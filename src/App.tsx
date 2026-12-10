import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { X } from "lucide-react";
import {
  api,
  onHistoryAdded,
  onHistoryCleared,
  onSettingsChanged,
  onStatusChanged,
} from "./api/tauri";
import { NAV_ITEMS, Sidebar, type NavTabId } from "./components/Sidebar";
import { TitleBar } from "./components/TitleBar";
import { AppsTab } from "./tabs/AppsTab";
import { GeneralHistoryTab } from "./tabs/GeneralHistoryTab";
import { MuteTab } from "./tabs/MuteTab";
import { SpeechTab } from "./tabs/SpeechTab";
import type {
  AppRule,
  AppSettings,
  AudioDeviceInfo,
  HistoryEntry,
  HistorySettings,
  MuteSettings,
  ReadingSettings,
  StatusSnapshot,
  VoicevoxSettings,
} from "./types/notifyvox";

const LAST_TAB_STORAGE_KEY = "notifyvox.activeTab";

function loadInitialTab(): NavTabId {
  try {
    const saved = window.localStorage.getItem(LAST_TAB_STORAGE_KEY);
    if (saved && NAV_ITEMS.some((item) => item.id === saved)) {
      return saved as NavTabId;
    }
  } catch {
    // ignore storage failures
  }
  return "apps";
}

interface ToastState {
  message: string;
  variant: "info" | "error";
}

export function App() {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [status, setStatus] = useState<StatusSnapshot | null>(null);
  const [outputDevices, setOutputDevices] = useState<AudioDeviceInfo[]>([]);
  const [isStartupEnabled, setIsStartupEnabled] = useState(false);
  const [startupStatusMessage, setStartupStatusMessage] = useState("");
  const [recentHistory, setRecentHistory] = useState<HistoryEntry[]>([]);
  const [activeTab, setActiveTab] = useState<NavTabId>(loadInitialTab);
  const [sidebarOpen, setSidebarOpen] = useState(() => window.innerWidth >= 860);
  const [isWindowFocused, setIsWindowFocused] = useState(true);
  const [toast, setToast] = useState<ToastState | null>(null);

  const userSidebarPrefRef = useRef(window.innerWidth >= 860);
  const saveTimerRef = useRef<number | null>(null);
  const toastTimerRef = useRef<number | null>(null);
  const pendingSaveRef = useRef<AppSettings | null>(null);

  const showToast = useCallback(
    (message: string, variant: "info" | "error" = "info") => {
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
        toastTimerRef.current = null;
      }
      setToast({ message, variant });
      // エラー通知はユーザーが閉じるまで維持し、正常系の短い案内のみ自動消去する
      if (variant === "info") {
        toastTimerRef.current = window.setTimeout(() => {
          setToast(null);
          toastTimerRef.current = null;
        }, 4500);
      }
    },
    []
  );

  const dismissToast = useCallback(() => {
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
      toastTimerRef.current = null;
    }
    setToast(null);
  }, []);

  const handleToggleSidebar = useCallback(() => {
    setSidebarOpen((prev) => {
      const next = !prev;
      if (window.innerWidth >= 860) {
        userSidebarPrefRef.current = next;
      }
      return next;
    });
  }, []);

  // 表示中ペイン名を記憶し、ウィンドウタイトルに反映 (settings.md › Desktop)
  useEffect(() => {
    try {
      window.localStorage.setItem(LAST_TAB_STORAGE_KEY, activeTab);
    } catch {
      // ignore storage failures
    }
    const label = NAV_ITEMS.find((i) => i.id === activeTab)?.label ?? "設定";
    void getCurrentWindow()
      .setTitle(`NotifyVox — ${label}`)
      .catch(() => {});
  }, [activeTab]);

  // 狭いウィンドウ幅では自動的に折りたたみ、十分広くなったらユーザー設定へ復帰 (sidebars.md › Desktop)
  useEffect(() => {
    const handleResize = () => {
      if (window.innerWidth < 860) {
        setSidebarOpen(false);
      } else {
        setSidebarOpen(userSidebarPrefRef.current);
      }
    };
    window.addEventListener("resize", handleResize);
    return () => window.removeEventListener("resize", handleResize);
  }, []);

  // ウィンドウのアクティブ/非アクティブ状態を追跡してフレームを差別化 (windows.md)
  useEffect(() => {
    let active = true;
    const win = getCurrentWindow();
    win
      .isFocused()
      .then((focused) => {
        if (active) setIsWindowFocused(focused);
      })
      .catch(() => {});

    const unlistenPromise = win.onFocusChanged(({ payload: focused }) => {
      if (active) setIsWindowFocused(focused);
    });

    return () => {
      active = false;
      unlistenPromise.then((fn) => fn()).catch(() => {});
    };
  }, []);

  // デスクトップ標準キーボードショートカット (Ctrl+1..4 / Ctrl+F / Ctrl+W / Esc)
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && toast) {
        e.preventDefault();
        dismissToast();
        return;
      }

      if (!e.ctrlKey || e.altKey || e.metaKey) return;

      if (!e.shiftKey && ["1", "2", "3", "4"].includes(e.key)) {
        const targetItem = NAV_ITEMS[Number(e.key) - 1];
        if (targetItem) {
          e.preventDefault();
          setActiveTab(targetItem.id);
        }
        return;
      }

      const lower = e.key.toLowerCase();
      if (!e.shiftKey && lower === "w") {
        e.preventDefault();
        void getCurrentWindow().close();
        return;
      }

      if (!e.shiftKey && lower === "f" && activeTab === "apps") {
        const searchInput = document.getElementById("apps-search-input");
        if (searchInput instanceof HTMLInputElement) {
          e.preventDefault();
          searchInput.focus();
          searchInput.select();
        }
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [activeTab, toast, dismissToast]);

  useEffect(() => {
    let active = true;

    api
      .getAppState()
      .then((payload) => {
        if (!active) return;
        setSettings(payload.settings);
        setStatus(payload.status);
        setOutputDevices(payload.outputDevices);
        setIsStartupEnabled(payload.isStartupEnabled);
        setRecentHistory(payload.recentHistory);
      })
      .catch((err) => {
        console.error("Failed to load NotifyVox state:", err);
      });

    const unlisteners: Promise<() => void>[] = [
      onStatusChanged((nextStatus) => {
        if (active) setStatus(nextStatus);
      }),
      onSettingsChanged((nextSettings) => {
        if (!active) return;
        // 自分が直前に保存した変更のデバウンス待ちでなければそのまま同期
        if (pendingSaveRef.current === null) {
          setSettings(nextSettings);
        }
      }),
      onHistoryAdded((entry) => {
        if (!active) return;
        setRecentHistory((prev) => [entry, ...prev].slice(0, 200));
      }),
      onHistoryCleared(() => {
        if (!active) return;
        setRecentHistory([]);
      }),
    ];

    return () => {
      active = false;
      if (saveTimerRef.current !== null) {
        window.clearTimeout(saveTimerRef.current);
      }
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
      }
      for (const p of unlisteners) {
        p.then((fn) => fn()).catch(() => {});
      }
    };
  }, []);

  const persistSettings = useCallback(
    (next: AppSettings, immediate = false) => {
      setSettings(next);
      pendingSaveRef.current = next;

      if (saveTimerRef.current !== null) {
        window.clearTimeout(saveTimerRef.current);
        saveTimerRef.current = null;
      }

      const flush = () => {
        const target = pendingSaveRef.current;
        if (!target) return;
        api
          .saveSettings(target)
          .then(() => {
            if (pendingSaveRef.current === target) {
              pendingSaveRef.current = null;
            }
          })
          .catch((err) => {
            console.error("Failed to save settings:", err);
            pendingSaveRef.current = null;
          });
      };

      if (immediate) {
        flush();
      } else {
        saveTimerRef.current = window.setTimeout(flush, 180);
      }
    },
    []
  );

  const handleChangeApps = useCallback(
    (apps: AppRule[]) => {
      if (!settings) return;
      persistSettings({ ...settings, apps }, true);
    },
    [settings, persistSettings]
  );

  const handleChangeVoicevox = useCallback(
    (patch: Partial<VoicevoxSettings>) => {
      if (!settings) return;
      const immediate =
        "defaultStyleId" in patch ||
        "outputDevice" in patch ||
        "autoStartEngine" in patch;
      persistSettings(
        { ...settings, voicevox: { ...settings.voicevox, ...patch } },
        immediate
      );
    },
    [settings, persistSettings]
  );

  const handleChangeReading = useCallback(
    (patch: Partial<ReadingSettings>) => {
      if (!settings) return;
      const immediate =
        "appendOmittedSuffix" in patch ||
        "speakUrlAsWord" in patch ||
        "readUnreadOnStartup" in patch;
      persistSettings(
        { ...settings, reading: { ...settings.reading, ...patch } },
        immediate
      );
    },
    [settings, persistSettings]
  );

  const handleChangeMute = useCallback(
    (patch: Partial<MuteSettings>) => {
      if (!settings) return;
      const immediate = "muteWhenFullscreen" in patch;
      persistSettings(
        { ...settings, mute: { ...settings.mute, ...patch } },
        immediate
      );
    },
    [settings, persistSettings]
  );

  const handleChangeHistorySettings = useCallback(
    (patch: Partial<HistorySettings>) => {
      if (!settings) return;
      persistSettings(
        { ...settings, history: { ...settings.history, ...patch } },
        false
      );
    },
    [settings, persistSettings]
  );

  const handleToggleManualMute = useCallback(
    async (muted?: boolean) => {
      if (!status) return;
      const target = muted ?? !status.isManuallyMuted;
      await api.setManualMute(target);
    },
    [status]
  );

  const handleTestSpeech = useCallback(async () => {
    const ok = await api.testSpeech();
    if (!ok) {
      showToast(
        "VOICEVOX に接続できません。VOICEVOX エディタまたはエンジンを起動してください。",
        "error"
      );
    }
  }, [showToast]);

  const handleRefreshVoicevox = useCallback(async () => {
    const ok = await api.refreshVoicevox();
    showToast(
      ok
        ? "VOICEVOX の話者一覧を更新しました。"
        : "VOICEVOX エンジンに接続できませんでした。",
      ok ? "info" : "error"
    );
  }, [showToast]);

  const handleRefreshOutputDevices = useCallback(async () => {
    const devices = await api.refreshOutputDevices();
    setOutputDevices(devices);
    showToast("オーディオ出力デバイス一覧を更新しました。", "info");
  }, [showToast]);

  const handleToggleStartup = useCallback(async (enabled: boolean) => {
    const res = await api.setStartupEnabled(enabled);
    setIsStartupEnabled(res.enabled);
    setStartupStatusMessage(res.message ?? "");
  }, []);

  if (!settings || !status) {
    return (
      <div
        className="flex h-full items-center justify-center text-[0.95rem]"
        style={{
          backgroundColor: "var(--nv-bg-canvas)",
          color: "var(--nv-text-secondary)",
        }}
      >
        読み込み中…
      </div>
    );
  }

  const enabledAppCount = settings.apps.filter((a) => a.enabled).length;
  const activeTabLabel =
    NAV_ITEMS.find((i) => i.id === activeTab)?.label ?? "NotifyVox";

  return (
    <div
      className="flex h-full flex-col overflow-hidden border"
      style={{
        backgroundColor: "var(--nv-bg-canvas)",
        borderColor: "var(--nv-border-subtle)",
      }}
    >
      <TitleBar
        status={status}
        sidebarOpen={sidebarOpen}
        isWindowFocused={isWindowFocused}
        activeTabLabel={activeTabLabel}
        onToggleSidebar={handleToggleSidebar}
        onToggleMute={() => void handleToggleManualMute()}
        onTestSpeech={() => void handleTestSpeech()}
        onStopSpeech={() => void api.stopSpeech()}
      />

      <div className="flex min-h-0 flex-1">
        {sidebarOpen && (
          <Sidebar
            activeTab={activeTab}
            onSelectTab={setActiveTab}
            appCount={settings.apps.length}
            enabledAppCount={enabledAppCount}
            isWindowFocused={isWindowFocused}
          />
        )}

        <main className="relative min-w-0 flex-1 overflow-y-auto px-7 py-6">
          {activeTab === "apps" && (
            <AppsTab
              apps={settings.apps}
              speakers={status.speakers}
              status={status}
              onChangeApps={handleChangeApps}
              onOpenWindowsNotificationSettings={() =>
                void api.openWindowsNotificationSettings()
              }
              onRecheckNotificationAccess={() =>
                void api.recheckNotificationAccess()
              }
            />
          )}

          {activeTab === "speech" && (
            <SpeechTab
              voicevox={settings.voicevox}
              reading={settings.reading}
              speakers={status.speakers}
              outputDevices={outputDevices}
              onChangeVoicevox={handleChangeVoicevox}
              onChangeReading={handleChangeReading}
              onRefreshVoicevox={() => void handleRefreshVoicevox()}
              onRefreshOutputDevices={() => void handleRefreshOutputDevices()}
            />
          )}

          {activeTab === "mute" && (
            <MuteTab
              mute={settings.mute}
              status={status}
              onChangeMute={handleChangeMute}
              onToggleManualMute={(m) => void handleToggleManualMute(m)}
            />
          )}

          {activeTab === "general" && (
            <GeneralHistoryTab
              voicevox={settings.voicevox}
              reading={settings.reading}
              historySettings={settings.history}
              recentHistory={recentHistory}
              isStartupEnabled={isStartupEnabled}
              startupStatusMessage={startupStatusMessage}
              onToggleStartup={(e) => void handleToggleStartup(e)}
              onChangeVoicevox={handleChangeVoicevox}
              onChangeReading={handleChangeReading}
              onChangeHistorySettings={handleChangeHistorySettings}
              onClearHistory={() => void api.clearHistory()}
              onOpenVoicevoxWebsite={() => void api.openVoicevoxWebsite()}
              onOpenLogsDirectory={() => void api.openLogsDirectory()}
              onOpenSettingsDirectory={() => void api.openSettingsDirectory()}
            />
          )}

          {toast && (
            <div
              role={toast.variant === "error" ? "alert" : "status"}
              aria-live={toast.variant === "error" ? "assertive" : "polite"}
              className="fixed bottom-5 right-6 z-50 flex max-w-[460px] items-center gap-3 rounded-[8px] border py-2.5 pl-3.5 pr-2 text-[0.9rem] font-medium shadow-lg"
              style={{
                backgroundColor:
                  toast.variant === "error"
                    ? "var(--nv-red-subtle)"
                    : "var(--nv-bg-surface)",
                borderColor:
                  toast.variant === "error"
                    ? "var(--nv-red-border)"
                    : "var(--nv-border-strong)",
                color:
                  toast.variant === "error"
                    ? "var(--nv-red)"
                    : "var(--nv-text-primary)",
              }}
            >
              <span>{toast.message}</span>
              <button
                type="button"
                onClick={dismissToast}
                aria-label="通知を閉じる"
                className="flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-[5px] transition-colors hover:bg-[var(--nv-bg-hover)]"
                style={{
                  color:
                    toast.variant === "error"
                      ? "var(--nv-red)"
                      : "var(--nv-text-secondary)",
                }}
              >
                <X size={14} />
              </button>
            </div>
          )}
        </main>
      </div>
    </div>
  );
}
export default App;
