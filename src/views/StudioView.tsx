import { useEffect, useMemo, useRef, useState } from "react";
import {
  Copy,
  Check,
  Save,
  Download,
  Undo2,
  Redo2,
  Search,
  Replace,
  ListTree,
  Package,
  AlertTriangle,
  FileCode2,
  ExternalLink,
  PanelRightOpen,
  PanelRightClose,
  RotateCw,
  FolderSymlink,
  Image as ImageIcon,
  FileText,
} from "lucide-react";
import type {
  ConvertedDocument,
  HeadingItem,
  MarkdownAnalysis,
  OcrEngineStatus,
  TokenizerMode,
} from "../lib/types";
import { api } from "../lib/tauri";
import { formatBytes, formatNumber } from "../lib/utils";
import { MarkdownPreview } from "../components/MarkdownPreview";
import { TokenStatsBar } from "../components/TokenStatsBar";
import { EmptyState } from "../components/EmptyState";
import { StatusBadge } from "../components/StatusBadge";

interface StudioViewProps {
  document: ConvertedDocument | null;
  tokenizer: TokenizerMode;
  ocrStatus: OcrEngineStatus | null;
  ocrLanguages: string[];
  onChangeTokenizer: (t: TokenizerMode) => void;
  onDocumentUpdated: (doc: ConvertedDocument) => void;
  onSendToPackager: (doc: ConvertedDocument) => void;
  onGoToConverter: () => void;
  onRevealPath: (path: string) => void;
  onNotify: (msg: string, tone?: "ok" | "warn" | "err") => void;
}

export function StudioView({
  document: doc,
  tokenizer,
  ocrStatus,
  ocrLanguages,
  onChangeTokenizer,
  onDocumentUpdated,
  onSendToPackager,
  onGoToConverter,
  onRevealPath,
  onNotify,
}: StudioViewProps) {
  const [draft, setDraft] = useState(doc?.markdown ?? "");
  const [undoStack, setUndoStack] = useState<string[]>([]);
  const [redoStack, setRedoStack] = useState<string[]>([]);
  const [analysis, setAnalysis] = useState<MarkdownAnalysis | null>(null);
  const [showOutline, setShowOutline] = useState(true);
  const [showInspector, setShowInspector] = useState(false);
  const [inspectorTab, setInspectorTab] = useState<"report" | "assets" | "pages">("report");
  const [showSearch, setShowSearch] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [replaceText, setReplaceText] = useState("");
  const [copied, setCopied] = useState(false);
  const [saving, setSaving] = useState(false);
  const [retryingPage, setRetryingPage] = useState<number | null>(null);
  const [assetUrls, setAssetUrls] = useState<Record<string, string>>({});
  const editorRef = useRef<HTMLTextAreaElement | null>(null);

  useEffect(() => {
    setDraft(doc?.markdown ?? "");
    setUndoStack([]);
    setRedoStack([]);
    setAnalysis(null);
    if (doc && ((doc.assets?.length ?? 0) > 0 || (doc.conversionReport?.ocrPages ?? 0) > 0)) {
      setShowInspector(true);
    }
  }, [doc?.id]);

  // Load secure base64 data URLs for document assets via validated IPC
  useEffect(() => {
    let cancelled = false;
    setAssetUrls({});
    if (!doc || !doc.assets || doc.assets.length === 0) return;

    (async () => {
      const next: Record<string, string> = {};
      for (const a of doc.assets ?? []) {
        try {
          const url = await api.getDocumentAssetDataUrl(doc.id, a.filename);
          if (!cancelled) next[a.filename] = url;
        } catch {
          // Missing asset handled gracefully by fallback badge in preview
        }
      }
      if (!cancelled) setAssetUrls(next);
    })();

    return () => {
      cancelled = true;
    };
  }, [doc?.id, doc?.assets?.length]);

  // Debounced live token & heading analysis via Rust backend
  useEffect(() => {
    if (!doc) return;
    const handle = window.setTimeout(async () => {
      try {
        const res = await api.analyzeMarkdown(draft, doc.rawMarkdown, tokenizer);
        setAnalysis(res);
      } catch {
        // Ignore transient analysis failures
      }
    }, 220);
    return () => window.clearTimeout(handle);
  }, [draft, doc?.id, doc?.rawMarkdown, tokenizer]);

  const dirty = doc ? draft !== doc.markdown : false;

  const updateDraft = (next: string) => {
    setUndoStack((prev) => [...prev.slice(-49), draft]);
    setRedoStack([]);
    setDraft(next);
  };

  const handleUndo = () => {
    if (undoStack.length === 0) return;
    const prev = undoStack[undoStack.length - 1];
    setUndoStack((s) => s.slice(0, -1));
    setRedoStack((r) => [...r, draft]);
    setDraft(prev);
  };

  const handleRedo = () => {
    if (redoStack.length === 0) return;
    const next = redoStack[redoStack.length - 1];
    setRedoStack((r) => r.slice(0, -1));
    setUndoStack((u) => [...u, draft]);
    setDraft(next);
  };

  const handleResetToRaw = () => {
    if (!doc) return;
    updateDraft(doc.rawMarkdown);
    onNotify("Restored raw extracted Markdown (reversible via Undo).", "ok");
  };

  const handleSave = async () => {
    if (!doc) return;
    setSaving(true);
    try {
      const updated = await api.saveDocumentMarkdown(doc.id, draft, tokenizer);
      onDocumentUpdated(updated);
      onNotify("Saved Markdown changes locally (original file untouched).", "ok");
    } catch (e) {
      onNotify(`Save failed: ${String(e)}`, "err");
    } finally {
      setSaving(false);
    }
  };

  const handleExport = async () => {
    if (!doc) return;
    const stem = doc.filename.replace(/\.[^.]+$/, "");
    const target = await api.pickSaveMarkdown(`${stem}.md`);
    if (!target) return;
    try {
      await api.exportMarkdownFile(target, draft);
      onNotify(`Exported Markdown to ${target}`, "ok");
    } catch (e) {
      onNotify(`Export failed: ${String(e)}`, "err");
    }
  };

  const handleOpenSource = async () => {
    if (!doc) return;
    try {
      await api.openSourceDocument(doc.sourcePath);
    } catch (e) {
      onNotify(`Could not open original file: ${String(e)}`, "err");
    }
  };

  const handleRetryPageOcr = async (page: number) => {
    if (!doc) return;
    if (!ocrStatus?.available) {
      onNotify("Local OCR engine (Tesseract) is not available.", "warn");
      return;
    }
    setRetryingPage(page);
    try {
      const langs = ocrLanguages.length > 0 ? ocrLanguages : ["eng"];
      const updated = await api.retryPdfPageOcr(doc.id, page, langs, "balanced", tokenizer);
      setDraft(updated.markdown);
      onDocumentUpdated(updated);
      onNotify(`Completed local OCR retry for page ${page}.`, "ok");
    } catch (e) {
      onNotify(`OCR retry failed on page ${page}: ${String(e)}`, "err");
    } finally {
      setRetryingPage(null);
    }
  };

  const handleCopy = async () => {
    await api.copyText(draft);
    setCopied(true);
    onNotify("Copied Markdown to clipboard.", "ok");
    window.setTimeout(() => setCopied(false), 1800);
  };

  const matchCount = useMemo(() => {
    if (!searchQuery) return 0;
    const hay = draft.toLowerCase();
    const needle = searchQuery.toLowerCase();
    let count = 0;
    let idx = 0;
    while ((idx = hay.indexOf(needle, idx)) !== -1) {
      count += 1;
      idx += needle.length;
    }
    return count;
  }, [draft, searchQuery]);

  const handleFindNext = () => {
    const el = editorRef.current;
    if (!el || !searchQuery) return;
    const start = el.selectionEnd ?? 0;
    const lower = draft.toLowerCase();
    const needle = searchQuery.toLowerCase();
    let pos = lower.indexOf(needle, start);
    if (pos === -1) pos = lower.indexOf(needle, 0);
    if (pos !== -1) {
      el.focus();
      el.setSelectionRange(pos, pos + searchQuery.length);
    }
  };

  const handleReplaceAll = () => {
    if (!searchQuery) return;
    const re = new RegExp(searchQuery.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "gi");
    const next = draft.replace(re, replaceText);
    if (next !== draft) {
      updateDraft(next);
      onNotify(`Replaced ${matchCount} occurrence(s).`, "ok");
    }
  };

  const jumpToText = (needle: string) => {
    const el = editorRef.current;
    if (!el) return;
    const pos = draft.indexOf(needle);
    if (pos !== -1) {
      el.focus();
      el.setSelectionRange(pos, pos + needle.length);
      const ratio = pos / Math.max(1, draft.length);
      el.scrollTop = Math.max(0, ratio * el.scrollHeight - 60);
    }
  };

  const jumpToHeading = (heading: HeadingItem) => {
    const el = editorRef.current;
    if (!el) return;
    const lines = draft.split("\n");
    let offset = 0;
    for (let i = 0; i < Math.min(heading.line - 1, lines.length); i++) {
      offset += lines[i].length + 1;
    }
    el.focus();
    el.setSelectionRange(offset, offset + (lines[heading.line - 1]?.length ?? 0));
    const ratio = heading.line / Math.max(1, lines.length);
    el.scrollTop = Math.max(0, ratio * el.scrollHeight - 60);
  };

  if (!doc) {
    return (
      <div className="flex h-full flex-col">
        <header className="border-b border-[var(--border-color)] bg-[var(--bg-panel)] px-6 py-4">
          <h1 className="text-[18px] font-semibold tracking-tight">Markdown Studio</h1>
          <p className="mt-0.5 text-[12.5px] text-[var(--text-muted)]">
            Split-screen editor with live preview, OCR indicators, asset inspector, and token analysis.
          </p>
        </header>
        <div className="p-6">
          <EmptyState
            icon={FileCode2}
            title="No document loaded"
            description="Convert a document in the Batch Converter or open one from History to inspect and edit its Markdown."
            action={
              <button
                type="button"
                onClick={onGoToConverter}
                className="bg-[var(--accent)] px-3.5 py-1.5 text-[12px] font-medium text-[var(--accent-ink)]"
              >
                Go to Converter
              </button>
            }
          />
        </div>
      </div>
    );
  }

  const activeTokens = analysis?.tokens ?? doc.tokens;
  const headings = analysis?.headings ?? doc.headings;
  const assets = doc.assets ?? [];
  const report = doc.conversionReport;
  const pages = doc.pdfInspection?.pages ?? [];

  return (
    <div className="flex h-full flex-col overflow-hidden">
      {/* Header toolbar */}
      <header className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-[var(--border-color)] bg-[var(--bg-panel)] px-5 py-2.5">
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            <h1 className="truncate text-[14.5px] font-semibold text-[var(--text-primary)]">
              {doc.filename}
            </h1>
            <StatusBadge status={doc.format} />
            <StatusBadge status="ok" label={doc.profile} />
            {doc.pdfInspection?.ocrPerformed && (
              <StatusBadge status="processing" label="OCR" />
            )}
            {dirty && <StatusBadge status="warning" label="Unsaved" />}
          </div>
          <div className="mt-0.5 font-mono text-[10.5px] text-[var(--text-muted)]">
            {doc.engineName} {doc.engineVersion}
            {doc.pageReferences.length > 0 && ` · ${doc.pageReferences.length} page/slide refs`}
            {assets.length > 0 && ` · ${assets.length} asset(s)`}
            {doc.pdfInspection && ` · PDF: ${doc.pdfInspection.pdfType}`}
          </div>
        </div>

        <div className="flex items-center gap-1.5">
          <select
            value={tokenizer}
            onChange={(e) => onChangeTokenizer(e.target.value as TokenizerMode)}
            className="border border-[var(--border-color)] bg-[var(--bg-panel)] px-2 py-1 font-mono text-[11px] text-[var(--text-primary)]"
          >
            <option value="cl100k_base">cl100k_base</option>
            <option value="o200k_base">o200k_base</option>
            <option value="approximate">approximate</option>
          </select>
          <button
            type="button"
            onClick={handleOpenSource}
            className="inline-flex items-center gap-1 border border-[var(--border-color)] px-2 py-1 text-[11.5px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
            title="Open original source document"
          >
            <ExternalLink className="h-3.5 w-3.5" />
            Source
          </button>
          <button
            type="button"
            onClick={() => setShowOutline((v) => !v)}
            className={`border px-2 py-1 text-[11.5px] ${
              showOutline
                ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]"
                : "border-[var(--border-color)] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
            }`}
            title="Toggle Outline"
          >
            <ListTree className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={() => setShowInspector((v) => !v)}
            className={`border px-2 py-1 text-[11.5px] ${
              showInspector
                ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]"
                : "border-[var(--border-color)] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
            }`}
            title="Toggle Report & Visual Assets Inspector"
          >
            {showInspector ? (
              <PanelRightClose className="h-3.5 w-3.5" />
            ) : (
              <PanelRightOpen className="h-3.5 w-3.5" />
            )}
          </button>
          <button
            type="button"
            onClick={() => setShowSearch((v) => !v)}
            className={`border px-2 py-1 text-[11.5px] ${
              showSearch
                ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]"
                : "border-[var(--border-color)] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
            }`}
            title="Find & Replace"
          >
            <Search className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={handleUndo}
            disabled={undoStack.length === 0}
            className="border border-[var(--border-color)] p-1.5 text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] disabled:opacity-35"
            title="Undo"
          >
            <Undo2 className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={handleRedo}
            disabled={redoStack.length === 0}
            className="border border-[var(--border-color)] p-1.5 text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] disabled:opacity-35"
            title="Redo"
          >
            <Redo2 className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={handleResetToRaw}
            className="border border-[var(--border-color)] px-2 py-1 text-[11.5px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
            title="Restore raw extracted Markdown"
          >
            Raw
          </button>
          <button
            type="button"
            onClick={handleCopy}
            className="inline-flex items-center gap-1 border border-[var(--border-color)] px-2.5 py-1 text-[11.5px] font-medium text-[var(--text-primary)] hover:bg-[var(--bg-subtle)]"
          >
            {copied ? <Check className="h-3.5 w-3.5 text-[var(--status-ok)]" /> : <Copy className="h-3.5 w-3.5" />}
            Copy
          </button>
          <button
            type="button"
            onClick={handleExport}
            className="inline-flex items-center gap-1 border border-[var(--border-color)] px-2.5 py-1 text-[11.5px] font-medium text-[var(--text-primary)] hover:bg-[var(--bg-subtle)]"
          >
            <Download className="h-3.5 w-3.5" />
            Export
          </button>
          <button
            type="button"
            onClick={() => onSendToPackager(doc)}
            className="inline-flex items-center gap-1 border border-[var(--accent)] px-2.5 py-1 text-[11.5px] font-medium text-[var(--accent)] hover:bg-[var(--accent-soft)]"
          >
            <Package className="h-3.5 w-3.5" />
            Pack
          </button>
          <button
            type="button"
            onClick={handleSave}
            disabled={saving}
            className="inline-flex items-center gap-1 bg-[var(--accent)] px-3 py-1 text-[11.5px] font-medium text-[var(--accent-ink)] hover:bg-[var(--accent-hover)] disabled:opacity-50"
          >
            <Save className="h-3.5 w-3.5" />
            Save
          </button>
        </div>
      </header>

      {/* Conversion warnings strip */}
      {(doc.warnings.length > 0 || analysis?.hasUnclosedFence) && (
        <div className="flex shrink-0 flex-wrap items-center gap-x-4 gap-y-1 border-b border-[var(--border-color)] bg-[var(--status-warn-bg)] px-5 py-1.5 text-[11.5px] text-[var(--status-warn)]">
          {analysis?.hasUnclosedFence && (
            <span className="inline-flex items-center gap-1 font-medium">
              <AlertTriangle className="h-3.5 w-3.5" />
              Unclosed fenced code block detected in editor.
            </span>
          )}
          {doc.warnings.map((w, i) => (
            <span key={`${w.code}-${i}`} className="inline-flex items-center gap-1">
              <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
              {w.message}
            </span>
          ))}
        </div>
      )}

      {/* Find & Replace bar */}
      {showSearch && (
        <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-[var(--border-color)] bg-[var(--bg-sidebar)] px-5 py-2 text-[12px]">
          <input
            type="text"
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            placeholder="Find..."
            className="w-48 border border-[var(--border-color)] bg-[var(--bg-panel)] px-2 py-1 text-[12px] text-[var(--text-primary)]"
          />
          <input
            type="text"
            value={replaceText}
            onChange={(e) => setReplaceText(e.target.value)}
            placeholder="Replace with..."
            className="w-48 border border-[var(--border-color)] bg-[var(--bg-panel)] px-2 py-1 text-[12px] text-[var(--text-primary)]"
          />
          <button
            type="button"
            onClick={handleFindNext}
            className="border border-[var(--border-color)] bg-[var(--bg-panel)] px-2.5 py-1 hover:bg-[var(--bg-subtle)]"
          >
            Find Next
          </button>
          <button
            type="button"
            onClick={handleReplaceAll}
            className="inline-flex items-center gap-1 border border-[var(--border-color)] bg-[var(--bg-panel)] px-2.5 py-1 hover:bg-[var(--bg-subtle)]"
          >
            <Replace className="h-3 w-3" />
            Replace All
          </button>
          <span className="font-mono text-[11px] text-[var(--text-muted)]">
            {searchQuery ? `${matchCount} matches` : ""}
          </span>
        </div>
      )}

      {/* Split-screen workspace */}
      <div className="flex min-h-0 flex-1 overflow-hidden">
        {/* Heading outline */}
        {showOutline && (
          <aside className="flex w-[195px] shrink-0 flex-col border-r border-[var(--border-color)] bg-[var(--bg-sidebar)]">
            <div className="border-b border-[var(--border-color)] px-3 py-2 text-[10px] font-semibold uppercase tracking-[0.07em] text-[var(--text-muted)]">
              Outline ({headings.length})
            </div>
            <div className="flex-1 overflow-y-auto py-1.5">
              {headings.length === 0 ? (
                <div className="px-3 py-4 text-[11.5px] text-[var(--text-muted)]">
                  No headings detected.
                </div>
              ) : (
                headings.map((h, i) => (
                  <button
                    key={`${h.line}-${i}`}
                    type="button"
                    onClick={() => jumpToHeading(h)}
                    style={{ paddingLeft: `${8 + (h.level - 1) * 10}px` }}
                    className="block w-full truncate py-1 pr-2 text-left text-[11.5px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)]"
                    title={`L${h.line}: ${h.text}`}
                  >
                    <span className="mr-1 font-mono text-[9.5px] text-[var(--text-muted)]">
                      H{h.level}
                    </span>
                    {h.text}
                  </button>
                ))
              )}
            </div>
          </aside>
        )}

        {/* LEFT: Editable Markdown source */}
        <section className="flex min-w-0 flex-1 flex-col border-r border-[var(--border-color)] bg-[var(--bg-panel)]">
          <div className="flex shrink-0 items-center justify-between border-b border-[var(--border-color)] bg-[var(--bg-subtle)]/60 px-4 py-1.5 text-[10px] font-semibold uppercase tracking-[0.07em] text-[var(--text-muted)]">
            <span>Markdown Source</span>
            <span className="font-mono">{draft.split("\n").length} lines</span>
          </div>
          <textarea
            ref={editorRef}
            value={draft}
            onChange={(e) => updateDraft(e.target.value)}
            spellCheck={false}
            className="flex-1 resize-none border-0 bg-[var(--bg-panel)] p-4 font-mono text-[12.5px] leading-[1.6] text-[var(--text-primary)] outline-none"
          />
        </section>

        {/* RIGHT: Rendered preview */}
        <section className="flex min-w-0 flex-1 flex-col bg-[var(--bg-panel)]">
          <div className="flex shrink-0 items-center justify-between border-b border-[var(--border-color)] bg-[var(--bg-subtle)]/60 px-4 py-1.5 text-[10px] font-semibold uppercase tracking-[0.07em] text-[var(--text-muted)]">
            <span>Rendered Preview</span>
            <span>GFM · Sanitized · Assets</span>
          </div>
          <div className="flex-1 overflow-y-auto px-7 py-5">
            <MarkdownPreview content={draft} assetUrls={assetUrls} />
          </div>
        </section>

        {/* Optional RIGHT Inspector Panel: Report / Assets / Pages */}
        {showInspector && (
          <aside className="flex w-[300px] shrink-0 flex-col border-l border-[var(--border-color)] bg-[var(--bg-sidebar)] overflow-hidden">
            <div className="flex shrink-0 border-b border-[var(--border-color)] bg-[var(--bg-panel)] text-[11px] font-medium">
              {(
                [
                  ["report", "Report"],
                  ["assets", `Assets (${assets.length})`],
                  ["pages", `Pages (${pages.length})`],
                ] as const
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  onClick={() => setInspectorTab(id)}
                  className={`flex-1 border-b-2 py-2 transition-colors ${
                    inspectorTab === id
                      ? "border-[var(--accent)] text-[var(--text-primary)]"
                      : "border-transparent text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>

            <div className="flex-1 overflow-y-auto p-3 text-[12px]">
              {inspectorTab === "report" && (
                <div className="space-y-3">
                  <div className="divide-y divide-[var(--border-color)] border border-[var(--border-color)] bg-[var(--bg-panel)]">
                    <ReportRow label="Total Pages" value={String(report?.totalPages ?? pages.length)} />
                    <ReportRow label="Native Text Pages" value={String(report?.nativeTextPages ?? 0)} />
                    <ReportRow label="OCR Pages" value={String(report?.ocrPages ?? 0)} />
                    <ReportRow label="Unrecoverable Pages" value={String(report?.unrecoverablePages ?? 0)} />
                    <ReportRow label="Extracted Images" value={String(report?.extractedImagesCount ?? assets.length)} />
                    <ReportRow label="Image References" value={String(report?.imageReferencesCount ?? 0)} />
                    <ReportRow
                      label="OCR Engine"
                      value={report?.ocrEngine ?? "None (native only)"}
                    />
                    <ReportRow
                      label="OCR Languages"
                      value={
                        report && report.ocrLanguagesUsed.length > 0
                          ? report.ocrLanguagesUsed.join(", ")
                          : "—"
                      }
                    />
                    <ReportRow
                      label="Avg OCR Confidence"
                      value={
                        report?.averageOcrConfidence != null
                          ? `${report.averageOcrConfidence.toFixed(1)}%`
                          : "—"
                      }
                    />
                    <ReportRow
                      label="OCR Time"
                      value={report && report.ocrDurationMs > 0 ? `${report.ocrDurationMs} ms` : "—"}
                    />
                    <ReportRow label="Warnings" value={String(doc.warnings.length)} />
                    <ReportRow label="Markdown Size" value={formatBytes(draft.length)} />
                    <ReportRow label="Est. Tokens" value={formatNumber(activeTokens.finalTokens)} />
                  </div>
                </div>
              )}

              {inspectorTab === "assets" && (
                <div className="space-y-2.5">
                  {assets.length === 0 ? (
                    <div className="border border-dashed border-[var(--border-color)] bg-[var(--bg-panel)] p-4 text-center text-[11.5px] text-[var(--text-muted)]">
                      <ImageIcon className="mx-auto mb-1.5 h-5 w-5 opacity-60" />
                      No visual assets extracted for this document.
                      <div className="mt-1">Choose Text + Images or Full Visual mode during conversion.</div>
                    </div>
                  ) : (
                    assets.map((a) => (
                      <div
                        key={a.id}
                        className="border border-[var(--border-color)] bg-[var(--bg-panel)] p-2 space-y-1.5"
                      >
                        {assetUrls[a.filename] ? (
                          <img
                            src={assetUrls[a.filename]}
                            alt={a.filename}
                            className="max-h-32 w-full object-contain border border-[var(--border-color)] bg-[var(--bg-subtle)]/40"
                          />
                        ) : (
                          <div className="flex h-20 items-center justify-center bg-[var(--bg-subtle)] font-mono text-[10px] text-[var(--text-muted)]">
                            {a.filename}
                          </div>
                        )}
                        <div className="flex items-center justify-between gap-2">
                          <span className="truncate font-mono text-[11px] font-semibold text-[var(--text-primary)]">
                            {a.filename}
                          </span>
                          <span className="font-mono text-[10px] text-[var(--text-muted)]">
                            {a.width}×{a.height}
                          </span>
                        </div>
                        <div className="text-[10.5px] text-[var(--text-muted)] truncate" title={a.origin}>
                          {a.origin} · {formatBytes(a.sizeBytes)}
                        </div>
                        {a.ocrConfidence != null && (
                          <div className="font-mono text-[10px] text-[var(--accent)]">
                            OCR confidence: {a.ocrConfidence.toFixed(1)}%
                          </div>
                        )}
                        <div className="flex items-center gap-1 pt-0.5">
                          <button
                            type="button"
                            onClick={() => jumpToText(`assets/${a.filename}`)}
                            className="flex-1 border border-[var(--border-color)] py-1 text-[10.5px] hover:bg-[var(--bg-subtle)]"
                          >
                            Find Ref
                          </button>
                          <button
                            type="button"
                            onClick={() => onRevealPath(a.absolutePath)}
                            className="border border-[var(--border-color)] p-1 text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
                            title="Reveal image file"
                          >
                            <FolderSymlink className="h-3 w-3" />
                          </button>
                        </div>
                      </div>
                    ))
                  )}
                </div>
              )}

              {inspectorTab === "pages" && (
                <div className="space-y-2">
                  {pages.length === 0 ? (
                    <div className="border border-dashed border-[var(--border-color)] bg-[var(--bg-panel)] p-4 text-center text-[11.5px] text-[var(--text-muted)]">
                      <FileText className="mx-auto mb-1.5 h-5 w-5 opacity-60" />
                      Per-page classification is available for PDF documents.
                    </div>
                  ) : (
                    pages.map((pg) => (
                      <div
                        key={pg.page}
                        className="border border-[var(--border-color)] bg-[var(--bg-panel)] p-2.5 space-y-1.5"
                      >
                        <div className="flex items-center justify-between gap-2">
                          <button
                            type="button"
                            onClick={() => jumpToText(`<!-- page ${pg.page} -->`)}
                            className="font-mono text-[11.5px] font-semibold text-[var(--accent)] hover:underline"
                          >
                            Page {pg.page}
                          </button>
                          <StatusBadge
                            status={
                              pg.ocrApplied
                                ? "completed"
                                : pg.needsOcr
                                  ? "warning"
                                  : "ok"
                            }
                            label={pg.ocrApplied ? "ocr" : pg.classification}
                          />
                        </div>
                        <div className="flex flex-wrap gap-x-3 gap-y-0.5 font-mono text-[10px] text-[var(--text-muted)]">
                          <span>{pg.charCount} native chars</span>
                          {(pg.imageCount ?? 0) > 0 && <span>{pg.imageCount} img</span>}
                          {pg.ocrConfidence != null && (
                            <span className="text-[var(--accent)]">
                              {pg.ocrConfidence.toFixed(1)}% conf
                            </span>
                          )}
                        </div>
                        <button
                          type="button"
                          disabled={retryingPage !== null || !ocrStatus?.available}
                          onClick={() => handleRetryPageOcr(pg.page)}
                          className="inline-flex w-full items-center justify-center gap-1 border border-[var(--border-color)] py-1 text-[10.5px] font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] disabled:opacity-45"
                        >
                          <RotateCw
                            className={`h-3 w-3 ${retryingPage === pg.page ? "animate-spin" : ""}`}
                          />
                          {retryingPage === pg.page ? "Running OCR..." : "Retry Page OCR"}
                        </button>
                      </div>
                    ))
                  )}
                </div>
              )}
            </div>
          </aside>
        )}
      </div>

      {/* Bottom stats bar */}
      <footer className="shrink-0 border-t border-[var(--border-color)] bg-[var(--bg-sidebar)] px-5 py-2">
        <TokenStatsBar tokens={activeTokens} compact />
      </footer>
    </div>
  );
}

function ReportRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-center justify-between gap-2 px-2.5 py-1.5 text-[11.5px]">
      <span className="text-[var(--text-muted)]">{label}</span>
      <span className="font-mono font-medium text-[var(--text-primary)] text-right truncate max-w-[140px]" title={value}>
        {value}
      </span>
    </div>
  );
}
