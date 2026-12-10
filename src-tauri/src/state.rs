use std::str::FromStr;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

use serde::Serialize;
use tauri::menu::CheckMenuItem;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::core::filter::{Clock, FilterPolicy, FullscreenDetector, SystemClock};
use crate::core::history::HistoryStore;
use crate::core::models::{
    AudioDeviceInfo, HistoryEntry, NotificationAccessState, VoicevoxSpeakerInfo,
};
use crate::core::pipeline::{AudioPlayer, NotificationPipeline};
use crate::core::queue::{SpeechQueue, DEFAULT_MAX_CAPACITY};
use crate::core::settings::{AppSettings, NotifyVoxPaths, SettingsStore};
use crate::core::voicevox::{VoicevoxApi, VoicevoxClient, VoicevoxEngineManager};
use crate::tray_icon::{create_tray_icon, TrayVisualState};
use crate::windows_os::audio::WasapiAudioPlayer;
use crate::windows_os::fullscreen::Win32FullscreenDetector;
use crate::windows_os::notifications::WindowsNotificationWatcher;

pub const TRAY_ID: &str = "main-tray";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusSnapshot {
    pub is_engine_connected: bool,
    pub engine_version: Option<String>,
    pub engine_status_text: String,
    pub speakers: Vec<VoicevoxSpeakerInfo>,
    pub access_state: NotificationAccessState,
    pub is_notification_access_warning_visible: bool,
    pub notification_access_message: String,
    pub is_manually_muted: bool,
    pub hotkey_status_text: String,
    pub is_hotkey_active: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStatePayload {
    pub settings: AppSettings,
    pub status: StatusSnapshot,
    pub output_devices: Vec<AudioDeviceInfo>,
    pub is_startup_enabled: bool,
    pub recent_history: Vec<HistoryEntry>,
}

#[derive(Debug, Clone, Default)]
pub struct HotkeyState {
    pub spec: String,
    pub is_active: bool,
    pub status_text: String,
}

pub struct TrayHandles {
    pub mute_item: CheckMenuItem<Wry>,
}

pub struct AppRuntime {
    pub settings_store: Arc<SettingsStore>,
    pub history_store: Arc<HistoryStore>,
    pub filter_policy: Arc<FilterPolicy>,
    pub speech_queue: Arc<SpeechQueue>,
    pub voicevox_client: Arc<VoicevoxClient>,
    pub engine_manager: Arc<VoicevoxEngineManager>,
    pub audio_player: Arc<WasapiAudioPlayer>,
    pub pipeline: Arc<NotificationPipeline>,
    pub notification_watcher: Arc<WindowsNotificationWatcher>,
    pub stop_token: CancellationToken,
    pub is_exiting: Arc<AtomicBool>,
    pub hotkey_state: RwLock<HotkeyState>,
    pub tray_handles: Mutex<Option<TrayHandles>>,
}

impl AppRuntime {
    pub fn initialize() -> Arc<Self> {
        let settings_store = Arc::new(SettingsStore::new(None));
        let history_store = Arc::new(HistoryStore::new(None));
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let fullscreen: Arc<dyn FullscreenDetector> = Arc::new(Win32FullscreenDetector);
        let filter_policy = Arc::new(FilterPolicy::new(clock, Some(fullscreen)));
        let speech_queue = SpeechQueue::new(DEFAULT_MAX_CAPACITY);
        let voicevox_client = VoicevoxClient::new(None);
        let vv_api: Arc<dyn VoicevoxApi> = voicevox_client.clone();
        let engine_manager = VoicevoxEngineManager::new(vv_api.clone(), settings_store.clone());
        let audio_player = WasapiAudioPlayer::new();
        let audio_api: Arc<dyn AudioPlayer> = audio_player.clone();
        let pipeline = NotificationPipeline::new(
            settings_store.clone(),
            filter_policy.clone(),
            speech_queue.clone(),
            vv_api,
            engine_manager.clone(),
            audio_api,
            history_store.clone(),
        );
        let notification_watcher = WindowsNotificationWatcher::new(settings_store.clone());

        Arc::new(Self {
            settings_store,
            history_store,
            filter_policy,
            speech_queue,
            voicevox_client,
            engine_manager,
            audio_player,
            pipeline,
            notification_watcher,
            stop_token: CancellationToken::new(),
            is_exiting: Arc::new(AtomicBool::new(false)),
            hotkey_state: RwLock::new(HotkeyState {
                spec: String::new(),
                is_active: false,
                status_text: "未登録".to_string(),
            }),
            tray_handles: Mutex::new(None),
        })
    }

    pub fn status_snapshot(&self) -> StatusSnapshot {
        let connected = self.engine_manager.is_connected();
        let version = self.engine_manager.engine_version();
        let endpoint = self.settings_store.current().voicevox.endpoint;
        let engine_status_text = if connected {
            format!(
                "VOICEVOX 接続済み (v{})",
                version.as_deref().unwrap_or("?")
            )
        } else {
            format!("VOICEVOX 未接続 ({endpoint})")
        };

        let access_state = self.notification_watcher.access_state();
        let access_warning = !matches!(access_state, NotificationAccessState::Allowed);
        let access_msg = self
            .notification_watcher
            .last_error_message()
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| {
                "Windows の「設定 > プライバシーとセキュリティ > 通知」で NotifyVox を許可してください。"
                    .to_string()
            });

        let hk = self.hotkey_state.read().expect("hotkey lock poisoned").clone();

        StatusSnapshot {
            is_engine_connected: connected,
            engine_version: version,
            engine_status_text,
            speakers: self.engine_manager.speakers(),
            access_state,
            is_notification_access_warning_visible: access_warning,
            notification_access_message: access_msg,
            is_manually_muted: self.filter_policy.is_manually_muted(),
            hotkey_status_text: hk.status_text,
            is_hotkey_active: hk.is_active,
        }
    }
}

pub fn update_tray_and_emit_status(app: &AppHandle, runtime: &AppRuntime) {
    let snapshot = runtime.status_snapshot();

    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let (visual_state, status_line) = match snapshot.access_state {
            NotificationAccessState::Denied => (TrayVisualState::PermissionOrError, "通知アクセス未許可".to_string()),
            NotificationAccessState::Error => (TrayVisualState::PermissionOrError, "通知取得エラー".to_string()),
            _ if snapshot.is_manually_muted => (TrayVisualState::Muted, "ミュート中".to_string()),
            _ if !snapshot.is_engine_connected => (TrayVisualState::EngineDisconnected, "VOICEVOX 未接続".to_string()),
            _ => (
                TrayVisualState::Ready,
                format!("待機中 (VOICEVOX {})", snapshot.engine_version.as_deref().unwrap_or("?")),
            ),
        };

        let _ = tray.set_icon(Some(create_tray_icon(visual_state)));
        let _ = tray.set_tooltip(Some(format!("NotifyVox — {status_line}")));
    }

    if let Some(handles) = &*runtime.tray_handles.lock().expect("tray lock poisoned") {
        let _ = handles.mute_item.set_checked(snapshot.is_manually_muted);
    }

    let _ = app.emit("notifyvox://status-changed", &snapshot);
}

pub fn apply_global_hotkey(app: &AppHandle, runtime: &Arc<AppRuntime>, raw_spec: &str) {
    let normalized_display = raw_spec.trim().to_string();
    let current_spec = {
        runtime
            .hotkey_state
            .read()
            .expect("hotkey lock poisoned")
            .spec
            .clone()
    };

    if current_spec == normalized_display {
        return;
    }

    let manager = app.global_shortcut();
    let _ = manager.unregister_all();

    if normalized_display.is_empty() {
        let mut hk = runtime.hotkey_state.write().expect("hotkey lock poisoned");
        *hk = HotkeyState {
            spec: String::new(),
            is_active: false,
            status_text: "ホットキー未設定".to_string(),
        };
        return;
    }

    // Win+... 表記を Tauri global-shortcut の Super+... へ変換
    let tauri_spec = normalized_display
        .replace("Win+", "Super+")
        .replace("win+", "Super+");

    match Shortcut::from_str(&tauri_spec) {
        Ok(shortcut) => {
            let rt_clone = Arc::clone(runtime);
            let app_clone = app.clone();
            let reg_res = manager.on_shortcut(shortcut, move |_app, _sc, event| {
                if event.state() == ShortcutState::Pressed {
                    let muted = rt_clone.filter_policy.toggle_manual_mute();
                    info!(muted, "グローバルホットキーによりミュート状態を切り替えました");
                    update_tray_and_emit_status(&app_clone, &rt_clone);
                }
            });

            let mut hk = runtime.hotkey_state.write().expect("hotkey lock poisoned");
            match reg_res {
                Ok(()) => {
                    info!(hotkey = %normalized_display, "グローバルホットキーを登録しました");
                    *hk = HotkeyState {
                        spec: normalized_display.clone(),
                        is_active: true,
                        status_text: format!("登録済み: {normalized_display}"),
                    };
                }
                Err(err) => {
                    warn!(hotkey = %normalized_display, error = %err, "グローバルホットキー登録に失敗しました");
                    *hk = HotkeyState {
                        spec: normalized_display.clone(),
                        is_active: false,
                        status_text: format!("登録失敗 ({normalized_display}): 他のアプリと競合している可能性があります"),
                    };
                }
            }
        }
        Err(err) => {
            warn!(hotkey = %normalized_display, error = %err, "ホットキー書式が不正です");
            let mut hk = runtime.hotkey_state.write().expect("hotkey lock poisoned");
            *hk = HotkeyState {
                spec: normalized_display.clone(),
                is_active: false,
                status_text: format!("書式エラー ({normalized_display})"),
            };
        }
    }
}

pub fn open_settings_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        return;
    }

    // MSIX パッケージ内 (WindowsApps 配下は読み取り専用) でも確実に WebView2 が動作するようデータディレクトリを明示指定する
    let data_dir = NotifyVoxPaths::webview2_data_directory();
    let _ = std::fs::create_dir_all(&data_dir);

    match WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("NotifyVox 設定")
        .inner_size(980.0, 700.0)
        .min_inner_size(820.0, 560.0)
        .decorations(false)
        .center()
        .data_directory(data_dir)
        .build()
    {
        Ok(win) => {
            let _ = win.show();
            let _ = win.set_focus();
            info!("設定ウィンドウを表示しました (Title=NotifyVox 設定)");
        }
        Err(err) => {
            warn!(error = %err, "設定ウィンドウの生成に失敗しました");
        }
    }
}
