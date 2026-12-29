import {
  LayoutDashboard,
  Files,
  FileCode2,
  Package,
  History,
  Settings,
  Sun,
  Moon,
  ShieldCheck,
} from "lucide-react";
import { cn } from "../lib/utils";
import type { AppSection } from "../lib/types";

interface SidebarProps {
  activeSection: AppSection;
  onSelect: (section: AppSection) => void;
  theme: "light" | "dark";
  onToggleTheme: () => void;
  queueCount: number;
  hasActiveDoc: boolean;
}

const NAV_ITEMS: Array<{
  id: AppSection;
  label: string;
  icon: typeof LayoutDashboard;
}> = [
  { id: "dashboard", label: "Dashboard", icon: LayoutDashboard },
  { id: "converter", label: "Converter", icon: Files },
  { id: "studio", label: "Markdown Studio", icon: FileCode2 },
  { id: "packager", label: "Context Packager", icon: Package },
  { id: "history", label: "History", icon: History },
  { id: "settings", label: "Settings", icon: Settings },
];

export function Sidebar({
  activeSection,
  onSelect,
  theme,
  onToggleTheme,
  queueCount,
  hasActiveDoc,
}: SidebarProps) {
  return (
    <aside className="flex h-full w-[228px] shrink-0 flex-col border-r border-[var(--border-color)] bg-[var(--bg-sidebar)] select-none">
      {/* Brand mark */}
      <div className="flex h-14 items-center gap-3 border-b border-[var(--border-color)] px-4">
        <div className="flex h-7 w-7 items-center justify-center bg-[#003366] text-[11px] font-bold tracking-tight text-white">
          MD
        </div>
        <div className="min-w-0 leading-tight">
          <div className="text-[13.5px] font-semibold tracking-tight text-[var(--text-primary)]">
            MD Forge
          </div>
          <div className="text-[10.5px] uppercase tracking-[0.06em] text-[var(--text-muted)]">
            Conversion Studio
          </div>
        </div>
      </div>

      {/* Navigation */}
      <nav className="flex-1 overflow-y-auto py-3">
        <div className="px-4 pb-1.5 text-[10px] font-semibold uppercase tracking-[0.08em] text-[var(--text-muted)]">
          Workspace
        </div>
        <ul className="space-y-0.5 px-2">
          {NAV_ITEMS.map((item) => {
            const Icon = item.icon;
            const active = activeSection === item.id;
            return (
              <li key={item.id}>
                <button
                  type="button"
                  onClick={() => onSelect(item.id)}
                  className={cn(
                    "group flex w-full items-center gap-2.5 border-l-2 px-2.5 py-2 text-left text-[13px] transition-colors",
                    active
                      ? "border-[var(--accent)] bg-[var(--bg-panel)] font-medium text-[var(--text-primary)]"
                      : "border-transparent text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)]"
                  )}
                >
                  <Icon
                    className={cn(
                      "h-4 w-4 shrink-0",
                      active ? "text-[var(--accent)]" : "text-[var(--text-muted)]"
                    )}
                    strokeWidth={1.75}
                  />
                  <span className="flex-1 truncate">{item.label}</span>
                  {item.id === "converter" && queueCount > 0 && (
                    <span className="bg-[var(--accent-soft)] px-1.5 py-0.5 font-mono text-[10.5px] font-medium text-[var(--accent)]">
                      {queueCount}
                    </span>
                  )}
                  {item.id === "studio" && hasActiveDoc && (
                    <span
                      className="h-1.5 w-1.5 bg-[var(--status-ok)]"
                      title="Active document loaded"
                    />
                  )}
                </button>
              </li>
            );
          })}
        </ul>
      </nav>

      {/* Footer status & theme switch */}
      <div className="border-t border-[var(--border-color)] px-3 py-3 space-y-2.5">
        <div className="flex items-center gap-2 px-1 text-[11px] text-[var(--text-muted)]">
          <ShieldCheck className="h-3.5 w-3.5 text-[var(--status-ok)] shrink-0" strokeWidth={1.75} />
          <span className="truncate">100% Local · Rust Engine</span>
        </div>

        <button
          type="button"
          onClick={onToggleTheme}
          className="flex w-full items-center justify-between border border-[var(--border-color)] bg-[var(--bg-panel)] px-2.5 py-1.5 text-[12px] text-[var(--text-secondary)] hover:border-[var(--border-strong)] hover:text-[var(--text-primary)] transition-colors"
        >
          <span className="flex items-center gap-2">
            {theme === "dark" ? (
              <Moon className="h-3.5 w-3.5" strokeWidth={1.75} />
            ) : (
              <Sun className="h-3.5 w-3.5" strokeWidth={1.75} />
            )}
            {theme === "dark" ? "Dark Mode" : "Light Mode"}
          </span>
          <span className="font-mono text-[10px] uppercase tracking-wider text-[var(--text-muted)]">
            {theme}
          </span>
        </button>
      </div>
    </aside>
  );
}
