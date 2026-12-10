use std::sync::OnceLock;

use chrono::Local;
use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

use crate::core::models::NotificationEvent;
use crate::core::settings::ReadingSettings;

fn url_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?i)https?://[^\s<>"'）)」】]+"#).expect("valid url regex"))
}

fn dup_period_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?:。\s*){2,}").expect("valid dup period regex"))
}

/// 通知テンプレート展開・テキスト整形・文分割を行う純粋ロジック (SPEC §4.3 F17-F18, §4.4 F19-F20, §4.5 F22-1)
pub struct TextFormatter;

impl TextFormatter {
    /// 通知イベントと設定から読み上げ用テキストを生成する。
    /// タイトル・本文がともに空の場合は空文字列を返す (SPEC §7)。
    pub fn format(
        notification: &NotificationEvent,
        settings: &ReadingSettings,
        app_template_override: Option<&str>,
    ) -> String {
        let raw_title = Self::sanitize_segment(
            notification.title.as_deref().unwrap_or(""),
            settings.speak_url_as_word,
        )
        .trim()
        .to_string();
        let raw_body = Self::sanitize_segment(&notification.body, settings.speak_url_as_word)
            .trim()
            .to_string();

        // SPEC §7: 両方空なら読み上げない
        if raw_title.trim().is_empty() && raw_body.trim().is_empty() {
            return String::new();
        }

        // SPEC F19: タイトルと本文が同一なら本文のみ（タイトル側を省略）
        let effective_title = if raw_title == raw_body {
            String::new()
        } else {
            raw_title
        };
        let effective_body = raw_body;

        let template = match app_template_override {
            Some(t) if !t.trim().is_empty() => t,
            _ if !settings.template.trim().is_empty() => settings.template.as_str(),
            _ => "{app}。{title}。{body}",
        };

        let time_text = notification
            .received_at
            .with_timezone(&Local)
            .format("%H:%M")
            .to_string();
        let app_name = notification.app_name.trim();

        let mut expanded = replace_case_insensitive(template, "{app}", app_name);
        expanded = expanded.replace("{アプリ名}", app_name);
        expanded = replace_case_insensitive(&expanded, "{title}", &effective_title);
        expanded = expanded.replace("{タイトル}", &effective_title);
        expanded = replace_case_insensitive(&expanded, "{body}", &effective_body);
        expanded = expanded.replace("{本文}", &effective_body);
        expanded = replace_case_insensitive(&expanded, "{time}", &time_text);

        // 空プレースホルダ展開で生じた連続句点「。。」や先頭・末尾の不要な句点を正規化
        expanded = dup_period_regex().replace_all(&expanded, "。").trim().to_string();
        while let Some(rest) = expanded.strip_prefix('。') {
            expanded = rest.trim_start().to_string();
        }
        while expanded.ends_with("。。") {
            expanded.pop();
        }
        if effective_body.trim().is_empty() && expanded.ends_with('。') {
            expanded.pop();
            expanded = expanded.trim_end().to_string();
        }

        if expanded.trim().is_empty() {
            return String::new();
        }

        // SPEC F17: 文字数上限（グラフェムクラスタ単位でサロゲートペア/結合文字破壊を防止）
        if settings.max_chars_per_notification > 0 {
            expanded = Self::truncate_by_graphemes(
                &expanded,
                settings.max_chars_per_notification,
                settings.append_omitted_suffix,
            );
        }

        expanded
    }

    /// 読み上げテキストを文単位（。！？!? および改行）に分割する (SPEC §4.5 F22-1)。
    /// 疑問文抑揚調整 (enable_interrogative_upspeak) を活かすため、句点・感嘆符・疑問符は文末に保持する。
    pub fn split_sentences(text: &str) -> Vec<String> {
        if text.trim().is_empty() {
            return Vec::new();
        }

        let mut result = Vec::new();
        let mut current = String::new();
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;

        while i < chars.len() {
            let ch = chars[i];
            if ch == '\r' || ch == '\n' {
                flush_sentence(&mut current, &mut result);
                i += 1;
                continue;
            }

            current.push(ch);

            if is_sentence_terminator(ch) {
                while i + 1 < chars.len() && is_sentence_terminator(chars[i + 1]) {
                    i += 1;
                    current.push(chars[i]);
                }
                flush_sentence(&mut current, &mut result);
            }

            i += 1;
        }

        flush_sentence(&mut current, &mut result);
        result
    }

    /// URL 読み替えと連続絵文字除去を適用する (SPEC F18)。メンション記号 '@' は保持する。
    pub fn sanitize_segment(input: &str, speak_url_as_word: bool) -> String {
        if input.is_empty() {
            return String::new();
        }

        let working = if speak_url_as_word {
            url_regex().replace_all(input, "URL").into_owned()
        } else {
            input.to_string()
        };

        remove_consecutive_emojis(&working)
    }

    fn truncate_by_graphemes(text: &str, max_elements: usize, append_suffix: bool) -> String {
        let graphemes: Vec<&str> = text.graphemes(true).collect();
        if graphemes.len() <= max_elements {
            return text.to_string();
        }

        let mut truncated: String = graphemes[..max_elements].concat();
        truncated = truncated.trim_end().to_string();
        while let Some(stripped) = truncated.strip_suffix('。') {
            truncated = stripped.trim_end().to_string();
        }

        if append_suffix {
            format!("{truncated}。以下省略")
        } else {
            truncated
        }
    }
}

fn replace_case_insensitive(haystack: &str, needle_lower: &str, replacement: &str) -> String {
    let haystack_lower = haystack.to_ascii_lowercase();
    let mut out = String::with_capacity(haystack.len());
    let mut last = 0;
    for (idx, _) in haystack_lower.match_indices(needle_lower) {
        out.push_str(&haystack[last..idx]);
        out.push_str(replacement);
        last = idx + needle_lower.len();
    }
    out.push_str(&haystack[last..]);
    out
}

fn remove_consecutive_emojis(text: &str) -> String {
    let elements: Vec<(&str, bool)> = text
        .graphemes(true)
        .map(|g| (g, is_emoji_grapheme(g)))
        .collect();

    let mut out = String::with_capacity(text.len());
    let mut idx = 0;
    while idx < elements.len() {
        if !elements[idx].1 {
            out.push_str(elements[idx].0);
            idx += 1;
            continue;
        }

        let mut run_end = idx + 1;
        while run_end < elements.len() && elements[run_end].1 {
            run_end += 1;
        }

        let emoji_run_count = run_end - idx;
        if emoji_run_count == 1 {
            out.push_str(elements[idx].0);
        }
        // emoji_run_count >= 2 の連続絵文字は除去 (SPEC F18)
        idx = run_end;
    }

    out
}

fn is_emoji_grapheme(element: &str) -> bool {
    let char_count = element.chars().count();
    for ch in element.chars() {
        let v = ch as u32;
        if (0x1F000..=0x1FAFF).contains(&v) {
            return true;
        }
        if (0x2600..=0x27BF).contains(&v)
            || (0x231A..=0x23F3).contains(&v)
            || v == 0x2B50
            || v == 0x2B55
        {
            return true;
        }
        if v == 0xFE0F && char_count > 1 {
            return true;
        }
    }
    false
}

fn is_sentence_terminator(ch: char) -> bool {
    matches!(ch, '。' | '！' | '？' | '!' | '?')
}

fn flush_sentence(current: &mut String, target: &mut Vec<String>) {
    if current.is_empty() {
        return;
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        target.push(trimmed.to_string());
    }
    current.clear();
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;

    use super::*;

    fn fixed_time() -> chrono::DateTime<chrono::FixedOffset> {
        DateTime::parse_from_rfc3339("2026-11-03T14:35:00+09:00").unwrap()
    }

    fn make_event(app_id: &str, app_name: &str, title: Option<&str>, body: &str) -> NotificationEvent {
        NotificationEvent {
            app_id: app_id.to_string(),
            app_name: app_name.to_string(),
            title: title.map(ToString::to_string),
            body: body.to_string(),
            received_at: fixed_time(),
        }
    }

    #[test]
    fn format_default_template_expands_app_title_and_body() {
        let ev = make_event("Discord", "Discord", Some("Alice"), "こんにちは！");
        let result = TextFormatter::format(&ev, &ReadingSettings::default(), None);
        assert_eq!("Discord。Alice。こんにちは！", result);
    }

    #[test]
    fn format_empty_title_omits_title_without_double_periods() {
        let ev = make_event("App1", "Slack", Some(""), "ビルドが完了しました");
        let result = TextFormatter::format(&ev, &ReadingSettings::default(), None);
        assert_eq!("Slack。ビルドが完了しました", result);
    }

    #[test]
    fn format_empty_body_speaks_title_only() {
        let ev = make_event("App1", "Timer", Some("5分経過しました"), "   ");
        let result = TextFormatter::format(&ev, &ReadingSettings::default(), None);
        assert_eq!("Timer。5分経過しました", result);
    }

    #[test]
    fn format_both_title_and_body_empty_returns_empty_string() {
        let ev = make_event("App1", "Slack", None, "  ");
        let result = TextFormatter::format(&ev, &ReadingSettings::default(), None);
        assert_eq!("", result);
    }

    #[test]
    fn format_identical_title_and_body_omits_duplicate_title() {
        let ev = make_event(
            "App1",
            "LINE",
            Some("新しいメッセージがあります"),
            "新しいメッセージがあります",
        );
        let result = TextFormatter::format(&ev, &ReadingSettings::default(), None);
        assert_eq!("LINE。新しいメッセージがあります", result);
    }

    #[test]
    fn format_japanese_placeholders_and_app_override_expands_properly() {
        let ev = make_event("App1", "Teams", Some("会議連絡"), "開始します");
        let result = TextFormatter::format(
            &ev,
            &ReadingSettings::default(),
            Some("{アプリ名}から連絡。{タイトル}。{本文}"),
        );
        assert_eq!("Teamsから連絡。会議連絡。開始します", result);
    }

    #[test]
    fn format_replaces_url_with_word_when_enabled() {
        let ev = make_event(
            "Discord",
            "Discord",
            Some("Bob"),
            "@alice 資料はこちら https://example.com/docs/spec?id=123&lang=ja を確認してください",
        );

        let result_on = TextFormatter::format(
            &ev,
            &ReadingSettings {
                speak_url_as_word: true,
                ..Default::default()
            },
            None,
        );
        assert_eq!("Discord。Bob。@alice 資料はこちら URL を確認してください", result_on);

        let result_off = TextFormatter::format(
            &ev,
            &ReadingSettings {
                speak_url_as_word: false,
                ..Default::default()
            },
            None,
        );
        assert!(result_off.contains("https://example.com/docs/spec?id=123&lang=ja"));
    }

    #[test]
    fn format_removes_consecutive_emojis_preserves_single_emoji_and_mention() {
        let ev = make_event(
            "Discord",
            "Discord",
            Some("Carol"),
            "@here リリース完了🎉🎉🎉 お疲れ様👍",
        );
        let result = TextFormatter::format(&ev, &ReadingSettings::default(), None);
        assert_eq!("Discord。Carol。@here リリース完了 お疲れ様👍", result);
    }

    #[test]
    fn format_truncates_at_max_chars_and_appends_omitted_suffix() {
        let long_body = "あ".repeat(250);
        let ev = make_event("App1", "App", Some("件名"), &long_body);
        let settings = ReadingSettings {
            max_chars_per_notification: 20,
            append_omitted_suffix: true,
            ..Default::default()
        };

        let result = TextFormatter::format(&ev, &settings, None);
        assert!(result.ends_with("。以下省略"));
        assert!(result.chars().count() <= 25);
    }

    #[test]
    fn split_sentences_splits_by_punctuation_and_newlines_keeping_interrogative_marks() {
        let input = "Discord。Aliceからの通知ですか？\r\nえっ！？今すぐ確認します！了解";
        let sentences = TextFormatter::split_sentences(input);

        assert_eq!(
            vec![
                "Discord。",
                "Aliceからの通知ですか？",
                "えっ！？",
                "今すぐ確認します！",
                "了解"
            ],
            sentences
        );
    }
}
