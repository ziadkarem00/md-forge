import { useEffect, useState } from "react";
import {
  FolderOutput,
  Save,
  Trash2,
  ShieldCheck,
  Cpu,
  ScanText,
  FolderOpen,
  Eraser,
} from "lucide-react";
import type {
  AppSettings,
  ConversionProfile,
  EngineInfo,
  OcrEngineStatus,
  OcrQuality,
  PdfOcrStrategy,
  TokenizerMode,
  VisualMode,
} from "../lib/types";
import { api } from "../lib/tauri";
import { formatBytes } from "../lib/utils";
import { StatusBadge } from "../components/StatusBadge";

interface SettingsViewProps {
  settings: AppSettings;
  ocrStatus: OcrEngineStatus | null;
  onRefreshOcrStatus: () => Promise<void>;
  onSaveSettings: (next: AppSettings) => Promise<void>;
  onClearAllData: () => Promise<void>;
  onNotify: (msg: string, tone?: "ok" | "warn" | "err") => void;
}

export function SettingsView({
  settings,
  ocrStatus,
  onRefreshOcrStatus,
  onSaveSettings,
  onClearAllData,
  onNotify,
}: SettingsViewProps) {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [engines, setEngines] = useState<EngineInfo[]>([]);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    setDraft(settings);
  }, [settings]);

  useEffect(() => {
    api.getEngineInfo().then(setEngines).catch(() => {});
  }, []);

  const handleSave = async () => {
    setSaving(true);
    try {
      await onSaveSettings(draft);
    } finally {
      setSaving(false);
    }
  };

  const handlePickOutput = async () => {
    const dir = await api.pickFolder("Select Default Output Folder");
    if (dir) setDraft((prev) => ({ ...prev, defaultOutputDir: dir }));
  };

  const handleClearCache = async () => {
    try {
      const removed = await api.clearOcrCache();
      await onRefreshOcrStatus();
      onNotify(`Cleared ${removed} cached OCR page entry(ies).`, "ok");
    } catch (e) {
      onNotify(`Failed clearing OCR cache: ${String(e)}`, "err");
    }
  };

  const handleOpenTessdata = async () => {
    try {
      await api.openUserTessdataDir();
    } catch (e) {
      onNotify(`Could not open user tessdata folder: ${String(e)}`, "err");
    }
  };

  const toggleOcrLang = (code: string) => {
    const exists = draft.ocrLanguages.includes(code);
    let next = exists
      ? draft.ocrLanguages.filter((c) => c !== code)
      : [...draft.ocrLanguages, code];
    if (next.length === 0) next = [code];
    setDraft({ ...draft, ocrLanguages: next });
  };

  const installedLangs = ocrStatus?.installedLanguages ?? [];

  return (
    <div className="flex h-full flex-col overflow-y-auto">
      <header className="flex shrink-0 items-center justify-between border-b border-[var(--border-color)] bg-[var(--bg-panel)] px-6 py-4">
        <div>
          <h1 className="text-[18px] font-semibold tracking-tight">Settings</h1>
          <p className="mt-0.5 text-[12.5px] text-[var(--text-muted)]">
            Configure defaults, local OCR, visual preservation, privacy, and inspect bundled engines.
          </p>
        </div>
        <button
          type="button"
          onClick={handleSave}
          disabled={saving}
          className="inline-flex items-center gap-1.5 bg-[var(--accent)] px-3.5 py-1.5 text-[12px] font-medium text-[var(--accent-ink)] hover:bg-[var(--accent-hover)] disabled:opacity-50"
        >
          <Save className="h-3.5 w-3.5" />
          Save Settings
        </button>
      </header>

      <div className="max-w-4xl space-y-6 p-6">
        {/* General Defaults */}
        <section className="border border-[var(--border-color)] bg-[var(--bg-panel)] p-5 space-y-4">
          <h2 className="border-b border-[var(--border-color)] pb-2 text-[12px] font-semibold uppercase tracking-[0.06em] text-[var(--text-secondary)]">
            Conversion & Packaging Defaults
          </h2>

          <div>
            <label className="mb-1 block text-[11.5px] font-medium text-[var(--text-secondary)]">
              Default Output Directory
            </label>
            <div className="flex">
              <input
                type="text"
                readOnly
                value={draft.defaultOutputDir}
                className="min-w-0 flex-1 border border-[var(--border-color)] bg-[var(--bg-subtle)]/40 px-2.5 py-1.5 font-mono text-[12px]"
              />
              <button
                type="button"
                onClick={handlePickOutput}
                className="inline-flex items-center gap-1.5 border border-l-0 border-[var(--border-color)] bg-[var(--bg-panel)] px-3 py-1.5 text-[12px] hover:bg-[var(--bg-subtle)]"
              >
                <FolderOutput className="h-3.5 w-3.5" />
                Browse
              </button>
            </div>
          </div>

          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <div>
              <label className="mb-1 block text-[11.5px] font-medium text-[var(--text-secondary)]">
                Default Conversion Profile
              </label>
              <select
                value={draft.defaultProfile}
                onChange={(e) =>
                  setDraft({ ...draft, defaultProfile: e.target.value as ConversionProfile })
                }
                className="w-full border border-[var(--border-color)] bg-[var(--bg-panel)] px-2.5 py-1.5 text-[12.5px]"
              >
                <option value="faithful">Faithful — Preserve extracted text & structure</option>
                <option value="clean">Clean — Normalize whitespace & noise headers</option>
                <option value="ai-ready">AI-Ready — Safe cleaning + frontmatter metadata</option>
              </select>
            </div>
            <div>
              <label className="mb-1 block text-[11.5px] font-medium text-[var(--text-secondary)]">
                Default Tokenizer
              </label>
              <select
                value={draft.defaultTokenizer}
                onChange={(e) =>
                  setDraft({ ...draft, defaultTokenizer: e.target.value as TokenizerMode })
                }
                className="w-full border border-[var(--border-color)] bg-[var(--bg-panel)] px-2.5 py-1.5 font-mono text-[12px]"
              >
                <option value="cl100k_base">cl100k_base (GPT-4 / 3.5 reference)</option>
                <option value="o200k_base">o200k_base (GPT-4o / o-series reference)</option>
                <option value="approximate">approximate (cross-model estimate)</option>
              </select>
            </div>
            <div>
              <label className="mb-1 block text-[11.5px] font-medium text-[var(--text-secondary)]">
                Default Chunk Token Budget
              </label>
              <input
                type="number"
                min={128}
                step={512}
                value={draft.defaultChunkBudget}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    defaultChunkBudget: Math.max(128, Number(e.target.value) || 8000),
                  })
                }
                className="w-full border border-[var(--border-color)] bg-[var(--bg-panel)] px-2.5 py-1.5 font-mono text-[12px]"
              />
            </div>
            <div>
              <label className="mb-1 block text-[11.5px] font-medium text-[var(--text-secondary)]">
                Default Chunk Overlap Tokens
              </label>
              <input
                type="number"
                min={0}
                step={64}
                value={draft.defaultOverlapTokens}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    defaultOverlapTokens: Math.max(0, Number(e.target.value) || 0),
                  })
                }
                className="w-full border border-[var(--border-color)] bg-[var(--bg-panel)] px-2.5 py-1.5 font-mono text-[12px]"
              />
            </div>
          </div>

          <div className="space-y-2 pt-1 text-[12.5px] text-[var(--text-secondary)]">
            <label className="flex items-center gap-2 cursor-pointer">
              <input
                type="checkbox"
                checked={draft.writeIndividualFiles}
                onChange={(e) => setDraft({ ...draft, writeIndividualFiles: e.target.checked })}
                className="accent-[var(--accent)]"
              />
              Write individual .md output files during batch conversion
            </label>
            <label className="flex items-center gap-2 cursor-pointer">
              <input
                type="checkbox"
                checked={draft.overwriteExisting}
                onChange={(e) => setDraft({ ...draft, overwriteExisting: e.target.checked })}
                className="accent-[var(--accent)]"
              />
              Overwrite existing .md files with the same name (otherwise auto-number)
            </label>
            <label className="flex items-center gap-2 cursor-pointer">
              <input
                type="checkbox"
                checked={draft.includeMetadataFrontmatter}
                onChange={(e) =>
                  setDraft({ ...draft, includeMetadataFrontmatter: e.target.checked })
                }
                className="accent-[var(--accent)]"
              />
              Include YAML metadata frontmatter when using the AI-Ready profile
            </label>
          </div>
        </section>

        {/* Local OCR & Visual Intelligence */}
        <section className="border border-[var(--border-color)] bg-[var(--bg-panel)] p-5 space-y-4">
          <div className="flex items-center justify-between border-b border-[var(--border-color)] pb-2">
            <div className="flex items-center gap-2">
              <ScanText className="h-4 w-4 text-[var(--accent)]" />
              <h2 className="text-[12px] font-semibold uppercase tracking-[0.06em] text-[var(--text-secondary)]">
                Local OCR & Visual Preservation
              </h2>
            </div>
            <div className="flex items-center gap-1.5">
              <StatusBadge
                status={ocrStatus?.available ? "completed" : "warning"}
                label={ocrStatus?.available ? "Tesseract Ready" : "OCR Missing"}
              />
              <StatusBadge
                status={ocrStatus?.pdfiumAvailable ? "completed" : "warning"}
                label={ocrStatus?.pdfiumAvailable ? "PDFium Ready" : "PDFium Missing"}
              />
            </div>
          </div>

          <div className="grid grid-cols-1 gap-3 text-[11.5px] font-mono text-[var(--text-secondary)] border border-[var(--border-color)] bg-[var(--bg-subtle)]/40 p-3 sm:grid-cols-2">
            <div>
              <span className="text-[var(--text-muted)]">Engine: </span>
              {ocrStatus?.version ?? ocrStatus?.engineName ?? "Checking..."}
            </div>
            <div>
              <span className="text-[var(--text-muted)]">Cached OCR Pages: </span>
              {ocrStatus?.cacheEntries ?? 0}
            </div>
            <div className="truncate" title={ocrStatus?.bundledTessdataDir ?? ""}>
              <span className="text-[var(--text-muted)]">Bundled Models: </span>
              {ocrStatus?.bundledTessdataDir ?? "Not found"}
            </div>
            <div className="truncate" title={ocrStatus?.userTessdataDir ?? ""}>
              <span className="text-[var(--text-muted)]">User Models: </span>
              {ocrStatus?.userTessdataDir ?? "Not configured"}
            </div>
          </div>

          <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
            <div>
              <label className="mb-1 block text-[11.5px] font-medium text-[var(--text-secondary)]">
                Default OCR Quality
              </label>
              <select
                value={draft.ocrQuality}
                onChange={(e) => {
                  const q = e.target.value as OcrQuality;
                  const dpi = q === "fast" ? 150 : q === "high" ? 300 : 200;
                  setDraft({ ...draft, ocrQuality: q, ocrDpi: dpi });
                }}
                className="w-full border border-[var(--border-color)] bg-[var(--bg-panel)] px-2.5 py-1.5 text-[12px]"
              >
                <option value="fast">Fast (150 DPI)</option>
                <option value="balanced">Balanced (200 DPI)</option>
                <option value="high">High Accuracy (300 DPI)</option>
              </select>
            </div>
            <div>
              <label className="mb-1 block text-[11.5px] font-medium text-[var(--text-secondary)]">
                Default PDF Strategy
              </label>
              <select
                value={draft.defaultPdfStrategy}
                onChange={(e) =>
                  setDraft({ ...draft, defaultPdfStrategy: e.target.value as PdfOcrStrategy })
                }
                className="w-full border border-[var(--border-color)] bg-[var(--bg-panel)] px-2.5 py-1.5 text-[12px]"
              >
                <option value="native-only">Native text only</option>
                <option value="scanned-only">OCR scanned pages only</option>
                <option value="all-pages">OCR all pages</option>
                <option value="manual-pages">Manual page selection</option>
              </select>
            </div>
            <div>
              <label className="mb-1 block text-[11.5px] font-medium text-[var(--text-secondary)]">
                Default Visual Mode
              </label>
              <select
                value={draft.defaultVisualMode}
                onChange={(e) =>
                  setDraft({ ...draft, defaultVisualMode: e.target.value as VisualMode })
                }
                className="w-full border border-[var(--border-color)] bg-[var(--bg-panel)] px-2.5 py-1.5 text-[12px]"
              >
                <option value="text-only">Text only</option>
                <option value="text-and-images">Text + extracted images</option>
                <option value="full-visual">Full visual preservation</option>
              </select>
            </div>
          </div>

          <div className="space-y-2 text-[12.5px] text-[var(--text-secondary)]">
            <label className="flex items-center gap-2 cursor-pointer">
              <input
                type="checkbox"
                checked={draft.ocrEnabled}
                onChange={(e) => setDraft({ ...draft, ocrEnabled: e.target.checked })}
                className="accent-[var(--accent)]"
              />
              Enable local OCR by default in the Converter (opt-in)
            </label>
            <label className="flex items-center gap-2 cursor-pointer">
              <input
                type="checkbox"
                checked={draft.ocrEmbeddedImages}
                onChange={(e) => setDraft({ ...draft, ocrEmbeddedImages: e.target.checked })}
                className="accent-[var(--accent)]"
              />
              Run local OCR on embedded images inside Office / ODF / EPUB documents when OCR is enabled
            </label>
            <label className="flex items-center gap-2 cursor-pointer">
              <input
                type="checkbox"
                checked={draft.includeAssetsInPacks}
                onChange={(e) => setDraft({ ...draft, includeAssetsInPacks: e.target.checked })}
                className="accent-[var(--accent)]"
              />
              Include extracted visual assets (assets/) in AI Context Packs by default
            </label>
          </div>

          {/* Installed languages list (never advertises uninstalled models) */}
          <div className="space-y-2 pt-1">
            <div className="flex items-center justify-between">
              <span className="text-[11px] font-semibold uppercase tracking-[0.06em] text-[var(--text-muted)]">
                Installed Language Models ({installedLangs.length})
              </span>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={handleClearCache}
                  className="inline-flex items-center gap-1 border border-[var(--border-color)] px-2.5 py-1 text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
                >
                  <Eraser className="h-3 w-3" />
                  Clear OCR Cache
                </button>
                <button
                  type="button"
                  onClick={handleOpenTessdata}
                  className="inline-flex items-center gap-1 border border-[var(--border-color)] px-2.5 py-1 text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
                >
                  <FolderOpen className="h-3 w-3" />
                  Open User tessdata Folder
                </button>
              </div>
            </div>

            {installedLangs.length === 0 ? (
              <div className="border border-dashed border-[var(--status-warn)] bg-[var(--status-warn-bg)] px-3 py-2.5 text-[12px] text-[var(--status-warn)]">
                No `.traineddata` OCR language models found. Add `eng.traineddata` or `ara.traineddata` to the user tessdata folder.
              </div>
            ) : (
              <div className="overflow-x-auto border border-[var(--border-color)]">
                <table className="w-full border-collapse text-left text-[12px]">
                  <thead>
                    <tr className="border-b border-[var(--border-color)] bg-[var(--bg-subtle)] text-[10px] uppercase tracking-[0.05em] text-[var(--text-muted)]">
                      <th className="px-3 py-1.5 font-semibold">Default</th>
                      <th className="px-3 py-1.5 font-semibold">Code</th>
                      <th className="px-3 py-1.5 font-semibold">Language</th>
                      <th className="px-3 py-1.5 text-right font-semibold">Size</th>
                      <th className="px-3 py-1.5 font-semibold">Source</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-[var(--border-color)]">
                    {installedLangs.map((lang) => (
                      <tr key={lang.code} className="hover:bg-[var(--bg-subtle)]/40">
                        <td className="px-3 py-1.5">
                          <input
                            type="checkbox"
                            checked={draft.ocrLanguages.includes(lang.code)}
                            onChange={() => toggleOcrLang(lang.code)}
                            className="accent-[var(--accent)]"
                          />
                        </td>
                        <td className="px-3 py-1.5 font-mono text-[11.5px] font-semibold">
                          {lang.code}
                        </td>
                        <td className="px-3 py-1.5">{lang.name}</td>
                        <td className="px-3 py-1.5 text-right font-mono text-[11px] text-[var(--text-muted)]">
                          {formatBytes(lang.sizeBytes)}
                        </td>
                        <td className="px-3 py-1.5 font-mono text-[10.5px] text-[var(--text-secondary)]">
                          {lang.bundled ? "bundled" : "user"}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        </section>

        {/* Bundled Rust Engines */}
        <section className="border border-[var(--border-color)] bg-[var(--bg-panel)] p-5 space-y-3">
          <div className="flex items-center gap-2 border-b border-[var(--border-color)] pb-2">
            <Cpu className="h-4 w-4 text-[var(--accent)]" />
            <h2 className="text-[12px] font-semibold uppercase tracking-[0.06em] text-[var(--text-secondary)]">
              Bundled Local Conversion Engines
            </h2>
          </div>
          <div className="divide-y divide-[var(--border-color)]">
            {engines.map((eng) => (
              <div key={eng.name} className="py-3">
                <div className="flex items-baseline justify-between gap-4">
                  <span className="font-mono text-[12.5px] font-semibold text-[var(--text-primary)]">
                    {eng.name}
                  </span>
                  <span className="font-mono text-[11px] text-[var(--text-muted)]">
                    v{eng.version}
                  </span>
                </div>
                <p className="mt-0.5 text-[12px] text-[var(--text-secondary)]">{eng.notes}</p>
                <div className="mt-1.5 flex flex-wrap gap-1">
                  {eng.formats.map((f) => (
                    <span
                      key={f}
                      className="border border-[var(--border-color)] bg-[var(--bg-subtle)] px-1.5 py-0.5 font-mono text-[10px] uppercase text-[var(--text-secondary)]"
                    >
                      {f}
                    </span>
                  ))}
                </div>
              </div>
            ))}
          </div>
        </section>

        {/* Privacy & Data */}
        <section className="border border-[var(--border-color)] bg-[var(--bg-panel)] p-5 space-y-3">
          <div className="flex items-center gap-2 border-b border-[var(--border-color)] pb-2">
            <ShieldCheck className="h-4 w-4 text-[var(--status-ok)]" />
            <h2 className="text-[12px] font-semibold uppercase tracking-[0.06em] text-[var(--text-secondary)]">
              Privacy & Local Data
            </h2>
          </div>
          <p className="text-[12.5px] text-[var(--text-secondary)]">
            All conversions, local OCR (bundled Tesseract 5.5.6, Apache-2.0), PDF rendering (bundled
            PDFium), tokenization, chunking, and history storage run strictly offline on this
            computer. No telemetry, no cloud OCR, no Python or Node.js runtime required.
          </p>
          <div className="pt-2">
            <button
              type="button"
              onClick={onClearAllData}
              className="inline-flex items-center gap-1.5 border border-[var(--status-err)] px-3 py-1.5 text-[12px] font-medium text-[var(--status-err)] hover:bg-[var(--status-err-bg)]"
            >
              <Trash2 className="h-3.5 w-3.5" />
              Clear All Application Data & History
            </button>
          </div>
        </section>
      </div>
    </div>
  );
}
