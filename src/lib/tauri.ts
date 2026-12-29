import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import {
  SUPPORTED_EXTENSIONS,
  type AppSettings,
  type BatchConvertRequest,
  type BatchConvertSummary,
  type BatchProgressEvent,
  type ContextPackRecord,
  type ConvertedDocument,
  type DashboardStats,
  type EngineInfo,
  type HistoryRecord,
  type MarkdownAnalysis,
  type OcrEngineStatus,
  type OcrQuality,
  type PackExportRequest,
  type PackExportResult,
  type PackPreview,
  type PackPreviewRequest,
  type QueuedFileInfo,
  type TokenizerMode,
} from "./types";

export const api = {
  getDashboardStats: () => invoke<DashboardStats>("get_dashboard_stats"),
  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) => invoke<AppSettings>("save_settings", { settings }),
  getEngineInfo: () => invoke<EngineInfo[]>("get_engine_info"),

  getOcrStatus: () => invoke<OcrEngineStatus>("get_ocr_status"),
  clearOcrCache: () => invoke<number>("clear_ocr_cache"),
  openUserTessdataDir: () => invoke<string>("open_user_tessdata_dir"),
  getDocumentAssetDataUrl: (docId: string, filename: string) =>
    invoke<string>("get_document_asset_data_url", { docId, filename }),
  openSourceDocument: (path: string) => invoke<void>("open_source_document", { path }),

  inspectPaths: (paths: string[]) => invoke<QueuedFileInfo[]>("inspect_paths", { paths }),
  startBatchConvert: (request: BatchConvertRequest) =>
    invoke<BatchConvertSummary>("start_batch_convert", { request }),
  cancelBatchJob: (jobId: string) => invoke<boolean>("cancel_batch_job", { jobId }),
  retryPdfPageOcr: (
    docId: string,
    page: number,
    languages: string[],
    quality: OcrQuality,
    tokenizer: TokenizerMode
  ) =>
    invoke<ConvertedDocument>("retry_pdf_page_ocr", {
      docId,
      page,
      languages,
      quality,
      tokenizer,
    }),

  listDocuments: (limit = 200) => invoke<HistoryRecord[]>("list_documents", { limit }),
  getDocument: (id: string) => invoke<ConvertedDocument>("get_document", { id }),
  saveDocumentMarkdown: (id: string, markdown: string, tokenizer: TokenizerMode) =>
    invoke<ConvertedDocument>("save_document_markdown", { id, markdown, tokenizer }),
  exportMarkdownFile: (targetPath: string, content: string) =>
    invoke<string>("export_markdown_file", { targetPath, content }),
  deleteDocument: (id: string) => invoke<void>("delete_document", { id }),

  analyzeMarkdown: (markdown: string, originalMarkdown: string, tokenizer: TokenizerMode) =>
    invoke<MarkdownAnalysis>("analyze_markdown", { markdown, originalMarkdown, tokenizer }),

  previewContextPack: (request: PackPreviewRequest) =>
    invoke<PackPreview>("preview_context_pack", { request }),
  exportContextPack: (request: PackExportRequest) =>
    invoke<PackExportResult>("export_context_pack", { request }),
  listContextPacks: (limit = 50) => invoke<ContextPackRecord[]>("list_context_packs", { limit }),
  deleteContextPack: (id: string) => invoke<void>("delete_context_pack", { id }),

  clearHistory: () => invoke<void>("clear_history"),
  clearAllData: () => invoke<AppSettings>("clear_all_data"),
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),

  onBatchProgress: (handler: (event: BatchProgressEvent) => void): Promise<UnlistenFn> =>
    listen<BatchProgressEvent>("batch-progress", (e) => handler(e.payload)),

  pickFiles: async (): Promise<string[]> => {
    const res = await open({
      multiple: true,
      directory: false,
      title: "Select Documents to Convert",
      filters: [
        { name: "Supported Documents", extensions: SUPPORTED_EXTENSIONS },
        { name: "All Files", extensions: ["*"] },
      ],
    });
    if (!res) return [];
    return Array.isArray(res) ? res : [res];
  },

  pickFolder: async (title = "Select Folder"): Promise<string | null> => {
    const res = await open({
      multiple: false,
      directory: true,
      title,
    });
    return typeof res === "string" ? res : null;
  },

  pickSaveMarkdown: async (defaultName: string): Promise<string | null> => {
    const safeName = defaultName.endsWith(".md") ? defaultName : `${defaultName}.md`;
    const res = await save({
      title: "Export Markdown File",
      defaultPath: safeName,
      filters: [{ name: "Markdown", extensions: ["md"] }],
    });
    return res ?? null;
  },

  copyText: async (text: string): Promise<void> => {
    try {
      await writeText(text);
    } catch {
      await navigator.clipboard.writeText(text);
    }
  },
};
