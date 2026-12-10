use chrono::{DateTime, FixedOffset, Utc};
use serde::{Deserialize, Serialize};

/// 読み上げ優先度 (SPEC §4.2 F7, §4.3 F14, §6.2)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Priority {
    #[default]
    Normal,
    High,
}

/// Windows 通知アクセス許可の状態 (SPEC §4.1 F1, F5)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotificationAccessState {
    #[default]
    Unknown,
    Allowed,
    Denied,
    Error,
}

/// 正規化された通知イベント (SPEC §6.2)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationEvent {
    pub app_id: String,
    pub app_name: String,
    pub title: Option<String>,
    pub body: String,
    pub received_at: DateTime<FixedOffset>,
}

/// キューへ投入される読み上げリクエスト (SPEC §6.2)
#[derive(Debug, Clone)]
pub struct SpeechRequest {
    pub source: NotificationEvent,
    pub text: String,
    pub speaker_id: i32,
    pub priority: Priority,
    pub is_test: bool,
}

/// 読み上げ履歴エントリ (SPEC §4.7 F27)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub timestamp: DateTime<Utc>,
    pub app_id: String,
    pub app_name: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub body: String,
    pub was_spoken: bool,
    #[serde(default)]
    pub reason: Option<String>,
}

/// WAV ストリーム先頭から解析した PCM フォーマット情報
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WavHeader {
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
}

fn default_style_type() -> String {
    "talk".to_string()
}

/// VOICEVOX 話者スタイル情報
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoicevoxStyleInfo {
    pub id: i32,
    pub name: String,
    #[serde(rename = "type", default = "default_style_type")]
    pub style_type: String,
}

impl VoicevoxStyleInfo {
    pub fn supports_streaming(&self) -> bool {
        self.style_type.eq_ignore_ascii_case("streaming_talk")
    }
}

/// VOICEVOX キャラクター（話者）情報
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoicevoxSpeakerInfo {
    pub name: String,
    #[serde(default)]
    pub speaker_uuid: String,
    #[serde(default)]
    pub styles: Vec<VoicevoxStyleInfo>,
}

/// 音声出力デバイス情報
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
}

/// 1文の音声合成パラメータ
#[derive(Debug, Clone)]
pub struct VoicevoxSynthesisOptions {
    pub speaker_id: i32,
    pub default_speaker_id: i32,
    pub speed_scale: f64,
    pub pitch_scale: f64,
    pub intonation_scale: f64,
}

impl Default for VoicevoxSynthesisOptions {
    fn default() -> Self {
        Self {
            speaker_id: 3,
            default_speaker_id: 3,
            speed_scale: 1.05,
            pitch_scale: 0.0,
            intonation_scale: 1.0,
        }
    }
}
