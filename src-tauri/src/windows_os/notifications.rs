use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, FixedOffset, Local, TimeZone, Utc};
use tokio::sync::broadcast;
use tracing::{error, info, warn};
use windows::core::{Error as WinError, HSTRING};
use windows::Foundation::Metadata::ApiInformation;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{
    KnownNotificationBindings, NotificationKinds, UserNotification,
    UserNotificationChangedEventArgs, UserNotificationChangedKind,
};

use crate::core::models::{NotificationAccessState, NotificationEvent};
use crate::core::settings::SettingsStore;

const MAX_SEEN_NOTIFICATION_IDS: usize = 512;
const HRESULT_ELEMENT_NOT_FOUND: i32 = 0x80070490u32 as i32;

struct WatcherShared {
    settings_store: Arc<SettingsStore>,
    state: Mutex<WatcherInner>,
    notification_tx: broadcast::Sender<NotificationEvent>,
    access_state_tx: broadcast::Sender<NotificationAccessState>,
}

struct WatcherInner {
    listener: Option<UserNotificationListener>,
    event_token: Option<i64>,
    subscribed: bool,
    access_state: NotificationAccessState,
    last_error_message: Option<String>,
    seen_ids: HashSet<u32>,
    seen_order: VecDeque<u32>,
}

/// WinRT UserNotificationListener を用いて Windows アクションセンターの通知をリアルタイム取得する実装 (SPEC §4.1 F1-F5)
pub struct WindowsNotificationWatcher {
    shared: Arc<WatcherShared>,
}

impl WindowsNotificationWatcher {
    pub fn new(settings_store: Arc<SettingsStore>) -> Arc<Self> {
        let (notification_tx, _) = broadcast::channel(128);
        let (access_state_tx, _) = broadcast::channel(32);

        Arc::new(Self {
            shared: Arc::new(WatcherShared {
                settings_store,
                state: Mutex::new(WatcherInner {
                    listener: None,
                    event_token: None,
                    subscribed: false,
                    access_state: NotificationAccessState::Unknown,
                    last_error_message: None,
                    seen_ids: HashSet::new(),
                    seen_order: VecDeque::new(),
                }),
                notification_tx,
                access_state_tx,
            }),
        })
    }

    pub fn access_state(&self) -> NotificationAccessState {
        self.shared
            .state
            .lock()
            .expect("Watcher state lock poisoned")
            .access_state
    }

    pub fn last_error_message(&self) -> Option<String> {
        self.shared
            .state
            .lock()
            .expect("Watcher state lock poisoned")
            .last_error_message
            .clone()
    }

    pub fn subscribe_notifications(&self) -> broadcast::Receiver<NotificationEvent> {
        self.shared.notification_tx.subscribe()
    }

    pub fn subscribe_access_state(&self) -> broadcast::Receiver<NotificationAccessState> {
        self.shared.access_state_tx.subscribe()
    }

    pub async fn initialize_and_start(&self) -> NotificationAccessState {
        let shared = Arc::clone(&self.shared);
        tokio::task::spawn_blocking(move || Self::initialize_blocking(&shared))
            .await
            .unwrap_or(NotificationAccessState::Error)
    }

    fn initialize_blocking(shared: &Arc<WatcherShared>) -> NotificationAccessState {
        let present = ApiInformation::IsTypePresent(&HSTRING::from(
            "Windows.UI.Notifications.Management.UserNotificationListener",
        ))
        .unwrap_or(false);

        if !present {
            Self::set_state(
                shared,
                NotificationAccessState::Error,
                Some("このバージョンの Windows は UserNotificationListener に対応していません。".to_string()),
            );
            return NotificationAccessState::Error;
        }

        let listener = match UserNotificationListener::Current() {
            Ok(l) => l,
            Err(err) => {
                return Self::handle_win_error(shared, &err);
            }
        };

        let mut status = match listener.GetAccessStatus() {
            Ok(s) => s,
            Err(err) => {
                return Self::handle_win_error(shared, &err);
            }
        };

        if status != UserNotificationListenerAccessStatus::Allowed {
            match listener.RequestAccessAsync().and_then(|op| op.get()) {
                Ok(s) => status = s,
                Err(err) => {
                    return Self::handle_win_error(shared, &err);
                }
            }
        }

        if status != UserNotificationListenerAccessStatus::Allowed {
            warn!(status = ?status, "Windows 通知アクセスが許可されていません");
            Self::set_state(
                shared,
                NotificationAccessState::Denied,
                Some("Windows の通知アクセス許可が必要です。設定画面から許可を有効にしてください。".to_string()),
            );
            return NotificationAccessState::Denied;
        }

        // 既存通知走査・候補収集・任意の起動時未読読み上げ (SPEC F4)
        Self::baseline_existing_notifications(shared, &listener);

        let should_subscribe = {
            let guard = shared.state.lock().expect("Watcher state lock poisoned");
            !guard.subscribed
        };

        if should_subscribe {
            let shared_cb = Arc::clone(shared);
            let handler = TypedEventHandler::<
                UserNotificationListener,
                UserNotificationChangedEventArgs,
            >::new(move |sender, args| {
                if let (Some(listener_ref), Some(args_ref)) = (sender.as_ref(), args.as_ref()) {
                    Self::on_notification_changed(&shared_cb, listener_ref, args_ref);
                }
                Ok(())
            });

            match listener.NotificationChanged(&handler) {
                Ok(token) => {
                    let mut guard = shared.state.lock().expect("Watcher state lock poisoned");
                    guard.listener = Some(listener);
                    guard.event_token = Some(token.Value);
                    guard.subscribed = true;
                }
                Err(err) => {
                    return Self::handle_win_error(shared, &err);
                }
            }
        }

        Self::set_state(shared, NotificationAccessState::Allowed, None);
        info!("UserNotificationListener の購読を開始しました。");
        NotificationAccessState::Allowed
    }

    fn handle_win_error(shared: &Arc<WatcherShared>, err: &WinError) -> NotificationAccessState {
        let code = err.code().0;
        let hint = if code == HRESULT_ELEMENT_NOT_FOUND {
            "MSIX パッケージ ID が付与されていない状態で起動されました。scripts/register-dev.ps1 -Launch またはスタートメニューから起動してください。".to_string()
        } else {
            format!("通知監視 API の初期化に失敗しました (0x{:08X})", code as u32)
        };
        error!(hresult = format!("0x{:08X}", code as u32), hint = %hint, "UserNotificationListener 初期化エラー");
        Self::set_state(shared, NotificationAccessState::Error, Some(hint));
        NotificationAccessState::Error
    }

    fn baseline_existing_notifications(
        shared: &Arc<WatcherShared>,
        listener: &UserNotificationListener,
    ) {
        let existing = match listener
            .GetNotificationsAsync(NotificationKinds::Toast)
            .and_then(|op| op.get())
        {
            Ok(list) => list,
            Err(err) => {
                warn!(error = %err, "既存通知一覧の取得に失敗しました");
                return;
            }
        };

        let mut startup_candidates = Vec::new();
        for item in existing {
            if let Ok(id) = item.Id() {
                Self::mark_id_seen(shared, id);
            }
            if let Some(normalized) = Self::try_normalize(&item) {
                shared
                    .settings_store
                    .register_discovered_app(&normalized.app_id, &normalized.app_name);
                startup_candidates.push(normalized);
            }
        }

        // SPEC F4: 「起動時に未読を最大 N 件まで読む」が有効な場合のみ直近分を発火
        let reading = shared.settings_store.current().reading;
        if reading.read_unread_on_startup
            && reading.max_unread_on_startup > 0
            && !startup_candidates.is_empty()
        {
            startup_candidates.sort_by_key(|a| std::cmp::Reverse(a.received_at));
            startup_candidates.truncate(reading.max_unread_on_startup);
            startup_candidates.reverse();

            for ev in startup_candidates {
                let _ = shared.notification_tx.send(ev);
            }
        }
    }

    fn on_notification_changed(
        shared: &Arc<WatcherShared>,
        listener: &UserNotificationListener,
        args: &UserNotificationChangedEventArgs,
    ) {
        let Ok(kind) = args.ChangeKind() else { return };
        if kind != UserNotificationChangedKind::Added {
            return;
        }

        let Ok(id) = args.UserNotificationId() else {
            return;
        };

        if !Self::mark_id_seen(shared, id) {
            return;
        }

        match listener.GetNotification(id) {
            Ok(user_notification) => {
                if let Some(normalized) = Self::try_normalize(&user_notification) {
                    let _ = shared.notification_tx.send(normalized);
                }
            }
            Err(err) => {
                // SPEC F5: 権限剥奪や API 例外時は自動リトライせず状態をエラーへ遷移
                let code = err.code().0;
                error!(
                    hresult = format!("0x{:08X}", code as u32),
                    "通知取得中に COM エラーが発生しました"
                );
                Self::unsubscribe_safe(shared);
                Self::set_state(
                    shared,
                    NotificationAccessState::Error,
                    Some("通知アクセス権限が失われたか API エラーが発生しました。再許可を確認してください。".to_string()),
                );
            }
        }
    }

    fn try_normalize(user_notification: &UserNotification) -> Option<NotificationEvent> {
        let notification = user_notification.Notification().ok()?;
        let visual = notification.Visual().ok()?;
        let toast_generic = KnownNotificationBindings::ToastGeneric().ok()?;
        let binding = visual.GetBinding(&toast_generic).ok()?;
        let text_elements = binding.GetTextElements().ok()?;

        let count = text_elements.Size().unwrap_or(0);
        let title = if count > 0 {
            text_elements
                .GetAt(0)
                .ok()
                .and_then(|el| el.Text().ok())
                .map(|s| s.to_string())
                .unwrap_or_default()
        } else {
            String::new()
        };

        let body = if count <= 1 {
            String::new()
        } else if count == 2 {
            text_elements
                .GetAt(1)
                .ok()
                .and_then(|el| el.Text().ok())
                .map(|s| s.to_string())
                .unwrap_or_default()
        } else {
            let mut lines = Vec::new();
            for i in 1..count {
                if let Ok(el) = text_elements.GetAt(i) {
                    if let Ok(t) = el.Text() {
                        let s = t.to_string();
                        if !s.trim().is_empty() {
                            lines.push(s);
                        }
                    }
                }
            }
            lines.join("\r\n")
        };

        let mut app_id = String::new();
        let mut app_name = "不明なアプリ".to_string();

        if let Ok(app_info) = user_notification.AppInfo() {
            if let Ok(aumid) = app_info.AppUserModelId() {
                app_id = aumid.to_string();
            }
            if app_id.is_empty() {
                if let Ok(id) = app_info.Id() {
                    app_id = id.to_string();
                }
            }
            if let Ok(display_info) = app_info.DisplayInfo() {
                if let Ok(name) = display_info.DisplayName() {
                    let s = name.to_string();
                    if !s.trim().is_empty() {
                        app_name = s;
                    } else if !app_id.trim().is_empty() {
                        app_name = app_id.clone();
                    }
                }
            } else if !app_id.trim().is_empty() {
                app_name = app_id.clone();
            }
        }

        if app_id.trim().is_empty() {
            app_id = app_name.clone();
        }

        let received_at = user_notification
            .CreationTime()
            .ok()
            .and_then(|dt| winrt_datetime_to_fixed_offset(dt.UniversalTime))
            .unwrap_or_else(|| Local::now().fixed_offset());

        Some(NotificationEvent {
            app_id,
            app_name,
            title: Some(title),
            body,
            received_at,
        })
    }

    fn mark_id_seen(shared: &Arc<WatcherShared>, id: u32) -> bool {
        let mut guard = shared.state.lock().expect("Watcher state lock poisoned");
        if !guard.seen_ids.insert(id) {
            return false;
        }
        guard.seen_order.push_back(id);
        while guard.seen_order.len() > MAX_SEEN_NOTIFICATION_IDS {
            if let Some(oldest) = guard.seen_order.pop_front() {
                guard.seen_ids.remove(&oldest);
            }
        }
        true
    }

    fn set_state(
        shared: &Arc<WatcherShared>,
        state: NotificationAccessState,
        error_message: Option<String>,
    ) {
        let changed = {
            let mut guard = shared.state.lock().expect("Watcher state lock poisoned");
            let c = guard.access_state != state || guard.last_error_message != error_message;
            guard.access_state = state;
            guard.last_error_message = error_message;
            c
        };
        if changed {
            let _ = shared.access_state_tx.send(state);
        }
    }

    fn unsubscribe_safe(shared: &Arc<WatcherShared>) {
        let mut guard = shared.state.lock().expect("Watcher state lock poisoned");
        if guard.subscribed {
            if let (Some(listener), Some(tok)) = (&guard.listener, guard.event_token) {
                let _ = listener.RemoveNotificationChanged(windows::Foundation::EventRegistrationToken { Value: tok });
            }
            guard.subscribed = false;
            guard.event_token = None;
        }
    }
}

impl Drop for WindowsNotificationWatcher {
    fn drop(&mut self) {
        Self::unsubscribe_safe(&self.shared);
    }
}

fn winrt_datetime_to_fixed_offset(universal_time_100ns: i64) -> Option<DateTime<FixedOffset>> {
    const WINDOWS_EPOCH_TO_UNIX_EPOCH_100NS: i64 = 116_444_736_000_000_000;
    let unix_100ns = universal_time_100ns.checked_sub(WINDOWS_EPOCH_TO_UNIX_EPOCH_100NS)?;
    let secs = unix_100ns.div_euclid(10_000_000);
    let nanos = (unix_100ns.rem_euclid(10_000_000) * 100) as u32;
    let utc = Utc.timestamp_opt(secs, nanos).single()?;
    Some(utc.with_timezone(&Local).fixed_offset())
}
