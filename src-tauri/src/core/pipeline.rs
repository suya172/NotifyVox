use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use chrono::{Local, Utc};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::core::filter::{FilterAction, FilterPolicy};
use crate::core::formatter::TextFormatter;
use crate::core::history::HistoryStore;
use crate::core::models::{
    AudioDeviceInfo, HistoryEntry, NotificationEvent, Priority, SpeechRequest,
    VoicevoxSynthesisOptions, WavHeader,
};
use crate::core::queue::SpeechQueue;
use crate::core::settings::SettingsStore;
use crate::core::voicevox::{VoicevoxApi, VoicevoxEngineManager, VoicevoxError};

pub trait AudioPlayer: Send + Sync {
    fn get_output_devices(&self) -> Vec<AudioDeviceInfo>;

    fn play_pcm_stream(
        &self,
        header: WavHeader,
        chunk_rx: mpsc::Receiver<Vec<u8>>,
        volume: f32,
        output_device_id: Option<String>,
        interrupt_token: CancellationToken,
        abort_token: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>>;

    fn stop_playback(&self);
}

struct PreparedSentence {
    header_rx: oneshot::Receiver<Result<WavHeader, VoicevoxError>>,
    chunk_rx: mpsc::Receiver<Vec<u8>>,
    pump_handle: JoinHandle<Result<(), VoicevoxError>>,
    cancel_token: CancellationToken,
}

impl PreparedSentence {
    fn cancel(self) {
        self.cancel_token.cancel();
        self.pump_handle.abort();
    }
}

/// 通知受信からフィルタ判定・テキスト整形・キュー投入・文単位パイプライン合成再生・履歴記録までを統括する (SPEC §6.5)
pub struct NotificationPipeline {
    settings_store: Arc<SettingsStore>,
    filter_policy: Arc<FilterPolicy>,
    speech_queue: Arc<SpeechQueue>,
    voicevox_client: Arc<dyn VoicevoxApi>,
    engine_manager: Arc<VoicevoxEngineManager>,
    audio_player: Arc<dyn AudioPlayer>,
    history_store: Arc<HistoryStore>,
}

impl NotificationPipeline {
    pub fn new(
        settings_store: Arc<SettingsStore>,
        filter_policy: Arc<FilterPolicy>,
        speech_queue: Arc<SpeechQueue>,
        voicevox_client: Arc<dyn VoicevoxApi>,
        engine_manager: Arc<VoicevoxEngineManager>,
        audio_player: Arc<dyn AudioPlayer>,
        history_store: Arc<HistoryStore>,
    ) -> Arc<Self> {
        Arc::new(Self {
            settings_store,
            filter_policy,
            speech_queue,
            voicevox_client,
            engine_manager,
            audio_player,
            history_store,
        })
    }

    pub fn start(self: &Arc<Self>, stop_token: CancellationToken) {
        let this = Arc::clone(self);
        tokio::spawn(async move {
            this.worker_loop(stop_token).await;
        });
    }

    pub async fn handle_notification(&self, notification: NotificationEvent) {
        // SPEC §4.6-1: 通知を発行したアプリを候補一覧へ自動収集
        self.settings_store
            .register_discovered_app(&notification.app_id, &notification.app_name);

        let settings = self.settings_store.current();
        let decision = self.filter_policy.evaluate(&notification, &settings);

        if !decision.should_speak() {
            self.record_history_safe(&notification, false, decision.reject_reason.as_deref())
                .await;
            return;
        }

        // SPEC F21: エンジン未接続時はキューに保持せず破棄し、履歴にのみ残す
        if !self.engine_manager.is_connected() {
            info!(
                app = %notification.app_name,
                title = %notification.title.as_deref().unwrap_or("(なし)"),
                "VOICEVOX エンジン未接続のため通知読み上げをスキップしました"
            );
            self.record_history_safe(&notification, false, Some("VOICEVOX 未接続"))
                .await;
            return;
        }

        let formatted_text = if decision.action == FilterAction::Summarize {
            decision.summary_text.unwrap_or_default()
        } else {
            TextFormatter::format(
                &notification,
                &settings.reading,
                decision.app_template_override.as_deref(),
            )
        };

        if formatted_text.trim().is_empty() {
            self.record_history_safe(&notification, false, Some("整形後テキスト空"))
                .await;
            return;
        }

        self.speech_queue.enqueue(SpeechRequest {
            source: notification,
            text: formatted_text,
            speaker_id: decision.speaker_id,
            priority: decision.priority,
            is_test: false,
        });
    }

    /// トレイメニューや設定画面からの読み上げテストを実行する (SPEC F26)
    pub async fn enqueue_test_speech(
        &self,
        custom_text: Option<String>,
        style_id_override: Option<i32>,
    ) -> bool {
        if !self.engine_manager.is_connected() {
            let connected = self.engine_manager.refresh_now(CancellationToken::new()).await;
            if !connected {
                return false;
            }
        }

        let settings = self.settings_store.current();
        let text = match custom_text {
            Some(t) if !t.trim().is_empty() => t,
            _ => "NotifyVox。読み上げテストです。通知のストリーミング再生が正常に動作しています。"
                .to_string(),
        };

        let source = NotificationEvent {
            app_id: "NotifyVox.Test".to_string(),
            app_name: "NotifyVox".to_string(),
            title: Some("読み上げテスト".to_string()),
            body: text.clone(),
            received_at: Local::now().into(),
        };

        self.speech_queue.enqueue(SpeechRequest {
            source,
            text,
            speaker_id: style_id_override.unwrap_or(settings.voicevox.default_style_id),
            priority: Priority::High,
            is_test: true,
        });

        true
    }

    pub fn stop_current_speech(&self) {
        self.speech_queue.stop_current();
        self.audio_player.stop_playback();
    }

    pub fn clear_all_speech(&self) {
        self.speech_queue.clear_all();
        self.audio_player.stop_playback();
    }

    async fn worker_loop(&self, stop_token: CancellationToken) {
        while let Some(request) = self.speech_queue.dequeue(&stop_token).await {
            self.process_speech_request(request, &stop_token).await;
        }
    }

    async fn process_speech_request(&self, request: SpeechRequest, stop_token: &CancellationToken) {
        let scope = self
            .speech_queue
            .begin_active_speech(request.priority, stop_token);
        let sentences = TextFormatter::split_sentences(&request.text);
        if sentences.is_empty() {
            return;
        }

        let settings = self.settings_store.current();
        let synth_options = VoicevoxSynthesisOptions {
            speaker_id: request.speaker_id,
            default_speaker_id: settings.voicevox.default_style_id,
            speed_scale: settings.voicevox.speed_scale,
            pitch_scale: settings.voicevox.pitch_scale,
            intonation_scale: settings.voicevox.intonation_scale,
        };

        let mut any_sentence_played = false;
        let mut prefetched_next: Option<PreparedSentence> = None;

        // SPEC F22-3: 文単位パイプライン処理（現在の文を再生しながら次の文を先行合成する）
        let mut current_prepared = self.start_sentence_synthesis(
            sentences[0].clone(),
            settings.voicevox.endpoint.clone(),
            synth_options.clone(),
            &scope.abort_token,
        );

        for (i, _) in sentences.iter().enumerate() {
            if scope.abort_token.is_cancelled() || scope.chunk_interrupt_token.is_cancelled() {
                current_prepared.cancel();
                break;
            }

            if i + 1 < sentences.len() && !scope.chunk_interrupt_token.is_cancelled() {
                prefetched_next = Some(self.start_sentence_synthesis(
                    sentences[i + 1].clone(),
                    settings.voicevox.endpoint.clone(),
                    synth_options.clone(),
                    &scope.abort_token,
                ));
            }

            let PreparedSentence {
                header_rx,
                chunk_rx,
                pump_handle,
                cancel_token,
            } = current_prepared;

            match header_rx.await {
                Ok(Ok(header)) => {
                    if i == 0 {
                        let latency_ms = (Local::now().fixed_offset() - request.source.received_at)
                            .num_milliseconds();
                        info!(
                            app = %request.source.app_name,
                            speaker = request.speaker_id,
                            sentences = sentences.len(),
                            latency_ms,
                            "ストリーミング発話開始"
                        );
                    }

                    let play_res = self
                        .audio_player
                        .play_pcm_stream(
                            header,
                            chunk_rx,
                            settings.voicevox.volume,
                            Some(settings.voicevox.output_device.clone()),
                            scope.chunk_interrupt_token.clone(),
                            scope.abort_token.clone(),
                        )
                        .await;

                    if scope.abort_token.is_cancelled() || scope.chunk_interrupt_token.is_cancelled()
                    {
                        cancel_token.cancel();
                        pump_handle.abort();
                        if let Some(p) = prefetched_next.take() {
                            p.cancel();
                        }
                        break;
                    }

                    match (play_res, pump_handle.await) {
                        (Ok(()), Ok(Ok(()))) => {
                            any_sentence_played = true;
                        }
                        (_, Ok(Err(err))) if err.is_connection_failure() => {
                            warn!(app = %request.source.app_name, error = %err, "VOICEVOX エンジン通信エラーのため発話を中断しました");
                            self.engine_manager.report_communication_failure();
                            if let Some(p) = prefetched_next.take() {
                                p.cancel();
                            }
                            break;
                        }
                        (play_r, pump_r) => {
                            warn!(
                                index = i + 1,
                                total = sentences.len(),
                                app = %request.source.app_name,
                                play_err = ?play_r.err(),
                                pump_err = ?pump_r,
                                "文の合成・再生に失敗したためスキップします"
                            );
                        }
                    }
                }
                Ok(Err(err)) => {
                    pump_handle.abort();
                    if scope.abort_token.is_cancelled() || scope.chunk_interrupt_token.is_cancelled()
                    {
                        if let Some(p) = prefetched_next.take() {
                            p.cancel();
                        }
                        break;
                    }
                    if err.is_connection_failure() {
                        warn!(app = %request.source.app_name, error = %err, "VOICEVOX エンジン通信エラーのため発話を中断しました");
                        self.engine_manager.report_communication_failure();
                        if let Some(p) = prefetched_next.take() {
                            p.cancel();
                        }
                        break;
                    }
                    warn!(
                        index = i + 1,
                        total = sentences.len(),
                        app = %request.source.app_name,
                        error = %err,
                        "文の合成に失敗したためスキップします"
                    );
                }
                Err(_) => {
                    pump_handle.abort();
                    if scope.abort_token.is_cancelled() || scope.chunk_interrupt_token.is_cancelled()
                    {
                        if let Some(p) = prefetched_next.take() {
                            p.cancel();
                        }
                        break;
                    }
                    // pump_handle が header_tx を drop して失敗した場合のエラー確認
                    if let Ok(Err(err)) = pump_handle.await {
                        if err.is_connection_failure() {
                            warn!(app = %request.source.app_name, error = %err, "VOICEVOX エンジン通信エラーのため発話を中断しました");
                            self.engine_manager.report_communication_failure();
                            if let Some(p) = prefetched_next.take() {
                                p.cancel();
                            }
                            break;
                        }
                        warn!(
                            index = i + 1,
                            total = sentences.len(),
                            app = %request.source.app_name,
                            error = %err,
                            "文の合成に失敗したためスキップします"
                        );
                    }
                }
            }

            if let Some(next) = prefetched_next.take() {
                current_prepared = next;
            } else {
                break;
            }
        }

        if let Some(p) = prefetched_next.take() {
            p.cancel();
        }

        if !request.is_test {
            let reason = if any_sentence_played {
                None
            } else if scope.abort_token.is_cancelled() || scope.chunk_interrupt_token.is_cancelled()
            {
                Some("ユーザー停止または割込み")
            } else {
                Some("音声合成失敗")
            };
            self.record_history_safe(&request.source, any_sentence_played, reason)
                .await;
        }
    }

    fn start_sentence_synthesis(
        &self,
        sentence: String,
        endpoint: String,
        options: VoicevoxSynthesisOptions,
        abort_token: &CancellationToken,
    ) -> PreparedSentence {
        let cancel_token = abort_token.child_token();
        let (chunk_tx, chunk_rx) = mpsc::channel(64);
        let (header_tx, header_rx) = oneshot::channel();
        let client = Arc::clone(&self.voicevox_client);
        let ct_clone = cancel_token.clone();

        let pump_handle = tokio::spawn(async move {
            client
                .synthesize_sentence_to_channel(
                    endpoint,
                    sentence,
                    options,
                    chunk_tx,
                    header_tx,
                    ct_clone,
                )
                .await
        });

        PreparedSentence {
            header_rx,
            chunk_rx,
            pump_handle,
            cancel_token,
        }
    }

    async fn record_history_safe(
        &self,
        notification: &NotificationEvent,
        was_spoken: bool,
        reason: Option<&str>,
    ) {
        self.history_store
            .append(HistoryEntry {
                timestamp: Utc::now(),
                app_id: notification.app_id.clone(),
                app_name: notification.app_name.clone(),
                title: notification.title.clone(),
                body: notification.body.clone(),
                was_spoken,
                reason: reason.map(ToString::to_string),
            })
            .await;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use chrono::Duration;
    use tokio::sync::Notify;

    use super::*;
    use crate::core::filter::SystemClock;
    use crate::core::models::VoicevoxSpeakerInfo;
    use crate::core::queue::DEFAULT_MAX_CAPACITY;

    struct FakeVoicevoxClient;

    impl VoicevoxApi for FakeVoicevoxClient {
        fn get_version<'a>(
            &'a self,
            _endpoint: &'a str,
            _ct: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = Result<String, VoicevoxError>> + Send + 'a>> {
            Box::pin(async { Ok("0.26.0".to_string()) })
        }

        fn get_speakers<'a>(
            &'a self,
            _endpoint: &'a str,
            _ct: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = Result<Vec<VoicevoxSpeakerInfo>, VoicevoxError>> + Send + 'a>>
        {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn synthesize_sentence_to_channel(
            &self,
            _endpoint: String,
            _sentence: String,
            _options: VoicevoxSynthesisOptions,
            chunk_tx: mpsc::Sender<Vec<u8>>,
            header_tx: oneshot::Sender<Result<WavHeader, VoicevoxError>>,
            _ct: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = Result<(), VoicevoxError>> + Send + '_>> {
            Box::pin(async move {
                let _ = header_tx.send(Ok(WavHeader {
                    sample_rate: 24000,
                    channels: 1,
                    bits_per_sample: 16,
                }));
                let _ = chunk_tx.send(vec![1, 2, 3, 4]).await;
                Ok(())
            })
        }
    }

    struct FakeAudioPlayer {
        played_sentences: AtomicUsize,
        done_notify: Notify,
    }

    impl AudioPlayer for FakeAudioPlayer {
        fn get_output_devices(&self) -> Vec<AudioDeviceInfo> {
            Vec::new()
        }

        fn play_pcm_stream(
            &self,
            _header: WavHeader,
            mut chunk_rx: mpsc::Receiver<Vec<u8>>,
            _volume: f32,
            _output_device_id: Option<String>,
            _interrupt_token: CancellationToken,
            _abort_token: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
            Box::pin(async move {
                while chunk_rx.recv().await.is_some() {}
                self.played_sentences.fetch_add(1, Ordering::SeqCst);
                self.done_notify.notify_waiters();
                Ok(())
            })
        }

        fn stop_playback(&self) {}
    }

    #[tokio::test]
    async fn settings_and_history_stores_persist_prune_and_pipeline_executes_e2e() {
        let temp_dir = tempfile::tempdir().unwrap();
        let settings_path = temp_dir.path().join("settings.json");
        let history_path = temp_dir.path().join("history.jsonl");

        let settings_store = Arc::new(SettingsStore::new(Some(settings_path)));
        settings_store.register_discovered_app("Test.App", "テストアプリ");
        assert_eq!(1, settings_store.current().apps.len());
        assert!(!settings_store.current().apps[0].enabled);

        settings_store.update(|s| {
            let mut next = s.clone();
            next.apps[0].enabled = true;
            next.apps[0].style_id = Some(3);
            next
        });

        let history_store = Arc::new(HistoryStore::new(Some(history_path)));
        let now_utc = Utc::now();
        history_store
            .append(HistoryEntry {
                timestamp: now_utc - Duration::days(10),
                app_id: "Old".to_string(),
                app_name: "Old".to_string(),
                title: Some("T".to_string()),
                body: "B".to_string(),
                was_spoken: true,
                reason: None,
            })
            .await;
        history_store.prune_expired(7, now_utc).await;
        assert!(history_store.get_recent(200).is_empty());

        let vv_client: Arc<dyn VoicevoxApi> = Arc::new(FakeVoicevoxClient);
        let engine_manager =
            VoicevoxEngineManager::new(Arc::clone(&vv_client), Arc::clone(&settings_store));
        let audio_player = Arc::new(FakeAudioPlayer {
            played_sentences: AtomicUsize::new(0),
            done_notify: Notify::new(),
        });
        let filter_policy = Arc::new(FilterPolicy::new(Arc::new(SystemClock), None));
        let speech_queue = SpeechQueue::new(DEFAULT_MAX_CAPACITY);

        let pipeline = NotificationPipeline::new(
            Arc::clone(&settings_store),
            filter_policy,
            speech_queue,
            vv_client,
            Arc::clone(&engine_manager),
            audio_player.clone(),
            Arc::clone(&history_store),
        );

        let stop_ct = CancellationToken::new();
        engine_manager.start(stop_ct.clone()).await;
        pipeline.start(stop_ct.clone());

        pipeline
            .handle_notification(NotificationEvent {
                app_id: "Test.App".to_string(),
                app_name: "テストアプリ".to_string(),
                title: Some("お知らせ".to_string()),
                body: "1文目です！2文目ですか？".to_string(),
                received_at: Local::now().into(),
            })
            .await;

        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while audio_player.played_sentences.load(Ordering::SeqCst) < 3 {
                audio_player.done_notify.notified().await;
            }
        })
        .await
        .unwrap();

        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let rec = history_store.get_recent(200);
                if rec.len() == 1 && rec[0].was_spoken {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();

        stop_ct.cancel();
    }
}
