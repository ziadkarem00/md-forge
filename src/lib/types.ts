export type DocumentFormat =
  | "pdf"
  | "docx"
  | "doc"
  | "docm"
  | "xlsx"
  | "xls"
  | "xlsm"
  | "xlsb"
  | "pptx"
  | "ppt"
  | "rtf"
  | "odt"
  | "ods"
  | "odp"
  | "epub"
  | "csv"
  | "txt"
  | "html"
  | "md"
  | "json"
  | "xml"
  | "zip"
  | "png"
  | "jpg"
  | "tiff"
  | "unknown";

export type ConversionProfile = "faithful" | "clean" | "ai-ready";

export type TokenizerMode = "cl100k_base" | "o200k_base" | "approximate";

export type VisualMode = "text-only" | "text-and-images" | "full-visual";

export type PdfOcrStrategy =
  | "native-only"
  | "scanned-only"
  | "all-pages"
  | "manual-pages";

export type OcrQuality = "fast" | "balanced" | "high";

export type WarningSeverity = "info" | "warning" | "error";

export interface ConversionWarning {
  severity: WarningSeverity;
  code: string;
  message: string;
  page?: number | null;
}

export interface OcrLanguageInfo {
  code: string;
  name: string;
  path: string;
  sizeBytes: number;
  bundled: boolean;
}

export interface OcrEngineStatus {
  available: boolean;
  engineName: string;
  version?: string | null;
  binaryPath?: string | null;
  pdfiumAvailable: boolean;
  pdfiumPath?: string | null;
  bundledTessdataDir?: string | null;
  userTessdataDir?: string | null;
  installedLanguages: OcrLanguageInfo[];
  cacheEntries: number;
}

export interface ExtractedAsset {
  id: string;
  filename: string;
  relativePath: string;
  absolutePath: string;
  mimeType: string;
  sizeBytes: number;
  width: number;
  height: number;
  pageOrSlide?: number | null;
  origin: string;
  isFullPageRender?: boolean;
  ocrText?: string | null;
  ocrConfidence?: number | null;
}

export interface ConversionReport {
  totalPages: number;
  nativeTextPages: number;
  ocrPages: number;
  unrecoverablePages: number;
  extractedImagesCount: number;
  imageReferencesCount: number;
  ocrLanguagesUsed: string[];
  ocrEngine?: string | null;
  averageOcrConfidence?: number | null;
  ocrDurationMs: number;
  warningsCount: number;
  markdownSizeBytes: number;
  estimatedTokens: number;
}

export interface OcrOptions {
  enabled: boolean;
  languages: string[];
  quality: OcrQuality;
  pdfStrategy: PdfOcrStrategy;
  manualPages: number[];
  ocrEmbeddedImages: boolean;
  dpiOverride?: number | null;
}

export interface PdfPageReport {
  page: number;
  classification: string;
  charCount: number;
  needsOcr: boolean;
  confidence?: number | null;
  ocrApplied?: boolean;
  ocrConfidence?: number | null;
  imageCount?: number;
}

export interface PdfInspection {
  pdfType: string;
  totalPages: number;
  textPages: number;
  scannedPages: number[];
  lowTextPages: number[];
  ocrPerformed: boolean;
  pages: PdfPageReport[];
}

export interface TokenMetrics {
  tokenizer: string;
  isApproximate: boolean;
  originalTokens: number;
  cleanedTokens: number;
  finalTokens: number;
  tokensSaved: number;
  reductionPercent: number;
  charCount: number;
  wordCount: number;
  lineCount: number;
}

export interface HeadingItem {
  level: number;
  text: string;
  line: number;
  slug: string;
}

export interface QueuedFileInfo {
  path: string;
  filename: string;
  format: DocumentFormat;
  formatLabel: string;
  supported: boolean;
  sizeBytes: number;
  extension: string;
}

export interface ConvertedDocument {
  id: string;
  sourcePath: string;
  filename: string;
  format: DocumentFormat;
  originalSizeBytes: number;
  markdownSizeBytes: number;
  outputPath?: string | null;
  profile: ConversionProfile;
  engineName: string;
  engineVersion: string;
  rawMarkdown: string;
  markdown: string;
  tokens: TokenMetrics;
  warnings: ConversionWarning[];
  pdfInspection?: PdfInspection | null;
  headings: HeadingItem[];
  pageReferences: number[];
  createdAt: string;
  updatedAt: string;
  sha256: string;
  archivedChildren: string[];
  visualMode?: VisualMode;
  assets?: ExtractedAsset[];
  conversionReport?: ConversionReport | null;
}

export interface HistoryRecord {
  id: string;
  sourcePath: string;
  filename: string;
  format: string;
  originalSizeBytes: number;
  markdownSizeBytes: number;
  outputPath?: string | null;
  profile: string;
  engineName: string;
  engineVersion: string;
  tokenizer: string;
  originalTokens: number;
  finalTokens: number;
  warningCount: number;
  status: string;
  errorMessage?: string | null;
  createdAt: string;
}

export interface BatchConvertRequest {
  jobId: string;
  paths: string[];
  outputDir: string;
  profile: ConversionProfile;
  tokenizer: TokenizerMode;
  writeIndividualFiles: boolean;
  overwriteExisting: boolean;
  visualMode: VisualMode;
  ocr: OcrOptions;
}

export interface BatchProgressEvent {
  jobId: string;
  path: string;
  filename: string;
  status: "processing" | "completed" | "failed" | "cancelled";
  index: number;
  total: number;
  document?: ConvertedDocument | null;
  error?: string | null;
}

export interface BatchFileError {
  path: string;
  filename: string;
  error: string;
}

export interface BatchConvertSummary {
  jobId: string;
  total: number;
  succeeded: number;
  failed: number;
  cancelled: boolean;
  documents: ConvertedDocument[];
  errors: BatchFileError[];
}

export interface ChunkConfig {
  maxTokens: number;
  overlapTokens: number;
  tokenizer: TokenizerMode;
  repeatTableHeaders: boolean;
  preserveHeadingContext: boolean;
}

export interface DocumentChunk {
  index: number;
  filename: string;
  title: string;
  headingPath: string[];
  sourceDocumentId: string;
  sourceFilename: string;
  content: string;
  tokenCount: number;
  charCount: number;
  wordCount: number;
  oversized: boolean;
  oversizeReason?: string | null;
  pageReferences: number[];
  repeatedTableHeader: boolean;
}

export interface PackDocumentInput {
  id: string;
  excludeHeadings: string[];
}

export interface PackPreviewRequest {
  packName: string;
  documents: PackDocumentInput[];
  combineDocuments: boolean;
  includeFullDocument: boolean;
  includeAssets: boolean;
  config: ChunkConfig;
}

export interface PackStats {
  documentCount: number;
  chunkCount: number;
  totalTokens: number;
  averageChunkTokens: number;
  largestChunkTokens: number;
  oversizedChunks: number;
  assetCount?: number;
  tokenizer: string;
  isApproximate: boolean;
}

export interface PackPreview {
  packName: string;
  sanitizedFolderName: string;
  indexMarkdown: string;
  manifestJson: string;
  chunks: DocumentChunk[];
  stats: PackStats;
  warnings: string[];
  combinedFullMarkdown?: string | null;
  assets?: ExtractedAsset[];
}

export interface PackExportRequest {
  previewRequest: PackPreviewRequest;
  outputDir: string;
  exportZip: boolean;
  exportFolder: boolean;
}

export interface PackExportResult {
  id: string;
  packName: string;
  folderPath?: string | null;
  zipPath?: string | null;
  chunkCount: number;
  totalTokens: number;
  createdAt: string;
}

export interface ContextPackRecord {
  id: string;
  packName: string;
  folderPath?: string | null;
  zipPath?: string | null;
  documentCount: number;
  chunkCount: number;
  totalTokens: number;
  maxTokensBudget: number;
  overlapTokens: number;
  tokenizer: string;
  createdAt: string;
}

export interface AppSettings {
  defaultOutputDir: string;
  defaultProfile: ConversionProfile;
  defaultTokenizer: TokenizerMode;
  defaultChunkBudget: number;
  defaultOverlapTokens: number;
  theme: "light" | "dark";
  writeIndividualFiles: boolean;
  overwriteExisting: boolean;
  includeMetadataFrontmatter: boolean;
  recentOutputDirs: string[];
  ocrEnabled: boolean;
  ocrLanguages: string[];
  ocrQuality: OcrQuality;
  defaultPdfStrategy: PdfOcrStrategy;
  defaultVisualMode: VisualMode;
  ocrEmbeddedImages: boolean;
  includeAssetsInPacks: boolean;
  ocrDpi: number;
}

export interface DashboardStats {
  totalDocuments: number;
  totalPacks: number;
  totalOutputTokens: number;
  totalTokensSaved: number;
  failedCount: number;
  recentDocuments: HistoryRecord[];
  recentPacks: ContextPackRecord[];
}

export interface MarkdownAnalysis {
  tokens: TokenMetrics;
  headings: HeadingItem[];
  isValidUtf8: boolean;
  hasUnclosedFence: boolean;
}

export interface EngineInfo {
  name: string;
  version: string;
  formats: string[];
  notes: string;
}

export type AppSection =
  | "dashboard"
  | "converter"
  | "studio"
  | "packager"
  | "history"
  | "settings";

export const SUPPORTED_EXTENSIONS = [
  "pdf",
  "docx",
  "doc",
  "docm",
  "xlsx",
  "xls",
  "xlsm",
  "xlsb",
  "pptx",
  "ppt",
  "rtf",
  "odt",
  "ods",
  "odp",
  "epub",
  "csv",
  "txt",
  "html",
  "htm",
  "xhtml",
  "md",
  "markdown",
  "json",
  "xml",
  "zip",
  "png",
  "jpg",
  "jpeg",
  "tif",
  "tiff",
];
