use std::sync::Arc;

use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;
use tokio_util::sync::CancellationToken;

use crate::core::pipeline::AudioPlayer;
use crate::core::settings::{AppSettings, NotifyVoxPaths};
use crate::state::{apply_global_hotkey, update_tray_and_emit_status, AppRuntime, AppStatePayload};
use crate::windows_os::startup::{self, StartupToggleResult};

#[tauri::command]
pub async fn get_app_state(runtime: State<'_, Arc<AppRuntime>>) -> Result<AppStatePayload, String> {
    let settings = runtime.settings_store.current();
    let status = runtime.status_snapshot();
    let output_devices = runtime.audio_player.get_output_devices();
    let is_startup_enabled = startup::is_startup_enabled().await;
    let recent_history = runtime.history_store.get_recent(200);

    Ok(AppStatePayload {
        settings,
        status,
        output_devices,
        is_startup_enabled,
        recent_history,
    })
}

#[tauri::command]
pub async fn save_settings(
    app: AppHandle,
    runtime: State<'_, Arc<AppRuntime>>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let hotkey = settings.mute.hotkey.clone();
    runtime.settings_store.save(settings.clone());
    apply_global_hotkey(&app, runtime.inner(), &hotkey);
    update_tray_and_emit_status(&app, runtime.inner());
    Ok(settings)
}

#[tauri::command]
pub async fn set_manual_mute(
    app: AppHandle,
    runtime: State<'_, Arc<AppRuntime>>,
    muted: bool,
) -> Result<bool, String> {
    runtime.filter_policy.set_manually_muted(muted);
    update_tray_and_emit_status(&app, runtime.inner());
    Ok(runtime.filter_policy.is_manually_muted())
}

#[tauri::command]
pub async fn test_speech(runtime: State<'_, Arc<AppRuntime>>) -> Result<bool, String> {
    Ok(runtime.pipeline.enqueue_test_speech(None, None).await)
}

#[tauri::command]
pub async fn stop_speech(runtime: State<'_, Arc<AppRuntime>>) -> Result<(), String> {
    runtime.pipeline.stop_current_speech();
    Ok(())
}

#[tauri::command]
pub async fn clear_speech_queue(runtime: State<'_, Arc<AppRuntime>>) -> Result<(), String> {
    runtime.pipeline.clear_all_speech();
    Ok(())
}

#[tauri::command]
pub async fn refresh_voicevox(
    app: AppHandle,
    runtime: State<'_, Arc<AppRuntime>>,
) -> Result<bool, String> {
    let ok = runtime
        .engine_manager
        .refresh_now(CancellationToken::new())
        .await;
    update_tray_and_emit_status(&app, runtime.inner());
    Ok(ok)
}

#[tauri::command]
pub async fn refresh_output_devices(
    runtime: State<'_, Arc<AppRuntime>>,
) -> Result<Vec<crate::core::models::AudioDeviceInfo>, String> {
    Ok(runtime.audio_player.get_output_devices())
}

#[tauri::command]
pub async fn recheck_notification_access(
    app: AppHandle,
    runtime: State<'_, Arc<AppRuntime>>,
) -> Result<(), String> {
    let _ = runtime.notification_watcher.initialize_and_start().await;
    update_tray_and_emit_status(&app, runtime.inner());
    Ok(())
}

#[tauri::command]
pub async fn set_startup_enabled(enabled: bool) -> Result<StartupToggleResult, String> {
    Ok(startup::set_startup_enabled(enabled).await)
}

#[tauri::command]
pub async fn clear_history(
    app: AppHandle,
    runtime: State<'_, Arc<AppRuntime>>,
) -> Result<(), String> {
    runtime.history_store.clear().await;
    let _ = app.emit("notifyvox://history-cleared", ());
    Ok(())
}

#[tauri::command]
pub async fn open_windows_notification_settings(app: AppHandle) -> Result<(), String> {
    app.opener()
        .open_url("ms-settings:privacy-notifications", None::<&str>)
        .map_err(|e| format!("Windows 通知設定を開けませんでした: {e}"))
}

#[tauri::command]
pub async fn open_voicevox_website(app: AppHandle) -> Result<(), String> {
    app.opener()
        .open_url("https://voicevox.hiroshiba.jp/", None::<&str>)
        .map_err(|e| format!("公式サイトを開けませんでした: {e}"))
}

#[tauri::command]
pub async fn open_logs_directory(app: AppHandle) -> Result<(), String> {
    let dir = NotifyVoxPaths::default_logs_directory();
    let _ = std::fs::create_dir_all(&dir);
    app.opener()
        .open_path(dir.to_string_lossy().as_ref(), None::<&str>)
        .map_err(|e| format!("ログフォルダを開けませんでした: {e}"))
}

#[tauri::command]
pub async fn open_settings_directory(app: AppHandle) -> Result<(), String> {
    let dir = NotifyVoxPaths::settings_directory();
    let _ = std::fs::create_dir_all(&dir);
    app.opener()
        .open_path(dir.to_string_lossy().as_ref(), None::<&str>)
        .map_err(|e| format!("設定フォルダを開けませんでした: {e}"))
}
