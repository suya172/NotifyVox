import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  CheckCircle2,
  Copy,
  Maximize2,
  Minus,
  PanelLeft,
  Play,
  Square,
  Volume2,
  VolumeX,
  WifiOff,
  X,
} from "lucide-react";
import type { StatusSnapshot } from "../types/notifyvox";

interface TitleBarProps {
  status: StatusSnapshot;
  sidebarOpen: boolean;
  isWindowFocused: boolean;
  activeTabLabel: string;
  onToggleSidebar: () => void;
  onToggleMute: () => void;
  onTestSpeech: () => void;
  onStopSpeech: () => void;
}

export function TitleBar({
  status,
  sidebarOpen,
  isWindowFocused,
  activeTabLabel,
  onToggleSidebar,
  onToggleMute,
  onTestSpeech,
  onStopSpeech,
}: TitleBarProps) {
  const [isMaximized, setIsMaximized] = useState(false);

  useEffect(() => {
    const win = getCurrentWindow();
    let mounted = true;

    win
      .isMaximized()
      .then((m) => {
        if (mounted) setIsMaximized(m);
      })
      .catch(() => {});

    const unlistenPromise = win.onResized(() => {
      win
        .isMaximized()
        .then((m) => {
          if (mounted) setIsMaximized(m);
        })
        .catch(() => {});
    });

    return () => {
      mounted = false;
      unlistenPromise.then((fn) => fn()).catch(() => {});
    };
  }, []);

  const handleMinimize = () => {
    void getCurrentWindow().minimize();
  };

  const handleToggleMaximize = () => {
    void getCurrentWindow().toggleMaximize();
  };

  const handleClose = () => {
    // WebView ウィンドウを破棄し、純 Rust プロセスのみトレイ常駐を維持する
    void getCurrentWindow().close();
  };

  return (
    <header className="nv-titlebar flex h-[48px] shrink-0 items-center justify-between border-b">
      {/* 左側: サイドバー開閉 + アプリアイコン + 現在のペインタイトル + VOICEVOX 接続ピル */}
      <div
        className={`flex items-center gap-2.5 pl-3 transition-opacity ${
          isWindowFocused ? "opacity-100" : "opacity-65"
        }`}
      >
        <button
          type="button"
          onClick={onToggleSidebar}
          aria-label={sidebarOpen ? "サイドバーを閉じる" : "サイドバーを開く"}
          title={sidebarOpen ? "サイドバーを閉じる" : "サイドバーを開く"}
          className="flex h-8 w-8 cursor-pointer items-center justify-center rounded-[6px] transition-colors hover:bg-[var(--nv-bg-hover)] active:scale-[0.96]"
          style={{ color: "var(--nv-text-secondary)" }}
        >
          <PanelLeft size={16} />
        </button>

        {/* NotifyVox ブランドバッジ (パレット調和ボタニカルグリーン) */}
        <div
          className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-[0.92rem] font-bold text-white shadow-xs"
          style={{
            background: "linear-gradient(135deg, #558b2f 0%, #8bc34a 100%)",
          }}
        >
          V
        </div>

        <span
          className="text-[1rem] font-semibold tracking-tight"
          style={{ color: "var(--nv-text-primary)" }}
        >
          {activeTabLabel}
        </span>

        {/* VOICEVOX 接続状態ピル (色＋アイコンで表現) */}
        <div
          className="ml-1 flex max-w-[260px] items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-[0.86rem] font-medium"
          title={status.engineStatusText}
          style={{
            backgroundColor: status.isEngineConnected
              ? "var(--nv-primary-subtle)"
              : "var(--nv-red-subtle)",
            borderColor: status.isEngineConnected
              ? "transparent"
              : "var(--nv-red-border)",
            color: status.isEngineConnected
              ? "var(--nv-primary-text)"
              : "var(--nv-red)",
          }}
        >
          {status.isEngineConnected ? (
            <CheckCircle2 size={13} className="shrink-0" />
          ) : (
            <WifiOff size={13} className="shrink-0" />
          )}
          <span className="truncate tabular-nums">{status.engineStatusText}</span>
        </div>
      </div>

      {/* 中央: ウィンドウドラッグ移動領域 */}
      <div
        data-tauri-drag-region
        onDoubleClick={handleToggleMaximize}
        className="h-full min-w-[32px] flex-1 cursor-default"
      />

      {/* 右側: クイック操作 + キャプションボタン */}
      <div
        className={`flex h-full items-center transition-opacity ${
          isWindowFocused ? "opacity-100" : "opacity-65"
        }`}
      >
        <div className="flex items-center gap-1.5 pr-2">
          <button
            type="button"
            onClick={onToggleMute}
            aria-pressed={status.isManuallyMuted}
            title="すべての通知読み上げを一時停止/再開 (ホットキーで切替可)"
            className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-[6px] border px-2.5 text-[0.88rem] font-medium transition-all hover:bg-[var(--nv-bg-hover)] active:scale-[0.97]"
            style={{
              backgroundColor: status.isManuallyMuted
                ? "var(--nv-red-subtle)"
                : "transparent",
              borderColor: status.isManuallyMuted
                ? "var(--nv-red-border)"
                : "var(--nv-border-strong)",
              color: status.isManuallyMuted
                ? "var(--nv-red)"
                : "var(--nv-text-primary)",
            }}
          >
            {status.isManuallyMuted ? <VolumeX size={14} /> : <Volume2 size={14} />}
            <span>{status.isManuallyMuted ? "ミュート中" : "読み上げ中"}</span>
          </button>

          <button
            type="button"
            onClick={onTestSpeech}
            title="VOICEVOX への接続テストとサンプル音声を再生"
            className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-[6px] px-2.5 text-[0.88rem] font-medium transition-colors hover:bg-[var(--nv-bg-hover)] active:scale-[0.97]"
            style={{ color: "var(--nv-text-secondary)" }}
          >
            <Play size={13} />
            <span>テスト発話</span>
          </button>

          <button
            type="button"
            onClick={onStopSpeech}
            title="現在再生中の音声を即時停止"
            className="inline-flex h-8 cursor-pointer items-center gap-1 rounded-[6px] px-2 text-[0.88rem] font-medium transition-colors hover:bg-[var(--nv-bg-hover)] active:scale-[0.97]"
            style={{ color: "var(--nv-text-secondary)" }}
          >
            <Square size={12} />
            <span>停止</span>
          </button>
        </div>

        <div
          className="mx-1 h-5 w-[1px]"
          style={{ backgroundColor: "var(--nv-border-strong)" }}
        />

        {/* 最小化・最大化/元に戻す・閉じる */}
        <button
          type="button"
          onClick={handleMinimize}
          aria-label="最小化"
          title="最小化"
          className="flex h-full w-[44px] cursor-pointer items-center justify-center transition-colors hover:bg-[var(--nv-bg-hover)]"
          style={{ color: "var(--nv-text-primary)" }}
        >
          <Minus size={14} />
        </button>

        <button
          type="button"
          onClick={handleToggleMaximize}
          aria-label={isMaximized ? "元に戻す" : "最大化"}
          title={isMaximized ? "元に戻す" : "最大化"}
          className="flex h-full w-[44px] cursor-pointer items-center justify-center transition-colors hover:bg-[var(--nv-bg-hover)]"
          style={{ color: "var(--nv-text-primary)" }}
        >
          {isMaximized ? <Copy size={12} /> : <Maximize2 size={12} />}
        </button>

        <button
          type="button"
          onClick={handleClose}
          aria-label="閉じる (タスクトレイに常駐)"
          title="閉じる (タスクトレイに常駐)"
          className="flex h-full w-[46px] cursor-pointer items-center justify-center transition-colors hover:bg-[#b92b27] hover:text-white"
          style={{ color: "var(--nv-text-primary)" }}
        >
          <X size={15} />
        </button>
      </div>
    </header>
  );
}
