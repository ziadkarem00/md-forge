import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { Sidebar } from "./components/Sidebar";
import { DashboardView } from "./views/DashboardView";
import { ConverterView, type QueueRow } from "./views/ConverterView";
import { StudioView } from "./views/StudioView";
import { PackagerView } from "./views/PackagerView";
import { HistoryView } from "./views/HistoryView";
import { SettingsView } from "./views/SettingsView";
import { api } from "./lib/tauri";
import type {
  AppSection,
  AppSettings,
  ContextPackRecord,
  ConversionProfile,
  ConvertedDocument,
  DashboardStats,
  HistoryRecord,
  OcrEngineStatus,
  OcrOptions,
  TokenizerMode,
  VisualMode,
} from "./lib/types";

interface Toast {
  id: number;
  message: string;
  tone: "ok" | "warn" | "err";
}

const DEFAULT_SETTINGS: AppSettings = {
  defaultOutputDir: "",
  defaultProfile: "clean",
  defaultTokenizer: "cl100k_base",
  defaultChunkBudget: 8000,
  defaultOverlapTokens: 0,
  theme: "light",
  writeIndividualFiles: true,
  overwriteExisting: true,
  includeMetadataFrontmatter: true,
  recentOutputDirs: [],
  ocrEnabled: false,
  ocrLanguages: ["eng"],
  ocrQuality: "balanced",
  defaultPdfStrategy: "scanned-only",
  defaultVisualMode: "text-only",
  ocrEmbeddedImages: false,
  includeAssetsInPacks: true,
  ocrDpi: 200,
};

function parseManualPages(input: string): number[] {
  const pages = new Set<number>();
  for (const part of input.split(",")) {
    const trimmed = part.trim();
    if (!trimmed) continue;
    const rangeMatch = trimmed.match(/^(\d+)\s*-\s*(\d+)$/);
    if (rangeMatch) {
      const a = Number(rangeMatch[1]);
      const b = Number(rangeMatch[2]);
      if (Number.isFinite(a) && Number.isFinite(b) && a > 0 && b >= a && b - a < 500) {
        for (let p = a; p <= b; p++) pages.add(p);
      }
    } else if (/^\d+$/.test(trimmed)) {
      const p = Number(trimmed);
      if (p > 0) pages.add(p);
    }
  }
  return Array.from(pages).sort((a, b) => a - b);
}

export function App() {
  const [section, setSection] = useState<AppSection>("dashboard");
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [ocrStatus, setOcrStatus] = useState<OcrEngineStatus | null>(null);
  const [stats, setStats] = useState<DashboardStats | null>(null);
  const [historyDocs, setHistoryDocs] = useState<HistoryRecord[]>([]);
  const [historyPacks, setHistoryPacks] = useState<ContextPackRecord[]>([]);

  // Converter workspace state
  const [queue, setQueue] = useState<QueueRow[]>([]);
  const [outputDir, setOutputDir] = useState("");
  const [profile, setProfile] = useState<ConversionProfile>("clean");
  const [tokenizer, setTokenizer] = useState<TokenizerMode>("cl100k_base");
  const [visualMode, setVisualMode] = useState<VisualMode>("text-only");
  const [ocrOptions, setOcrOptions] = useState<OcrOptions>({
    enabled: false,
    languages: ["eng"],
    quality: "balanced",
    pdfStrategy: "scanned-only",
    manualPages: [],
    ocrEmbeddedImages: false,
  });
  const [manualPagesText, setManualPagesText] = useState("");
  const [writeIndividualFiles, setWriteIndividualFiles] = useState(true);
  const [isConverting, setIsConverting] = useState(false);
  const [progressCurrent, setProgressCurrent] = useState(0);
  const [progressTotal, setProgressTotal] = useState(0);
  const activeJobIdRef = useRef<string | null>(null);

  // Studio & Packager state
  const [activeDoc, setActiveDoc] = useState<ConvertedDocument | null>(null);
  const [packagerPreselect, setPackagerPreselect] = useState<string[]>([]);

  // Drag & drop + toast
  const [isDragging, setIsDragging] = useState(false);
  const [toast, setToast] = useState<Toast | null>(null);

  const notify = useCallback((message: string, tone: "ok" | "warn" | "err" = "ok") => {
    const id = Date.now();
    setToast({ id, message, tone });
    window.setTimeout(() => {
      setToast((prev) => (prev?.id === id ? null : prev));
    }, 3600);
  }, []);

  const refreshOcrStatus = useCallback(async () => {
    try {
      const st = await api.getOcrStatus();
      setOcrStatus(st);
    } catch (e) {
      console.error("Failed to fetch OCR status:", e);
    }
  }, []);

  const refreshData = useCallback(async () => {
    try {
      const [st, docs, packs] = await Promise.all([
        api.getDashboardStats(),
        api.listDocuments(250),
        api.listContextPacks(100),
      ]);
      setStats(st);
      setHistoryDocs(docs);
      setHistoryPacks(packs);
    } catch (e) {
      console.error("Failed to refresh data:", e);
    }
  }, []);

  // Initial load
  useEffect(() => {
    (async () => {
      try {
        const s = await api.getSettings();
        setSettings(s);
        setOutputDir(s.defaultOutputDir);
        setProfile(s.defaultProfile);
        setTokenizer(s.defaultTokenizer);
        setWriteIndividualFiles(s.writeIndividualFiles);
        setVisualMode(s.defaultVisualMode ?? "text-only");
        setOcrOptions({
          enabled: s.ocrEnabled ?? false,
          languages: s.ocrLanguages?.length ? s.ocrLanguages : ["eng"],
          quality: s.ocrQuality ?? "balanced",
          pdfStrategy: s.defaultPdfStrategy ?? "scanned-only",
          manualPages: [],
          ocrEmbeddedImages: s.ocrEmbeddedImages ?? false,
          dpiOverride: s.ocrDpi ?? 200,
        });
      } catch (e) {
        console.error("Failed to load settings:", e);
      }
      await Promise.all([refreshData(), refreshOcrStatus()]);
    })();
  }, [refreshData, refreshOcrStatus]);

  // Apply light/dark theme class on <html>
  useEffect(() => {
    const root = document.documentElement;
    if (settings.theme === "dark") {
      root.classList.add("dark");
    } else {
      root.classList.remove("dark");
    }
  }, [settings.theme]);

  // Subscribe to backend batch progress events
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    api
      .onBatchProgress((evt) => {
        setProgressCurrent(evt.index);
        setProgressTotal(evt.total);
        setQueue((prev) =>
          prev.map((row) => {
            if (row.info.path.toLowerCase() !== evt.path.toLowerCase()) return row;
            return {
              ...row,
              status: evt.status,
              document: evt.document ?? row.document,
              error: evt.error ?? undefined,
            };
          })
        );
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  const addPathsToQueue = useCallback(
    async (paths: string[], switchToConverter = true) => {
      if (paths.length === 0) return;
      try {
        const infos = await api.inspectPaths(paths);
        if (infos.length === 0) {
          notify("No files found in the selected path(s).", "warn");
          return;
        }
        setQueue((prev) => {
          const existing = new Set(prev.map((r) => r.info.path.toLowerCase()));
          const additions: QueueRow[] = [];
          for (const info of infos) {
            if (!existing.has(info.path.toLowerCase())) {
              additions.push({ info, status: "queued" });
            }
          }
          return [...prev, ...additions];
        });
        notify(`Queued ${infos.length} file(s).`, "ok");
        if (switchToConverter) setSection("converter");
      } catch (e) {
        notify(`Failed to inspect files: ${String(e)}`, "err");
      }
    },
    [notify]
  );

  // Native Tauri drag-and-drop file handler
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    try {
      const webview = getCurrentWebview();
      webview
        .onDragDropEvent((event) => {
          if (event.payload.type === "over" || event.payload.type === "enter") {
            setIsDragging(true);
          } else if (event.payload.type === "leave") {
            setIsDragging(false);
          } else if (event.payload.type === "drop") {
            setIsDragging(false);
            const droppedPaths = event.payload.paths;
            if (droppedPaths && droppedPaths.length > 0) {
              addPathsToQueue(droppedPaths, true);
            }
          }
        })
        .then((fn) => {
          unlisten = fn;
        })
        .catch(() => {});
    } catch {
      // Ignore outside Tauri runtime
    }
    return () => {
      if (unlisten) unlisten();
    };
  }, [addPathsToQueue]);

  const handleBrowseFiles = async () => {
    const paths = await api.pickFiles();
    await addPathsToQueue(paths, true);
  };

  const handleBrowseFolder = async () => {
    const folder = await api.pickFolder("Import Folder of Documents");
    if (folder) await addPathsToQueue([folder], true);
  };

  const handlePickOutputDir = async () => {
    const dir = await api.pickFolder("Select Output Folder");
    if (dir) setOutputDir(dir);
  };

  const runBatch = async (pathsToConvert: string[]) => {
    if (pathsToConvert.length === 0) return;
    const jobId = `job-${Date.now()}`;
    activeJobIdRef.current = jobId;
    setIsConverting(true);
    setProgressCurrent(0);
    setProgressTotal(pathsToConvert.length);

    const effectiveOcr: OcrOptions = {
      ...ocrOptions,
      manualPages: parseManualPages(manualPagesText),
    };

    try {
      const summary = await api.startBatchConvert({
        jobId,
        paths: pathsToConvert,
        outputDir: outputDir || settings.defaultOutputDir,
        profile,
        tokenizer,
        writeIndividualFiles,
        overwriteExisting: settings.overwriteExisting,
        visualMode,
        ocr: effectiveOcr,
      });
      await Promise.all([refreshData(), refreshOcrStatus()]);
      if (summary.cancelled) {
        notify(`Batch cancelled (${summary.succeeded} completed before stop).`, "warn");
      } else if (summary.failed > 0) {
        notify(
          `Finished: ${summary.succeeded} succeeded, ${summary.failed} failed.`,
          "warn"
        );
      } else {
        notify(`Successfully converted ${summary.succeeded} document(s).`, "ok");
      }
      if (summary.documents.length > 0 && !activeDoc) {
        setActiveDoc(summary.documents[0]);
      }
    } catch (e) {
      notify(`Conversion error: ${String(e)}`, "err");
    } finally {
      setIsConverting(false);
      activeJobIdRef.current = null;
    }
  };

  const handleStartConvert = () => {
    const pending = queue
      .filter((r) => r.status === "queued" || r.status === "cancelled")
      .map((r) => r.info.path);
    if (pending.length === 0) {
      const failed = queue.filter((r) => r.status === "failed").map((r) => r.info.path);
      if (failed.length > 0) runBatch(failed);
      return;
    }
    runBatch(pending);
  };

  const handleRetryFailed = () => {
    const failed = queue.filter((r) => r.status === "failed").map((r) => r.info.path);
    if (failed.length === 0) return;
    setQueue((prev) =>
      prev.map((r) => (r.status === "failed" ? { ...r, status: "queued", error: undefined } : r))
    );
    runBatch(failed);
  };

  const handleCancelConvert = async () => {
    if (activeJobIdRef.current) {
      await api.cancelBatchJob(activeJobIdRef.current);
      notify("Cancelling batch after current step...", "warn");
    }
  };

  const handleOpenDocumentById = async (id: string) => {
    try {
      const doc = await api.getDocument(id);
      setActiveDoc(doc);
      setSection("studio");
    } catch (e) {
      notify(`Could not open document: ${String(e)}`, "err");
    }
  };

  const handleRevealPath = async (path: string) => {
    try {
      await api.revealPath(path);
    } catch (e) {
      notify(`Cannot reveal path: ${String(e)}`, "err");
    }
  };

  const handleSaveSettings = async (next: AppSettings) => {
    try {
      const saved = await api.saveSettings(next);
      setSettings(saved);
      setOutputDir(saved.defaultOutputDir);
      setProfile(saved.defaultProfile);
      setTokenizer(saved.defaultTokenizer);
      setWriteIndividualFiles(saved.writeIndividualFiles);
      setVisualMode(saved.defaultVisualMode ?? "text-only");
      setOcrOptions({
        enabled: saved.ocrEnabled ?? false,
        languages: saved.ocrLanguages?.length ? saved.ocrLanguages : ["eng"],
        quality: saved.ocrQuality ?? "balanced",
        pdfStrategy: saved.defaultPdfStrategy ?? "scanned-only",
        manualPages: [],
        ocrEmbeddedImages: saved.ocrEmbeddedImages ?? false,
        dpiOverride: saved.ocrDpi ?? 200,
      });
      notify("Settings saved locally.", "ok");
    } catch (e) {
      notify(`Failed to save settings: ${String(e)}`, "err");
    }
  };

  const handleToggleTheme = async () => {
    const nextTheme: "light" | "dark" = settings.theme === "dark" ? "light" : "dark";
    const next = { ...settings, theme: nextTheme };
    setSettings(next);
    try {
      await api.saveSettings(next);
    } catch {
      // ignore
    }
  };

  const handleClearHistory = async () => {
    try {
      await api.clearHistory();
      setActiveDoc(null);
      setPackagerPreselect([]);
      await refreshData();
      notify("Conversion and context pack history cleared.", "ok");
    } catch (e) {
      notify(`Failed to clear history: ${String(e)}`, "err");
    }
  };

  const handleClearAllData = async () => {
    try {
      const reset = await api.clearAllData();
      setSettings(reset);
      setOutputDir(reset.defaultOutputDir);
      setActiveDoc(null);
      setQueue([]);
      setPackagerPreselect([]);
      await Promise.all([refreshData(), refreshOcrStatus()]);
      notify("All local application data cleared.", "ok");
    } catch (e) {
      notify(`Failed to clear data: ${String(e)}`, "err");
    }
  };

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-[var(--bg-app)] text-[var(--text-primary)]">
      <Sidebar
        activeSection={section}
        onSelect={setSection}
        theme={settings.theme}
        onToggleTheme={handleToggleTheme}
        queueCount={queue.filter((r) => r.status === "queued").length}
        hasActiveDoc={!!activeDoc}
      />

      <main className="relative flex min-w-0 flex-1 flex-col overflow-hidden">
        {section === "dashboard" && (
          <DashboardView
            stats={stats}
            isDragging={isDragging}
            onBrowseFiles={handleBrowseFiles}
            onBrowseFolder={handleBrowseFolder}
            onOpenConverter={() => setSection("converter")}
            onOpenDocument={handleOpenDocumentById}
            onOpenPackager={() => setSection("packager")}
            onRevealPath={handleRevealPath}
          />
        )}

        {section === "converter" && (
          <ConverterView
            rows={queue}
            outputDir={outputDir}
            profile={profile}
            tokenizer={tokenizer}
            visualMode={visualMode}
            ocrOptions={ocrOptions}
            ocrStatus={ocrStatus}
            manualPagesText={manualPagesText}
            writeIndividualFiles={writeIndividualFiles}
            isConverting={isConverting}
            isDragging={isDragging}
            progressCurrent={progressCurrent}
            progressTotal={progressTotal}
            onChangeOutputDir={setOutputDir}
            onPickOutputDir={handlePickOutputDir}
            onChangeProfile={setProfile}
            onChangeTokenizer={setTokenizer}
            onChangeVisualMode={setVisualMode}
            onChangeOcrOptions={setOcrOptions}
            onChangeManualPagesText={setManualPagesText}
            onToggleWriteFiles={setWriteIndividualFiles}
            onAddFiles={handleBrowseFiles}
            onAddFolder={handleBrowseFolder}
            onStartConvert={handleStartConvert}
            onCancelConvert={handleCancelConvert}
            onRetryFailed={handleRetryFailed}
            onRemoveRow={(path) => setQueue((prev) => prev.filter((r) => r.info.path !== path))}
            onClearQueue={() => setQueue([])}
            onOpenInStudio={(doc) => {
              setActiveDoc(doc);
              setSection("studio");
            }}
            onSendToPackager={(docs) => {
              setPackagerPreselect(docs.map((d) => d.id));
              setSection("packager");
            }}
            onRevealPath={handleRevealPath}
          />
        )}

        {section === "studio" && (
          <StudioView
            document={activeDoc}
            tokenizer={tokenizer}
            ocrStatus={ocrStatus}
            ocrLanguages={ocrOptions.languages}
            onChangeTokenizer={setTokenizer}
            onDocumentUpdated={(updated) => {
              setActiveDoc(updated);
              refreshData();
            }}
            onSendToPackager={(doc) => {
              setPackagerPreselect([doc.id]);
              setSection("packager");
            }}
            onGoToConverter={() => setSection("converter")}
            onRevealPath={handleRevealPath}
            onNotify={notify}
          />
        )}

        {section === "packager" && (
          <PackagerView
            availableRecords={historyDocs}
            preselectedDocIds={packagerPreselect}
            defaultOutputDir={outputDir || settings.defaultOutputDir}
            defaultTokenizer={tokenizer}
            defaultBudget={settings.defaultChunkBudget}
            defaultOverlap={settings.defaultOverlapTokens}
            defaultIncludeAssets={settings.includeAssetsInPacks ?? true}
            onPackExported={refreshData}
            onRevealPath={handleRevealPath}
            onNotify={notify}
          />
        )}

        {section === "history" && (
          <HistoryView
            documents={historyDocs}
            packs={historyPacks}
            onOpenDocument={handleOpenDocumentById}
            onAddToPackager={(id) => {
              setPackagerPreselect([id]);
              setSection("packager");
            }}
            onDeleteDocument={async (id) => {
              await api.deleteDocument(id);
              if (activeDoc?.id === id) setActiveDoc(null);
              await refreshData();
              notify("Removed document from history.", "ok");
            }}
            onDeletePack={async (id) => {
              await api.deleteContextPack(id);
              await refreshData();
              notify("Removed context pack record.", "ok");
            }}
            onClearHistory={handleClearHistory}
            onRevealPath={handleRevealPath}
          />
        )}

        {section === "settings" && (
          <SettingsView
            settings={settings}
            ocrStatus={ocrStatus}
            onRefreshOcrStatus={refreshOcrStatus}
            onSaveSettings={handleSaveSettings}
            onClearAllData={handleClearAllData}
            onNotify={notify}
          />
        )}

        {/* Toast notification */}
        {toast && (
          <div
            className={`fixed bottom-4 right-5 z-50 border px-4 py-2.5 text-[12.5px] font-medium ${
              toast.tone === "ok"
                ? "border-[var(--status-ok)]/40 bg-[var(--status-ok-bg)] text-[var(--status-ok)]"
                : toast.tone === "warn"
                  ? "border-[var(--status-warn)]/40 bg-[var(--status-warn-bg)] text-[var(--status-warn)]"
                  : "border-[var(--status-err)]/40 bg-[var(--status-err-bg)] text-[var(--status-err)]"
            }`}
          >
            {toast.message}
          </div>
        )}
      </main>
    </div>
  );
}

export default App;
