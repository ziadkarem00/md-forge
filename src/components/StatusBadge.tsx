import { cn } from "../lib/utils";

interface StatusBadgeProps {
  status: string;
  label?: string;
  className?: string;
}

export function StatusBadge({ status, label, className }: StatusBadgeProps) {
  const s = status.toLowerCase();
  let tone = "bg-[var(--bg-subtle)] text-[var(--text-secondary)] border-[var(--border-color)]";
  let text = label ?? status;

  if (s === "completed" || s === "done" || s === "ok" || s === "supported") {
    tone = "bg-[var(--status-ok-bg)] text-[var(--status-ok)] border-transparent";
  } else if (
    s === "warning" ||
    s === "scanned" ||
    s === "oversized" ||
    s === "cancelled" ||
    s === "mixed"
  ) {
    tone = "bg-[var(--status-warn-bg)] text-[var(--status-warn)] border-transparent";
  } else if (s === "failed" || s === "error" || s === "unsupported") {
    tone = "bg-[var(--status-err-bg)] text-[var(--status-err)] border-transparent";
  } else if (s === "processing" || s === "running") {
    tone = "bg-[var(--accent-soft)] text-[var(--accent)] border-transparent";
  }

  return (
    <span
      className={cn(
        "inline-flex items-center border px-1.5 py-0.5 font-mono text-[10.5px] font-medium uppercase tracking-[0.04em]",
        tone,
        className
      )}
    >
      {text}
    </span>
  );
}
