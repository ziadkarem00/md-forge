import {
  FileUp,
  FolderOpen,
  FileText,
  Package,
  ArrowRight,
  AlertTriangle,
  Clock,
  FolderSymlink,
} from "lucide-react";
import type { DashboardStats } from "../lib/types";
import { formatBytes, formatNumber, formatRelativeTime } from "../lib/utils";
import { StatusBadge } from "../components/StatusBadge";
import { EmptyState } from "../components/EmptyState";

interface DashboardViewProps {
  stats: DashboardStats | null;
  isDragging: boolean;
  onBrowseFiles: () => void;
  onBrowseFolder: () => void;
  onOpenConverter: () => void;
  onOpenDocument: (id: string) => void;
  onOpenPackager: () => void;
  onRevealPath: (path: string) => void;
}

export function DashboardView({
  stats,
  isDragging,
  onBrowseFiles,
  onBrowseFolder,
  onOpenConverter,
  onOpenDocument,
  onOpenPackager,
  onRevealPath,
}: DashboardViewProps) {
  const totalDocs = stats?.totalDocuments ?? 0;
  const totalPacks = stats?.totalPacks ?? 0;
  const totalTokens = stats?.totalOutputTokens ?? 0;
  const tokensSaved = stats?.totalTokensSaved ?? 0;
  const recentDocs = stats?.recentDocuments ?? [];
  const recentPacks = stats?.recentPacks ?? [];

  return (
    <div className="flex h-full flex-col overflow-y-auto">
      {/* Header */}
      <header className="flex shrink-0 items-center justify-between border-b border-[var(--border-color)] bg-[var(--bg-panel)] px-6 py-4">
        <div>
          <h1 className="text-[18px] font-semibold tracking-tight text-[var(--text-primary)]">
            Overview
          </h1>
          <p className="mt-0.5 text-[12.5px] text-[var(--text-muted)]">
            Local Rust document-to-Markdown conversion studio. Zero cloud processing.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onBrowseFolder}
            className="inline-flex items-center gap-1.5 border border-[var(--border-color)] bg-[var(--bg-panel)] px-3 py-1.5 text-[12.5px] font-medium text-[var(--text-primary)] hover:border-[var(--border-strong)] hover:bg-[var(--bg-subtle)] transition-colors"
          >
            <FolderOpen className="h-3.5 w-3.5" strokeWidth={1.75} />
            Import Folder
          </button>
          <button
            type="button"
            onClick={onBrowseFiles}
            className="inline-flex items-center gap-1.5 bg-[var(--accent)] px-3.5 py-1.5 text-[12.5px] font-medium text-[var(--accent-ink)] hover:bg-[var(--accent-hover)] transition-colors"
          >
            <FileUp className="h-3.5 w-3.5" strokeWidth={1.75} />
            Browse Files
          </button>
        </div>
      </header>

      <div className="space-y-6 p-6">
        {/* Drop zone */}
        <section
          className={`flex items-center justify-between border border-dashed px-6 py-6 transition-colors ${
            isDragging
              ? "border-[var(--accent)] bg-[var(--accent-soft)]"
              : "border-[var(--border-strong)] bg-[var(--bg-panel)]"
          }`}
        >
          <div className="flex items-center gap-4">
            <div className="flex h-10 w-10 items-center justify-center border border-[var(--border-color)] bg-[var(--bg-subtle)] text-[var(--accent)]">
              <FileUp className="h-5 w-5" strokeWidth={1.6} />
            </div>
            <div>
              <div className="text-[14px] font-semibold text-[var(--text-primary)]">
                {isDragging ? "Release files to add to Converter Queue" : "Drop documents anywhere in this window"}
              </div>
              <div className="mt-0.5 text-[12px] text-[var(--text-muted)]">
                PDF, DOCX, DOC, DOCM, XLSX, XLS, XLSM, PPTX, PPT, RTF, ODT, ODS, ODP, EPUB, CSV, TXT, HTML, MD, JSON, XML, ZIP
              </div>
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-2">
            <button
              type="button"
              onClick={onBrowseFiles}
              className="border border-[var(--border-color)] bg-[var(--bg-subtle)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-primary)] hover:border-[var(--border-strong)] transition-colors"
            >
              Select Files
            </button>
          </div>
        </section>

        {/* Real measured KPIs */}
        <section className="grid grid-cols-2 divide-x divide-y divide-[var(--border-color)] border border-[var(--border-color)] bg-[var(--bg-panel)] lg:grid-cols-4 lg:divide-y-0">
          <StatCard label="Processed Documents" value={formatNumber(totalDocs)} sub={stats?.failedCount ? `${stats.failedCount} failed recorded` : "SQLite history"} />
          <StatCard label="Output Tokens" value={formatNumber(totalTokens)} sub="Cumulative converted output" />
          <StatCard
            label="Tokens Reduced"
            value={tokensSaved > 0 ? formatNumber(tokensSaved) : "0"}
            sub={tokensSaved > 0 ? "Measured cleaning reduction" : "Run Clean / AI-Ready profile"}
          />
          <StatCard label="Context Packs" value={formatNumber(totalPacks)} sub="Exported AI packages" />
        </section>

        {/* Recent conversions + packs */}
        <div className="grid grid-cols-1 gap-6 xl:grid-cols-3">
          {/* Recent conversions */}
          <section className="xl:col-span-2">
            <div className="mb-2.5 flex items-center justify-between">
              <h2 className="text-[12px] font-semibold uppercase tracking-[0.06em] text-[var(--text-secondary)]">
                Recent Conversions
              </h2>
              {recentDocs.length > 0 && (
                <button
                  type="button"
                  onClick={onOpenConverter}
                  className="inline-flex items-center gap-1 text-[12px] text-[var(--accent)] hover:underline"
                >
                  Open Converter
                  <ArrowRight className="h-3 w-3" />
                </button>
              )}
            </div>

            {recentDocs.length === 0 ? (
              <EmptyState
                icon={FileText}
                title="No conversions yet"
                description="Import PDFs, Office files, spreadsheets, or reference archives to start building your local Markdown library."
                action={
                  <button
                    type="button"
                    onClick={onBrowseFiles}
                    className="bg-[var(--accent)] px-3.5 py-1.5 text-[12px] font-medium text-[var(--accent-ink)] hover:bg-[var(--accent-hover)]"
                  >
                    Convert First Document
                  </button>
                }
              />
            ) : (
              <div className="overflow-x-auto border border-[var(--border-color)] bg-[var(--bg-panel)]">
                <table className="w-full border-collapse text-left text-[12.5px]">
                  <thead>
                    <tr className="border-b border-[var(--border-color)] bg-[var(--bg-subtle)] text-[10.5px] uppercase tracking-[0.05em] text-[var(--text-muted)]">
                      <th className="px-3.5 py-2 font-semibold">Document</th>
                      <th className="px-3 py-2 font-semibold">Type</th>
                      <th className="px-3 py-2 font-semibold">Profile</th>
                      <th className="px-3 py-2 text-right font-semibold">Tokens</th>
                      <th className="px-3 py-2 font-semibold">Status</th>
                      <th className="px-3 py-2 text-right font-semibold">When</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-[var(--border-color)]">
                    {recentDocs.map((doc) => (
                      <tr
                        key={doc.id}
                        className="hover:bg-[var(--bg-subtle)]/60 transition-colors cursor-pointer"
                        onClick={() => {
                          if (doc.status === "completed") onOpenDocument(doc.id);
                        }}
                      >
                        <td className="max-w-[260px] truncate px-3.5 py-2.5 font-medium text-[var(--text-primary)]">
                          <div className="flex items-center gap-2">
                            <span className="truncate">{doc.filename}</span>
                            {doc.warningCount > 0 && (
                              <span
                                className="inline-flex items-center gap-0.5 text-[10.5px] text-[var(--status-warn)]"
                                title={`${doc.warningCount} warning(s)`}
                              >
                                <AlertTriangle className="h-3 w-3" />
                                {doc.warningCount}
                              </span>
                            )}
                          </div>
                          <div className="mt-0.5 font-mono text-[10.5px] font-normal text-[var(--text-muted)]">
                            {formatBytes(doc.originalSizeBytes)} → {formatBytes(doc.markdownSizeBytes)}
                          </div>
                        </td>
                        <td className="px-3 py-2.5 font-mono text-[11px] uppercase text-[var(--text-secondary)]">
                          {doc.format}
                        </td>
                        <td className="px-3 py-2.5 font-mono text-[11px] text-[var(--text-secondary)]">
                          {doc.profile}
                        </td>
                        <td className="px-3 py-2.5 text-right font-mono text-[12px] text-[var(--text-primary)]">
                          {doc.status === "completed" ? formatNumber(doc.finalTokens) : "—"}
                        </td>
                        <td className="px-3 py-2.5">
                          <StatusBadge status={doc.status} />
                        </td>
                        <td className="px-3 py-2.5 text-right text-[11.5px] text-[var(--text-muted)] whitespace-nowrap">
                          {formatRelativeTime(doc.createdAt)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </section>

          {/* Recent Context Packs */}
          <section>
            <div className="mb-2.5 flex items-center justify-between">
              <h2 className="text-[12px] font-semibold uppercase tracking-[0.06em] text-[var(--text-secondary)]">
                Recent Context Packs
              </h2>
              <button
                type="button"
                onClick={onOpenPackager}
                className="inline-flex items-center gap-1 text-[12px] text-[var(--accent)] hover:underline"
              >
                New Pack
                <ArrowRight className="h-3 w-3" />
              </button>
            </div>

            {recentPacks.length === 0 ? (
              <EmptyState
                icon={Package}
                title="No context packs"
                description="Combine converted documents into token-budgeted chunks with INDEX.md and manifest.json."
              />
            ) : (
              <div className="divide-y divide-[var(--border-color)] border border-[var(--border-color)] bg-[var(--bg-panel)]">
                {recentPacks.map((pack) => (
                  <div key={pack.id} className="px-3.5 py-3 hover:bg-[var(--bg-subtle)]/50 transition-colors">
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0">
                        <div className="truncate text-[13px] font-semibold text-[var(--text-primary)]">
                          {pack.packName}
                        </div>
                        <div className="mt-1 flex flex-wrap items-center gap-x-2.5 gap-y-0.5 font-mono text-[10.5px] text-[var(--text-muted)]">
                          <span>{pack.documentCount} docs</span>
                          <span>{pack.chunkCount} chunks</span>
                          <span>{formatNumber(pack.totalTokens)} tok</span>
                        </div>
                      </div>
                      {(pack.folderPath || pack.zipPath) && (
                        <button
                          type="button"
                          onClick={() => onRevealPath(pack.folderPath ?? pack.zipPath ?? "")}
                          className="shrink-0 border border-[var(--border-color)] p-1 text-[var(--text-muted)] hover:border-[var(--border-strong)] hover:text-[var(--text-primary)]"
                          title="Show in Explorer"
                        >
                          <FolderSymlink className="h-3.5 w-3.5" />
                        </button>
                      )}
                    </div>
                    <div className="mt-1.5 flex items-center gap-1 text-[11px] text-[var(--text-muted)]">
                      <Clock className="h-3 w-3" />
                      <span>{formatRelativeTime(pack.createdAt)}</span>
                      <span className="ml-auto font-mono text-[10px]">{pack.tokenizer}</span>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </section>
        </div>
      </div>
    </div>
  );
}

function StatCard({ label, value, sub }: { label: string; value: string; sub: string }) {
  return (
    <div className="px-5 py-4">
      <div className="text-[10.5px] font-semibold uppercase tracking-[0.06em] text-[var(--text-muted)]">
        {label}
      </div>
      <div className="mt-1 font-mono text-[24px] font-semibold tracking-tight text-[var(--text-primary)]">
        {value}
      </div>
      <div className="mt-0.5 text-[11.5px] text-[var(--text-muted)]">{sub}</div>
    </div>
  );
}
