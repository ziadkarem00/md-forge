import { useEffect, useState } from "react";
import {
  Package,
  ArrowUp,
  ArrowDown,
  RefreshCw,
  FolderOutput,
  Download,
  AlertTriangle,
  FileArchive,
  FolderCheck,
  Check,
  Eye,
  X,
} from "lucide-react";
import type {
  ConvertedDocument,
  HistoryRecord,
  PackPreview,
  TokenizerMode,
} from "../lib/types";
import { api } from "../lib/tauri";
import { formatNumber } from "../lib/utils";
import { EmptyState } from "../components/EmptyState";
import { StatusBadge } from "../components/StatusBadge";
import { MarkdownPreview } from "../components/MarkdownPreview";

interface PackagerViewProps {
  availableRecords: HistoryRecord[];
  preselectedDocIds: string[];
  defaultOutputDir: string;
  defaultTokenizer: TokenizerMode;
  defaultBudget: number;
  defaultOverlap: number;
  defaultIncludeAssets: boolean;
  onPackExported: () => void;
  onRevealPath: (path: string) => void;
  onNotify: (msg: string, tone?: "ok" | "warn" | "err") => void;
}

interface SelectedDocEntry {
  id: string;
  doc: ConvertedDocument;
  excludeHeadings: string[];
}

export function PackagerView({
  availableRecords,
  preselectedDocIds,
  defaultOutputDir,
  defaultTokenizer,
  defaultBudget,
  defaultOverlap,
  defaultIncludeAssets,
  onPackExported,
  onRevealPath,
  onNotify,
}: PackagerViewProps) {
  const [selected, setSelected] = useState<SelectedDocEntry[]>([]);
  const [packName, setPackName] = useState("ai-context-pack");
  const [combineDocuments, setCombineDocuments] = useState(true);
  const [includeFullDocument, setIncludeFullDocument] = useState(false);
  const [includeAssets, setIncludeAssets] = useState(defaultIncludeAssets);
  const [maxTokens, setMaxTokens] = useState(defaultBudget || 8000);
  const [overlapTokens, setOverlapTokens] = useState(defaultOverlap || 0);
  const [tokenizer, setTokenizer] = useState<TokenizerMode>(defaultTokenizer);
  const [repeatTableHeaders, setRepeatTableHeaders] = useState(true);
  const [preserveHeadingContext, setPreserveHeadingContext] = useState(true);
  const [outputDir, setOutputDir] = useState(defaultOutputDir);
  const [exportFolder, setExportFolder] = useState(true);
  const [exportZip, setExportZip] = useState(true);

  const [preview, setPreview] = useState<PackPreview | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [activeTab, setActiveTab] = useState<"chunks" | "index" | "manifest" | "assets">("chunks");
  const [activeChunkIndex, setActiveChunkIndex] = useState<number>(0);
  const [expandedExclusionsId, setExpandedExclusionsId] = useState<string | null>(null);
  const [assetUrls, setAssetUrls] = useState<Record<string, string>>({});
  const [lastExportResult, setLastExportResult] = useState<{
    folderPath?: string | null;
    zipPath?: string | null;
  } | null>(null);

  useEffect(() => {
    if (!outputDir && defaultOutputDir) setOutputDir(defaultOutputDir);
  }, [defaultOutputDir]);

  // Load any preselected docs passed from Converter/Studio
  useEffect(() => {
    if (preselectedDocIds.length === 0) return;
    let cancelled = false;
    (async () => {
      const existingIds = new Set(selected.map((s) => s.id));
      const toLoad = preselectedDocIds.filter((id) => !existingIds.has(id));
      if (toLoad.length === 0) return;
      const loaded: SelectedDocEntry[] = [];
      for (const id of toLoad) {
        try {
          const doc = await api.getDocument(id);
          loaded.push({ id, doc, excludeHeadings: [] });
        } catch {
          // skip
        }
      }
      if (!cancelled && loaded.length > 0) {
        setSelected((prev) => {
          const merged = [...prev];
          for (const item of loaded) {
            if (!merged.some((m) => m.id === item.id)) merged.push(item);
          }
          return merged;
        });
        if (loaded.length === 1 && selected.length === 0) {
          setPackName(loaded[0].doc.filename.replace(/\.[^.]+$/, ""));
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [preselectedDocIds.join(",")]);

  const completedRecords = availableRecords.filter((r) => r.status === "completed");

  const toggleDocument = async (record: HistoryRecord) => {
    if (selected.some((s) => s.id === record.id)) {
      setSelected((prev) => prev.filter((s) => s.id !== record.id));
      setPreview(null);
      return;
    }
    try {
      const doc = await api.getDocument(record.id);
      setSelected((prev) => [...prev, { id: record.id, doc, excludeHeadings: [] }]);
      if (selected.length === 0 && packName === "ai-context-pack") {
        setPackName(doc.filename.replace(/\.[^.]+$/, ""));
      }
      setPreview(null);
    } catch (e) {
      onNotify(`Could not load document: ${String(e)}`, "err");
    }
  };

  const moveDoc = (index: number, delta: -1 | 1) => {
    const target = index + delta;
    if (target < 0 || target >= selected.length) return;
    setSelected((prev) => {
      const next = [...prev];
      const [item] = next.splice(index, 1);
      next.splice(target, 0, item);
      return next;
    });
    setPreview(null);
  };

  const toggleExcludedHeading = (docId: string, headingText: string) => {
    setSelected((prev) =>
      prev.map((entry) => {
        if (entry.id !== docId) return entry;
        const exists = entry.excludeHeadings.includes(headingText);
        return {
          ...entry,
          excludeHeadings: exists
            ? entry.excludeHeadings.filter((h) => h !== headingText)
            : [...entry.excludeHeadings, headingText],
        };
      })
    );
    setPreview(null);
  };

  const buildPreviewRequest = () => ({
    packName: packName.trim() || "ai-context-pack",
    documents: selected.map((s) => ({
      id: s.id,
      excludeHeadings: s.excludeHeadings,
    })),
    combineDocuments,
    includeFullDocument,
    includeAssets,
    config: {
      maxTokens: Math.max(128, Number(maxTokens) || 8000),
      overlapTokens: Math.max(0, Number(overlapTokens) || 0),
      tokenizer,
      repeatTableHeaders,
      preserveHeadingContext,
    },
  });

  const handlePreview = async () => {
    if (selected.length === 0) {
      onNotify("Select at least one converted document first.", "warn");
      return;
    }
    setPreviewLoading(true);
    setLastExportResult(null);
    try {
      const res = await api.previewContextPack(buildPreviewRequest());
      setPreview(res);
      setActiveChunkIndex(0);
      setActiveTab("chunks");
      // Load preview thumbnails for referenced pack assets
      const urls: Record<string, string> = {};
      for (const a of res.assets ?? []) {
        const owner = selected.find((s) =>
          (s.doc.assets ?? []).some((da) => da.id === a.id)
        );
        if (owner) {
          try {
            const origAsset = (owner.doc.assets ?? []).find((da) => da.id === a.id);
            if (origAsset) {
              urls[a.filename] = await api.getDocumentAssetDataUrl(owner.id, origAsset.filename);
            }
          } catch {
            // skip missing preview
          }
        }
      }
      setAssetUrls(urls);
    } catch (e) {
      onNotify(`Preview failed: ${String(e)}`, "err");
    } finally {
      setPreviewLoading(false);
    }
  };

  const handleExport = async () => {
    if (selected.length === 0) {
      onNotify("Select at least one document.", "warn");
      return;
    }
    if (!outputDir.trim()) {
      onNotify("Choose an output directory.", "warn");
      return;
    }
    if (!exportFolder && !exportZip) {
      onNotify("Select folder and/or ZIP export.", "warn");
      return;
    }
    setExporting(true);
    try {
      const res = await api.exportContextPack({
        previewRequest: buildPreviewRequest(),
        outputDir,
        exportFolder,
        exportZip,
      });
      setLastExportResult({ folderPath: res.folderPath, zipPath: res.zipPath });
      onPackExported();
      onNotify(
        `Exported AI Context Pack "${res.packName}" (${res.chunkCount} chunks, ${formatNumber(res.totalTokens)} tokens).`,
        "ok"
      );
    } catch (e) {
      onNotify(`Export failed: ${String(e)}`, "err");
    } finally {
      setExporting(false);
    }
  };

  const handlePickOutput = async () => {
    const dir = await api.pickFolder("Select Context Pack Output Folder");
    if (dir) setOutputDir(dir);
  };

  const activeChunk = preview?.chunks[activeChunkIndex] ?? null;

  return (
    <div className="flex h-full flex-col overflow-hidden">
      {/* Header */}
      <header className="flex shrink-0 items-center justify-between border-b border-[var(--border-color)] bg-[var(--bg-panel)] px-6 py-4">
        <div>
          <h1 className="text-[18px] font-semibold tracking-tight text-[var(--text-primary)]">
            AI Context Packager
          </h1>
          <p className="mt-0.5 text-[12.5px] text-[var(--text-muted)]">
            Build structure-aware, token-budgeted context packs with INDEX.md, manifest.json, and chunk inspection.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={handlePreview}
            disabled={selected.length === 0 || previewLoading}
            className="inline-flex items-center gap-1.5 border border-[var(--border-color)] bg-[var(--bg-panel)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-primary)] hover:bg-[var(--bg-subtle)] disabled:opacity-45"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${previewLoading ? "animate-spin" : ""}`} />
            {preview ? "Rebuild Preview" : "Preview Chunks"}
          </button>
          <button
            type="button"
            onClick={handleExport}
            disabled={selected.length === 0 || exporting}
            className="inline-flex items-center gap-1.5 bg-[var(--accent)] px-3.5 py-1.5 text-[12px] font-medium text-[var(--accent-ink)] hover:bg-[var(--accent-hover)] disabled:opacity-45"
          >
            <Download className="h-3.5 w-3.5" />
            Export Pack
          </button>
        </div>
      </header>

      {/* Main split */}
      <div className="flex min-h-0 flex-1 overflow-hidden">
        {/* Left config pane */}
        <aside className="flex w-[360px] shrink-0 flex-col overflow-y-auto border-r border-[var(--border-color)] bg-[var(--bg-sidebar)] p-4 space-y-5">
          {/* Pack Name & Mode */}
          <div className="space-y-3">
            <div>
              <label className="mb-1 block text-[10px] font-semibold uppercase tracking-[0.06em] text-[var(--text-muted)]">
                Package Name
              </label>
              <input
                type="text"
                value={packName}
                onChange={(e) => setPackName(e.target.value)}
                className="w-full border border-[var(--border-color)] bg-[var(--bg-panel)] px-2.5 py-1.5 font-mono text-[12px] text-[var(--text-primary)]"
              />
            </div>

            <div className="grid grid-cols-2 border border-[var(--border-color)] bg-[var(--bg-panel)]">
              <button
                type="button"
                onClick={() => {
                  setCombineDocuments(true);
                  setPreview(null);
                }}
                className={`py-1.5 text-[11.5px] font-medium ${
                  combineDocuments
                    ? "bg-[var(--accent)] text-[var(--accent-ink)]"
                    : "text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
                }`}
              >
                Combine Docs
              </button>
              <button
                type="button"
                onClick={() => {
                  setCombineDocuments(false);
                  setPreview(null);
                }}
                className={`py-1.5 text-[11.5px] font-medium ${
                  !combineDocuments
                    ? "bg-[var(--accent)] text-[var(--accent-ink)]"
                    : "text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
                }`}
              >
                Keep Separate
              </button>
            </div>
          </div>

          {/* Token budget */}
          <div className="space-y-2.5 border-t border-[var(--border-color)] pt-4">
            <div className="text-[10px] font-semibold uppercase tracking-[0.06em] text-[var(--text-muted)]">
              Token Budget
            </div>
            <div className="grid grid-cols-3 gap-1.5">
              {[8000, 16000, 32000].map((preset) => (
                <button
                  key={preset}
                  type="button"
                  onClick={() => {
                    setMaxTokens(preset);
                    setPreview(null);
                  }}
                  className={`border py-1.5 font-mono text-[11.5px] font-medium ${
                    maxTokens === preset
                      ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]"
                      : "border-[var(--border-color)] bg-[var(--bg-panel)] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
                  }`}
                >
                  {preset / 1000}K
                </button>
              ))}
            </div>
            <div className="grid grid-cols-2 gap-2">
              <div>
                <label className="mb-1 block text-[10.5px] text-[var(--text-muted)]">
                  Custom Max Tokens
                </label>
                <input
                  type="number"
                  min={128}
                  step={256}
                  value={maxTokens}
                  onChange={(e) => {
                    setMaxTokens(Number(e.target.value));
                    setPreview(null);
                  }}
                  className="w-full border border-[var(--border-color)] bg-[var(--bg-panel)] px-2 py-1 font-mono text-[12px]"
                />
              </div>
              <div>
                <label className="mb-1 block text-[10.5px] text-[var(--text-muted)]">
                  Overlap Tokens
                </label>
                <input
                  type="number"
                  min={0}
                  step={64}
                  value={overlapTokens}
                  onChange={(e) => {
                    setOverlapTokens(Number(e.target.value));
                    setPreview(null);
                  }}
                  className="w-full border border-[var(--border-color)] bg-[var(--bg-panel)] px-2 py-1 font-mono text-[12px]"
                />
              </div>
            </div>
            <div>
              <label className="mb-1 block text-[10.5px] text-[var(--text-muted)]">
                Tokenizer
              </label>
              <select
                value={tokenizer}
                onChange={(e) => {
                  setTokenizer(e.target.value as TokenizerMode);
                  setPreview(null);
                }}
                className="w-full border border-[var(--border-color)] bg-[var(--bg-panel)] px-2 py-1 font-mono text-[11.5px]"
              >
                <option value="cl100k_base">cl100k_base (GPT-4 / 3.5 ref)</option>
                <option value="o200k_base">o200k_base (GPT-4o / o-series ref)</option>
                <option value="approximate">approximate (cross-model est.)</option>
              </select>
            </div>
            <div className="space-y-1.5 pt-1 text-[12px] text-[var(--text-secondary)]">
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={preserveHeadingContext}
                  onChange={(e) => {
                    setPreserveHeadingContext(e.target.checked);
                    setPreview(null);
                  }}
                  className="accent-[var(--accent)]"
                />
                Preserve heading context across chunks
              </label>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={repeatTableHeaders}
                  onChange={(e) => {
                    setRepeatTableHeaders(e.target.checked);
                    setPreview(null);
                  }}
                  className="accent-[var(--accent)]"
                />
                Repeat table headers when split
              </label>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={includeFullDocument}
                  onChange={(e) => {
                    setIncludeFullDocument(e.target.checked);
                    setPreview(null);
                  }}
                  className="accent-[var(--accent)]"
                />
                Include FULL_DOCUMENT.md
              </label>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={includeAssets}
                  onChange={(e) => {
                    setIncludeAssets(e.target.checked);
                    setPreview(null);
                  }}
                  className="accent-[var(--accent)]"
                />
                Include visual assets (assets/)
              </label>
            </div>
          </div>

          {/* Selected docs & reorder */}
          <div className="space-y-2 border-t border-[var(--border-color)] pt-4">
            <div className="flex items-center justify-between">
              <span className="text-[10px] font-semibold uppercase tracking-[0.06em] text-[var(--text-muted)]">
                Included Documents ({selected.length})
              </span>
            </div>
            {selected.length === 0 ? (
              <div className="border border-dashed border-[var(--border-color)] bg-[var(--bg-panel)] px-3 py-3 text-[11.5px] text-[var(--text-muted)]">
                Select converted documents below to include them.
              </div>
            ) : (
              <div className="divide-y divide-[var(--border-color)] border border-[var(--border-color)] bg-[var(--bg-panel)]">
                {selected.map((entry, idx) => (
                  <div key={entry.id} className="px-2.5 py-2">
                    <div className="flex items-center gap-1.5">
                      <span className="font-mono text-[10px] text-[var(--text-muted)]">
                        {String(idx + 1).padStart(2, "0")}
                      </span>
                      <span className="min-w-0 flex-1 truncate text-[12px] font-medium text-[var(--text-primary)]">
                        {entry.doc.filename}
                      </span>
                      <button
                        type="button"
                        onClick={() => moveDoc(idx, -1)}
                        disabled={idx === 0}
                        className="p-0.5 text-[var(--text-muted)] hover:text-[var(--text-primary)] disabled:opacity-30"
                        title="Move up"
                      >
                        <ArrowUp className="h-3.5 w-3.5" />
                      </button>
                      <button
                        type="button"
                        onClick={() => moveDoc(idx, 1)}
                        disabled={idx === selected.length - 1}
                        className="p-0.5 text-[var(--text-muted)] hover:text-[var(--text-primary)] disabled:opacity-30"
                        title="Move down"
                      >
                        <ArrowDown className="h-3.5 w-3.5" />
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setSelected((prev) => prev.filter((s) => s.id !== entry.id));
                          setPreview(null);
                        }}
                        className="p-0.5 text-[var(--text-muted)] hover:text-[var(--status-err)]"
                        title="Remove"
                      >
                        <X className="h-3.5 w-3.5" />
                      </button>
                    </div>
                    {entry.doc.headings.length > 0 && (
                      <div className="mt-1">
                        <button
                          type="button"
                          onClick={() =>
                            setExpandedExclusionsId(
                              expandedExclusionsId === entry.id ? null : entry.id
                            )
                          }
                          className="text-[10.5px] text-[var(--accent)] hover:underline"
                        >
                          {entry.excludeHeadings.length > 0
                            ? `${entry.excludeHeadings.length} section(s) excluded — edit`
                            : `Exclude sections (${entry.doc.headings.length} headings)`}
                        </button>
                        {expandedExclusionsId === entry.id && (
                          <div className="mt-1.5 max-h-36 overflow-y-auto border border-[var(--border-color)] bg-[var(--bg-subtle)]/50 p-1.5 space-y-0.5">
                            {entry.doc.headings.map((h, hi) => {
                              const excluded = entry.excludeHeadings.includes(h.text);
                              return (
                                <label
                                  key={`${h.line}-${hi}`}
                                  className="flex items-center gap-1.5 text-[11px] text-[var(--text-secondary)] cursor-pointer"
                                  style={{ paddingLeft: `${(h.level - 1) * 8}px` }}
                                >
                                  <input
                                    type="checkbox"
                                    checked={excluded}
                                    onChange={() => toggleExcludedHeading(entry.id, h.text)}
                                    className="accent-[var(--status-err)]"
                                  />
                                  <span className={excluded ? "line-through text-[var(--text-muted)]" : ""}>
                                    {h.text}
                                  </span>
                                </label>
                              );
                            })}
                          </div>
                        )}
                      </div>
                    )}
                  </div>
                ))}
              </div>
            )}

            {/* Picker list of available documents */}
            <div className="pt-2">
              <div className="mb-1 text-[10px] font-semibold uppercase tracking-[0.06em] text-[var(--text-muted)]">
                Library Documents
              </div>
              <div className="max-h-44 overflow-y-auto divide-y divide-[var(--border-color)] border border-[var(--border-color)] bg-[var(--bg-panel)]">
                {completedRecords.length === 0 ? (
                  <div className="px-3 py-3 text-[11.5px] text-[var(--text-muted)]">
                    No converted documents yet.
                  </div>
                ) : (
                  completedRecords.map((rec) => {
                    const isPicked = selected.some((s) => s.id === rec.id);
                    return (
                      <button
                        key={rec.id}
                        type="button"
                        onClick={() => toggleDocument(rec)}
                        className={`flex w-full items-center gap-2 px-2.5 py-1.5 text-left text-[11.5px] hover:bg-[var(--bg-subtle)] ${
                          isPicked ? "bg-[var(--accent-soft)]/60" : ""
                        }`}
                      >
                        <span
                          className={`flex h-3.5 w-3.5 shrink-0 items-center justify-center border ${
                            isPicked
                              ? "border-[var(--accent)] bg-[var(--accent)] text-white"
                              : "border-[var(--border-strong)]"
                          }`}
                        >
                          {isPicked && <Check className="h-2.5 w-2.5" strokeWidth={3} />}
                        </span>
                        <span className="min-w-0 flex-1 truncate text-[var(--text-primary)]">
                          {rec.filename}
                        </span>
                        <span className="font-mono text-[10px] text-[var(--text-muted)]">
                          {formatNumber(rec.finalTokens)}
                        </span>
                      </button>
                    );
                  })
                )}
              </div>
            </div>
          </div>

          {/* Export targets */}
          <div className="space-y-2.5 border-t border-[var(--border-color)] pt-4">
            <div className="text-[10px] font-semibold uppercase tracking-[0.06em] text-[var(--text-muted)]">
              Export Targets
            </div>
            <div className="flex">
              <input
                type="text"
                readOnly
                value={outputDir}
                className="min-w-0 flex-1 border border-[var(--border-color)] bg-[var(--bg-panel)] px-2 py-1 font-mono text-[11px]"
              />
              <button
                type="button"
                onClick={handlePickOutput}
                className="border border-l-0 border-[var(--border-color)] bg-[var(--bg-panel)] px-2 py-1 hover:bg-[var(--bg-subtle)]"
                title="Choose output folder"
              >
                <FolderOutput className="h-3.5 w-3.5" />
              </button>
            </div>
            <div className="flex items-center gap-4 text-[12px] text-[var(--text-secondary)]">
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={exportFolder}
                  onChange={(e) => setExportFolder(e.target.checked)}
                  className="accent-[var(--accent)]"
                />
                Folder
              </label>
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={exportZip}
                  onChange={(e) => setExportZip(e.target.checked)}
                  className="accent-[var(--accent)]"
                />
                ZIP archive
              </label>
            </div>
            {lastExportResult && (
              <div className="space-y-1.5 border border-[var(--status-ok)]/30 bg-[var(--status-ok-bg)] p-2.5 text-[11.5px] text-[var(--status-ok)]">
                <div className="font-semibold">Export completed</div>
                {lastExportResult.folderPath && (
                  <button
                    type="button"
                    onClick={() => onRevealPath(lastExportResult.folderPath!)}
                    className="flex items-center gap-1.5 underline hover:opacity-80"
                  >
                    <FolderCheck className="h-3.5 w-3.5" />
                    Open pack folder
                  </button>
                )}
                {lastExportResult.zipPath && (
                  <button
                    type="button"
                    onClick={() => onRevealPath(lastExportResult.zipPath!)}
                    className="flex items-center gap-1.5 underline hover:opacity-80"
                  >
                    <FileArchive className="h-3.5 w-3.5" />
                    Reveal ZIP archive
                  </button>
                )}
              </div>
            )}
          </div>
        </aside>

        {/* Right preview pane */}
        <section className="flex min-w-0 flex-1 flex-col overflow-hidden bg-[var(--bg-panel)]">
          {!preview ? (
            <div className="p-8">
              <EmptyState
                icon={Package}
                title="Ready to inspect your AI Context Pack"
                description="Select one or more converted documents on the left, configure your token budget and structure options, then click Preview Chunks to inspect every chunk, INDEX.md, and manifest.json before exporting."
                action={
                  <button
                    type="button"
                    onClick={handlePreview}
                    disabled={selected.length === 0 || previewLoading}
                    className="inline-flex items-center gap-1.5 bg-[var(--accent)] px-3.5 py-1.5 text-[12px] font-medium text-[var(--accent-ink)] disabled:opacity-40"
                  >
                    <Eye className="h-3.5 w-3.5" />
                    Preview Chunks
                  </button>
                }
              />
            </div>
          ) : (
            <>
              {/* Stats bar */}
              <div className="grid shrink-0 grid-cols-6 divide-x divide-[var(--border-color)] border-b border-[var(--border-color)] bg-[var(--bg-panel)]">
                <MiniStat label="Chunks" value={formatNumber(preview.stats.chunkCount)} />
                <MiniStat
                  label="Total Tokens"
                  value={`${preview.stats.isApproximate ? "~" : ""}${formatNumber(preview.stats.totalTokens)}`}
                />
                <MiniStat
                  label="Avg Chunk"
                  value={`${preview.stats.isApproximate ? "~" : ""}${formatNumber(preview.stats.averageChunkTokens)}`}
                />
                <MiniStat
                  label="Largest Chunk"
                  value={`${preview.stats.isApproximate ? "~" : ""}${formatNumber(preview.stats.largestChunkTokens)}`}
                />
                <MiniStat
                  label="Assets"
                  value={formatNumber(preview.stats.assetCount ?? preview.assets?.length ?? 0)}
                />
                <MiniStat
                  label="Oversized"
                  value={String(preview.stats.oversizedChunks)}
                  warn={preview.stats.oversizedChunks > 0}
                />
              </div>

              {preview.warnings.length > 0 && (
                <div className="shrink-0 space-y-0.5 border-b border-[var(--border-color)] bg-[var(--status-warn-bg)] px-5 py-2 text-[11.5px] text-[var(--status-warn)]">
                  {preview.warnings.map((w, i) => (
                    <div key={i} className="flex items-center gap-1.5">
                      <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                      <span>{w}</span>
                    </div>
                  ))}
                </div>
              )}

              {/* Tabs */}
              <div className="flex shrink-0 items-center justify-between border-b border-[var(--border-color)] bg-[var(--bg-sidebar)] px-4">
                <div className="flex">
                  {(
                    [
                      ["chunks", `Chunks (${preview.chunks.length})`],
                      ["assets", `Assets (${preview.assets?.length ?? 0})`],
                      ["index", "INDEX.md"],
                      ["manifest", "manifest.json"],
                    ] as const
                  ).map(([id, label]) => (
                    <button
                      key={id}
                      type="button"
                      onClick={() => setActiveTab(id)}
                      className={`border-b-2 px-3.5 py-2 text-[12px] font-medium transition-colors ${
                        activeTab === id
                          ? "border-[var(--accent)] text-[var(--text-primary)]"
                          : "border-transparent text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                </div>
                <div className="font-mono text-[10.5px] text-[var(--text-muted)]">
                  {preview.sanitizedFolderName}/
                </div>
              </div>

              {activeTab === "chunks" && (
                <div className="flex min-h-0 flex-1 overflow-hidden">
                  {/* Chunk list */}
                  <div className="w-[260px] shrink-0 overflow-y-auto border-r border-[var(--border-color)] bg-[var(--bg-sidebar)]/40 divide-y divide-[var(--border-color)]">
                    {preview.chunks.map((c, idx) => (
                      <button
                        key={c.filename}
                        type="button"
                        onClick={() => setActiveChunkIndex(idx)}
                        className={`block w-full px-3 py-2.5 text-left transition-colors ${
                          idx === activeChunkIndex
                            ? "border-l-2 border-[var(--accent)] bg-[var(--bg-panel)]"
                            : "border-l-2 border-transparent hover:bg-[var(--bg-subtle)]"
                        }`}
                      >
                        <div className="flex items-center justify-between gap-2">
                          <span className="truncate font-mono text-[11px] font-semibold text-[var(--text-primary)]">
                            {c.filename}
                          </span>
                          <span className="font-mono text-[10.5px] text-[var(--text-muted)]">
                            {formatNumber(c.tokenCount)}
                          </span>
                        </div>
                        <div className="mt-0.5 truncate text-[11px] text-[var(--text-secondary)]">
                          {c.title}
                        </div>
                        <div className="mt-1 flex flex-wrap gap-1">
                          {c.oversized && <StatusBadge status="oversized" />}
                          {c.repeatedTableHeader && (
                            <StatusBadge status="ok" label="hdr repeat" />
                          )}
                        </div>
                      </button>
                    ))}
                  </div>

                  {/* Selected chunk detail */}
                  <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
                    {activeChunk && (
                      <>
                        <div className="shrink-0 border-b border-[var(--border-color)] bg-[var(--bg-subtle)]/50 px-5 py-2.5">
                          <div className="flex items-center justify-between gap-3">
                            <div className="min-w-0">
                              <div className="truncate font-mono text-[12px] font-semibold text-[var(--text-primary)]">
                                chunks/{activeChunk.filename}
                              </div>
                              <div className="mt-0.5 truncate text-[11px] text-[var(--text-muted)]">
                                {activeChunk.headingPath.length > 0
                                  ? activeChunk.headingPath.join(" › ")
                                  : activeChunk.sourceFilename}
                              </div>
                            </div>
                            <div className="shrink-0 font-mono text-[11px] text-[var(--text-secondary)]">
                              {formatNumber(activeChunk.tokenCount)} tok · {formatNumber(activeChunk.wordCount)} words
                            </div>
                          </div>
                          {activeChunk.oversizeReason && (
                            <div className="mt-1.5 text-[11.5px] text-[var(--status-warn)]">
                              {activeChunk.oversizeReason}
                            </div>
                          )}
                        </div>
                        <div className="flex-1 overflow-y-auto px-6 py-5">
                          <MarkdownPreview content={activeChunk.content} assetUrls={assetUrls} />
                        </div>
                      </>
                    )}
                  </div>
                </div>
              )}

              {activeTab === "index" && (
                <div className="flex-1 overflow-y-auto px-7 py-5">
                  <MarkdownPreview content={preview.indexMarkdown} assetUrls={assetUrls} />
                </div>
              )}

              {activeTab === "assets" && (
                <div className="flex-1 overflow-y-auto p-6">
                  {(preview.assets?.length ?? 0) === 0 ? (
                    <div className="border border-dashed border-[var(--border-color)] p-8 text-center text-[12.5px] text-[var(--text-muted)]">
                      No visual assets included in this context pack. Enable &ldquo;Include visual assets&rdquo; when packaging documents that contain extracted images.
                    </div>
                  ) : (
                    <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
                      {(preview.assets ?? []).map((a) => (
                        <div
                          key={a.filename}
                          className="border border-[var(--border-color)] bg-[var(--bg-panel)] p-2.5 space-y-1.5"
                        >
                          {assetUrls[a.filename] ? (
                            <img
                              src={assetUrls[a.filename]}
                              alt={a.filename}
                              className="h-36 w-full object-contain border border-[var(--border-color)] bg-[var(--bg-subtle)]/40"
                            />
                          ) : (
                            <div className="flex h-36 items-center justify-center bg-[var(--bg-subtle)] font-mono text-[10.5px] text-[var(--text-muted)]">
                              {a.filename}
                            </div>
                          )}
                          <div className="font-mono text-[11px] font-semibold truncate text-[var(--text-primary)]">
                            assets/{a.filename}
                          </div>
                          <div className="font-mono text-[10px] text-[var(--text-muted)] truncate">
                            {a.width}×{a.height} · {a.origin}
                          </div>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              )}

              {activeTab === "manifest" && (
                <pre className="flex-1 overflow-auto bg-[var(--bg-panel)] p-5 font-mono text-[12px] leading-[1.55] text-[var(--text-primary)]">
                  {preview.manifestJson}
                </pre>
              )}
            </>
          )}
        </section>
      </div>
    </div>
  );
}

function MiniStat({ label, value, warn }: { label: string; value: string; warn?: boolean }) {
  return (
    <div className="px-4 py-2.5">
      <div className="text-[10px] font-semibold uppercase tracking-[0.06em] text-[var(--text-muted)]">
        {label}
      </div>
      <div
        className={`mt-0.5 font-mono text-[15px] font-semibold ${
          warn ? "text-[var(--status-warn)]" : "text-[var(--text-primary)]"
        }`}
      >
        {value}
      </div>
    </div>
  );
}
