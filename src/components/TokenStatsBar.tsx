import type { TokenMetrics } from "../lib/types";
import { formatNumber } from "../lib/utils";

interface TokenStatsBarProps {
  tokens: TokenMetrics;
  compact?: boolean;
}

export function TokenStatsBar({ tokens, compact = false }: TokenStatsBarProps) {
  const saved = tokens.tokensSaved;
  const approxPrefix = tokens.isApproximate ? "~" : "";

  if (compact) {
    return (
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 font-mono text-[11px] text-[var(--text-secondary)]">
        <span>
          <span className="text-[var(--text-muted)]">TOKENS </span>
          <strong className="text-[var(--text-primary)]">
            {approxPrefix}
            {formatNumber(tokens.finalTokens)}
          </strong>
        </span>
        <span>
          <span className="text-[var(--text-muted)]">WORDS </span>
          {formatNumber(tokens.wordCount)}
        </span>
        <span>
          <span className="text-[var(--text-muted)]">CHARS </span>
          {formatNumber(tokens.charCount)}
        </span>
        <span>
          <span className="text-[var(--text-muted)]">ENCODING </span>
          {tokens.tokenizer}
          {tokens.isApproximate ? " (est.)" : ""}
        </span>
        {saved !== 0 && (
          <span
            className={saved > 0 ? "text-[var(--status-ok)]" : "text-[var(--status-warn)]"}
          >
            {saved > 0 ? `-${formatNumber(saved)}` : `+${formatNumber(Math.abs(saved))}`} (
            {saved > 0 ? `${tokens.reductionPercent.toFixed(1)}% saved` : `${Math.abs(tokens.reductionPercent).toFixed(1)}% larger`})
          </span>
        )}
      </div>
    );
  }

  return (
    <div className="grid grid-cols-2 divide-x divide-[var(--border-color)] border border-[var(--border-color)] bg-[var(--bg-panel)] sm:grid-cols-5">
      <MetricCell label="Original Tokens" value={`${approxPrefix}${formatNumber(tokens.originalTokens)}`} />
      <MetricCell label="Cleaned Tokens" value={`${approxPrefix}${formatNumber(tokens.cleanedTokens)}`} />
      <MetricCell
        label="Final Export Tokens"
        value={`${approxPrefix}${formatNumber(tokens.finalTokens)}`}
        highlight
      />
      <MetricCell
        label="Measured Delta"
        value={
          saved > 0
            ? `-${formatNumber(saved)} (${tokens.reductionPercent.toFixed(1)}%)`
            : saved < 0
              ? `+${formatNumber(Math.abs(saved))}`
              : "0 (0.0%)"
        }
        tone={saved > 0 ? "ok" : saved < 0 ? "warn" : undefined}
      />
      <MetricCell
        label="Tokenizer"
        value={tokens.tokenizer}
        sub={tokens.isApproximate ? "Approximate estimate" : "Exact reference BPE"}
      />
    </div>
  );
}

function MetricCell({
  label,
  value,
  sub,
  highlight,
  tone,
}: {
  label: string;
  value: string;
  sub?: string;
  highlight?: boolean;
  tone?: "ok" | "warn";
}) {
  return (
    <div className="px-3.5 py-2.5">
      <div className="text-[10px] font-medium uppercase tracking-[0.06em] text-[var(--text-muted)]">
        {label}
      </div>
      <div
        className={`mt-0.5 font-mono text-[14px] font-semibold ${
          tone === "ok"
            ? "text-[var(--status-ok)]"
            : tone === "warn"
              ? "text-[var(--status-warn)]"
              : highlight
                ? "text-[var(--accent)]"
                : "text-[var(--text-primary)]"
        }`}
      >
        {value}
      </div>
      {sub && <div className="text-[10.5px] text-[var(--text-muted)]">{sub}</div>}
    </div>
  );
}
