import type { MuteSettings, StatusSnapshot } from "../types/notifyvox";
import {
  FieldError,
  GroupedCard,
  PageHeader,
  SettingRow,
  ToggleSwitch,
  inputClassName,
  inputStyle,
} from "../components/ui/Controls";

interface MuteTabProps {
  mute: MuteSettings;
  status: StatusSnapshot;
  onChangeMute: (patch: Partial<MuteSettings>) => void;
  onToggleManualMute: (muted: boolean) => void;
}

const TIME_PATTERN = /^([01]\d|2[0-3]):[0-5]\d$/;

function isHotkeySyntaxValid(raw: string): boolean {
  const trimmed = raw.trim();
  if (!trimmed) return true;
  return (
    /^((ctrl|alt|shift|win|super)\s*\+\s*)*([a-z0-9]|f([1-9]|1[0-9]|2[0-4])|space|escape|esc|tab|enter|return|backspace|delete|insert|home|end|pageup|pagedown|up|down|left|right)$/i.test(
      trimmed
    ) &&
    (/^f([1-9]|1[0-9]|2[0-4])$/i.test(trimmed) || /\+/.test(trimmed))
  );
}

export function MuteTab({
  mute,
  status,
  onChangeMute,
  onToggleManualMute,
}: MuteTabProps) {
  const hotkeySyntaxInvalid = !isHotkeySyntaxValid(mute.hotkey);
  const hotkeyError = hotkeySyntaxInvalid
    ? "Ctrl+Alt+M のように修飾キーとキーを「+」で組み合わせてください（F1〜F24 単体も可）。"
    : mute.hotkey.trim() !== "" && !status.isHotkeyActive
    ? status.hotkeyStatusText
    : null;

  const quietTimeError =
    mute.quietHours.enabled &&
    (!TIME_PATTERN.test(mute.quietHours.start) ||
      !TIME_PATTERN.test(mute.quietHours.end))
      ? "開始・終了時刻を HH:mm 形式で指定してください。"
      : null;

  return (
    <div className="mx-auto max-w-[840px] pb-6">
      <PageHeader
        title="ミュート・通知制御"
        description="手動ミュート、ホットキーによる即時切替、おやすみモード、および除外キーワードを設定します。"
      />

      {/* カード1: 手動ミュートとグローバルホットキー */}
      <GroupedCard
        title="手動ミュートとグローバルホットキー"
        description="作業中や通話中にすばやく音声を一時停止するためのショートカットを設定します。"
      >
        <SettingRow
          label="今すぐミュートを有効にする"
          description="有効にしている間は、すべての通知読み上げとキューへの登録を一時停止します。"
          htmlFor="manual-mute-switch"
        >
          <ToggleSwitch
            id="manual-mute-switch"
            checked={status.isManuallyMuted}
            onChange={onToggleManualMute}
            ariaLabel="今すぐミュートを有効にする"
          />
        </SettingRow>

        <SettingRow
          label="ミュート切替グローバルホットキー"
          description={status.hotkeyStatusText}
          htmlFor="hotkey-input"
          alignTop={Boolean(hotkeyError)}
          noDivider
        >
          <div className="flex flex-col items-end">
            <div className="flex items-center gap-2">
              <span
                className="rounded-full px-2 py-0.5 text-[0.84rem] font-medium"
                style={{
                  backgroundColor: status.isHotkeyActive
                    ? "var(--nv-primary-subtle)"
                    : "var(--nv-orange-subtle)",
                  color: status.isHotkeyActive
                    ? "var(--nv-primary-text)"
                    : "var(--nv-orange)",
                }}
              >
                {status.isHotkeyActive ? "有効" : "未登録"}
              </span>
              <input
                id="hotkey-input"
                type="text"
                value={mute.hotkey}
                aria-invalid={Boolean(hotkeyError)}
                onChange={(e) => onChangeMute({ hotkey: e.target.value })}
                placeholder="Ctrl+Alt+M"
                className={`${inputClassName} font-mono-code w-[170px]`}
                style={{
                  ...inputStyle,
                  borderColor: hotkeySyntaxInvalid
                    ? "var(--nv-red)"
                    : inputStyle.borderColor,
                }}
              />
            </div>
            <FieldError message={hotkeyError} />
          </div>
        </SettingRow>
      </GroupedCard>

      {/* カード2: おやすみ時間帯・フルスクリーン抑制 */}
      <GroupedCard
        title="おやすみ時間帯・フルスクリーン抑制"
        description="就寝時やプレゼンテーション、ゲームプレイ中の通知読み上げを自動で抑制します。"
      >
        <SettingRow
          label="おやすみ時間帯は自動でミュートする"
          description="指定した時間帯 (24時間表記) の間に届いた通知は自動的にスキップされます。"
          htmlFor="quiet-hours-switch"
          alignTop={Boolean(quietTimeError)}
        >
          <div className="flex flex-col items-end">
            <div className="flex items-center gap-2">
              <ToggleSwitch
                id="quiet-hours-switch"
                checked={mute.quietHours.enabled}
                onChange={(enabled) =>
                  onChangeMute({
                    quietHours: { ...mute.quietHours, enabled },
                  })
                }
                ariaLabel="おやすみ時間帯自動ミュート"
              />
              <input
                type="time"
                aria-label="おやすみ開始時刻"
                disabled={!mute.quietHours.enabled}
                aria-invalid={Boolean(quietTimeError)}
                value={mute.quietHours.start}
                onChange={(e) =>
                  onChangeMute({
                    quietHours: { ...mute.quietHours, start: e.target.value },
                  })
                }
                className={`${inputClassName} font-mono-code ml-1 w-[104px] text-center disabled:cursor-not-allowed disabled:opacity-50`}
                style={inputStyle}
              />
              <span
                className="text-[0.9rem]"
                style={{ color: "var(--nv-text-secondary)" }}
              >
                〜
              </span>
              <input
                type="time"
                aria-label="おやすみ終了時刻"
                disabled={!mute.quietHours.enabled}
                aria-invalid={Boolean(quietTimeError)}
                value={mute.quietHours.end}
                onChange={(e) =>
                  onChangeMute({
                    quietHours: { ...mute.quietHours, end: e.target.value },
                  })
                }
                className={`${inputClassName} font-mono-code w-[104px] text-center disabled:cursor-not-allowed disabled:opacity-50`}
                style={inputStyle}
              />
            </div>
            <FieldError message={quietTimeError} />
          </div>
        </SettingRow>

        <SettingRow
          label="フルスクリーンアプリ実行中はミュートする"
          description="ゲーム・全画面動画・プレゼンがアクティブな間は読み上げを抑制します。"
          htmlFor="fullscreen-mute-switch"
          noDivider
        >
          <ToggleSwitch
            id="fullscreen-mute-switch"
            checked={mute.muteWhenFullscreen}
            onChange={(muteWhenFullscreen) =>
              onChangeMute({ muteWhenFullscreen })
            }
            ariaLabel="フルスクリーンアプリ実行中はミュートする"
          />
        </SettingRow>
      </GroupedCard>

      {/* カード3: 全体ミュートキーワード */}
      <GroupedCard
        title="全体ミュートキーワード"
        description="タイトルまたは本文に以下の語句を含む通知は読み上げません（1行に1語句、大文字小文字を区別しません）。"
      >
        <div className="p-4">
          <textarea
            aria-label="全体ミュートキーワード"
            rows={5}
            value={mute.keywords.join("\n")}
            onChange={(e) => {
              const keywords = e.target.value
                .split(/\r?\n/)
                .map((s) => s.trim())
                .filter(Boolean);
              onChangeMute({ keywords });
            }}
            placeholder="例: パスワード&#10;認証コード"
            className="w-full resize-y rounded-[8px] border p-2.5 text-[0.95rem] transition-colors focus:border-[var(--nv-primary)]"
            style={inputStyle}
          />
        </div>
      </GroupedCard>
    </div>
  );
}
