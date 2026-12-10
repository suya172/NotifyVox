use tracing::{debug, warn};
use windows::core::HSTRING;
use windows::ApplicationModel::Activation::ActivationKind;
use windows::ApplicationModel::{AppInstance, StartupTask, StartupTaskState};

pub const STARTUP_TASK_ID: &str = "NotifyVoxStartup";

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupToggleResult {
    pub enabled: bool,
    pub message: Option<String>,
}

/// AppxManifest.xml で宣言された StartupTask ("NotifyVoxStartup") を制御するサービス (SPEC §4.6-4)
pub async fn is_startup_enabled() -> bool {
    tokio::task::spawn_blocking(|| {
        let task_id = HSTRING::from(STARTUP_TASK_ID);
        let Ok(op) = StartupTask::GetAsync(&task_id) else {
            return false;
        };
        match op.get() {
            Ok(task) => matches!(
                task.State(),
                Ok(StartupTaskState::Enabled) | Ok(StartupTaskState::EnabledByPolicy)
            ),
            Err(err) => {
                debug!(error = %err, "StartupTask 状態の取得に失敗しました（非パッケージ実行時の可能性）");
                false
            }
        }
    })
    .await
    .unwrap_or(false)
}

pub async fn set_startup_enabled(enable: bool) -> StartupToggleResult {
    tokio::task::spawn_blocking(move || {
        let task_id = HSTRING::from(STARTUP_TASK_ID);
        let task = match StartupTask::GetAsync(&task_id).and_then(|op| op.get()) {
            Ok(t) => t,
            Err(err) => {
                warn!(error = %err, "StartupTask の切り替えに失敗しました");
                return StartupToggleResult {
                    enabled: false,
                    message: Some(
                        "MSIX パッケージとして起動されている場合のみ自動起動を設定できます。"
                            .to_string(),
                    ),
                };
            }
        };

        if enable {
            match task.RequestEnableAsync().and_then(|op| op.get()) {
                Ok(StartupTaskState::Enabled) | Ok(StartupTaskState::EnabledByPolicy) => {
                    StartupToggleResult {
                        enabled: true,
                        message: None,
                    }
                }
                Ok(StartupTaskState::DisabledByUser) => StartupToggleResult {
                    enabled: false,
                    message: Some(
                        "Windows の「スタートアップ アプリ」設定で無効化されているため、Windows 設定から有効化してください。"
                            .to_string(),
                    ),
                },
                Ok(StartupTaskState::DisabledByPolicy) => StartupToggleResult {
                    enabled: false,
                    message: Some("グループ ポリシーにより自動起動が無効化されています。".to_string()),
                },
                Ok(_) | Err(_) => StartupToggleResult {
                    enabled: false,
                    message: Some("自動起動を有効化できませんでした。".to_string()),
                },
            }
        } else {
            let _ = task.Disable();
            StartupToggleResult {
                enabled: false,
                message: None,
            }
        }
    })
    .await
    .unwrap_or(StartupToggleResult {
        enabled: false,
        message: Some("自動起動設定の呼び出しに失敗しました。".to_string()),
    })
}

/// StartupTask 経由での Windows サインイン時自動起動かどうかを判定する
pub fn is_launched_from_startup_task() -> bool {
    let Ok(args) = AppInstance::GetActivatedEventArgs() else {
        return false;
    };
    matches!(args.Kind(), Ok(ActivationKind::StartupTask))
}
