use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use futures_util::TryStreamExt;
use serde_json::Value;
use thiserror::Error;
use tokio::io::AsyncReadExt;
use tokio::sync::{broadcast, mpsc};
use tokio_util::io::StreamReader;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::core::models::{VoicevoxSpeakerInfo, VoicevoxSynthesisOptions, WavHeader};
use crate::core::settings::SettingsStore;
use crate::core::wav::read_wav_header;

pub const CONSECUTIVE_FAILURE_FALLBACK_THRESHOLD: usize = 5; // SPEC §7
const RECONNECT_INTERVAL_SECS: u64 = 30; // SPEC §7

#[derive(Debug, Error)]
pub enum VoicevoxError {
    #[error("VOICEVOX 通信エラー: {0}")]
    Transport(String),
    #[error("VOICEVOX HTTP エラー ({status}): {message}")]
    HttpStatus { status: u16, message: String },
    #[error("VOICEVOX 合成リクエストがタイムアウトしました")]
    Timeout,
    #[error("VOICEVOX 応答データが不正です: {0}")]
    InvalidData(String),
    #[error("キャンセルされました")]
    Cancelled,
}

impl VoicevoxError {
    /// エンジン未起動・切断とみなすべき接続エラーかどうか
    pub fn is_connection_failure(&self) -> bool {
        matches!(self, VoicevoxError::Transport(_))
    }
}

pub trait VoicevoxApi: Send + Sync {
    fn get_version<'a>(
        &'a self,
        endpoint: &'a str,
        ct: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<String, VoicevoxError>> + Send + 'a>>;

    fn get_speakers<'a>(
        &'a self,
        endpoint: &'a str,
        ct: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<VoicevoxSpeakerInfo>, VoicevoxError>> + Send + 'a>>;

    fn synthesize_sentence_to_channel(
        &self,
        endpoint: String,
        sentence: String,
        options: VoicevoxSynthesisOptions,
        chunk_tx: mpsc::Sender<Vec<u8>>,
        header_tx: tokio::sync::oneshot::Sender<Result<WavHeader, VoicevoxError>>,
        ct: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<(), VoicevoxError>> + Send + '_>>;
}

/// VOICEVOX エンジン (0.26.0+) との HTTP 通信・ストリーミング音声合成・フォールバックを担うクライアント (SPEC §4.5 F21-F24, §7)
pub struct VoicevoxClient {
    http: reqwest::Client,
    sentence_timeout: Duration,
    streaming_support_cache: RwLock<HashMap<i32, bool>>,
    consecutive_failures: AtomicUsize,
    fallback_speaker_active: AtomicBool,
}

impl VoicevoxClient {
    pub fn new(sentence_timeout: Option<Duration>) -> Arc<Self> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("reqwest client build");
        Arc::new(Self {
            http,
            sentence_timeout: sentence_timeout.unwrap_or_else(|| Duration::from_secs(10)), // SPEC F24
            streaming_support_cache: RwLock::new(HashMap::new()),
            consecutive_failures: AtomicUsize::new(0),
            fallback_speaker_active: AtomicBool::new(false),
        })
    }

    fn normalize_endpoint(endpoint: &str) -> Result<reqwest::Url, VoicevoxError> {
        let trimmed = if endpoint.trim().is_empty() {
            "http://127.0.0.1:50021/"
        } else if endpoint.ends_with('/') {
            endpoint
        } else {
            // allocate below
            endpoint
        };
        let owned = if trimmed.ends_with('/') {
            trimmed.to_string()
        } else {
            format!("{trimmed}/")
        };
        reqwest::Url::parse(&owned)
            .map_err(|e| VoicevoxError::InvalidData(format!("不正なエンドポイント URL: {e}")))
    }

    fn resolve_effective_speaker_id(&self, options: &VoicevoxSynthesisOptions) -> i32 {
        if self.fallback_speaker_active.load(Ordering::Relaxed)
            && options.speaker_id != options.default_speaker_id
        {
            return options.default_speaker_id;
        }
        options.speaker_id
    }

    fn record_failure(&self, options: &VoicevoxSynthesisOptions) {
        let count = self.consecutive_failures.fetch_add(1, Ordering::SeqCst) + 1;
        if count >= CONSECUTIVE_FAILURE_FALLBACK_THRESHOLD
            && !self.fallback_speaker_active.load(Ordering::Relaxed)
            && options.speaker_id != options.default_speaker_id
        {
            self.fallback_speaker_active.store(true, Ordering::Relaxed);
            warn!(
                count,
                default_speaker_id = options.default_speaker_id,
                "音声合成が連続失敗したため既定話者スタイルへフォールバックします (SPEC §7)"
            );
        }
    }

    fn should_fallback_to_standard_synthesis(status: reqwest::StatusCode) -> bool {
        matches!(
            status.as_u16(),
            404 | 400 | 405 | 422 | 501
        )
    }

    async fn create_audio_query(
        &self,
        base_url: &reqwest::Url,
        sentence: &str,
        speaker_id: i32,
        options: &VoicevoxSynthesisOptions,
    ) -> Result<String, VoicevoxError> {
        let mut url = base_url
            .join("audio_query")
            .map_err(|e| VoicevoxError::InvalidData(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("text", sentence)
            .append_pair("speaker", &speaker_id.to_string());

        let resp = self
            .http
            .post(url)
            .send()
            .await
            .map_err(|e| VoicevoxError::Transport(e.to_string()))?;

        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            return Err(VoicevoxError::HttpStatus {
                status,
                message: "audio_query 失敗".to_string(),
            });
        }

        let mut node: Value = resp
            .json()
            .await
            .map_err(|e| VoicevoxError::InvalidData(format!("audio_query JSON 応答が不正です: {e}")))?;

        let obj = node.as_object_mut().ok_or_else(|| {
            VoicevoxError::InvalidData("VOICEVOX audio_query の応答 JSON がオブジェクトではありません".to_string())
        })?;

        // SPEC F23: 話速・音高・抑揚を適用
        obj.insert("speedScale".to_string(), Value::from(options.speed_scale));
        obj.insert("pitchScale".to_string(), Value::from(options.pitch_scale));
        obj.insert("intonationScale".to_string(), Value::from(options.intonation_scale));

        serde_json::to_string(&node)
            .map_err(|e| VoicevoxError::InvalidData(e.to_string()))
    }

    async fn post_synthesis_request(
        &self,
        base_url: &reqwest::Url,
        path: &str,
        speaker_id: i32,
        query_json: &str,
        include_segment_length: bool,
    ) -> Result<reqwest::Response, VoicevoxError> {
        let mut url = base_url
            .join(path)
            .map_err(|e| VoicevoxError::InvalidData(e.to_string()))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("speaker", &speaker_id.to_string());
            if include_segment_length {
                qp.append_pair("segment_length", "0.3");
            }
            qp.append_pair("enable_interrogative_upspeak", "true");
        }

        self.http
            .post(url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(query_json.to_string())
            .send()
            .await
            .map_err(|e| VoicevoxError::Transport(e.to_string()))
    }

    async fn synthesize_inner(
        &self,
        endpoint: &str,
        sentence: &str,
        options: &VoicevoxSynthesisOptions,
        chunk_tx: mpsc::Sender<Vec<u8>>,
        mut header_tx: Option<tokio::sync::oneshot::Sender<Result<WavHeader, VoicevoxError>>>,
        ct: CancellationToken,
    ) -> Result<(), VoicevoxError> {
        if sentence.trim().is_empty() {
            return Err(VoicevoxError::InvalidData("空文は合成できません".to_string()));
        }

        let base_url = Self::normalize_endpoint(endpoint)?;
        let speaker_id = self.resolve_effective_speaker_id(options);

        let query_json = self
            .create_audio_query(&base_url, sentence, speaker_id, options)
            .await?;

        let try_streaming = self
            .streaming_support_cache
            .read()
            .expect("cache lock poisoned")
            .get(&speaker_id)
            .copied()
            .unwrap_or(true);

        let mut synth_resp: Option<reqwest::Response> = None;

        if try_streaming {
            let resp = self
                .post_synthesis_request(&base_url, "streaming_synthesis", speaker_id, &query_json, true)
                .await?;

            if !resp.status().is_success() && Self::should_fallback_to_standard_synthesis(resp.status()) {
                info!(
                    speaker_id,
                    status = resp.status().as_u16(),
                    "/streaming_synthesis が非対応ステータスのため /synthesis へフォールバックします"
                );
                self.streaming_support_cache
                    .write()
                    .expect("cache lock poisoned")
                    .insert(speaker_id, false);
            } else {
                synth_resp = Some(resp);
            }
        }

        let resp = match synth_resp {
            Some(r) => r,
            None => {
                self.post_synthesis_request(&base_url, "synthesis", speaker_id, &query_json, false)
                    .await?
            }
        };

        if !resp.status().is_success() {
            return Err(VoicevoxError::HttpStatus {
                status: resp.status().as_u16(),
                message: "音声合成 API がエラーを返しました".to_string(),
            });
        }

        let byte_stream = resp.bytes_stream().map_err(std::io::Error::other);
        let mut reader = StreamReader::new(byte_stream);

        let header = read_wav_header(&mut reader)
            .await
            .map_err(|e| VoicevoxError::InvalidData(e.to_string()))?;

        if let Some(tx) = header_tx.take() {
            let _ = tx.send(Ok(header));
        }

        let mut buf = vec![0u8; 8192];
        loop {
            tokio::select! {
                _ = ct.cancelled() => return Err(VoicevoxError::Cancelled),
                read_res = reader.read(&mut buf) => {
                    match read_res {
                        Ok(0) => break,
                        Ok(n) => {
                            if chunk_tx.send(buf[..n].to_vec()).await.is_err() {
                                break;
                            }
                        }
                        Err(e) => return Err(VoicevoxError::Transport(e.to_string())),
                    }
                }
            }
        }

        self.consecutive_failures.store(0, Ordering::SeqCst);
        if options.speaker_id == speaker_id {
            self.fallback_speaker_active.store(false, Ordering::Relaxed);
        }

        Ok(())
    }
}

impl VoicevoxApi for VoicevoxClient {
    fn get_version<'a>(
        &'a self,
        endpoint: &'a str,
        ct: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<String, VoicevoxError>> + Send + 'a>> {
        Box::pin(async move {
            let base_url = Self::normalize_endpoint(endpoint)?;
            let url = base_url
                .join("version")
                .map_err(|e| VoicevoxError::InvalidData(e.to_string()))?;

            let req_fut = async {
                let resp = self
                    .http
                    .get(url)
                    .send()
                    .await
                    .map_err(|e| VoicevoxError::Transport(e.to_string()))?;
                if !resp.status().is_success() {
                    return Err(VoicevoxError::HttpStatus {
                        status: resp.status().as_u16(),
                        message: "version 取得失敗".to_string(),
                    });
                }
                let raw = resp
                    .text()
                    .await
                    .map_err(|e| VoicevoxError::Transport(e.to_string()))?;
                Ok(raw.trim().trim_matches('"').to_string())
            };

            tokio::select! {
                _ = ct.cancelled() => Err(VoicevoxError::Cancelled),
                _ = tokio::time::sleep(Duration::from_secs(3)) => Err(VoicevoxError::Timeout),
                res = req_fut => res,
            }
        })
    }

    fn get_speakers<'a>(
        &'a self,
        endpoint: &'a str,
        ct: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<VoicevoxSpeakerInfo>, VoicevoxError>> + Send + 'a>> {
        Box::pin(async move {
            let base_url = Self::normalize_endpoint(endpoint)?;
            let url = base_url
                .join("speakers")
                .map_err(|e| VoicevoxError::InvalidData(e.to_string()))?;

            let req_fut = async {
                let resp = self
                    .http
                    .get(url)
                    .send()
                    .await
                    .map_err(|e| VoicevoxError::Transport(e.to_string()))?;
                if !resp.status().is_success() {
                    return Err(VoicevoxError::HttpStatus {
                        status: resp.status().as_u16(),
                        message: "speakers 取得失敗".to_string(),
                    });
                }
                let speakers: Vec<VoicevoxSpeakerInfo> = resp
                    .json()
                    .await
                    .map_err(|e| VoicevoxError::InvalidData(format!("speakers JSON 不正: {e}")))?;

                {
                    let mut cache = self
                        .streaming_support_cache
                        .write()
                        .expect("cache lock poisoned");
                    for sp in &speakers {
                        for st in &sp.styles {
                            cache.insert(st.id, st.supports_streaming());
                        }
                    }
                }
                Ok(speakers)
            };

            tokio::select! {
                _ = ct.cancelled() => Err(VoicevoxError::Cancelled),
                _ = tokio::time::sleep(Duration::from_secs(5)) => Err(VoicevoxError::Timeout),
                res = req_fut => res,
            }
        })
    }

    fn synthesize_sentence_to_channel(
        &self,
        endpoint: String,
        sentence: String,
        options: VoicevoxSynthesisOptions,
        chunk_tx: mpsc::Sender<Vec<u8>>,
        header_tx: tokio::sync::oneshot::Sender<Result<WavHeader, VoicevoxError>>,
        ct: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<(), VoicevoxError>> + Send + '_>> {
        Box::pin(async move {
            // header_tx を確実に応答できるようにセルに保持
            let header_slot = Arc::new(Mutex::new(Some(header_tx)));
            let header_tx_take = header_slot.lock().unwrap().take();

            let work = self.synthesize_inner(&endpoint, &sentence, &options, chunk_tx, header_tx_take, ct.clone());
            let timeout = self.sentence_timeout;

            let res = tokio::select! {
                _ = ct.cancelled() => Err(VoicevoxError::Cancelled),
                _ = tokio::time::sleep(timeout) => Err(VoicevoxError::Timeout),
                r = work => r,
            };

            if let Err(ref err) = res {
                if !matches!(err, VoicevoxError::Cancelled) {
                    self.record_failure(&options);
                }
            }
            res
        })
    }
}

struct EngineState {
    is_connected: bool,
    engine_version: Option<String>,
    last_checked_endpoint: String,
    speakers: Vec<VoicevoxSpeakerInfo>,
    startup_notice_raised: bool,
}

/// VOICEVOX エンジンの接続状態監視・起動時自動起動・30秒周期の再接続試行を担うマネージャ (SPEC §4.5 F21, §7)
pub struct VoicevoxEngineManager {
    client: Arc<dyn VoicevoxApi>,
    settings_store: Arc<SettingsStore>,
    state: Mutex<EngineState>,
    state_changed_tx: broadcast::Sender<bool>,
    speakers_updated_tx: broadcast::Sender<Vec<VoicevoxSpeakerInfo>>,
    manual_guidance_tx: broadcast::Sender<()>,
}

impl VoicevoxEngineManager {
    pub fn new(client: Arc<dyn VoicevoxApi>, settings_store: Arc<SettingsStore>) -> Arc<Self> {
        let (state_changed_tx, _) = broadcast::channel(32);
        let (speakers_updated_tx, _) = broadcast::channel(16);
        let (manual_guidance_tx, _) = broadcast::channel(8);

        Arc::new(Self {
            client,
            settings_store,
            state: Mutex::new(EngineState {
                is_connected: false,
                engine_version: None,
                last_checked_endpoint: String::new(),
                speakers: Vec::new(),
                startup_notice_raised: false,
            }),
            state_changed_tx,
            speakers_updated_tx,
            manual_guidance_tx,
        })
    }

    pub fn is_connected(&self) -> bool {
        self.state.lock().expect("EngineState lock poisoned").is_connected
    }

    pub fn engine_version(&self) -> Option<String> {
        self.state
            .lock()
            .expect("EngineState lock poisoned")
            .engine_version
            .clone()
    }

    pub fn speakers(&self) -> Vec<VoicevoxSpeakerInfo> {
        self.state
            .lock()
            .expect("EngineState lock poisoned")
            .speakers
            .clone()
    }

    pub fn subscribe_connection_state(&self) -> broadcast::Receiver<bool> {
        self.state_changed_tx.subscribe()
    }

    pub fn subscribe_speakers(&self) -> broadcast::Receiver<Vec<VoicevoxSpeakerInfo>> {
        self.speakers_updated_tx.subscribe()
    }

    pub fn subscribe_manual_guidance(&self) -> broadcast::Receiver<()> {
        self.manual_guidance_tx.subscribe()
    }

    pub async fn start(self: &Arc<Self>, stop_token: CancellationToken) {
        let mut connected = self.check_connection_once(stop_token.clone()).await;
        if !connected {
            let vv = self.settings_store.current().voicevox;
            if vv.auto_start_engine && !vv.engine_exe_path.trim().is_empty() && Path::new(&vv.engine_exe_path).exists() {
                connected = self
                    .try_auto_start_engine(&vv.engine_exe_path, stop_token.clone())
                    .await;
            }

            if !connected {
                let should_notify = {
                    let mut guard = self.state.lock().expect("EngineState lock poisoned");
                    if !guard.startup_notice_raised {
                        guard.startup_notice_raised = true;
                        true
                    } else {
                        false
                    }
                };
                if should_notify {
                    let _ = self.manual_guidance_tx.send(());
                }
            }
        }

        // 30秒周期再接続 + 設定のエンドポイント変更即検知ループ
        let this = Arc::clone(self);
        let mut settings_rx = self.settings_store.subscribe();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(RECONNECT_INTERVAL_SECS));
            // 最初の tick は即時発火するのでスキップ
            interval.tick().await;

            loop {
                tokio::select! {
                    _ = stop_token.cancelled() => break,
                    _ = interval.tick() => {
                        this.check_connection_once(stop_token.clone()).await;
                    }
                    res = settings_rx.recv() => {
                        if let Ok(next_settings) = res {
                            let endpoint_changed = {
                                let guard = this.state.lock().expect("EngineState lock poisoned");
                                !guard.last_checked_endpoint.eq_ignore_ascii_case(&next_settings.voicevox.endpoint)
                            };
                            if endpoint_changed {
                                this.check_connection_once(stop_token.clone()).await;
                            }
                        }
                    }
                }
            }
        });
    }

    pub async fn refresh_now(&self, ct: CancellationToken) -> bool {
        self.check_connection_once(ct).await
    }

    pub fn report_communication_failure(&self) {
        self.update_connection_state(false, None);
    }

    async fn try_auto_start_engine(&self, exe_path: &str, ct: CancellationToken) -> bool {
        info!(exe_path = %exe_path, "VOICEVOX エンジンの自動起動を試みます");
        let work_dir = Path::new(exe_path).parent().unwrap_or_else(|| Path::new("."));
        let mut cmd = std::process::Command::new(exe_path);
        cmd.current_dir(work_dir);
        if let Err(err) = cmd.spawn() {
            warn!(error = %err, exe_path = %exe_path, "VOICEVOX エンジンの起動に失敗しました");
            return false;
        }

        for _ in 0..15 {
            tokio::select! {
                _ = ct.cancelled() => return false,
                _ = tokio::time::sleep(Duration::from_secs(1)) => {}
            }
            if self.check_connection_once(ct.clone()).await {
                info!("VOICEVOX エンジンの自動起動と接続に成功しました");
                return true;
            }
        }
        false
    }

    async fn check_connection_once(&self, ct: CancellationToken) -> bool {
        let endpoint = self.settings_store.current().voicevox.endpoint;
        {
            let mut guard = self.state.lock().expect("EngineState lock poisoned");
            guard.last_checked_endpoint = endpoint.clone();
        }

        match self.client.get_version(&endpoint, ct.clone()).await {
            Ok(version) => {
                let was_connected = self.is_connected();
                let speakers_empty = self.speakers().is_empty();
                self.update_connection_state(true, Some(version));

                if !was_connected || speakers_empty {
                    if let Ok(speakers) = self.client.get_speakers(&endpoint, ct).await {
                        {
                            let mut guard = self.state.lock().expect("EngineState lock poisoned");
                            guard.speakers = speakers.clone();
                        }
                        let _ = self.speakers_updated_tx.send(speakers);
                    }
                }
                true
            }
            Err(_) => {
                if self.is_connected() {
                    warn!(endpoint = %endpoint, "VOICEVOX エンジンとの接続が失われました。30秒ごとに再接続を試行します。");
                }
                self.update_connection_state(false, None);
                false
            }
        }
    }

    fn update_connection_state(&self, connected: bool, version: Option<String>) {
        let changed = {
            let mut guard = self.state.lock().expect("EngineState lock poisoned");
            let c = guard.is_connected != connected;
            guard.is_connected = connected;
            guard.engine_version = version.clone();
            c
        };

        if changed {
            if connected {
                info!(version = ?version, "VOICEVOX エンジンへ接続しました");
            }
            let _ = self.state_changed_tx.send(connected);
        }
    }
}

#[cfg(test)]
mod tests {
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::core::wav::tests::build_test_wav;

    #[tokio::test]
    async fn voicevox_client_falls_back_to_standard_synthesis_when_streaming_returns_404() {
        let server = MockServer::start().await;
        let pcm = vec![1u8, 2, 3, 4, 5, 6, 7, 8];
        let wav = build_test_wav(24000, 1, 16, &pcm);

        Mock::given(method("POST"))
            .and(path("/audio_query"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"speedScale":1.0,"pitchScale":0.0,"intonationScale":1.0}"#),
            )
            .expect(1)
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/streaming_synthesis"))
            .respond_with(ResponseTemplate::new(404))
            .expect(1)
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/synthesis"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(wav))
            .expect(1)
            .mount(&server)
            .await;

        let client = VoicevoxClient::new(None);
        let (chunk_tx, mut chunk_rx) = mpsc::channel(16);
        let (header_tx, header_rx) = tokio::sync::oneshot::channel();
        let ct = CancellationToken::new();

        client
            .synthesize_sentence_to_channel(
                server.uri(),
                "テスト文です。".to_string(),
                VoicevoxSynthesisOptions {
                    speaker_id: 99,
                    default_speaker_id: 3,
                    speed_scale: 1.2,
                    ..Default::default()
                },
                chunk_tx,
                header_tx,
                ct,
            )
            .await
            .unwrap();

        let header = header_rx.await.unwrap().unwrap();
        assert_eq!(24000, header.sample_rate);

        let mut received = Vec::new();
        while let Some(c) = chunk_rx.recv().await {
            received.extend_from_slice(&c);
        }
        assert_eq!(pcm, received);
    }

    #[tokio::test]
    async fn voicevox_client_falls_back_to_default_speaker_after_5_consecutive_failures() {
        let server = MockServer::start().await;
        let wav = build_test_wav(24000, 1, 16, &[1, 2]);

        Mock::given(method("POST"))
            .and(path("/audio_query"))
            .and(query_param("speaker", "999"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/audio_query"))
            .and(query_param("speaker", "3"))
            .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"speedScale":1.0}"#))
            .expect(1)
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/streaming_synthesis"))
            .and(query_param("speaker", "3"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(wav))
            .expect(1)
            .mount(&server)
            .await;

        let client = VoicevoxClient::new(None);
        let opts = VoicevoxSynthesisOptions {
            speaker_id: 999,
            default_speaker_id: 3,
            ..Default::default()
        };

        for _ in 0..5 {
            let (chunk_tx, _) = mpsc::channel(4);
            let (header_tx, _) = tokio::sync::oneshot::channel();
            let err = client
                .synthesize_sentence_to_channel(
                    server.uri(),
                    "失敗する話者".to_string(),
                    opts.clone(),
                    chunk_tx,
                    header_tx,
                    CancellationToken::new(),
                )
                .await
                .unwrap_err();
            assert!(matches!(err, VoicevoxError::HttpStatus { status: 500, .. }));
        }

        // 6回目は既定話者 (speaker=3) へ自動フォールバックして成功 (SPEC §7)
        let (chunk_tx, _) = mpsc::channel(4);
        let (header_tx, header_rx) = tokio::sync::oneshot::channel();
        client
            .synthesize_sentence_to_channel(
                server.uri(),
                "フォールバック成功".to_string(),
                opts,
                chunk_tx,
                header_tx,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(24000, header_rx.await.unwrap().unwrap().sample_rate);
    }
}
