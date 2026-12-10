import { Fragment, useEffect, useMemo, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  ChevronDown,
  ChevronRight,
  ExternalLink,
  FolderOpen,
  Info,
  Trash2,
} from "lucide-react";
import type {
  HistoryEntry,
  HistorySettings,
  ReadingSettings,
  VoicevoxSettings,
} from "../types/notifyvox";
import { isLoopbackEndpoint } from "../utils/speakers";
import {
  FieldError,
  GroupedCard,
  PageHeader,
  SettingRow,
  ToggleSwitch,
  inputClassName,
  inputStyle,
  secondaryButtonClassName,
} from "../components/ui/Controls";

interface GeneralHistoryTabProps {
  voicevox: VoicevoxSettings;
  reading: ReadingSettings;
  historySettings: HistorySettings;
  recentHistory: HistoryEntry[];
  isStartupEnabled: boolean;
  startupStatusMessage: string;
  onToggleStartup: (enabled: boolean) => void;
  onChangeVoicevox: (patch: Partial<VoicevoxSettings>) => void;
  onChangeReading: (patch: Partial<ReadingSettings>) => void;
  onChangeHistorySettings: (patch: Partial<HistorySettings>) => void;
  onClearHistory: () => void;
  onOpenVoicevoxWebsite: () => void;
  onOpenLogsDirectory: () => void;
  onOpenSettingsDirectory: () => void;
}

function formatLocalTimestamp(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const mm = String(d.getMonth() + 1).padStart(2, "0");
  const dd = String(d.getDate()).padStart(2, "0");
  const hh = String(d.getHours()).padStart(2, "0");
  const min = String(d.getMinutes()).padStart(2, "0");
  const ss = String(d.getSeconds()).padStart(2, "0");
  return `${mm}/${dd} ${hh}:${min}:${ss}`;
}

function isValidHttpUrl(raw: string): boolean {
  try {
    const parsed = new URL(raw.trim());
    return (
      (parsed.protocol === "http:" || parsed.protocol === "https:") &&
      Boolean(parsed.hostname)
    );
  } catch {
    return false;
  }
}

export function GeneralHistoryTab({
  voicevox,
  reading,
  historySettings,
  recentHistory,
  isStartupEnabled,
  startupStatusMessage,
  onToggleStartup,
  onChangeVoicevox,
  onChangeReading,
  onChangeHistorySettings,
  onClearHistory,
  onOpenVoicevoxWebsite,
  onOpenLogsDirectory,
  onOpenSettingsDirectory,
}: GeneralHistoryTabProps) {
  const [confirmingClear, setConfirmingClear] = useState(false);
  const [maxUnreadText, setMaxUnreadText] = useState(
    String(reading.maxUnreadOnStartup)
  );
  const [maxUnreadError, setMaxUnreadError] = useState<string | null>(null);
  const [retentionText, setRetentionText] = useState(
    String(historySettings.retentionDays)
  );
  const [retentionError, setRetentionError] = useState<string | null>(null);
  const [endpointError, setEndpointError] = useState<string | null>(() =>
    isValidHttpUrl(voicevox.endpoint)
      ? null
      : "http:// または https:// で始まる有効な URL を入力してください。"
  );
  const [sortKey, setSortKey] = useState<"timestamp" | "appName">("timestamp");
  const [sortDir, setSortDir] = useState<"desc" | "asc">("desc");
  const [expandedRowKey, setExpandedRowKey] = useState<string | null>(null);

  useEffect(() => {
    setMaxUnreadText(String(reading.maxUnreadOnStartup));
    setMaxUnreadError(null);
  }, [reading.maxUnreadOnStartup]);

  useEffect(() => {
    setRetentionText(String(historySettings.retentionDays));
    setRetentionError(null);
  }, [historySettings.retentionDays]);

  useEffect(() => {
    setEndpointError(
      isValidHttpUrl(voicevox.endpoint)
        ? null
        : "http:// または https:// で始まる有効な URL を入力してください。"
    );
  }, [voicevox.endpoint]);

  const showNonLoopbackWarning =
    !endpointError && !isLoopbackEndpoint(voicevox.endpoint);

  const sortedHistory = useMemo(() => {
    const items = recentHistory.map((item, origIdx) => ({
      item,
      rowKey: `${item.timestamp}-${item.appId}-${origIdx}`,
    }));
    items.sort((a, b) => {
      const cmp =
        sortKey === "timestamp"
          ? a.item.timestamp.localeCompare(b.item.timestamp)
          : a.item.appName.localeCompare(b.item.appName, "ja");
      return sortDir === "asc" ? cmp : -cmp;
    });
    return items;
  }, [recentHistory, sortKey, sortDir]);

  const handleSort = (key: "timestamp" | "appName") => {
    if (sortKey === key) {
      setSortDir((prev) => (prev === "asc" ? "desc" : "asc"));
    } else {
      setSortKey(key);
      setSortDir(key === "timestamp" ? "desc" : "asc");
    }
  };

  const handleMaxUnreadChange = (raw: string) => {
    setMaxUnreadText(raw);
    const trimmed = raw.trim();
    if (!/^\d+$/.test(trimmed)) {
      setMaxUnreadError("1〜20 の整数を入力してください。");
      return;
    }
    const parsed = Number(trimmed);
    if (parsed < 1 || parsed > 20) {
      setMaxUnreadError("1〜20 の整数を入力してください。");
      return;
    }
    setMaxUnreadError(null);
    onChangeReading({ maxUnreadOnStartup: parsed });
  };

  const handleMaxUnreadBlur = () => {
    if (maxUnreadError) {
      setMaxUnreadText(String(reading.maxUnreadOnStartup));
      setMaxUnreadError(null);
    }
  };

  const handleRetentionChange = (raw: string) => {
    setRetentionText(raw);
    const trimmed = raw.trim();
    if (!/^\d+$/.test(trimmed)) {
      setRetentionError("1〜365 の整数を入力してください。");
      return;
    }
    const parsed = Number(trimmed);
    if (parsed < 1 || parsed > 365) {
      setRetentionError("1〜365 の整数を入力してください。");
      return;
    }
    setRetentionError(null);
    onChangeHistorySettings({ retentionDays: parsed });
  };

  const handleRetentionBlur = () => {
    if (retentionError) {
      setRetentionText(String(historySettings.retentionDays));
      setRetentionError(null);
    }
  };

  const handleBrowseExe = async () => {
    const selected = await open({
      title: "VOICEVOX エンジン実行ファイル (run.exe / VOICEVOX.exe) を選択",
      multiple: false,
      directory: false,
      filters: [{ name: "実行ファイル", extensions: ["exe"] }],
    });
    if (typeof selected === "string" && selected.trim()) {
      onChangeVoicevox({ engineExePath: selected });
    }
  };

  return (
    <div className="mx-auto max-w-[840px] pb-6">
      <PageHeader
        title="全般設定・通知履歴"
        description="Windows サインイン時の自動起動、VOICEVOX エンジン連携、および直近の通知受信ログを確認します。"
      />

      {/* カード1: スタートアップと VOICEVOX エンジン連携 */}
      <GroupedCard
        title="スタートアップと VOICEVOX エンジン連携"
        description="Windows 起動時の自動実行や、VOICEVOX エンジンの自動起動・通信先を指定します。"
      >
        <SettingRow
          label="Windows サインイン時に NotifyVox を自動起動する"
          description={startupStatusMessage || "バックグラウンドで常駐を開始します。"}
          htmlFor="startup-switch"
        >
          <ToggleSwitch
            id="startup-switch"
            checked={isStartupEnabled}
            onChange={onToggleStartup}
            ariaLabel="Windows サインイン時に自動起動"
          />
        </SettingRow>

        <SettingRow
          label="起動時にアクションセンターの未読通知を読む"
          description="アプリ起動時に Windows の未読通知を遡って読み上げます (最大 1〜20 件)。"
          htmlFor="unread-startup-switch"
          alignTop={Boolean(maxUnreadError)}
        >
          <div className="flex flex-col items-end">
            <div className="flex items-center gap-2">
              <ToggleSwitch
                id="unread-startup-switch"
                checked={reading.readUnreadOnStartup}
                onChange={(readUnreadOnStartup) =>
                  onChangeReading({ readUnreadOnStartup })
                }
                ariaLabel="起動時に未読通知を読む"
              />
              <label
                htmlFor="max-unread"
                className="ml-2 text-[0.9rem]"
                style={{ color: "var(--nv-text-secondary)" }}
              >
                最大
              </label>
              <input
                id="max-unread"
                type="number"
                min={1}
                max={20}
                disabled={!reading.readUnreadOnStartup}
                aria-invalid={Boolean(maxUnreadError)}
                value={maxUnreadText}
                onChange={(e) => handleMaxUnreadChange(e.target.value)}
                onBlur={handleMaxUnreadBlur}
                className={`${inputClassName} font-mono-code w-[58px] text-center disabled:cursor-not-allowed disabled:opacity-50`}
                style={{
                  ...inputStyle,
                  borderColor: maxUnreadError
                    ? "var(--nv-red)"
                    : inputStyle.borderColor,
                }}
              />
              <span
                className="text-[0.9rem]"
                style={{ color: "var(--nv-text-secondary)" }}
              >
                件
              </span>
            </div>
            <FieldError message={maxUnreadError} />
          </div>
        </SettingRow>

        <SettingRow
          label="VOICEVOX エンドポイント"
          description="既定: http://127.0.0.1:50021"
          htmlFor="vv-endpoint"
          alignTop={Boolean(endpointError)}
        >
          <div className="flex flex-col items-end">
            <div className="flex items-center gap-2">
              <input
                id="vv-endpoint"
                type="url"
                value={voicevox.endpoint}
                aria-invalid={Boolean(endpointError)}
                onChange={(e) => {
                  const val = e.target.value;
                  onChangeVoicevox({ endpoint: val });
                }}
                className={`${inputClassName} font-mono-code w-[220px]`}
                style={{
                  ...inputStyle,
                  borderColor: endpointError
                    ? "var(--nv-red)"
                    : inputStyle.borderColor,
                }}
              />
              <button
                type="button"
                onClick={onOpenVoicevoxWebsite}
                className={secondaryButtonClassName}
              >
                <ExternalLink size={13} />
                <span>公式サイト…</span>
              </button>
            </div>
            <FieldError message={endpointError} />
          </div>
        </SettingRow>

        {showNonLoopbackWarning && (
          <div
            role="alert"
            className="mx-4 my-2 flex items-center gap-2 rounded-[8px] border px-3 py-2 text-[0.88rem]"
            style={{
              backgroundColor: "var(--nv-red-subtle)",
              borderColor: "var(--nv-red-border)",
              color: "var(--nv-red)",
            }}
          >
            <AlertTriangle size={15} className="shrink-0" />
            <span>
              警告: localhost 以外のアドレスが指定されています。通知内容がネットワーク経由で外部へ送信される恐れがあります。
            </span>
          </div>
        )}

        <SettingRow
          label="エンジン実行ファイルパス"
          description="run.exe または VOICEVOX.exe"
          htmlFor="vv-exe"
        >
          <input
            id="vv-exe"
            type="text"
            value={voicevox.engineExePath}
            onChange={(e) =>
              onChangeVoicevox({ engineExePath: e.target.value })
            }
            placeholder="C:\...\VOICEVOX.exe"
            className={`${inputClassName} font-mono-code w-[220px]`}
            style={inputStyle}
          />
          <button
            type="button"
            onClick={() => void handleBrowseExe()}
            className={secondaryButtonClassName}
          >
            参照…
          </button>
        </SettingRow>

        <SettingRow
          label="未接続時に上記パスから VOICEVOX を自動起動する"
          description="NotifyVox 起動時に接続できない場合、エンジンの起動を試みます。"
          htmlFor="autostart-engine-switch"
          noDivider
        >
          <ToggleSwitch
            id="autostart-engine-switch"
            checked={voicevox.autoStartEngine}
            onChange={(autoStartEngine) =>
              onChangeVoicevox({ autoStartEngine })
            }
            ariaLabel="VOICEVOX 自動起動"
          />
        </SettingRow>

        <div
          className="flex flex-wrap items-center justify-between gap-3 border-t px-4 py-2.5"
          style={{
            borderColor: "var(--nv-divider)",
            backgroundColor: "var(--nv-bg-surface-muted)",
          }}
        >
          <div
            className="flex min-w-0 flex-1 items-center gap-2 text-[0.86rem]"
            style={{ color: "var(--nv-text-secondary)" }}
          >
            <Info size={14} className="shrink-0" />
            <span>
              設定は自動保存されます。ウィンドウを閉じてもタスクトレイに常駐し、完全終了はトレイの右クリックメニューから行えます。
            </span>
          </div>
          <div className="flex shrink-0 flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={onOpenLogsDirectory}
              className={secondaryButtonClassName}
            >
              <FolderOpen size={13} />
              <span>ログフォルダを開く…</span>
            </button>
            <button
              type="button"
              onClick={onOpenSettingsDirectory}
              className={secondaryButtonClassName}
            >
              <FolderOpen size={13} />
              <span>設定フォルダを開く…</span>
            </button>
          </div>
        </div>
      </GroupedCard>

      {/* カード2: 履歴テーブル */}
      <div className="mb-2 flex flex-wrap items-start justify-between gap-2 px-1">
        <h2
          className="pt-1 text-[1.05rem] font-semibold"
          style={{ color: "var(--nv-text-primary)" }}
        >
          直近の通知・読み上げ履歴 (最大200件)
        </h2>

        <div className="flex flex-col items-end">
          <div className="flex flex-wrap items-center gap-2">
            <label
              htmlFor="retention-days"
              className="text-[0.88rem]"
              style={{ color: "var(--nv-text-secondary)" }}
            >
              保持日数:
            </label>
            <input
              id="retention-days"
              type="number"
              min={1}
              max={365}
              aria-invalid={Boolean(retentionError)}
              value={retentionText}
              onChange={(e) => handleRetentionChange(e.target.value)}
              onBlur={handleRetentionBlur}
              className={`${inputClassName} font-mono-code w-[60px] text-center`}
              style={{
                ...inputStyle,
                borderColor: retentionError
                  ? "var(--nv-red)"
                  : inputStyle.borderColor,
              }}
            />
            <span
              className="mr-1 text-[0.88rem]"
              style={{ color: "var(--nv-text-secondary)" }}
            >
              日
            </span>

            {!confirmingClear ? (
              <button
                type="button"
                disabled={recentHistory.length === 0}
                onClick={() => setConfirmingClear(true)}
                className="inline-flex h-8 cursor-pointer items-center gap-1 rounded-[6px] px-2.5 text-[0.9rem] font-medium transition-colors hover:bg-[var(--nv-red-subtle)] disabled:cursor-not-allowed disabled:opacity-45"
                style={{ color: "var(--nv-red)" }}
              >
                <Trash2 size={13} />
                <span>履歴をクリア</span>
              </button>
            ) : (
              <div className="flex items-center gap-1.5">
                <span
                  className="text-[0.88rem] font-medium"
                  style={{ color: "var(--nv-red)" }}
                >
                  全件削除しますか？
                </span>
                <button
                  type="button"
                  onClick={() => {
                    setConfirmingClear(false);
                    onClearHistory();
                  }}
                  className="inline-flex h-8 cursor-pointer items-center rounded-[6px] px-2.5 text-[0.88rem] font-semibold text-white transition-opacity hover:opacity-90"
                  style={{ backgroundColor: "var(--nv-red)" }}
                >
                  削除する
                </button>
                <button
                  type="button"
                  onClick={() => setConfirmingClear(false)}
                  className={secondaryButtonClassName}
                >
                  キャンセル
                </button>
              </div>
            )}
          </div>
          <FieldError message={retentionError} />
        </div>
      </div>

      <GroupedCard>
        {recentHistory.length === 0 ? (
          <div
            className="px-4 py-8 text-center text-[0.92rem]"
            style={{ color: "var(--nv-text-tertiary)" }}
          >
            まだ通知履歴はありません。
          </div>
        ) : (
          <div className="max-h-[300px] overflow-auto">
            <table className="w-full border-collapse text-left text-[0.9rem]">
              <thead
                className="sticky top-0 z-10 border-b text-[0.86rem] font-semibold"
                style={{
                  backgroundColor: "var(--nv-bg-surface-muted)",
                  borderColor: "var(--nv-border-subtle)",
                  color: "var(--nv-text-secondary)",
                }}
              >
                <tr>
                  <th
                    aria-sort={
                      sortKey === "timestamp"
                        ? sortDir === "asc"
                          ? "ascending"
                          : "descending"
                        : "none"
                    }
                    className="w-[128px] px-3.5 py-2.5"
                  >
                    <button
                      type="button"
                      onClick={() => handleSort("timestamp")}
                      className="inline-flex cursor-pointer items-center gap-1 hover:underline"
                    >
                      <span>日時</span>
                      {sortKey === "timestamp" &&
                        (sortDir === "asc" ? (
                          <ArrowUp size={12} />
                        ) : (
                          <ArrowDown size={12} />
                        ))}
                    </button>
                  </th>
                  <th
                    aria-sort={
                      sortKey === "appName"
                        ? sortDir === "asc"
                          ? "ascending"
                          : "descending"
                        : "none"
                    }
                    className="w-[130px] px-3 py-2.5"
                  >
                    <button
                      type="button"
                      onClick={() => handleSort("appName")}
                      className="inline-flex cursor-pointer items-center gap-1 hover:underline"
                    >
                      <span>アプリ</span>
                      {sortKey === "appName" &&
                        (sortDir === "asc" ? (
                          <ArrowUp size={12} />
                        ) : (
                          <ArrowDown size={12} />
                        ))}
                    </button>
                  </th>
                  <th className="w-[140px] px-3 py-2.5">タイトル</th>
                  <th className="px-3 py-2.5">本文</th>
                  <th className="w-[160px] px-3.5 py-2.5">状態</th>
                </tr>
              </thead>
              <tbody>
                {sortedHistory.map(({ item, rowKey }, idx) => {
                  const isExpanded = expandedRowKey === rowKey;
                  const toggleRow = () =>
                    setExpandedRowKey((prev) =>
                      prev === rowKey ? null : rowKey
                    );
                  return (
                    <Fragment key={rowKey}>
                      <tr
                        tabIndex={0}
                        aria-expanded={isExpanded}
                        onClick={toggleRow}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            toggleRow();
                          }
                        }}
                        className="cursor-pointer border-b transition-colors hover:bg-[var(--nv-bg-hover)]"
                        style={{
                          borderColor: "var(--nv-divider)",
                          backgroundColor:
                            idx % 2 === 1 ? "var(--nv-row-stripe)" : undefined,
                        }}
                      >
                        <td
                          className="font-mono-code whitespace-nowrap px-3.5 py-2 text-[0.86rem]"
                          style={{ color: "var(--nv-text-secondary)" }}
                        >
                          <span className="inline-flex items-center gap-1">
                            {isExpanded ? (
                              <ChevronDown size={12} />
                            ) : (
                              <ChevronRight size={12} />
                            )}
                            {formatLocalTimestamp(item.timestamp)}
                          </span>
                        </td>
                        <td className="max-w-[130px] truncate px-3 py-2 font-medium">
                          {item.appName}
                        </td>
                        <td
                          className="max-w-[140px] truncate px-3 py-2"
                          style={{ color: "var(--nv-text-secondary)" }}
                        >
                          {item.title ?? ""}
                        </td>
                        <td
                          className="max-w-[260px] truncate px-3 py-2"
                          title={item.body}
                        >
                          {item.body}
                        </td>
                        <td className="px-3.5 py-2">
                          <span
                            className="inline-block max-w-[150px] truncate rounded-full px-2 py-0.5 text-[0.82rem] font-medium"
                            style={{
                              backgroundColor: item.wasSpoken
                                ? "var(--nv-primary-subtle)"
                                : "var(--nv-bg-surface-muted)",
                              color: item.wasSpoken
                                ? "var(--nv-primary-text)"
                                : "var(--nv-text-secondary)",
                            }}
                            title={
                              item.wasSpoken
                                ? "読み上げ済"
                                : item.reason ?? "スキップ"
                            }
                          >
                            {item.wasSpoken
                              ? "読み上げ済"
                              : item.reason
                              ? `スキップ (${item.reason})`
                              : "スキップ"}
                          </span>
                        </td>
                      </tr>
                      {isExpanded && (
                        <tr
                          className="border-b"
                          style={{
                            borderColor: "var(--nv-divider)",
                            backgroundColor: "var(--nv-bg-surface-muted)",
                          }}
                        >
                          <td colSpan={5} className="px-4 py-2.5 text-[0.88rem]">
                            <div className="space-y-1">
                              {item.title && (
                                <div>
                                  <span
                                    className="font-semibold"
                                    style={{ color: "var(--nv-text-secondary)" }}
                                  >
                                    タイトル:{" "}
                                  </span>
                                  <span>{item.title}</span>
                                </div>
                              )}
                              <div>
                                <span
                                  className="font-semibold"
                                  style={{ color: "var(--nv-text-secondary)" }}
                                >
                                  本文:{" "}
                                </span>
                                <span className="break-words">{item.body || "(本文なし)"}</span>
                              </div>
                              <div>
                                <span
                                  className="font-semibold"
                                  style={{ color: "var(--nv-text-secondary)" }}
                                >
                                  詳細:{" "}
                                </span>
                                <span className="font-mono-code">
                                  {item.appId} /{" "}
                                  {item.wasSpoken
                                    ? "読み上げ済"
                                    : item.reason ?? "スキップ"}
                                </span>
                              </div>
                            </div>
                          </td>
                        </tr>
                      )}
                    </Fragment>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </GroupedCard>
    </div>
  );
}
