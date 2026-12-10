import { useEffect, useMemo, useState } from "react";
import { RefreshCw } from "lucide-react";
import type {
  AudioDeviceInfo,
  ReadingSettings,
  VoicevoxSettings,
  VoicevoxSpeakerInfo,
} from "../types/notifyvox";
import { buildDefaultSpeakerOptions } from "../utils/speakers";
import {
  Checkbox,
  FieldError,
  GroupedCard,
  PageHeader,
  RangeSlider,
  SettingRow,
  ToggleSwitch,
  inputClassName,
  inputStyle,
  secondaryButtonClassName,
} from "../components/ui/Controls";

interface SpeechTabProps {
  voicevox: VoicevoxSettings;
  reading: ReadingSettings;
  speakers: VoicevoxSpeakerInfo[];
  outputDevices: AudioDeviceInfo[];
  onChangeVoicevox: (patch: Partial<VoicevoxSettings>) => void;
  onChangeReading: (patch: Partial<ReadingSettings>) => void;
  onRefreshVoicevox: () => void;
  onRefreshOutputDevices: () => void;
}

export function SpeechTab({
  voicevox,
  reading,
  speakers,
  outputDevices,
  onChangeVoicevox,
  onChangeReading,
  onRefreshVoicevox,
  onRefreshOutputDevices,
}: SpeechTabProps) {
  const [maxCharsText, setMaxCharsText] = useState(
    String(reading.maxCharsPerNotification)
  );
  const [maxCharsError, setMaxCharsError] = useState<string | null>(null);

  useEffect(() => {
    setMaxCharsText(String(reading.maxCharsPerNotification));
    setMaxCharsError(null);
  }, [reading.maxCharsPerNotification]);

  const speakerOptions = useMemo(
    () => buildDefaultSpeakerOptions(speakers, voicevox.defaultStyleId),
    [speakers, voicevox.defaultStyleId]
  );

  const volumePercent = Math.round(voicevox.volume * 100);

  const handleMaxCharsChange = (raw: string) => {
    setMaxCharsText(raw);
    const trimmed = raw.trim();
    if (!/^\d+$/.test(trimmed)) {
      setMaxCharsError("10〜2000 の整数を入力してください。");
      return;
    }
    const parsed = Number(trimmed);
    if (parsed < 10 || parsed > 2000) {
      setMaxCharsError("10〜2000 の整数を入力してください。");
      return;
    }
    setMaxCharsError(null);
    onChangeReading({ maxCharsPerNotification: parsed });
  };

  const handleMaxCharsBlur = () => {
    if (maxCharsError) {
      setMaxCharsText(String(reading.maxCharsPerNotification));
      setMaxCharsError(null);
    }
  };

  return (
    <div className="mx-auto max-w-[840px] pb-6">
      <PageHeader
        title="読み上げ・音声パラメータ"
        description="VOICEVOX の話者選択、話速・音高・抑揚・音量の調整、および読み上げテンプレートを設定します。"
      />

      {/* カード1: 話者・音声パラメータ */}
      <GroupedCard
        title="話者・音声パラメータ"
        description="VOICEVOX エンジンで合成する音声の基本設定です。"
      >
        <SettingRow
          label="既定の話者スタイル"
          description="アプリ別設定で話者が指定されていないすべての通知に適用されます。"
          htmlFor="default-speaker"
        >
          <select
            id="default-speaker"
            value={String(voicevox.defaultStyleId)}
            onChange={(e) =>
              onChangeVoicevox({ defaultStyleId: Number(e.target.value) })
            }
            className={`${inputClassName} w-[230px]`}
            style={inputStyle}
          >
            {speakerOptions.map((opt) => (
              <option key={opt.id} value={String(opt.id)}>
                {opt.label}
              </option>
            ))}
          </select>
          <button
            type="button"
            onClick={onRefreshVoicevox}
            className={secondaryButtonClassName}
          >
            <RefreshCw size={13} />
            <span>再取得</span>
          </button>
        </SettingRow>

        <SettingRow
          label="話速"
          description="読み上げ速度を調整します (0.50x 〜 2.00x、既定: 1.05x)。"
          htmlFor="speed-slider"
        >
          <RangeSlider
            id="speed-slider"
            min={0.5}
            max={2.0}
            step={0.05}
            value={voicevox.speedScale}
            valueLabel={`${voicevox.speedScale.toFixed(2)}x`}
            defaultValue={1.05}
            onChange={(speedScale) => onChangeVoicevox({ speedScale })}
          />
        </SettingRow>

        <SettingRow
          label="音高"
          description="声の高さを調整します (-0.15 〜 +0.15、既定: 0.00)。"
          htmlFor="pitch-slider"
        >
          <RangeSlider
            id="pitch-slider"
            min={-0.15}
            max={0.15}
            step={0.01}
            value={voicevox.pitchScale}
            valueLabel={`${voicevox.pitchScale >= 0 ? "+" : ""}${voicevox.pitchScale.toFixed(2)}`}
            defaultValue={0}
            onChange={(pitchScale) => onChangeVoicevox({ pitchScale })}
          />
        </SettingRow>

        <SettingRow
          label="抑揚"
          description="声の抑揚の強弱を調整します (0.00 〜 2.00、既定: 1.00)。"
          htmlFor="intonation-slider"
        >
          <RangeSlider
            id="intonation-slider"
            min={0.0}
            max={2.0}
            step={0.05}
            value={voicevox.intonationScale}
            valueLabel={voicevox.intonationScale.toFixed(2)}
            defaultValue={1.0}
            onChange={(intonationScale) => onChangeVoicevox({ intonationScale })}
          />
        </SettingRow>

        <SettingRow
          label="再生音量"
          description="合成音声の再生音量を調整します (0% 〜 150%、既定: 80%)。"
          htmlFor="volume-slider"
        >
          <RangeSlider
            id="volume-slider"
            min={0}
            max={150}
            step={5}
            value={volumePercent}
            valueLabel={`${volumePercent}%`}
            defaultValue={80}
            onChange={(pct) => onChangeVoicevox({ volume: pct / 100 })}
          />
        </SettingRow>

        <SettingRow
          label="出力オーディオデバイス"
          description="通知音声を再生する Windows オーディオエンドポイントを選択します。"
          htmlFor="output-device"
          noDivider
        >
          <select
            id="output-device"
            value={voicevox.outputDevice}
            onChange={(e) =>
              onChangeVoicevox({ outputDevice: e.target.value })
            }
            className={`${inputClassName} w-[230px]`}
            style={inputStyle}
          >
            {outputDevices.map((d) => (
              <option key={d.id || "default"} value={d.id}>
                {d.name}
              </option>
            ))}
          </select>
          <button
            type="button"
            onClick={onRefreshOutputDevices}
            className={secondaryButtonClassName}
          >
            <RefreshCw size={13} />
            <span>更新</span>
          </button>
        </SettingRow>
      </GroupedCard>

      {/* カード2: 読み上げテンプレートとテキスト整形 */}
      <GroupedCard
        title="読み上げテンプレートとテキスト整形"
        description="通知を受信した際にどのような文章フォーマットで発話するかをカスタマイズします。"
      >
        <div className="px-4 py-3.5">
          <label
            htmlFor="reading-template"
            className="block text-[0.96rem] font-medium"
            style={{ color: "var(--nv-text-primary)" }}
          >
            既定テンプレート
          </label>
          <p
            className="mt-0.5 text-[0.86rem]"
            style={{ color: "var(--nv-text-tertiary)" }}
          >
            埋め込み変数: {"{app}"} (アプリ名), {"{title}"} (タイトル), {"{body}"} (本文), {"{time}"} (受信時刻)
          </p>
          <input
            id="reading-template"
            type="text"
            value={reading.template}
            onChange={(e) => onChangeReading({ template: e.target.value })}
            className={`${inputClassName} mt-2 w-full`}
            style={inputStyle}
          />
        </div>

        <div
          className="mx-4 h-[1px]"
          style={{ backgroundColor: "var(--nv-divider)" }}
        />

        <SettingRow
          label="1通知あたりの最大文字数"
          description="指定した文字数 (10〜2000) を超える長文の通知は切り詰めて発話します。"
          htmlFor="max-chars"
          alignTop={Boolean(maxCharsError)}
        >
          <div className="flex flex-col items-end">
            <div className="flex flex-wrap items-center gap-2">
              <input
                id="max-chars"
                type="number"
                min={10}
                max={2000}
                value={maxCharsText}
                aria-invalid={Boolean(maxCharsError)}
                onChange={(e) => handleMaxCharsChange(e.target.value)}
                onBlur={handleMaxCharsBlur}
                className={`${inputClassName} font-mono-code w-[78px] text-right`}
                style={{
                  ...inputStyle,
                  borderColor: maxCharsError
                    ? "var(--nv-red)"
                    : inputStyle.borderColor,
                }}
              />
              <span
                className="mr-2 text-[0.9rem]"
                style={{ color: "var(--nv-text-secondary)" }}
              >
                文字
              </span>
              <Checkbox
                id="append-omitted"
                checked={reading.appendOmittedSuffix}
                onChange={(appendOmittedSuffix) =>
                  onChangeReading({ appendOmittedSuffix })
                }
                label="「以下省略」を付与"
              />
            </div>
            <FieldError message={maxCharsError} />
          </div>
        </SettingRow>

        <SettingRow
          label="本文中の URL を「URL」と読み替える"
          description="長いリンク文字列を省略し、連続する絵文字も自動除去して聴きやすくします。"
          htmlFor="speak-url-switch"
          noDivider
        >
          <ToggleSwitch
            id="speak-url-switch"
            checked={reading.speakUrlAsWord}
            onChange={(speakUrlAsWord) => onChangeReading({ speakUrlAsWord })}
            ariaLabel="本文中の URL を「URL」と読み替える"
          />
        </SettingRow>
      </GroupedCard>
    </div>
  );
}
