export type Priority = "normal" | "high";

export type NotificationAccessState = "unknown" | "allowed" | "denied" | "error";

export interface VoicevoxStyleInfo {
  id: number;
  name: string;
  type: string;
}

export interface VoicevoxSpeakerInfo {
  name: string;
  speaker_uuid: string;
  styles: VoicevoxStyleInfo[];
}

export interface AudioDeviceInfo {
  id: string;
  name: string;
}

export interface AppRule {
  appId: string;
  appName: string;
  enabled: boolean;
  styleId: number | null;
  priority: Priority;
  template: string | null;
  muteKeywords: string[];
}

export interface VoicevoxSettings {
  endpoint: string;
  engineExePath: string;
  autoStartEngine: boolean;
  defaultStyleId: number;
  speedScale: number;
  pitchScale: number;
  intonationScale: number;
  volume: number;
  outputDevice: string;
}

export interface ReadingSettings {
  template: string;
  maxCharsPerNotification: number;
  appendOmittedSuffix: boolean;
  speakUrlAsWord: boolean;
  readUnreadOnStartup: boolean;
  maxUnreadOnStartup: number;
}

export interface QuietHoursSettings {
  enabled: boolean;
  start: string;
  end: string;
}

export interface MuteSettings {
  keywords: string[];
  quietHours: QuietHoursSettings;
  muteWhenFullscreen: boolean;
  hotkey: string;
}

export interface HistorySettings {
  retentionDays: number;
}

export interface AppSettings {
  version: number;
  voicevox: VoicevoxSettings;
  reading: ReadingSettings;
  apps: AppRule[];
  mute: MuteSettings;
  history: HistorySettings;
}

export interface StatusSnapshot {
  isEngineConnected: boolean;
  engineVersion: string | null;
  engineStatusText: string;
  speakers: VoicevoxSpeakerInfo[];
  accessState: NotificationAccessState;
  isNotificationAccessWarningVisible: boolean;
  notificationAccessMessage: string;
  isManuallyMuted: boolean;
  hotkeyStatusText: string;
  isHotkeyActive: boolean;
}

export interface HistoryEntry {
  timestamp: string;
  appId: string;
  appName: string;
  title: string | null;
  body: string;
  wasSpoken: boolean;
  reason: string | null;
}

export interface AppStatePayload {
  settings: AppSettings;
  status: StatusSnapshot;
  outputDevices: AudioDeviceInfo[];
  isStartupEnabled: boolean;
  recentHistory: HistoryEntry[];
}

export interface StartupToggleResult {
  enabled: boolean;
  message: string | null;
}
