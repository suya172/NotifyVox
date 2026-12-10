import { useMemo, useState } from "react";
import {
  AlertTriangle,
  ChevronDown,
  ChevronRight,
  Plus,
  Search,
  Trash2,
} from "lucide-react";
import type {
  AppRule,
  Priority,
  StatusSnapshot,
  VoicevoxSpeakerInfo,
} from "../types/notifyvox";
import { buildPerAppSpeakerOptions } from "../utils/speakers";
import {
  FieldError,
  GroupedCard,
  PageHeader,
  ToggleSwitch,
  inputClassName,
  inputStyle,
  primaryButtonClassName,
  secondaryButtonClassName,
} from "../components/ui/Controls";

interface AppsTabProps {
  apps: AppRule[];
  speakers: VoicevoxSpeakerInfo[];
  status: StatusSnapshot;
  onChangeApps: (apps: AppRule[]) => void;
  onOpenWindowsNotificationSettings: () => void;
  onRecheckNotificationAccess: () => void;
}

export function AppsTab({
  apps,
  speakers,
  status,
  onChangeApps,
  onOpenWindowsNotificationSettings,
  onRecheckNotificationAccess,
}: AppsTabProps) {
  const [searchQuery, setSearchQuery] = useState("");
  const [expandedAppIds, setExpandedAppIds] = useState<Record<string, boolean>>({});
  const [newAppId, setNewAppId] = useState("");
  const [newAppName, setNewAppName] = useState("");
  const [addError, setAddError] = useState<string | null>(null);

  const perAppSpeakerOptions = useMemo(
    () =>
      buildPerAppSpeakerOptions(
        speakers,
        apps.map((a) => a.styleId)
      ),
    [speakers, apps]
  );

  const filteredApps = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return apps;
    return apps.filter(
      (a) =>
        a.appName.toLowerCase().includes(q) || a.appId.toLowerCase().includes(q)
    );
  }, [apps, searchQuery]);

  const updateRule = (appId: string, patch: Partial<AppRule>) => {
    onChangeApps(
      apps.map((a) => (a.appId === appId ? { ...a, ...patch } : a))
    );
  };

  const removeRule = (appId: string) => {
    onChangeApps(apps.filter((a) => a.appId !== appId));
  };

  const toggleAll = (enabled: boolean) => {
    onChangeApps(apps.map((a) => ({ ...a, enabled })));
  };

  const handleAddManualApp = (e: React.FormEvent) => {
    e.preventDefault();
    const id = newAppId.trim();
    if (!id) return;
    if (apps.some((a) => a.appId.toLowerCase() === id.toLowerCase())) {
      setAddError("この AppId はすでに登録されています。");
      return;
    }
    setAddError(null);
    const name = newAppName.trim() || id;
    onChangeApps([
      ...apps,
      {
        appId: id,
        appName: name,
        enabled: true,
        styleId: null,
        priority: "normal",
        template: null,
        muteKeywords: [],
      },
    ]);
    setNewAppId("");
    setNewAppName("");
  };

  const toggleExpanded = (appId: string) => {
    setExpandedAppIds((prev) => ({ ...prev, [appId]: !prev[appId] }));
  };

  return (
    <div className="mx-auto max-w-[840px] pb-6">
      <PageHeader
        title="アプリ別読み上げ設定"
        description="通知を受信したアプリが自動的に候補追加されます。読み上げたいアプリをオンにしてください。"
        actions={
          <>
            <button
              type="button"
              onClick={() => toggleAll(true)}
              disabled={apps.length === 0}
              className={secondaryButtonClassName}
            >
              すべてオン
            </button>
            <button
              type="button"
              onClick={() => toggleAll(false)}
              disabled={apps.length === 0}
              className={secondaryButtonClassName}
            >
              すべてオフ
            </button>
          </>
        }
      />

      {/* 通知アクセス未許可警告バナー (SPEC F1) */}
      {status.isNotificationAccessWarningVisible && (
        <div
          role="alert"
          className="mb-5 flex flex-wrap items-center justify-between gap-4 rounded-[10px] border px-4 py-3.5"
          style={{
            backgroundColor: "var(--nv-red-subtle)",
            borderColor: "var(--nv-red-border)",
          }}
        >
          <div className="flex min-w-0 flex-1 items-start gap-3">
            <AlertTriangle
              size={20}
              className="mt-0.5 shrink-0"
              style={{ color: "var(--nv-red)" }}
            />
            <div className="min-w-0">
              <div
                className="text-[0.98rem] font-semibold"
                style={{ color: "var(--nv-red)" }}
              >
                Windows の通知アクセス権限が必要です
              </div>
              <p
                className="mt-0.5 text-[0.88rem]"
                style={{ color: "var(--nv-text-secondary)" }}
              >
                {status.notificationAccessMessage}
              </p>
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-2">
            <button
              type="button"
              onClick={onOpenWindowsNotificationSettings}
              className={primaryButtonClassName}
            >
              Windows 設定を開く…
            </button>
            <button
              type="button"
              onClick={onRecheckNotificationAccess}
              className={secondaryButtonClassName}
            >
              再チェック
            </button>
          </div>
        </div>
      )}

      {/* 検索フィルタ */}
      {apps.length > 0 && (
        <div className="relative mb-3">
          <Search
            size={15}
            className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2"
            style={{ color: "var(--nv-text-tertiary)" }}
          />
          <input
            id="apps-search-input"
            type="search"
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            placeholder="アプリ名または AppId で絞り込み…"
            aria-label="アプリを絞り込み"
            className={`${inputClassName} w-full pl-9`}
            style={inputStyle}
          />
        </div>
      )}

      {/* アプリ一覧 */}
      {filteredApps.length === 0 ? (
        <GroupedCard>
          <div className="px-6 py-10 text-center">
            <p
              className="text-[0.98rem] font-medium"
              style={{ color: "var(--nv-text-secondary)" }}
            >
              {apps.length === 0
                ? "まだ通知を受信したアプリがありません"
                : "検索条件に一致するアプリが見つかりません"}
            </p>
            <p
              className="mt-1 text-[0.88rem]"
              style={{ color: "var(--nv-text-tertiary)" }}
            >
              {apps.length === 0
                ? "Windows 通知を受信すると自動的にここへ追加されます。下のフォームから手動登録もできます。"
                : "キーワードを変更して再度お試しください。"}
            </p>
          </div>
        </GroupedCard>
      ) : (
        <div className="mb-5 space-y-2.5">
          {filteredApps.map((rule) => {
            const isExpanded = Boolean(expandedAppIds[rule.appId]);
            return (
              <div
                key={rule.appId}
                className="overflow-hidden rounded-[10px] border transition-colors"
                style={{
                  backgroundColor: "var(--nv-bg-surface)",
                  borderColor: "var(--nv-border-subtle)",
                  boxShadow: "var(--nv-shadow-card)",
                }}
              >
                <div className="flex flex-wrap items-center gap-3 px-4 py-3">
                  <ToggleSwitch
                    checked={rule.enabled}
                    onChange={(enabled) => updateRule(rule.appId, { enabled })}
                    ariaLabel={`${rule.appName} の通知読み上げを有効にする`}
                  />

                  <div className="min-w-[160px] flex-1">
                    <div
                      className="truncate text-[0.98rem] font-semibold"
                      style={{ color: "var(--nv-text-primary)" }}
                    >
                      {rule.appName || rule.appId}
                    </div>
                    <div
                      className="font-mono-code truncate text-[0.85rem]"
                      style={{ color: "var(--nv-text-tertiary)" }}
                      title={rule.appId}
                    >
                      {rule.appId}
                    </div>
                  </div>

                  <select
                    aria-label={`${rule.appName} の話者スタイル`}
                    value={rule.styleId === null ? "" : String(rule.styleId)}
                    onChange={(e) =>
                      updateRule(rule.appId, {
                        styleId:
                          e.target.value === "" ? null : Number(e.target.value),
                      })
                    }
                    className={`${inputClassName} w-[205px]`}
                    style={inputStyle}
                  >
                    {perAppSpeakerOptions.map((opt) => (
                      <option
                        key={opt.id === null ? "default" : opt.id}
                        value={opt.id === null ? "" : String(opt.id)}
                      >
                        {opt.label}
                      </option>
                    ))}
                  </select>

                  <select
                    aria-label={`${rule.appName} の読み上げ優先度`}
                    value={rule.priority}
                    onChange={(e) =>
                      updateRule(rule.appId, {
                        priority: e.target.value as Priority,
                      })
                    }
                    className={`${inputClassName} w-[112px]`}
                    style={inputStyle}
                  >
                    <option value="normal">通常</option>
                    <option value="high">高 (割込み)</option>
                  </select>

                  <button
                    type="button"
                    onClick={() => removeRule(rule.appId)}
                    title="このアプリのルールを削除"
                    aria-label={`${rule.appName} を削除`}
                    className="flex h-8 w-8 cursor-pointer items-center justify-center rounded-[6px] transition-colors hover:bg-[var(--nv-red-subtle)]"
                    style={{ color: "var(--nv-red)" }}
                  >
                    <Trash2 size={15} />
                  </button>
                </div>

                {/* 詳細設定開閉バー */}
                <div
                  className="border-t px-4 py-1.5"
                  style={{ borderColor: "var(--nv-divider)" }}
                >
                  <button
                    type="button"
                    onClick={() => toggleExpanded(rule.appId)}
                    aria-expanded={isExpanded}
                    className="flex w-full cursor-pointer items-center gap-1.5 rounded-[5px] py-1 text-[0.88rem] font-medium hover:bg-[var(--nv-bg-hover)]"
                    style={{ color: "var(--nv-text-secondary)" }}
                  >
                    {isExpanded ? (
                      <ChevronDown size={14} />
                    ) : (
                      <ChevronRight size={14} />
                    )}
                    <span>個別テンプレート・個別ミュート語</span>
                    {(rule.template || rule.muteKeywords.length > 0) && (
                      <span
                        className="ml-1 rounded-full px-2 py-0.5 text-[0.82rem] font-medium"
                        style={{
                          backgroundColor: "var(--nv-primary-subtle)",
                          color: "var(--nv-primary-text)",
                        }}
                      >
                        設定あり
                      </span>
                    )}
                  </button>

                  {isExpanded && (
                    <div className="mt-2 grid gap-3 pb-2.5 sm:grid-cols-[160px_1fr] sm:items-center">
                      <label
                        htmlFor={`tpl-${rule.appId}`}
                        className="text-[0.88rem]"
                        style={{ color: "var(--nv-text-secondary)" }}
                      >
                        個別テンプレート (空欄で既定)
                      </label>
                      <input
                        id={`tpl-${rule.appId}`}
                        type="text"
                        value={rule.template ?? ""}
                        onChange={(e) =>
                          updateRule(rule.appId, {
                            template:
                              e.target.value.trim() === ""
                                ? null
                                : e.target.value,
                          })
                        }
                        placeholder="{app}。{title}。{body}"
                        className={`${inputClassName} w-full`}
                        style={inputStyle}
                      />

                      <label
                        htmlFor={`kw-${rule.appId}`}
                        className="text-[0.88rem]"
                        style={{ color: "var(--nv-text-secondary)" }}
                      >
                        個別ミュート語 (カンマ区切り)
                      </label>
                      <input
                        id={`kw-${rule.appId}`}
                        type="text"
                        value={rule.muteKeywords.join(", ")}
                        onChange={(e) => {
                          const kws = Array.from(
                            new Set(
                              e.target.value
                                .split(/[,、\r\n]+/)
                                .map((s) => s.trim())
                                .filter(Boolean)
                            )
                          );
                          updateRule(rule.appId, { muteKeywords: kws });
                        }}
                        placeholder="例: 広告, ダイジェスト"
                        className={`${inputClassName} w-full`}
                        style={inputStyle}
                      />
                    </div>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}

      {/* 手動追加カード */}
      <GroupedCard
        title="アプリの手動追加"
        description="まだ通知を受信していないアプリの AUMID や識別子を事前に追加できます。"
      >
        <div className="p-4">
          <form
            onSubmit={handleAddManualApp}
            className="flex flex-wrap items-center gap-2.5"
          >
            <input
              type="text"
              value={newAppId}
              onChange={(e) => {
                setNewAppId(e.target.value);
                if (addError) setAddError(null);
              }}
              aria-invalid={Boolean(addError)}
              placeholder="AppId (例: com.squirrel.Discord.Discord)"
              aria-label="追加する AppId"
              className={`${inputClassName} font-mono-code min-w-[220px] flex-[2]`}
              style={inputStyle}
            />
            <input
              type="text"
              value={newAppName}
              onChange={(e) => {
                setNewAppName(e.target.value);
                if (addError) setAddError(null);
              }}
              placeholder="表示名 (例: Discord)"
              aria-label="追加する表示名"
              className={`${inputClassName} min-w-[150px] flex-1`}
              style={inputStyle}
            />
            <button
              type="submit"
              disabled={!newAppId.trim()}
              className={secondaryButtonClassName}
            >
              <Plus size={14} />
              <span>手動追加</span>
            </button>
          </form>
          <FieldError message={addError} />
        </div>
      </GroupedCard>
    </div>
  );
}
