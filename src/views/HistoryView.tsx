import { useState } from "react";
import {
  History,
  Trash2,
  FileCode2,
  Package,
  FolderSymlink,
  Search,
  AlertTriangle,
} from "lucide-react";
import type { ContextPackRecord, HistoryRecord } from "../lib/types";
import { formatBytes, formatNumber, formatTimestamp } from "../lib/utils";
import { StatusBadge } from "../components/StatusBadge";
import { EmptyState } from "../components/EmptyState";

interface HistoryViewProps {
  documents: HistoryRecord[];
  packs: ContextPackRecord[];
  onOpenDocument: (id: string) => void;
  onAddToPackager: (id: string) => void;
  onDeleteDocument: (id: string) => void;
  onDeletePack: (id: string) => void;
  onClearHistory: () => void;
  onRevealPath: (path: string) => void;
}

export function HistoryView({
  documents,
  packs,
  onOpenDocument,
  onAddToPackager,
  onDeleteDocument,
  onDeletePack,
  onClearHistory,
  onRevealPath,
}: HistoryViewProps) {
  const [tab, setTab] = useState<"docs" | "packs">("docs");
  const [query, setQuery] = useState("");

  const q = query.trim().toLowerCase();
  const filteredDocs = documents.filter(
    (d) =>
      !q ||
      d.filename.toLowerCase().includes(q) ||
      d.format.toLowerCase().includes(q) ||
      d.profile.toLowerCase().includes(q)
  );
  const filteredPacks = packs.filter(
    (p) => !q || p.packName.toLowerCase().includes(q) || p.tokenizer.toLowerCase().includes(q)
  );

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <header className="flex shrink-0 items-center justify-between border-b border-[var(--border-color)] bg-[var(--bg-panel)] px-6 py-4">
        <div>
          <h1 className="text-[18px] font-semibold tracking-tight">History</h1>
          <p className="mt-0.5 text-[12.5px] text-[var(--text-muted)]">
            Local SQLite archive of converted documents and exported AI context packs.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <div className="relative">
            <Search className="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-[var(--text-muted)]" />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Filter history..."
              className="w-52 border border-[var(--border-color)] bg-[var(--bg-panel)] py-1.5 pl-8 pr-2.5 text-[12px] text-[var(--text-primary)]"
            />
          </div>
          {(documents.length > 0 || packs.length > 0) && (
            <button
              type="button"
              onClick={onClearHistory}
              className="inline-flex items-center gap-1.5 border border-[var(--border-color)] px-3 py-1.5 text-[12px] text-[var(--status-err)] hover:bg-[var(--status-err-bg)]"
            >
              <Trash2 className="h-3.5 w-3.5" />
              Clear History
            </button>
          )}
        </div>
      </header>

      <div className="flex shrink-0 border-b border-[var(--border-color)] bg-[var(--bg-sidebar)] px-6">
        <button
          type="button"
          onClick={() => setTab("docs")}
          className={`border-b-2 px-4 py-2.5 text-[12.5px] font-medium ${
            tab === "docs"
              ? "border-[var(--accent)] text-[var(--text-primary)]"
              : "border-transparent text-[var(--text-muted)] hover:text-[var(--text-primary)]"
          }`}
        >
          Documents ({documents.length})
        </button>
        <button
          type="button"
          onClick={() => setTab("packs")}
          className={`border-b-2 px-4 py-2.5 text-[12.5px] font-medium ${
            tab === "packs"
              ? "border-[var(--accent)] text-[var(--text-primary)]"
              : "border-transparent text-[var(--text-muted)] hover:text-[var(--text-primary)]"
          }`}
        >
          Context Packs ({packs.length})
        </button>
      </div>

      <div className="flex-1 overflow-y-auto p-6">
        {tab === "docs" ? (
          filteredDocs.length === 0 ? (
            <EmptyState
              icon={History}
              title="No matching documents"
              description="Converted documents stored in local SQLite history appear here."
            />
          ) : (
            <div className="overflow-x-auto border border-[var(--border-color)] bg-[var(--bg-panel)]">
              <table className="w-full border-collapse text-left text-[12.5px]">
                <thead>
                  <tr className="border-b border-[var(--border-color)] bg-[var(--bg-subtle)] text-[10.5px] uppercase tracking-[0.05em] text-[var(--text-muted)]">
                    <th className="px-3.5 py-2.5 font-semibold">Document</th>
                    <th className="px-3 py-2.5 font-semibold">Format</th>
                    <th className="px-3 py-2.5 font-semibold">Profile</th>
                    <th className="px-3 py-2.5 font-semibold">Engine</th>
                    <th className="px-3 py-2.5 text-right font-semibold">Size</th>
                    <th className="px-3 py-2.5 text-right font-semibold">Tokens</th>
                    <th className="px-3 py-2.5 font-semibold">Status</th>
                    <th className="px-3 py-2.5 font-semibold">Timestamp</th>
                    <th className="px-3 py-2.5 text-right font-semibold">Actions</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-[var(--border-color)]">
                  {filteredDocs.map((d) => (
                    <tr key={d.id} className="hover:bg-[var(--bg-subtle)]/40">
                      <td className="max-w-[260px] truncate px-3.5 py-2.5 font-medium text-[var(--text-primary)]">
                        <div className="flex items-center gap-1.5">
                          <span className="truncate">{d.filename}</span>
                          {d.warningCount > 0 && (
                            <span title={`${d.warningCount} warning(s)`} className="inline-flex shrink-0">
                              <AlertTriangle className="h-3.5 w-3.5 text-[var(--status-warn)]" />
                            </span>
                          )}
                        </div>
                        {d.errorMessage && (
                          <div className="mt-0.5 truncate text-[11px] font-normal text-[var(--status-err)]">
                            {d.errorMessage}
                          </div>
                        )}
                      </td>
                      <td className="px-3 py-2.5 font-mono text-[11px] uppercase text-[var(--text-secondary)]">
                        {d.format}
                      </td>
                      <td className="px-3 py-2.5 font-mono text-[11px] text-[var(--text-secondary)]">
                        {d.profile}
                      </td>
                      <td className="px-3 py-2.5 font-mono text-[10.5px] text-[var(--text-muted)]">
                        {d.engineName} {d.engineVersion}
                      </td>
                      <td className="px-3 py-2.5 text-right font-mono text-[11px] text-[var(--text-secondary)]">
                        {formatBytes(d.markdownSizeBytes)}
                      </td>
                      <td className="px-3 py-2.5 text-right font-mono text-[11.5px]">
                        {d.status === "completed" ? formatNumber(d.finalTokens) : "—"}
                      </td>
                      <td className="px-3 py-2.5">
                        <StatusBadge status={d.status} />
                      </td>
                      <td className="px-3 py-2.5 text-[11px] text-[var(--text-muted)] whitespace-nowrap">
                        {formatTimestamp(d.createdAt)}
                      </td>
                      <td className="px-3 py-2.5 text-right whitespace-nowrap">
                        <div className="inline-flex items-center gap-1">
                          {d.status === "completed" && (
                            <>
                              <button
                                type="button"
                                onClick={() => onOpenDocument(d.id)}
                                className="border border-[var(--border-color)] p-1.5 text-[var(--text-secondary)] hover:border-[var(--accent)] hover:text-[var(--accent)]"
                                title="Open in Studio"
                              >
                                <FileCode2 className="h-3.5 w-3.5" />
                              </button>
                              <button
                                type="button"
                                onClick={() => onAddToPackager(d.id)}
                                className="border border-[var(--border-color)] p-1.5 text-[var(--text-secondary)] hover:border-[var(--accent)] hover:text-[var(--accent)]"
                                title="Add to Context Packager"
                              >
                                <Package className="h-3.5 w-3.5" />
                              </button>
                            </>
                          )}
                          {d.outputPath && (
                            <button
                              type="button"
                              onClick={() => onRevealPath(d.outputPath!)}
                              className="border border-[var(--border-color)] p-1.5 text-[var(--text-secondary)] hover:border-[var(--border-strong)]"
                              title="Reveal output file"
                            >
                              <FolderSymlink className="h-3.5 w-3.5" />
                            </button>
                          )}
                          <button
                            type="button"
                            onClick={() => onDeleteDocument(d.id)}
                            className="border border-[var(--border-color)] p-1.5 text-[var(--text-muted)] hover:border-[var(--status-err)] hover:text-[var(--status-err)]"
                            title="Delete history entry"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )
        ) : filteredPacks.length === 0 ? (
          <EmptyState
            icon={Package}
            title="No exported context packs"
            description="Exported AI Context Packs are recorded locally here for quick retrieval."
          />
        ) : (
          <div className="overflow-x-auto border border-[var(--border-color)] bg-[var(--bg-panel)]">
            <table className="w-full border-collapse text-left text-[12.5px]">
              <thead>
                <tr className="border-b border-[var(--border-color)] bg-[var(--bg-subtle)] text-[10.5px] uppercase tracking-[0.05em] text-[var(--text-muted)]">
                  <th className="px-3.5 py-2.5 font-semibold">Pack Name</th>
                  <th className="px-3 py-2.5 text-right font-semibold">Docs</th>
                  <th className="px-3 py-2.5 text-right font-semibold">Chunks</th>
                  <th className="px-3 py-2.5 text-right font-semibold">Tokens</th>
                  <th className="px-3 py-2.5 text-right font-semibold">Budget</th>
                  <th className="px-3 py-2.5 font-semibold">Tokenizer</th>
                  <th className="px-3 py-2.5 font-semibold">Created</th>
                  <th className="px-3 py-2.5 text-right font-semibold">Actions</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[var(--border-color)]">
                {filteredPacks.map((p) => (
                  <tr key={p.id} className="hover:bg-[var(--bg-subtle)]/40">
                    <td className="px-3.5 py-2.5 font-medium text-[var(--text-primary)]">
                      {p.packName}
                    </td>
                    <td className="px-3 py-2.5 text-right font-mono">{p.documentCount}</td>
                    <td className="px-3 py-2.5 text-right font-mono">{p.chunkCount}</td>
                    <td className="px-3 py-2.5 text-right font-mono">
                      {formatNumber(p.totalTokens)}
                    </td>
                    <td className="px-3 py-2.5 text-right font-mono text-[var(--text-secondary)]">
                      {formatNumber(p.maxTokensBudget)}
                    </td>
                    <td className="px-3 py-2.5 font-mono text-[11px] text-[var(--text-secondary)]">
                      {p.tokenizer}
                    </td>
                    <td className="px-3 py-2.5 text-[11px] text-[var(--text-muted)] whitespace-nowrap">
                      {formatTimestamp(p.createdAt)}
                    </td>
                    <td className="px-3 py-2.5 text-right whitespace-nowrap">
                      <div className="inline-flex items-center gap-1">
                        {p.folderPath && (
                          <button
                            type="button"
                            onClick={() => onRevealPath(p.folderPath!)}
                            className="border border-[var(--border-color)] px-2 py-1 text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
                          >
                            Folder
                          </button>
                        )}
                        {p.zipPath && (
                          <button
                            type="button"
                            onClick={() => onRevealPath(p.zipPath!)}
                            className="border border-[var(--border-color)] px-2 py-1 text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
                          >
                            ZIP
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => onDeletePack(p.id)}
                          className="border border-[var(--border-color)] p-1.5 text-[var(--text-muted)] hover:border-[var(--status-err)] hover:text-[var(--status-err)]"
                          title="Delete pack entry"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </div>
  );
}
