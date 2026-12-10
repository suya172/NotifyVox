import { AppWindow, Settings, Volume2, VolumeX } from "lucide-react";

export type NavTabId = "apps" | "speech" | "mute" | "general";

export const NAV_ITEMS: { id: NavTabId; label: string; icon: typeof AppWindow }[] = [
  { id: "apps", label: "アプリ一覧", icon: AppWindow },
  { id: "speech", label: "読み上げ", icon: Volume2 },
  { id: "mute", label: "ミュート", icon: VolumeX },
  { id: "general", label: "全般・履歴", icon: Settings },
];

interface SidebarProps {
  activeTab: NavTabId;
  onSelectTab: (tab: NavTabId) => void;
  appCount: number;
  enabledAppCount: number;
  isWindowFocused?: boolean;
}

export function Sidebar({
  activeTab,
  onSelectTab,
  appCount,
  enabledAppCount,
  isWindowFocused = true,
}: SidebarProps) {
  return (
    <aside
      className="flex w-[220px] shrink-0 flex-col border-r px-3 py-3.5"
      style={{
        backgroundColor: "var(--nv-bg-sidebar)",
        borderColor: "var(--nv-border-subtle)",
      }}
    >
      <nav
        aria-label="設定カテゴリ"
        className={`flex flex-col gap-1 transition-opacity ${
          isWindowFocused ? "opacity-100" : "opacity-75"
        }`}
      >
        {NAV_ITEMS.map((item, idx) => {
          const Icon = item.icon;
          const isSelected = activeTab === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => onSelectTab(item.id)}
              aria-current={isSelected ? "page" : undefined}
              title={`${item.label} (Ctrl+${idx + 1})`}
              className={`relative flex h-[38px] w-full cursor-pointer items-center justify-between rounded-[8px] px-3 text-[0.95rem] transition-colors ${
                isSelected ? "" : "hover:bg-[var(--nv-bg-hover)]"
              }`}
              style={{
                backgroundColor: isSelected
                  ? "var(--nv-bg-nav-selected)"
                  : undefined,
                color: isSelected
                  ? "var(--nv-text-primary)"
                  : "var(--nv-text-secondary)",
                fontWeight: isSelected ? 600 : 500,
                boxShadow: isSelected ? "var(--nv-shadow-card)" : "none",
              }}
            >
              <span className="flex items-center gap-2.5">
                {isSelected && (
                  <span
                    className="absolute left-0 h-4 w-[3px] rounded-full"
                    style={{ backgroundColor: "var(--nv-accent)" }}
                  />
                )}
                <Icon
                  size={16}
                  style={{
                    color: isSelected
                      ? "var(--nv-primary-text)"
                      : "var(--nv-text-secondary)",
                  }}
                />
                <span>{item.label}</span>
              </span>
              {item.id === "apps" && appCount > 0 && (
                <span
                  className="rounded-full px-1.5 py-0.5 text-[0.85rem] font-medium tabular-nums"
                  style={{
                    backgroundColor: isSelected
                      ? "var(--nv-primary-subtle)"
                      : "var(--nv-bg-hover)",
                    color: isSelected
                      ? "var(--nv-primary-text)"
                      : "var(--nv-text-tertiary)",
                  }}
                >
                  {enabledAppCount}/{appCount}
                </span>
              )}
            </button>
          );
        })}
      </nav>
    </aside>
  );
}
