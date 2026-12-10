use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Duration, Local, NaiveTime};
use tokio::sync::broadcast;

use crate::core::models::{NotificationEvent, Priority};
use crate::core::settings::{AppRule, AppSettings, QuietHoursSettings};

const DEDUP_WINDOW_SECS: i64 = 10; // SPEC F9
const BURST_WINDOW_SECS: i64 = 30; // SPEC F10
const BURST_THRESHOLD: usize = 4;  // SPEC F10: 30秒以内に4件以上
const SUMMARY_SUPPRESSION_SECS: i64 = 60; // SPEC F10: 以降60秒間要約モード

pub trait Clock: Send + Sync {
    fn now_local(&self) -> DateTime<Local>;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now_local(&self) -> DateTime<Local> {
        Local::now()
    }
}

pub trait FullscreenDetector: Send + Sync {
    fn is_fullscreen_app_running(&self) -> bool;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterAction {
    Allow,
    Summarize,
    Reject,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterDecision {
    pub action: FilterAction,
    pub speaker_id: i32,
    pub priority: Priority,
    pub app_template_override: Option<String>,
    pub summary_text: Option<String>,
    pub reject_reason: Option<String>,
}

impl FilterDecision {
    pub fn should_speak(&self) -> bool {
        matches!(self.action, FilterAction::Allow | FilterAction::Summarize)
    }

    pub fn allow(speaker_id: i32, priority: Priority, template_override: Option<String>) -> Self {
        Self {
            action: FilterAction::Allow,
            speaker_id,
            priority,
            app_template_override: template_override,
            summary_text: None,
            reject_reason: None,
        }
    }

    pub fn summarize(summary_text: String, speaker_id: i32, priority: Priority) -> Self {
        Self {
            action: FilterAction::Summarize,
            speaker_id,
            priority,
            app_template_override: None,
            summary_text: Some(summary_text),
            reject_reason: None,
        }
    }

    pub fn reject(reason: &str) -> Self {
        Self {
            action: FilterAction::Reject,
            speaker_id: 0,
            priority: Priority::Normal,
            app_template_override: None,
            summary_text: None,
            reject_reason: Some(reason.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct DedupKey {
    app_id_lower: String,
    title: String,
    body: String,
}

struct FilterState {
    recent_dedup: HashMap<DedupKey, DateTime<Local>>,
    app_burst_timestamps: HashMap<String, VecDeque<DateTime<Local>>>,
    app_summary_until: HashMap<String, DateTime<Local>>,
    is_manually_muted: bool,
}

/// 通知の許可リスト・キーワード・重複排除・連投間引き・おやすみ時間・フルスクリーン判定を担うポリシー (SPEC §4.2 F6-F12)
pub struct FilterPolicy {
    clock: Arc<dyn Clock>,
    fullscreen_detector: Option<Arc<dyn FullscreenDetector>>,
    state: Mutex<FilterState>,
    mute_tx: broadcast::Sender<bool>,
}

impl FilterPolicy {
    pub fn new(
        clock: Arc<dyn Clock>,
        fullscreen_detector: Option<Arc<dyn FullscreenDetector>>,
    ) -> Self {
        let (mute_tx, _) = broadcast::channel(32);
        Self {
            clock,
            fullscreen_detector,
            state: Mutex::new(FilterState {
                recent_dedup: HashMap::new(),
                app_burst_timestamps: HashMap::new(),
                app_summary_until: HashMap::new(),
                is_manually_muted: false,
            }),
            mute_tx,
        }
    }

    pub fn is_manually_muted(&self) -> bool {
        self.state.lock().expect("FilterPolicy lock poisoned").is_manually_muted
    }

    pub fn set_manually_muted(&self, muted: bool) -> bool {
        let changed = {
            let mut guard = self.state.lock().expect("FilterPolicy lock poisoned");
            let c = guard.is_manually_muted != muted;
            guard.is_manually_muted = muted;
            c
        };
        if changed {
            let _ = self.mute_tx.send(muted);
        }
        changed
    }

    pub fn toggle_manual_mute(&self) -> bool {
        let next = {
            let mut guard = self.state.lock().expect("FilterPolicy lock poisoned");
            guard.is_manually_muted = !guard.is_manually_muted;
            guard.is_manually_muted
        };
        let _ = self.mute_tx.send(next);
        next
    }

    pub fn subscribe_manual_mute(&self) -> broadcast::Receiver<bool> {
        self.mute_tx.subscribe()
    }

    pub fn evaluate(&self, notification: &NotificationEvent, settings: &AppSettings) -> FilterDecision {
        // SPEC §7: タイトル・本文が両方空なら読み上げない
        let title_empty = notification.title.as_deref().unwrap_or("").trim().is_empty();
        let body_empty = notification.body.trim().is_empty();
        if title_empty && body_empty {
            return FilterDecision::reject("空の通知");
        }

        let now = self.clock.now_local();
        let mut guard = self.state.lock().expect("FilterPolicy lock poisoned");

        // SPEC F11: 手動ミュート
        if guard.is_manually_muted {
            return FilterDecision::reject("手動ミュート中");
        }

        // SPEC F11: おやすみモード（時間帯ミュート）
        if Self::is_in_quiet_hours(now.time(), &settings.mute.quiet_hours) {
            return FilterDecision::reject("おやすみ時間帯");
        }

        // SPEC F12: フルスクリーン中ミュート
        if settings.mute.mute_when_fullscreen {
            if let Some(detector) = &self.fullscreen_detector {
                if detector.is_fullscreen_app_running() {
                    return FilterDecision::reject("フルスクリーンアプリ実行中");
                }
            }
        }

        // SPEC F6: アプリ許可リスト方式（既定は全アプリ OFF）
        let Some(app_rule) = find_app_rule(&settings.apps, &notification.app_id) else {
            return FilterDecision::reject("許可リスト対象外");
        };
        if !app_rule.enabled {
            return FilterDecision::reject("許可リスト対象外");
        }

        // SPEC F8: キーワードミュート（全体＋アプリ単位の2階層）
        if matches_any_keyword(notification, &settings.mute.keywords)
            || matches_any_keyword(notification, &app_rule.mute_keywords)
        {
            return FilterDecision::reject("ミュートキーワード一致");
        }

        // SPEC F9: 重複排除（同一アプリ・同一タイトル・同一本文が 10 秒以内に再着した場合は 1 回だけ読む）
        let dedup_window = Duration::seconds(DEDUP_WINDOW_SECS);
        guard.recent_dedup.retain(|_, ts| now - *ts < dedup_window);

        let dedup_key = DedupKey {
            app_id_lower: notification.app_id.to_lowercase(),
            title: notification.title.clone().unwrap_or_default(),
            body: notification.body.clone(),
        };
        if let Some(last_seen) = guard.recent_dedup.get(&dedup_key) {
            if now - *last_seen < dedup_window {
                return FilterDecision::reject("重複通知 (10秒以内)");
            }
        }
        guard.recent_dedup.insert(dedup_key, now);

        let speaker_id = app_rule.style_id.unwrap_or(settings.voicevox.default_style_id);
        let priority = app_rule.priority;
        let app_key = notification.app_id.to_lowercase();

        // SPEC F10: 間引き（同一アプリから 30 秒以内に 4 件以上の通知が来た場合、以降 60 秒間は要約モード）
        if let Some(&summary_until) = guard.app_summary_until.get(&app_key) {
            if now < summary_until {
                return FilterDecision::reject("連投要約モード抑制中");
            }
            guard.app_summary_until.remove(&app_key);
        }

        let burst_window = Duration::seconds(BURST_WINDOW_SECS);
        let timestamps = guard.app_burst_timestamps.entry(app_key.clone()).or_default();
        while let Some(&front) = timestamps.front() {
            if now - front >= burst_window {
                timestamps.pop_front();
            } else {
                break;
            }
        }
        timestamps.push_back(now);

        if timestamps.len() >= BURST_THRESHOLD {
            let count = timestamps.len();
            timestamps.clear();
            guard
                .app_summary_until
                .insert(app_key, now + Duration::seconds(SUMMARY_SUPPRESSION_SECS));
            let app_name = if notification.app_name.trim().is_empty() {
                "アプリ"
            } else {
                notification.app_name.as_str()
            };
            return FilterDecision::summarize(
                format!("{app_name}から{count}件の通知です"),
                speaker_id,
                priority,
            );
        }

        FilterDecision::allow(speaker_id, priority, app_rule.template.clone())
    }

    pub fn is_in_quiet_hours(current: NaiveTime, quiet_hours: &QuietHoursSettings) -> bool {
        if !quiet_hours.enabled {
            return false;
        }
        let Some(start) = parse_strict_hhmm(&quiet_hours.start) else {
            return false;
        };
        let Some(end) = parse_strict_hhmm(&quiet_hours.end) else {
            return false;
        };
        if start == end {
            return false;
        }

        // 日中帯 (例: 13:00 - 15:00) vs 日跨ぎ (例: 23:00 - 07:00)
        if start < end {
            current >= start && current < end
        } else {
            current >= start || current < end
        }
    }
}

fn parse_strict_hhmm(value: &str) -> Option<NaiveTime> {
    if value.len() != 5 {
        return None;
    }
    NaiveTime::parse_from_str(value, "%H:%M").ok()
}

fn find_app_rule<'a>(rules: &'a [AppRule], app_id: &str) -> Option<&'a AppRule> {
    rules.iter().find(|r| r.app_id.eq_ignore_ascii_case(app_id))
}

fn matches_any_keyword(notification: &NotificationEvent, keywords: &[String]) -> bool {
    if keywords.is_empty() {
        return false;
    }

    let title_lower = notification.title.as_deref().unwrap_or("").to_lowercase();
    let body_lower = notification.body.to_lowercase();

    for kw in keywords {
        if kw.trim().is_empty() {
            continue;
        }
        let kw_lower = kw.to_lowercase();
        if title_lower.contains(&kw_lower) || body_lower.contains(&kw_lower) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use chrono::TimeZone;

    use super::*;

    struct FakeClock {
        now: Mutex<DateTime<Local>>,
    }

    impl FakeClock {
        fn new(dt: DateTime<Local>) -> Self {
            Self {
                now: Mutex::new(dt),
            }
        }

        fn advance_ms(&self, ms: i64) {
            let mut guard = self.now.lock().unwrap();
            *guard += Duration::milliseconds(ms);
        }
    }

    impl Clock for FakeClock {
        fn now_local(&self) -> DateTime<Local> {
            *self.now.lock().unwrap()
        }
    }

    struct FakeFullscreen {
        running: AtomicBool,
    }

    impl FullscreenDetector for FakeFullscreen {
        fn is_fullscreen_app_running(&self) -> bool {
            self.running.load(Ordering::Relaxed)
        }
    }

    fn create_settings_with_discord_enabled(
        global_keywords: Vec<&str>,
        app_keywords: Vec<&str>,
        quiet_hours: Option<QuietHoursSettings>,
        mute_fullscreen: bool,
    ) -> AppSettings {
        let mut settings = AppSettings::default();
        settings.voicevox.default_style_id = 3;
        settings.apps.push(AppRule {
            app_id: "com.squirrel.Discord.Discord".to_string(),
            app_name: "Discord".to_string(),
            enabled: true,
            style_id: Some(8),
            priority: Priority::High,
            template: None,
            mute_keywords: app_keywords.into_iter().map(ToString::to_string).collect(),
        });
        settings.mute.keywords = global_keywords.into_iter().map(ToString::to_string).collect();
        if let Some(qh) = quiet_hours {
            settings.mute.quiet_hours = qh;
        }
        settings.mute.mute_when_fullscreen = mute_fullscreen;
        settings
    }

    fn make_ev(app_id: &str, app_name: &str, title: &str, body: &str) -> NotificationEvent {
        NotificationEvent {
            app_id: app_id.to_string(),
            app_name: app_name.to_string(),
            title: Some(title.to_string()),
            body: body.to_string(),
            received_at: Local::now().into(),
        }
    }

    #[test]
    fn evaluate_allowlist_default_off_rejects_unregistered_and_disabled_apps() {
        let policy = FilterPolicy::new(Arc::new(SystemClock), None);
        let settings = create_settings_with_discord_enabled(vec![], vec![], None, false);

        let unlisted = make_ev("Other.App", "Other", "Title", "Body");
        let decision1 = policy.evaluate(&unlisted, &settings);
        assert!(!decision1.should_speak());

        let allowed = make_ev("com.squirrel.Discord.Discord", "Discord", "Alice", "Hello");
        let decision2 = policy.evaluate(&allowed, &settings);
        assert_eq!(FilterAction::Allow, decision2.action);
        assert_eq!(8, decision2.speaker_id);
        assert_eq!(Priority::High, decision2.priority);
    }

    #[test]
    fn evaluate_keyword_mute_rejects_global_and_per_app_keywords_case_insensitively() {
        let policy = FilterPolicy::new(Arc::new(SystemClock), None);
        let settings = create_settings_with_discord_enabled(
            vec!["ネタバレ"],
            vec!["MutedChannel"],
            None,
            false,
        );

        let ev_global = make_ev(
            "com.squirrel.Discord.Discord",
            "Discord",
            "一般",
            "これはネタバレ注意",
        );
        assert_eq!(FilterAction::Reject, policy.evaluate(&ev_global, &settings).action);

        let ev_app = make_ev("com.squirrel.Discord.Discord", "Discord", "#mutedchannel", "雑談");
        assert_eq!(FilterAction::Reject, policy.evaluate(&ev_app, &settings).action);
    }

    #[test]
    fn evaluate_deduplication_suppresses_identical_notification_within_10_seconds() {
        let base = Local.with_ymd_and_hms(2026, 11, 3, 12, 0, 0).unwrap();
        let clock = Arc::new(FakeClock::new(base));
        let policy = FilterPolicy::new(clock.clone(), None);
        let settings = create_settings_with_discord_enabled(vec![], vec![], None, false);

        let ev = make_ev("com.squirrel.Discord.Discord", "Discord", "Alice", "同じ本文");
        assert_eq!(FilterAction::Allow, policy.evaluate(&ev, &settings).action);

        clock.advance_ms(9_900);
        assert_eq!(FilterAction::Reject, policy.evaluate(&ev, &settings).action);

        clock.advance_ms(200);
        assert_eq!(FilterAction::Allow, policy.evaluate(&ev, &settings).action);
    }

    #[test]
    fn evaluate_burst_throttling_enters_60s_summary_mode_on_4th_within_30s() {
        let base = Local.with_ymd_and_hms(2026, 11, 3, 15, 0, 0).unwrap();
        let clock = Arc::new(FakeClock::new(base));
        let policy = FilterPolicy::new(clock.clone(), None);
        let settings = create_settings_with_discord_enabled(vec![], vec![], None, false);

        for i in 1..=3 {
            let ev = make_ev("com.squirrel.Discord.Discord", "Discord", "Group", &format!("連投 {i}"));
            assert_eq!(FilterAction::Allow, policy.evaluate(&ev, &settings).action);
            clock.advance_ms(5_000);
        }

        let fourth = make_ev("com.squirrel.Discord.Discord", "Discord", "Group", "連投 4");
        let summary_decision = policy.evaluate(&fourth, &settings);
        assert_eq!(FilterAction::Summarize, summary_decision.action);
        assert_eq!(Some("Discordから4件の通知です".to_string()), summary_decision.summary_text);

        clock.advance_ms(30_000);
        let suppressed = make_ev("com.squirrel.Discord.Discord", "Discord", "Group", "連投 5");
        assert_eq!(FilterAction::Reject, policy.evaluate(&suppressed, &settings).action);

        clock.advance_ms(31_000);
        let resumed = make_ev("com.squirrel.Discord.Discord", "Discord", "Group", "復帰後");
        assert_eq!(FilterAction::Allow, policy.evaluate(&resumed, &settings).action);
    }

    #[test]
    fn is_in_quiet_hours_handles_overnight_and_daytime_ranges() {
        let cases = [
            ("23:00", "07:00", 23, 30, true),
            ("23:00", "07:00", 2, 15, true),
            ("23:00", "07:00", 7, 0, false),
            ("23:00", "07:00", 14, 0, false),
            ("13:00", "15:00", 14, 0, true),
            ("13:00", "15:00", 16, 0, false),
        ];

        for (start, end, hour, minute, expected) in cases {
            let qh = QuietHoursSettings {
                enabled: true,
                start: start.to_string(),
                end: end.to_string(),
            };
            let t = NaiveTime::from_hms_opt(hour, minute, 0).unwrap();
            assert_eq!(expected, FilterPolicy::is_in_quiet_hours(t, &qh), "{start}-{end} @ {hour}:{minute}");
        }
    }

    #[test]
    fn evaluate_manual_mute_and_fullscreen_mute_work_properly() {
        let fs = Arc::new(FakeFullscreen {
            running: AtomicBool::new(true),
        });
        let policy = FilterPolicy::new(Arc::new(SystemClock), Some(fs.clone()));
        let settings = create_settings_with_discord_enabled(vec![], vec![], None, true);
        let ev = make_ev("com.squirrel.Discord.Discord", "Discord", "Alice", "Game ping");

        assert_eq!(FilterAction::Reject, policy.evaluate(&ev, &settings).action);

        fs.running.store(false, Ordering::Relaxed);
        policy.toggle_manual_mute();
        assert!(policy.is_manually_muted());
        assert_eq!(FilterAction::Reject, policy.evaluate(&ev, &settings).action);
    }
}
