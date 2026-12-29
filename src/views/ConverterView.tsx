import {
  FileUp,
  FolderOpen,
  Play,
  Square,
  RotateCcw,
  Trash2,
  FolderOutput,
  FileCode2,
  Package,
  AlertTriangle,
  CheckCircle2,
  XCircle,
  Loader2,
  FolderSymlink,
  ScanText,
  Image as ImageIcon,
} from "lucide-react";
import type {
  ConversionProfile,
  ConvertedDocument,
  OcrEngineStatus,
  OcrOptions,
  PdfOcrStrategy,
  QueuedFileInfo,
  TokenizerMode,
  VisualMode,
} from "../lib/types";
import { formatBytes, formatNumber, truncateMiddle } from "../lib/utils";
import { StatusBadge } from "../components/StatusBadge";
import { EmptyState } from "../components/EmptyState";

export interface QueueRow {
  info: QueuedFileInfo;
  status: "queued" | "processing" | "completed" | "failed" | "cancelled";
  document?: ConvertedDocument;
  error?: string;
}

interface ConverterViewProps {
  rows: QueueRow[];
  outputDir: string;
  profile: ConversionProfile;
  tokenizer: TokenizerMode;
  visualMode: VisualMode;
  ocrOptions: OcrOptions;
  ocrStatus: OcrEngineStatus | null;
  manualPagesText: string;
  writeIndividualFiles: boolean;
  isConverting: boolean;
  isDragging: boolean;
  progressCurrent: number;
  progressTotal: number;
  onChangeOutputDir: (dir: string) => void;
  onPickOutputDir: () => void;
  onChangeProfile: (p: ConversionProfile) => void;
  onChangeTokenizer: (t: TokenizerMode) => void;
  onChangeVisualMode: (m: VisualMode) => void;
  onChangeOcrOptions: (next: OcrOptions) => void;
  onChangeManualPagesText: (val: string) => void;
  onToggleWriteFiles: (val: boolean) => void;
  onAddFiles: () => void;
  onAddFolder: () => void;
  onStartConvert: () => void;
  onCancelConvert: () => void;
  onRetryFailed: () => void;
  onRemoveRow: (path: string) => void;
  onClearQueue: () => void;
  onOpenInStudio: (doc: ConvertedDocument) => void;
  onSendToPackager: (docs: ConvertedDocument[]) => void;
  onRevealPath: (path: string) => void;
}

export function ConverterView({
  rows,
  outputDir,
  profile,
  tokenizer,
  visualMode,
  ocrOptions,
  ocrStatus,
  manualPagesText,
  writeIndividualFiles,
  isConverting,
  isDragging,
  progressCurrent,
  progressTotal,
  onPickOutputDir,
  onChangeProfile,
  onChangeTokenizer,
  onChangeVisualMode,
  onChangeOcrOptions,
  onChangeManualPagesText,
  onToggleWriteFiles,
  onAddFiles,
  onAddFolder,
  onStartConvert,
  onCancelConvert,
  onRetryFailed,
  onRemoveRow,
  onClearQueue,
  onOpenInStudio,
  onSendToPackager,
  onRevealPath,
}: ConverterViewProps) {
  const queuedCount = rows.filter((r) => r.status === "queued" || r.status === "cancelled").length;
  const failedCount = rows.filter((r) => r.status === "failed").length;
  const completedDocs = rows
    .filter((r) => r.status === "completed" && r.document)
    .map((r) => r.document as ConvertedDocument);
  const progressPct =
    progressTotal > 0 ? Math.min(100, Math.round((progressCurrent / progressTotal) * 100)) : 0;

  const installedLangs = ocrStatus?.installedLanguages ?? [];
  const ocrAvailable = !!ocrStatus?.available && installedLangs.length > 0;

  const toggleLanguage = (code: string) => {
    const exists = ocrOptions.languages.includes(code);
    let next = exists
      ? ocrOptions.languages.filter((c) => c !== code)
      : [...ocrOptions.languages, code];
    if (next.length === 0) next = [code];
    onChangeOcrOptions({ ...ocrOptions, languages: next });
  };

  return (
    <div className="flex h-full flex-col overflow-hidden">
      {/* Header */}
      <header className="flex shrink-0 items-center justify-between border-b border-[var(--border-color)] bg-[var(--bg-panel)] px-6 py-4">
        <div>
          <h1 className="text-[18px] font-semibold tracking-tight text-[var(--text-primary)]">
            Batch Converter
          </h1>
          <p className="mt-0.5 text-[12.5px] text-[var(--text-muted)]">
            Queue documents or images, choose conversion profile, visual mode, and optional local OCR.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onAddFolder}
            disabled={isConverting}
            className="inline-flex items-center gap-1.5 border border-[var(--border-color)] bg-[var(--bg-panel)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-primary)] hover:bg-[var(--bg-subtle)] disabled:opacity-50"
          >
            <FolderOpen className="h-3.5 w-3.5" strokeWidth={1.75} />
            Import Folder
          </button>
          <button
            type="button"
            onClick={onAddFiles}
            disabled={isConverting}
            className="inline-flex items-center gap-1.5 border border-[var(--border-color)] bg-[var(--bg-panel)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-primary)] hover:bg-[var(--bg-subtle)] disabled:opacity-50"
          >
            <FileUp className="h-3.5 w-3.5" strokeWidth={1.75} />
            Add Files
          </button>
          {isConverting ? (
            <button
              type="button"
              onClick={onCancelConvert}
              className="inline-flex items-center gap-1.5 bg-[var(--status-err)] px-3.5 py-1.5 text-[12px] font-medium text-white hover:opacity-90"
            >
              <Square className="h-3.5 w-3.5 fill-current" />
              Cancel
            </button>
          ) : (
            <button
              type="button"
              onClick={onStartConvert}
              disabled={rows.length === 0 || (queuedCount === 0 && failedCount === 0)}
              className="inline-flex items-center gap-1.5 bg-[var(--accent)] px-3.5 py-1.5 text-[12px] font-medium text-[var(--accent-ink)] hover:bg-[var(--accent-hover)] disabled:opacity-45"
            >
              <Play className="h-3.5 w-3.5 fill-current" />
              Convert {queuedCount > 0 ? `(${queuedCount})` : "Queue"}
            </button>
          )}
        </div>
      </header>

      {/* Primary configuration strip */}
      <div className="grid shrink-0 grid-cols-1 gap-3 border-b border-[var(--border-color)] bg-[var(--bg-sidebar)] px-6 py-3 lg:grid-cols-12 lg:items-end">
        <div className="lg:col-span-5">
          <label className="mb-1 block text-[10px] font-semibold uppercase tracking-[0.06em] text-[var(--text-muted)]">
            Output Folder
          </label>
          <div className="flex">
            <input
              type="text"
              readOnly
              value={outputDir}
              placeholder="Select output directory..."
              className="min-w-0 flex-1 border border-[var(--border-color)] bg-[var(--bg-panel)] px-2.5 py-1.5 font-mono text-[11.5px] text-[var(--text-primary)]"
            />
            <button
              type="button"
              onClick={onPickOutputDir}
              className="inline-flex shrink-0 items-center gap-1 border border-l-0 border-[var(--border-color)] bg-[var(--bg-panel)] px-2.5 py-1.5 text-[12px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)]"
            >
              <FolderOutput className="h-3.5 w-3.5" />
              Browse
            </button>
          </div>
        </div>

        <div className="lg:col-span-3">
          <label className="mb-1 block text-[10px] font-semibold uppercase tracking-[0.06em] text-[var(--text-muted)]">
            Conversion Profile
          </label>
          <div className="grid grid-cols-3 border border-[var(--border-color)] bg-[var(--bg-panel)]">
            {(["faithful", "clean", "ai-ready"] as ConversionProfile[]).map((p) => (
              <button
                key={p}
                type="button"
                disabled={isConverting}
                onClick={() => onChangeProfile(p)}
                className={`py-1.5 text-[11.5px] font-medium capitalize transition-colors ${
                  profile === p
                    ? "bg-[var(--accent)] text-[var(--accent-ink)]"
                    : "text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
                }`}
              >
                {p === "ai-ready" ? "AI-Ready" : p}
              </button>
            ))}
          </div>
        </div>

        <div className="lg:col-span-2">
          <label className="mb-1 block text-[10px] font-semibold uppercase tracking-[0.06em] text-[var(--text-muted)]">
            Tokenizer
          </label>
          <select
            value={tokenizer}
            disabled={isConverting}
            onChange={(e) => onChangeTokenizer(e.target.value as TokenizerMode)}
            className="w-full border border-[var(--border-color)] bg-[var(--bg-panel)] px-2 py-1.5 font-mono text-[11.5px] text-[var(--text-primary)]"
          >
            <option value="cl100k_base">cl100k_base</option>
            <option value="o200k_base">o200k_base</option>
            <option value="approximate">approximate</option>
          </select>
        </div>

        <div className="flex items-center justify-between lg:col-span-2 lg:justify-end">
          <label className="inline-flex items-center gap-2 text-[12px] text-[var(--text-secondary)] cursor-pointer select-none">
            <input
              type="checkbox"
              checked={writeIndividualFiles}
              onChange={(e) => onToggleWriteFiles(e.target.checked)}
              className="accent-[var(--accent)]"
            />
            Write .md files
          </label>
        </div>
      </div>

      {/* Visual Preservation & Local OCR strip */}
      <div className="flex shrink-0 flex-wrap items-center gap-x-5 gap-y-2 border-b border-[var(--border-color)] bg-[var(--bg-panel)] px-6 py-2.5 text-[12px]">
        {/* Visual mode */}
        <div className="flex items-center gap-2">
          <span className="inline-flex items-center gap-1 text-[10px] font-semibold uppercase tracking-[0.06em] text-[var(--text-muted)]">
            <ImageIcon className="h-3.5 w-3.5" />
            Visuals
          </span>
          <div className="inline-flex border border-[var(--border-color)] bg-[var(--bg-sidebar)]">
            {(
              [
                ["text-only", "Text Only"],
                ["text-and-images", "Text + Images"],
                ["full-visual", "Full Visual"],
              ] as const
            ).map(([val, label]) => (
              <button
                key={val}
                type="button"
                disabled={isConverting}
                onClick={() => onChangeVisualMode(val)}
                className={`px-2.5 py-1 text-[11px] font-medium transition-colors ${
                  visualMode === val
                    ? "bg-[var(--accent)] text-[var(--accent-ink)]"
                    : "text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
                }`}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        {/* Local OCR toggle */}
        <div className="flex items-center gap-3 border-l border-[var(--border-color)] pl-4">
          <label
            className={`inline-flex items-center gap-1.5 font-medium select-none ${
              ocrAvailable ? "text-[var(--text-primary)] cursor-pointer" : "text-[var(--text-muted)]"
            }`}
            title={
              ocrAvailable
                ? "Enable opt-in local Tesseract OCR"
                : "Bundled Tesseract OCR or language models not found"
            }
          >
            <input
              type="checkbox"
              disabled={!ocrAvailable || isConverting}
              checked={ocrOptions.enabled && ocrAvailable}
              onChange={(e) =>
                onChangeOcrOptions({
                  ...ocrOptions,
                  enabled: e.target.checked,
                  pdfStrategy:
                    e.target.checked && ocrOptions.pdfStrategy === "native-only"
                      ? "scanned-only"
                      : ocrOptions.pdfStrategy,
                })
              }
              className="accent-[var(--accent)]"
            />
            <ScanText className="h-3.5 w-3.5 text-[var(--accent)]" />
            <span>Local OCR</span>
          </label>

          {ocrOptions.enabled && ocrAvailable && (
            <>
              <select
                value={ocrOptions.pdfStrategy}
                disabled={isConverting}
                onChange={(e) =>
                  onChangeOcrOptions({
                    ...ocrOptions,
                    pdfStrategy: e.target.value as PdfOcrStrategy,
                  })
                }
                className="border border-[var(--border-color)] bg-[var(--bg-sidebar)] px-2 py-1 text-[11px] text-[var(--text-primary)]"
              >
                <option value="native-only">PDF: Native Text Only</option>
                <option value="scanned-only">PDF: OCR Scanned Only</option>
                <option value="all-pages">PDF: OCR All Pages</option>
                <option value="manual-pages">PDF: Manual Pages</option>
              </select>

              {ocrOptions.pdfStrategy === "manual-pages" && (
                <input
                  type="text"
                  value={manualPagesText}
                  disabled={isConverting}
                  onChange={(e) => onChangeManualPagesText(e.target.value)}
                  placeholder="e.g. 1, 3, 5-7"
                  className="w-28 border border-[var(--border-color)] bg-[var(--bg-sidebar)] px-2 py-1 font-mono text-[11px]"
                />
              )}

              <div className="flex items-center gap-1">
                {installedLangs.map((lang) => {
                  const active = ocrOptions.languages.includes(lang.code);
                  return (
                    <button
                      key={lang.code}
                      type="button"
                      disabled={isConverting}
                      onClick={() => toggleLanguage(lang.code)}
                      className={`border px-2 py-0.5 font-mono text-[10.5px] uppercase transition-colors ${
                        active
                          ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)] font-semibold"
                          : "border-[var(--border-color)] bg-[var(--bg-sidebar)] text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                      }`}
                      title={lang.name}
                    >
                      {lang.code}
                    </button>
                  );
                })}
              </div>
            </>
          )}

          {!ocrAvailable && (
            <span className="font-mono text-[10.5px] text-[var(--status-warn)]">
              OCR unavailable
            </span>
          )}
        </div>
      </div>

      {/* Progress bar */}
      {isConverting && (
        <div className="shrink-0 border-b border-[var(--border-color)] bg-[var(--bg-panel)] px-6 py-2">
          <div className="flex items-center justify-between text-[11.5px]">
            <span className="inline-flex items-center gap-2 font-medium text-[var(--text-primary)]">
              <Loader2 className="h-3.5 w-3.5 animate-spin text-[var(--accent)]" />
              Converting {progressCurrent} of {progressTotal} files...
            </span>
            <span className="font-mono text-[var(--text-muted)]">{progressPct}%</span>
          </div>
          <div className="mt-1.5 h-1.5 w-full bg-[var(--bg-subtle)]">
            <div
              className="h-full bg-[var(--accent)] transition-all duration-200"
              style={{ width: `${progressPct}%` }}
            />
          </div>
        </div>
      )}

      {/* Action bar */}
      {rows.length > 0 && (
        <div className="flex shrink-0 items-center justify-between border-b border-[var(--border-color)] bg-[var(--bg-panel)] px-6 py-2 text-[12px]">
          <div className="flex items-center gap-4 font-mono text-[11px] text-[var(--text-muted)]">
            <span>{rows.length} files</span>
            {completedDocs.length > 0 && (
              <span className="text-[var(--status-ok)]">{completedDocs.length} completed</span>
            )}
            {failedCount > 0 && (
              <span className="text-[var(--status-err)]">{failedCount} failed</span>
            )}
          </div>
          <div className="flex items-center gap-2">
            {failedCount > 0 && !isConverting && (
              <button
                type="button"
                onClick={onRetryFailed}
                className="inline-flex items-center gap-1 border border-[var(--border-color)] px-2.5 py-1 text-[11.5px] font-medium text-[var(--text-primary)] hover:bg-[var(--bg-subtle)]"
              >
                <RotateCcw className="h-3 w-3" />
                Retry Failed ({failedCount})
              </button>
            )}
            {completedDocs.length > 0 && (
              <button
                type="button"
                onClick={() => onSendToPackager(completedDocs)}
                className="inline-flex items-center gap-1 border border-[var(--accent)] px-2.5 py-1 text-[11.5px] font-medium text-[var(--accent)] hover:bg-[var(--accent-soft)]"
              >
                <Package className="h-3 w-3" />
                Package Completed ({completedDocs.length})
              </button>
            )}
            <button
              type="button"
              onClick={onClearQueue}
              disabled={isConverting}
              className="inline-flex items-center gap-1 border border-[var(--border-color)] px-2.5 py-1 text-[11.5px] text-[var(--text-muted)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] disabled:opacity-40"
            >
              <Trash2 className="h-3 w-3" />
              Clear
            </button>
          </div>
        </div>
      )}

      {/* Queue table */}
      <div className={`flex-1 overflow-y-auto p-6 ${isDragging ? "bg-[var(--accent-soft)]/50" : ""}`}>
        {rows.length === 0 ? (
          <EmptyState
            icon={FileUp}
            title="Conversion queue is empty"
            description="Drag and drop files here, or click Add Files / Import Folder to queue PDFs, Word, Excel, PowerPoint, OpenDocument, RTF, EPUB, CSV, HTML, Markdown, JSON, XML, ZIP archives, or PNG/JPG/TIFF images."
            action={
              <>
                <button
                  type="button"
                  onClick={onAddFiles}
                  className="bg-[var(--accent)] px-3.5 py-1.5 text-[12px] font-medium text-[var(--accent-ink)] hover:bg-[var(--accent-hover)]"
                >
                  Browse Files
                </button>
                <button
                  type="button"
                  onClick={onAddFolder}
                  className="border border-[var(--border-color)] bg-[var(--bg-panel)] px-3.5 py-1.5 text-[12px] font-medium text-[var(--text-primary)] hover:bg-[var(--bg-subtle)]"
                >
                  Import Folder
                </button>
              </>
            }
          />
        ) : (
          <div className="overflow-x-auto border border-[var(--border-color)] bg-[var(--bg-panel)]">
            <table className="w-full border-collapse text-left text-[12.5px]">
              <thead>
                <tr className="border-b border-[var(--border-color)] bg-[var(--bg-subtle)] text-[10.5px] uppercase tracking-[0.05em] text-[var(--text-muted)]">
                  <th className="px-3.5 py-2.5 font-semibold">Filename</th>
                  <th className="px-3 py-2.5 font-semibold">Type</th>
                  <th className="px-3 py-2.5 text-right font-semibold">Original Size</th>
                  <th className="px-3 py-2.5 font-semibold">Status</th>
                  <th className="px-3 py-2.5 text-right font-semibold">MD Size</th>
                  <th className="px-3 py-2.5 text-right font-semibold">Est. Tokens</th>
                  <th className="px-3 py-2.5 font-semibold">Warnings / Report</th>
                  <th className="px-3 py-2.5 text-right font-semibold">Actions</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[var(--border-color)]">
                {rows.map((row) => {
                  const doc = row.document;
                  const warnings = doc?.warnings ?? [];
                  const report = doc?.conversionReport;
                  return (
                    <tr key={row.info.path} className="hover:bg-[var(--bg-subtle)]/40 align-top">
                      <td className="max-w-[280px] px-3.5 py-2.5">
                        <div className="truncate font-medium text-[var(--text-primary)]" title={row.info.path}>
                          {row.info.filename}
                        </div>
                        <div className="truncate font-mono text-[10.5px] text-[var(--text-muted)]" title={row.info.path}>
                          {truncateMiddle(row.info.path, 46)}
                        </div>
                      </td>
                      <td className="px-3 py-2.5 font-mono text-[11px] uppercase text-[var(--text-secondary)]">
                        {row.info.format}
                      </td>
                      <td className="px-3 py-2.5 text-right font-mono text-[11.5px] text-[var(--text-secondary)]">
                        {formatBytes(row.info.sizeBytes)}
                      </td>
                      <td className="px-3 py-2.5">
                        <div className="flex items-center gap-1.5">
                          {row.status === "processing" && (
                            <Loader2 className="h-3 w-3 animate-spin text-[var(--accent)]" />
                          )}
                          {row.status === "completed" && (
                            <CheckCircle2 className="h-3.5 w-3.5 text-[var(--status-ok)]" />
                          )}
                          {row.status === "failed" && (
                            <XCircle className="h-3.5 w-3.5 text-[var(--status-err)]" />
                          )}
                          <StatusBadge
                            status={!row.info.supported && row.status === "queued" ? "unsupported" : row.status}
                          />
                        </div>
                      </td>
                      <td className="px-3 py-2.5 text-right font-mono text-[11.5px] text-[var(--text-secondary)]">
                        {doc ? formatBytes(doc.markdownSizeBytes) : "—"}
                      </td>
                      <td className="px-3 py-2.5 text-right font-mono text-[11.5px] font-medium text-[var(--text-primary)]">
                        {doc
                          ? `${doc.tokens.isApproximate ? "~" : ""}${formatNumber(doc.tokens.finalTokens)}`
                          : "—"}
                      </td>
                      <td className="max-w-[270px] px-3 py-2.5 text-[11.5px]">
                        {row.error ? (
                          <span className="text-[var(--status-err)]">{row.error}</span>
                        ) : (
                          <div className="space-y-1">
                            {report && (report.ocrPages > 0 || report.extractedImagesCount > 0) && (
                              <div className="flex flex-wrap gap-1 font-mono text-[10px]">
                                {report.ocrPages > 0 && (
                                  <span className="bg-[var(--accent-soft)] px-1.5 py-0.5 text-[var(--accent)]">
                                    OCR {report.ocrPages}p
                                    {report.averageOcrConfidence != null
                                      ? ` (${report.averageOcrConfidence.toFixed(0)}%)`
                                      : ""}
                                  </span>
                                )}
                                {report.extractedImagesCount > 0 && (
                                  <span className="bg-[var(--bg-subtle)] px-1.5 py-0.5 text-[var(--text-secondary)]">
                                    {report.extractedImagesCount} img
                                  </span>
                                )}
                              </div>
                            )}
                            {warnings.length > 0 ? (
                              <div className="space-y-0.5">
                                {warnings.slice(0, 2).map((w, i) => (
                                  <div
                                    key={`${w.code}-${i}`}
                                    className="flex items-start gap-1 text-[var(--status-warn)]"
                                    title={w.message}
                                  >
                                    <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
                                    <span className="line-clamp-2">{w.message}</span>
                                  </div>
                                ))}
                                {warnings.length > 2 && (
                                  <span className="font-mono text-[10px] text-[var(--text-muted)]">
                                    +{warnings.length - 2} more
                                  </span>
                                )}
                              </div>
                            ) : doc ? (
                              <span className="font-mono text-[10.5px] text-[var(--text-muted)]">
                                {doc.engineName} {doc.engineVersion}
                              </span>
                            ) : !row.info.supported ? (
                              <span className="text-[var(--status-err)]">Format not supported</span>
                            ) : (
                              <span className="text-[var(--text-muted)]">Ready</span>
                            )}
                          </div>
                        )}
                      </td>
                      <td className="px-3 py-2.5 text-right whitespace-nowrap">
                        <div className="inline-flex items-center gap-1">
                          {doc && (
                            <>
                              <button
                                type="button"
                                onClick={() => onOpenInStudio(doc)}
                                className="border border-[var(--border-color)] p-1.5 text-[var(--text-secondary)] hover:border-[var(--accent)] hover:text-[var(--accent)]"
                                title="Open in Markdown Studio"
                              >
                                <FileCode2 className="h-3.5 w-3.5" />
                              </button>
                              {doc.outputPath && (
                                <button
                                  type="button"
                                  onClick={() => onRevealPath(doc.outputPath!)}
                                  className="border border-[var(--border-color)] p-1.5 text-[var(--text-secondary)] hover:border-[var(--border-strong)] hover:text-[var(--text-primary)]"
                                  title="Reveal output file"
                                >
                                  <FolderSymlink className="h-3.5 w-3.5" />
                                </button>
                              )}
                            </>
                          )}
                          <button
                            type="button"
                            disabled={isConverting}
                            onClick={() => onRemoveRow(row.info.path)}
                            className="border border-[var(--border-color)] p-1.5 text-[var(--text-muted)] hover:border-[var(--status-err)] hover:text-[var(--status-err)] disabled:opacity-40"
                            title="Remove from queue"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </div>
  );
}
