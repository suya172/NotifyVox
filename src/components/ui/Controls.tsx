import type { ReactNode } from "react";
import { AlertCircle, RotateCcw } from "lucide-react";

interface PageHeaderProps {
  title: string;
  description: string;
  actions?: ReactNode;
}

export function PageHeader({ title, description, actions }: PageHeaderProps) {
  return (
    <div className="mb-5 flex flex-wrap items-end justify-between gap-3">
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2.5">
          <span
            aria-hidden="true"
            className="h-[22px] w-[4px] shrink-0 rounded-full"
            style={{ backgroundColor: "var(--nv-accent)" }}
          />
          <h1
            className="text-[1.55rem] font-semibold tracking-tight"
            style={{ color: "var(--nv-text-primary)" }}
          >
            {title}
          </h1>
        </div>
        <p
          className="mt-1 pl-[14px] text-[0.92rem]"
          style={{ color: "var(--nv-text-secondary)" }}
        >
          {description}
        </p>
      </div>
      {actions && <div className="flex shrink-0 items-center gap-2">{actions}</div>}
    </div>
  );
}

interface ToggleSwitchProps {
  id?: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  ariaLabel?: string;
  disabled?: boolean;
}

export function ToggleSwitch({
  id,
  checked,
  onChange,
  ariaLabel,
  disabled = false,
}: ToggleSwitchProps) {
  return (
    <button
      id={id}
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className="relative inline-flex h-[24px] w-[44px] shrink-0 cursor-pointer items-center rounded-full border transition-colors duration-150 disabled:cursor-not-allowed disabled:opacity-45"
      style={{
        backgroundColor: checked ? "var(--nv-primary)" : "var(--nv-switch-off)",
        borderColor: checked ? "var(--nv-primary)" : "var(--nv-switch-off-border)",
      }}
    >
      {/* 色覚多様性向けに ON (縦棒) / OFF (中抜き丸) をトラック内へ補助表示 */}
      {checked ? (
        <span
          aria-hidden="true"
          className="pointer-events-none absolute left-[7px] h-[8px] w-[1.5px] rounded-full"
          style={{ backgroundColor: "var(--nv-primary-fg)", opacity: 0.9 }}
        />
      ) : (
        <span
          aria-hidden="true"
          className="pointer-events-none absolute right-[7px] h-[7px] w-[7px] rounded-full border-[1.5px]"
          style={{ borderColor: "var(--nv-text-tertiary)" }}
        />
      )}
      <span
        className="pointer-events-none inline-block h-[18px] w-[18px] rounded-full bg-white shadow-sm transition-transform duration-150"
        style={{
          transform: checked ? "translateX(21px)" : "translateX(2px)",
        }}
      />
    </button>
  );
}

interface CheckboxProps {
  id: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: string;
  disabled?: boolean;
}

export function Checkbox({
  id,
  checked,
  onChange,
  label,
  disabled = false,
}: CheckboxProps) {
  return (
    <label
      htmlFor={id}
      className={`inline-flex min-h-[28px] items-center gap-2 text-[0.9rem] ${
        disabled ? "cursor-not-allowed opacity-50" : "cursor-pointer"
      }`}
      style={{ color: "var(--nv-text-secondary)" }}
    >
      <input
        id={id}
        type="checkbox"
        checked={checked}
        disabled={disabled}
        onChange={(e) => onChange(e.target.checked)}
        className="h-4 w-4 cursor-pointer rounded accent-[var(--nv-primary)] disabled:cursor-not-allowed"
      />
      <span>{label}</span>
    </label>
  );
}

interface RangeSliderProps {
  id: string;
  min: number;
  max: number;
  step: number;
  value: number;
  valueLabel: string;
  defaultValue?: number;
  onChange: (value: number) => void;
}

export function RangeSlider({
  id,
  min,
  max,
  step,
  value,
  valueLabel,
  defaultValue,
  onChange,
}: RangeSliderProps) {
  const pct = max > min ? Math.max(0, Math.min(100, ((value - min) / (max - min)) * 100)) : 0;
  const isModified =
    defaultValue !== undefined && Math.abs(value - defaultValue) > step / 2;

  return (
    <>
      <input
        id={id}
        type="range"
        min={min}
        max={max}
        step={step}
        value={value}
        aria-valuetext={valueLabel}
        title={valueLabel}
        onChange={(e) => onChange(Number(e.target.value))}
        className="hig-slider w-[210px]"
        style={{
          backgroundImage: `linear-gradient(to right, var(--nv-primary) 0%, var(--nv-primary) ${pct}%, var(--nv-slider-track) ${pct}%, var(--nv-slider-track) 100%)`,
        }}
      />
      <span
        className="font-mono-code w-[58px] text-right text-[0.92rem] font-semibold"
        style={{ color: "var(--nv-text-secondary)" }}
      >
        {valueLabel}
      </span>
      {defaultValue !== undefined && (
        <div className="flex w-7 justify-end">
          {isModified && (
            <button
              type="button"
              onClick={() => onChange(defaultValue)}
              title="既定値に戻す"
              aria-label="既定値に戻す"
              className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-[6px] transition-colors hover:bg-[var(--nv-bg-hover)]"
              style={{ color: "var(--nv-text-tertiary)" }}
            >
              <RotateCcw size={13} />
            </button>
          )}
        </div>
      )}
    </>
  );
}

interface FieldErrorProps {
  message?: string | null;
}

export function FieldError({ message }: FieldErrorProps) {
  if (!message) return null;
  return (
    <div
      role="alert"
      className="mt-1.5 flex items-center gap-1.5 text-[0.85rem] font-medium"
      style={{ color: "var(--nv-red)" }}
    >
      <AlertCircle size={13} className="shrink-0" />
      <span>{message}</span>
    </div>
  );
}

interface GroupedCardProps {
  title?: string;
  description?: string;
  children: ReactNode;
  className?: string;
}

export function GroupedCard({
  title,
  description,
  children,
  className = "",
}: GroupedCardProps) {
  return (
    <section className={`mb-5 ${className}`}>
      {(title || description) && (
        <div className="mb-2 px-1">
          {title && (
            <h2
              className="text-[1.05rem] font-semibold tracking-tight"
              style={{ color: "var(--nv-text-primary)" }}
            >
              {title}
            </h2>
          )}
          {description && (
            <p
              className="mt-0.5 text-[0.88rem]"
              style={{ color: "var(--nv-text-tertiary)" }}
            >
              {description}
            </p>
          )}
        </div>
      )}
      <div
        className="overflow-hidden rounded-[10px] border"
        style={{
          backgroundColor: "var(--nv-bg-surface)",
          borderColor: "var(--nv-border-subtle)",
          boxShadow: "var(--nv-shadow-card)",
        }}
      >
        {children}
      </div>
    </section>
  );
}

interface SettingRowProps {
  label: string;
  description?: string;
  htmlFor?: string;
  children: ReactNode;
  noDivider?: boolean;
  alignTop?: boolean;
}

export function SettingRow({
  label,
  description,
  htmlFor,
  children,
  noDivider = false,
  alignTop = false,
}: SettingRowProps) {
  return (
    <div className="px-4">
      <div
        className={`flex min-h-[44px] gap-4 py-3 ${
          alignTop ? "items-start" : "items-center justify-between"
        }`}
      >
        <div className="min-w-0 flex-1">
          {htmlFor ? (
            <label
              htmlFor={htmlFor}
              className="block cursor-pointer text-[0.96rem] font-medium"
              style={{ color: "var(--nv-text-primary)" }}
            >
              {label}
            </label>
          ) : (
            <div
              className="text-[0.96rem] font-medium"
              style={{ color: "var(--nv-text-primary)" }}
            >
              {label}
            </div>
          )}
          {description && (
            <p
              className="mt-0.5 text-[0.86rem] leading-snug"
              style={{ color: "var(--nv-text-tertiary)" }}
            >
              {description}
            </p>
          )}
        </div>
        <div className="flex shrink-0 items-center gap-2">{children}</div>
      </div>
      {!noDivider && (
        <div
          className="h-[1px] w-full"
          style={{ backgroundColor: "var(--nv-divider)" }}
        />
      )}
    </div>
  );
}

export const inputClassName =
  "h-8 rounded-[6px] border px-2.5 text-[0.95rem] transition-colors focus:border-[var(--nv-primary)]";

export const inputStyle = {
  backgroundColor: "var(--nv-bg-control)",
  borderColor: "var(--nv-border-strong)",
  color: "var(--nv-text-primary)",
};

export const secondaryButtonClassName =
  "nv-secondary-btn inline-flex h-8 cursor-pointer items-center justify-center gap-1.5 rounded-[6px] border px-3 text-[0.92rem] font-medium transition-all active:scale-[0.97] disabled:cursor-not-allowed disabled:opacity-45";

export const secondaryButtonStyle = {};

export const primaryButtonClassName =
  "nv-primary-btn inline-flex h-8 cursor-pointer items-center justify-center gap-1.5 rounded-[6px] px-3.5 text-[0.92rem] font-semibold transition-all active:scale-[0.97] disabled:cursor-not-allowed disabled:opacity-45";
