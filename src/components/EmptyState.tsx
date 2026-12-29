import type { ReactNode } from "react";
import type { LucideIcon } from "lucide-react";

interface EmptyStateProps {
  icon: LucideIcon;
  title: string;
  description: string;
  action?: ReactNode;
}

export function EmptyState({ icon: Icon, title, description, action }: EmptyStateProps) {
  return (
    <div className="flex flex-col items-center justify-center border border-dashed border-[var(--border-strong)] bg-[var(--bg-panel)] px-8 py-14 text-center">
      <div className="mb-3 flex h-10 w-10 items-center justify-center border border-[var(--border-color)] bg-[var(--bg-subtle)] text-[var(--text-muted)]">
        <Icon className="h-5 w-5" strokeWidth={1.6} />
      </div>
      <h3 className="text-[14px] font-semibold text-[var(--text-primary)]">{title}</h3>
      <p className="mt-1 max-w-md text-[12.5px] text-[var(--text-muted)]">{description}</p>
      {action && <div className="mt-4 flex items-center gap-2">{action}</div>}
    </div>
  );
}
