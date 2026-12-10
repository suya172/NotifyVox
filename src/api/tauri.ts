import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppSettings,
  AppStatePayload,
  AudioDeviceInfo,
  HistoryEntry,
  StartupToggleResult,
  StatusSnapshot,
} from "../types/notifyvox";

export const api = {
  getAppState: () => invoke<AppStatePayload>("get_app_state"),
  saveSettings: (settings: AppSettings) =>
    invoke<AppSettings>("save_settings", { settings }),
  setManualMute: (muted: boolean) =>
    invoke<boolean>("set_manual_mute", { muted }),
  testSpeech: () => invoke<boolean>("test_speech"),
  stopSpeech: () => invoke<void>("stop_speech"),
  clearSpeechQueue: () => invoke<void>("clear_speech_queue"),
  refreshVoicevox: () => invoke<boolean>("refresh_voicevox"),
  refreshOutputDevices: () => invoke<AudioDeviceInfo[]>("refresh_output_devices"),
  recheckNotificationAccess: () => invoke<void>("recheck_notification_access"),
  setStartupEnabled: (enabled: boolean) =>
    invoke<StartupToggleResult>("set_startup_enabled", { enabled }),
  clearHistory: () => invoke<void>("clear_history"),
  openWindowsNotificationSettings: () =>
    invoke<void>("open_windows_notification_settings"),
  openVoicevoxWebsite: () => invoke<void>("open_voicevox_website"),
  openLogsDirectory: () => invoke<void>("open_logs_directory"),
  openSettingsDirectory: () => invoke<void>("open_settings_directory"),
};

export function onStatusChanged(
  handler: (status: StatusSnapshot) => void
): Promise<UnlistenFn> {
  return listen<StatusSnapshot>("notifyvox://status-changed", (e) =>
    handler(e.payload)
  );
}

export function onSettingsChanged(
  handler: (settings: AppSettings) => void
): Promise<UnlistenFn> {
  return listen<AppSettings>("notifyvox://settings-changed", (e) =>
    handler(e.payload)
  );
}

export function onHistoryAdded(
  handler: (entry: HistoryEntry) => void
): Promise<UnlistenFn> {
  return listen<HistoryEntry>("notifyvox://history-added", (e) =>
    handler(e.payload)
  );
}

export function onHistoryCleared(handler: () => void): Promise<UnlistenFn> {
  return listen<void>("notifyvox://history-cleared", () => handler());
}
