use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use tracing::warn;

use crate::core::models::Priority;

/// NotifyVox の永続化パス解決ヘルパー (SPEC §6.4)
pub struct NotifyVoxPaths;

impl NotifyVoxPaths {
    pub fn settings_directory() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("NotifyVox")
    }

    pub fn local_data_directory() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("NotifyVox")
    }

    pub fn default_settings_file_path() -> PathBuf {
        Self::settings_directory().join("settings.json")
    }

    pub fn default_history_file_path() -> PathBuf {
        Self::local_data_directory().join("history.jsonl")
    }

    pub fn default_logs_directory() -> PathBuf {
        Self::local_data_directory().join("logs")
    }

    pub fn webview2_data_directory() -> PathBuf {
        Self::local_data_directory().join("WebView2")
    }
}

/// アプリ設定ルートモデル (SPEC §6.3 settings.json 準拠)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub version: i32,
    pub voicevox: VoicevoxSettings,
    pub reading: ReadingSettings,
    pub apps: Vec<AppRule>,
    pub mute: MuteSettings,
    pub history: HistorySettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            version: 1,
            voicevox: VoicevoxSettings::default(),
            reading: ReadingSettings::default(),
            apps: Vec::new(),
            mute: MuteSettings::default(),
            history: HistorySettings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VoicevoxSettings {
    pub endpoint: String,
    pub engine_exe_path: String,
    pub auto_start_engine: bool,
    pub default_style_id: i32,
    pub speed_scale: f64,
    pub pitch_scale: f64,
    pub intonation_scale: f64,
    pub volume: f32,
    pub output_device: String,
}

impl Default for VoicevoxSettings {
    fn default() -> Self {
        Self {
            endpoint: "http://127.0.0.1:50021".to_string(),
            engine_exe_path: String::new(),
            auto_start_engine: false,
            default_style_id: 3, // ずんだもん (ノーマル)
            speed_scale: 1.05,
            pitch_scale: 0.0,
            intonation_scale: 1.0,
            volume: 0.8,
            output_device: String::new(),
        }
    }
}

impl VoicevoxSettings {
    /// SPEC §8: エンドポイントが localhost / ループバックアドレスかどうかを検証する。
    pub fn is_loopback_endpoint(endpoint: &str) -> bool {
        let Ok(url) = reqwest::Url::parse(endpoint) else {
            return false;
        };
        let Some(host) = url.host_str() else {
            return false;
        };
        let stripped = host.trim_start_matches('[').trim_end_matches(']');
        if stripped.eq_ignore_ascii_case("localhost") {
            return true;
        }
        if let Ok(ip) = stripped.parse::<IpAddr>() {
            return ip.is_loopback();
        }
        false
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReadingSettings {
    pub template: String,
    pub max_chars_per_notification: usize,
    pub append_omitted_suffix: bool,
    pub speak_url_as_word: bool,
    pub read_unread_on_startup: bool,
    pub max_unread_on_startup: usize,
}

impl Default for ReadingSettings {
    fn default() -> Self {
        Self {
            template: "{app}。{title}。{body}".to_string(),
            max_chars_per_notification: 200,
            append_omitted_suffix: true,
            speak_url_as_word: true,
            read_unread_on_startup: false,
            max_unread_on_startup: 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppRule {
    pub app_id: String,
    pub app_name: String,
    pub enabled: bool,
    pub style_id: Option<i32>,
    pub priority: Priority,
    pub template: Option<String>,
    pub mute_keywords: Vec<String>,
}

impl Default for AppRule {
    fn default() -> Self {
        Self {
            app_id: String::new(),
            app_name: String::new(),
            enabled: false,
            style_id: None,
            priority: Priority::Normal,
            template: None,
            mute_keywords: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MuteSettings {
    pub keywords: Vec<String>,
    pub quiet_hours: QuietHoursSettings,
    pub mute_when_fullscreen: bool,
    pub hotkey: String,
}

impl Default for MuteSettings {
    fn default() -> Self {
        Self {
            keywords: Vec::new(),
            quiet_hours: QuietHoursSettings::default(),
            mute_when_fullscreen: false,
            hotkey: "Ctrl+Alt+M".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuietHoursSettings {
    pub enabled: bool,
    pub start: String,
    pub end: String,
}

impl Default for QuietHoursSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            start: "23:00".to_string(),
            end: "07:00".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HistorySettings {
    pub retention_days: i64,
}

impl Default for HistorySettings {
    fn default() -> Self {
        Self { retention_days: 7 }
    }
}

/// settings.json のスレッドセーフな読み書きと即時反映通知を担うストア (SPEC §6.1, §6.3, F25)
pub struct SettingsStore {
    file_path: PathBuf,
    current: RwLock<AppSettings>,
    tx: broadcast::Sender<AppSettings>,
}

impl SettingsStore {
    pub fn new(file_path: Option<PathBuf>) -> Self {
        let path = file_path.unwrap_or_else(NotifyVoxPaths::default_settings_file_path);
        let initial = Self::load_or_create_default(&path);
        let (tx, _) = broadcast::channel(64);
        Self {
            file_path: path,
            current: RwLock::new(initial),
            tx,
        }
    }

    pub fn current(&self) -> AppSettings {
        self.current.read().expect("SettingsStore lock poisoned").clone()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AppSettings> {
        self.tx.subscribe()
    }

    pub fn save(&self, settings: AppSettings) {
        {
            let mut guard = self.current.write().expect("SettingsStore lock poisoned");
            *guard = settings.clone();
            Self::persist_unsafe(&self.file_path, &guard);
        }
        let _ = self.tx.send(settings);
    }

    pub fn update<F>(&self, mutator: F) -> bool
    where
        F: FnOnce(&AppSettings) -> AppSettings,
    {
        let updated = {
            let mut guard = self.current.write().expect("SettingsStore lock poisoned");
            let next = mutator(&guard);
            if *guard == next {
                return false;
            }
            *guard = next.clone();
            Self::persist_unsafe(&self.file_path, &guard);
            next
        };
        let _ = self.tx.send(updated);
        true
    }

    /// SPEC §4.6-1: 通知を受け取ったアプリを自動収集し、未登録であれば無効状態 (enabled=false) で候補リストに追加する。
    /// 表示名が変わった場合は表示名のみ更新する。
    pub fn register_discovered_app(&self, app_id: &str, app_name: &str) {
        if app_id.trim().is_empty() {
            return;
        }

        let changed = {
            let mut guard = self.current.write().expect("SettingsStore lock poisoned");
            let existing_idx = guard
                .apps
                .iter()
                .position(|a| a.app_id.eq_ignore_ascii_case(app_id));

            match existing_idx {
                None => {
                    guard.apps.push(AppRule {
                        app_id: app_id.to_string(),
                        app_name: app_name.to_string(),
                        enabled: false,
                        ..Default::default()
                    });
                    Self::persist_unsafe(&self.file_path, &guard);
                    tracing::info!(app_name = %app_name, app_id = %app_id, "新規通知元アプリを候補登録しました");
                    Some(guard.clone())
                }
                Some(idx) if !app_name.trim().is_empty() && guard.apps[idx].app_name != app_name => {
                    guard.apps[idx].app_name = app_name.to_string();
                    Self::persist_unsafe(&self.file_path, &guard);
                    Some(guard.clone())
                }
                _ => None,
            }
        };

        if let Some(next) = changed {
            let _ = self.tx.send(next);
        }
    }

    fn load_or_create_default(path: &Path) -> AppSettings {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }

        if !path.exists() {
            let defaults = AppSettings::default();
            Self::persist_unsafe(path, &defaults);
            return defaults;
        }

        match std::fs::read_to_string(path) {
            Ok(json) => {
                // UTF-8 BOM 付きで保存されていた場合にも対応
                let trimmed = json.trim_start_matches('\u{FEFF}');
                match serde_json::from_str::<AppSettings>(trimmed) {
                    Ok(loaded) => return loaded,
                    Err(err) => {
                        warn!(error = %err, path = %path.display(), "設定ファイルのパースに失敗したため既定値で復旧します");
                        Self::try_backup_corrupted_file(path);
                    }
                }
            }
            Err(err) => {
                warn!(error = %err, path = %path.display(), "設定ファイルの読み込みに失敗したため既定値で復旧します");
                Self::try_backup_corrupted_file(path);
            }
        }

        let fallback = AppSettings::default();
        Self::persist_unsafe(path, &fallback);
        fallback
    }

    fn persist_unsafe(path: &Path, settings: &AppSettings) {
        if let Some(dir) = path.parent() {
            if let Err(err) = std::fs::create_dir_all(dir) {
                warn!(error = %err, path = %dir.display(), "設定ディレクトリの作成に失敗しました");
                return;
            }
        }

        let json = match serde_json::to_string_pretty(settings) {
            Ok(s) => s,
            Err(err) => {
                warn!(error = %err, "設定のシリアライズに失敗しました");
                return;
            }
        };

        let tmp_path = path.with_extension("json.tmp");
        if let Err(err) = std::fs::write(&tmp_path, json.as_bytes()) {
            warn!(error = %err, path = %tmp_path.display(), "設定一時ファイルの書き込みに失敗しました");
            return;
        }

        if let Err(err) = std::fs::rename(&tmp_path, path) {
            // Windows の一部環境・ファイルシステムで上書き rename が失敗する場合のフォールバック
            if std::fs::remove_file(path).is_ok() {
                if let Err(err2) = std::fs::rename(&tmp_path, path) {
                    warn!(error = %err2, path = %path.display(), "設定ファイルの保存に失敗しました");
                }
            } else {
                warn!(error = %err, path = %path.display(), "設定ファイルの保存に失敗しました");
            }
        }
    }

    fn try_backup_corrupted_file(path: &Path) {
        if path.exists() {
            let stamp = chrono::Local::now().format("%Y%m%d%H%M%S");
            let backup = PathBuf::from(format!("{}.corrupt.{}", path.display(), stamp));
            let _ = std::fs::rename(path, backup);
        }
    }
}
