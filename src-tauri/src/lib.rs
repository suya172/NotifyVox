pub mod commands;
pub mod core;
pub mod logging;
pub mod state;
pub mod tray_icon;
pub mod windows_os;

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use tauri::menu::{CheckMenuItemBuilder, MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, RunEvent};
use tracing::{error, info};

use crate::core::models::NotificationAccessState;
use crate::state::{
    apply_global_hotkey, open_settings_window, update_tray_and_emit_status, AppRuntime,
    TrayHandles, TRAY_ID,
};
use crate::tray_icon::{create_tray_icon, TrayVisualState};
use crate::windows_os::startup;

pub fn run() {
    let _log_guard = logging::init_logging();
    info!("NotifyVox を起動しています。");

    let runtime = AppRuntime::initialize();
    let runtime_setup = Arc::clone(&runtime);
    let runtime_exit = Arc::clone(&runtime);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // 二重起動時は既存インスタンスの設定ウィンドウを前面表示する
            open_settings_window(app);
        }))
        .manage(runtime)
        .invoke_handler(tauri::generate_handler![
            commands::get_app_state,
            commands::save_settings,
            commands::set_manual_mute,
            commands::test_speech,
            commands::stop_speech,
            commands::clear_speech_queue,
            commands::refresh_voicevox,
            commands::refresh_output_devices,
            commands::recheck_notification_access,
            commands::set_startup_enabled,
            commands::clear_history,
            commands::open_windows_notification_settings,
            commands::open_voicevox_website,
            commands::open_logs_directory,
            commands::open_settings_directory,
        ])
        .setup(move |app| {
            let app_handle = app.handle().clone();
            let rt = Arc::clone(&runtime_setup);

            setup_tray(&app_handle, &rt)?;
            apply_global_hotkey(&app_handle, &rt, &rt.settings_store.current().mute.hotkey);
            spawn_event_bridges(&app_handle, &rt);

            // バックグラウンド初期化: 履歴メンテナンス・パイプライン・VOICEVOX監視・Windows通知監視
            let app_init = app_handle.clone();
            let rt_init = Arc::clone(&rt);
            let is_minimized_arg = std::env::args().any(|a| a.eq_ignore_ascii_case("--minimized"));

            tauri::async_runtime::spawn(async move {
                rt_init.pipeline.start(rt_init.stop_token.clone());
                spawn_history_maintenance_loop(Arc::clone(&rt_init));

                rt_init
                    .engine_manager
                    .start(rt_init.stop_token.clone())
                    .await;
                let access_state = rt_init.notification_watcher.initialize_and_start().await;
                update_tray_and_emit_status(&app_init, &rt_init);

                // StartupTask 起動または --minimized 指定時はトレイに静かに常駐。
                // 手動起動または通知アクセス未許可時 (SPEC F1) は設定画面を開く。
                let is_startup = startup::is_launched_from_startup_task();
                if access_state != NotificationAccessState::Allowed
                    || (!is_startup && !is_minimized_arg)
                {
                    open_settings_window(&app_init);
                }
            });

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building NotifyVox application");

    app.run(move |_app_handle, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            // ウィンドウを閉じて破棄しても、トレイ常駐の「終了」操作まではプロセスを維持する
            if !runtime_exit.is_exiting.load(Ordering::SeqCst) {
                api.prevent_exit();
            } else {
                runtime_exit.stop_token.cancel();
            }
        }
    });
}

fn setup_tray(app: &tauri::AppHandle, runtime: &Arc<AppRuntime>) -> tauri::Result<()> {
    let mute_item = CheckMenuItemBuilder::with_id("mute", "ミュート")
        .checked(runtime.filter_policy.is_manually_muted())
        .build(app)?;
    let stop_item = MenuItemBuilder::with_id("stop", "現在の読み上げを停止").build(app)?;
    let clear_item = MenuItemBuilder::with_id("clear", "キューを全消去").build(app)?;
    let test_item = MenuItemBuilder::with_id("test", "読み上げテスト").build(app)?;
    let settings_item = MenuItemBuilder::with_id("settings", "設定を開く...").build(app)?;
    let exit_item = MenuItemBuilder::with_id("exit", "終了").build(app)?;

    let menu = MenuBuilder::new(app)
        .item(&mute_item)
        .item(&stop_item)
        .item(&clear_item)
        .separator()
        .item(&test_item)
        .item(&settings_item)
        .separator()
        .item(&exit_item)
        .build()?;

    {
        let mut guard = runtime.tray_handles.lock().expect("tray lock poisoned");
        *guard = Some(TrayHandles { mute_item });
    }

    let rt_menu = Arc::clone(runtime);
    let rt_dbl = Arc::clone(runtime);

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(create_tray_icon(TrayVisualState::Ready))
        .tooltip("NotifyVox — 初期化中")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "mute" => {
                rt_menu.filter_policy.toggle_manual_mute();
                update_tray_and_emit_status(app, &rt_menu);
            }
            "stop" => {
                rt_menu.pipeline.stop_current_speech();
            }
            "clear" => {
                rt_menu.pipeline.clear_all_speech();
            }
            "test" => {
                let rt_test = Arc::clone(&rt_menu);
                let app_test = app.clone();
                tauri::async_runtime::spawn(async move {
                    let ok = rt_test.pipeline.enqueue_test_speech(None, None).await;
                    if !ok {
                        open_settings_window(&app_test);
                    }
                });
            }
            "settings" => {
                open_settings_window(app);
            }
            "exit" => {
                info!("ユーザー操作により NotifyVox を終了します。");
                rt_menu.is_exiting.store(true, Ordering::SeqCst);
                rt_menu.stop_token.cancel();
                rt_menu.pipeline.clear_all_speech();
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(move |tray, event| {
            if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                let _ = &rt_dbl;
                open_settings_window(tray.app_handle());
            }
        })
        .build(app)?;

    update_tray_and_emit_status(app, runtime);
    Ok(())
}

fn spawn_event_bridges(app: &tauri::AppHandle, runtime: &Arc<AppRuntime>) {
    // 1. Windows 通知 -> NotificationPipeline
    let mut notif_rx = runtime.notification_watcher.subscribe_notifications();
    let pipeline_for_notif = Arc::clone(&runtime.pipeline);
    let stop_notif = runtime.stop_token.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::select! {
                _ = stop_notif.cancelled() => break,
                res = notif_rx.recv() => {
                    match res {
                        Ok(ev) => {
                            let p = Arc::clone(&pipeline_for_notif);
                            tauri::async_runtime::spawn(async move {
                                p.handle_notification(ev).await;
                            });
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                            error!(skipped = n, "通知イベントチャネルが遅延しました");
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        }
    });

    // 2. 各種状態変更 -> トレイ更新 + フロントエンド通知
    let mut conn_rx = runtime.engine_manager.subscribe_connection_state();
    let mut speakers_rx = runtime.engine_manager.subscribe_speakers();
    let mut access_rx = runtime.notification_watcher.subscribe_access_state();
    let mut mute_rx = runtime.filter_policy.subscribe_manual_mute();
    let mut settings_rx = runtime.settings_store.subscribe();
    let mut history_rx = runtime.history_store.subscribe();

    let app_events = app.clone();
    let rt_events = Arc::clone(runtime);
    let stop_events = runtime.stop_token.clone();

    tauri::async_runtime::spawn(async move {
        loop {
            tokio::select! {
                _ = stop_events.cancelled() => break,
                Ok(_) = conn_rx.recv() => update_tray_and_emit_status(&app_events, &rt_events),
                Ok(_) = speakers_rx.recv() => update_tray_and_emit_status(&app_events, &rt_events),
                Ok(_) = access_rx.recv() => update_tray_and_emit_status(&app_events, &rt_events),
                Ok(_) = mute_rx.recv() => update_tray_and_emit_status(&app_events, &rt_events),
                Ok(next_settings) = settings_rx.recv() => {
                    let _ = app_events.emit("notifyvox://settings-changed", &next_settings);
                }
                Ok(entry) = history_rx.recv() => {
                    let _ = app_events.emit("notifyvox://history-added", &entry);
                }
            }
        }
    });
}

fn spawn_history_maintenance_loop(runtime: Arc<AppRuntime>) {
    let stop = runtime.stop_token.clone();
    tauri::async_runtime::spawn(async move {
        let days = runtime.settings_store.current().history.retention_days;
        runtime.history_store.prune_expired(days, Utc::now()).await;

        let mut interval = tokio::time::interval(Duration::from_secs(6 * 3600));
        interval.tick().await;

        loop {
            tokio::select! {
                _ = stop.cancelled() => break,
                _ = interval.tick() => {
                    let days = runtime.settings_store.current().history.retention_days;
                    runtime.history_store.prune_expired(days, Utc::now()).await;
                }
            }
        }
    });
}
