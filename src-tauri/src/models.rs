use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DocumentFormat {
    Pdf,
    Docx,
    Doc,
    Docm,
    Xlsx,
    Xls,
    Xlsm,
    Xlsb,
    Pptx,
    Ppt,
    Rtf,
    Odt,
    Ods,
    Odp,
    Epub,
    Csv,
    Txt,
    Html,
    Markdown,
    Json,
    Xml,
    Zip,
    Png,
    Jpeg,
    Tiff,
    Unknown,
}

impl DocumentFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Docx => "docx",
            Self::Doc => "doc",
            Self::Docm => "docm",
            Self::Xlsx => "xlsx",
            Self::Xls => "xls",
            Self::Xlsm => "xlsm",
            Self::Xlsb => "xlsb",
            Self::Pptx => "pptx",
            Self::Ppt => "ppt",
            Self::Rtf => "rtf",
            Self::Odt => "odt",
            Self::Ods => "ods",
            Self::Odp => "odp",
            Self::Epub => "epub",
            Self::Csv => "csv",
            Self::Txt => "txt",
            Self::Html => "html",
            Self::Markdown => "md",
            Self::Json => "json",
            Self::Xml => "xml",
            Self::Zip => "zip",
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Tiff => "tiff",
            Self::Unknown => "unknown",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Pdf => "PDF Document",
            Self::Docx => "Word Document (DOCX)",
            Self::Doc => "Word Document (DOC)",
            Self::Docm => "Word Macro-Enabled (DOCM)",
            Self::Xlsx => "Excel Workbook (XLSX)",
            Self::Xls => "Excel Workbook (XLS)",
            Self::Xlsm => "Excel Macro-Enabled (XLSM)",
            Self::Xlsb => "Excel Binary (XLSB)",
            Self::Pptx => "PowerPoint (PPTX)",
            Self::Ppt => "PowerPoint (PPT)",
            Self::Rtf => "Rich Text Format (RTF)",
            Self::Odt => "OpenDocument Text (ODT)",
            Self::Ods => "OpenDocument Sheet (ODS)",
            Self::Odp => "OpenDocument Slides (ODP)",
            Self::Epub => "EPUB E-Book",
            Self::Csv => "CSV Spreadsheet",
            Self::Txt => "Plain Text",
            Self::Html => "HTML Document",
            Self::Markdown => "Markdown",
            Self::Json => "JSON Data",
            Self::Xml => "XML Document",
            Self::Zip => "ZIP Archive",
            Self::Png => "PNG Image",
            Self::Jpeg => "JPEG Image",
            Self::Tiff => "TIFF Image",
            Self::Unknown => "Unsupported Format",
        }
    }

    pub fn is_supported(&self) -> bool {
        !matches!(self, Self::Unknown)
    }

    pub fn supported_extensions() -> &'static [&'static str] {
        &[
            "pdf", "docx", "doc", "docm", "xlsx", "xls", "xlsm", "xlsb", "pptx", "ppt", "rtf",
            "odt", "ods", "odp", "epub", "csv", "txt", "html", "htm", "xhtml", "md", "markdown",
            "json", "xml", "zip", "png", "jpg", "jpeg", "tif", "tiff",
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConversionProfile {
    Faithful,
    Clean,
    AiReady,
}

impl ConversionProfile {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Faithful => "faithful",
            Self::Clean => "clean",
            Self::AiReady => "ai-ready",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "clean" => Self::Clean,
            "ai-ready" | "aiready" | "ai_ready" => Self::AiReady,
            _ => Self::Faithful,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenizerMode {
    Cl100kBase,
    O200kBase,
    Approximate,
}

impl TokenizerMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Cl100kBase => "cl100k_base",
            Self::O200kBase => "o200k_base",
            Self::Approximate => "approximate",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "o200k_base" | "o200k" => Self::O200kBase,
            "approximate" | "approx" => Self::Approximate,
            _ => Self::Cl100kBase,
        }
    }

    pub fn is_exact_for_reference(&self) -> bool {
        !matches!(self, Self::Approximate)
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Cl100kBase => "cl100k_base (GPT-4 / 3.5 reference)",
            Self::O200kBase => "o200k_base (GPT-4o / o-series reference)",
            Self::Approximate => "Approximate (~chars/4, cross-model estimate)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WarningSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversionWarning {
    pub severity: WarningSeverity,
    pub code: String,
    pub message: String,
    pub page: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VisualMode {
    #[default]
    TextOnly,
    TextAndImages,
    FullVisual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PdfOcrStrategy {
    #[default]
    NativeOnly,
    ScannedOnly,
    AllPages,
    ManualPages,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OcrQuality {
    Fast,
    #[default]
    Balanced,
    High,
}

impl OcrQuality {
    pub fn default_dpi(&self) -> u32 {
        match self {
            Self::Fast => 150,
            Self::Balanced => 200,
            Self::High => 300,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrLanguageInfo {
    pub code: String,
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub bundled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrEngineStatus {
    pub available: bool,
    pub engine_name: String,
    pub version: Option<String>,
    pub binary_path: Option<String>,
    pub pdfium_available: bool,
    pub pdfium_path: Option<String>,
    pub bundled_tessdata_dir: Option<String>,
    pub user_tessdata_dir: Option<String>,
    pub installed_languages: Vec<OcrLanguageInfo>,
    pub cache_entries: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedAsset {
    pub id: String,
    pub filename: String,
    pub relative_path: String,
    pub absolute_path: String,
    pub mime_type: String,
    pub size_bytes: u64,
    pub width: u32,
    pub height: u32,
    pub page_or_slide: Option<u32>,
    pub origin: String,
    #[serde(default)]
    pub is_full_page_render: bool,
    #[serde(default)]
    pub ocr_text: Option<String>,
    #[serde(default)]
    pub ocr_confidence: Option<f32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversionReport {
    pub total_pages: usize,
    pub native_text_pages: usize,
    pub ocr_pages: usize,
    pub unrecoverable_pages: usize,
    pub extracted_images_count: usize,
    pub image_references_count: usize,
    pub ocr_languages_used: Vec<String>,
    pub ocr_engine: Option<String>,
    pub average_ocr_confidence: Option<f32>,
    pub ocr_duration_ms: u64,
    pub warnings_count: usize,
    pub markdown_size_bytes: usize,
    pub estimated_tokens: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrOptions {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_ocr_languages")]
    pub languages: Vec<String>,
    #[serde(default)]
    pub quality: OcrQuality,
    #[serde(default)]
    pub pdf_strategy: PdfOcrStrategy,
    #[serde(default)]
    pub manual_pages: Vec<u32>,
    #[serde(default)]
    pub ocr_embedded_images: bool,
    #[serde(default)]
    pub dpi_override: Option<u32>,
}

fn default_ocr_languages() -> Vec<String> {
    vec!["eng".to_string()]
}

impl Default for OcrOptions {
    fn default() -> Self {
        Self {
            enabled: false,
            languages: default_ocr_languages(),
            quality: OcrQuality::Balanced,
            pdf_strategy: PdfOcrStrategy::NativeOnly,
            manual_pages: Vec::new(),
            ocr_embedded_images: false,
            dpi_override: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPageReport {
    pub page: u32,
    pub classification: String,
    pub char_count: usize,
    pub needs_ocr: bool,
    pub confidence: Option<f32>,
    #[serde(default)]
    pub ocr_applied: bool,
    #[serde(default)]
    pub ocr_confidence: Option<f32>,
    #[serde(default)]
    pub image_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfInspection {
    pub pdf_type: String,
    pub total_pages: usize,
    pub text_pages: usize,
    pub scanned_pages: Vec<u32>,
    pub low_text_pages: Vec<u32>,
    pub ocr_performed: bool,
    pub pages: Vec<PdfPageReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenMetrics {
    pub tokenizer: String,
    pub is_approximate: bool,
    pub original_tokens: usize,
    pub cleaned_tokens: usize,
    pub final_tokens: usize,
    pub tokens_saved: isize,
    pub reduction_percent: f64,
    pub char_count: usize,
    pub word_count: usize,
    pub line_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeadingItem {
    pub level: u8,
    pub text: String,
    pub line: usize,
    pub slug: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedFileInfo {
    pub path: String,
    pub filename: String,
    pub format: DocumentFormat,
    pub format_label: String,
    pub supported: bool,
    pub size_bytes: u64,
    pub extension: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertedDocument {
    pub id: String,
    pub source_path: String,
    pub filename: String,
    pub format: DocumentFormat,
    pub original_size_bytes: u64,
    pub markdown_size_bytes: usize,
    pub output_path: Option<String>,
    pub profile: ConversionProfile,
    pub engine_name: String,
    pub engine_version: String,
    pub raw_markdown: String,
    pub markdown: String,
    pub tokens: TokenMetrics,
    pub warnings: Vec<ConversionWarning>,
    pub pdf_inspection: Option<PdfInspection>,
    pub headings: Vec<HeadingItem>,
    pub page_references: Vec<u32>,
    pub created_at: String,
    pub updated_at: String,
    pub sha256: String,
    pub archived_children: Vec<String>,
    #[serde(default)]
    pub visual_mode: VisualMode,
    #[serde(default)]
    pub assets: Vec<ExtractedAsset>,
    #[serde(default)]
    pub conversion_report: Option<ConversionReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRecord {
    pub id: String,
    pub source_path: String,
    pub filename: String,
    pub format: String,
    pub original_size_bytes: u64,
    pub markdown_size_bytes: usize,
    pub output_path: Option<String>,
    pub profile: String,
    pub engine_name: String,
    pub engine_version: String,
    pub tokenizer: String,
    pub original_tokens: usize,
    pub final_tokens: usize,
    pub warning_count: usize,
    pub status: String,
    pub error_message: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchConvertRequest {
    pub job_id: String,
    pub paths: Vec<String>,
    pub output_dir: String,
    pub profile: ConversionProfile,
    pub tokenizer: TokenizerMode,
    pub write_individual_files: bool,
    pub overwrite_existing: bool,
    #[serde(default)]
    pub visual_mode: VisualMode,
    #[serde(default)]
    pub ocr: OcrOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchProgressEvent {
    pub job_id: String,
    pub path: String,
    pub filename: String,
    pub status: String,
    pub index: usize,
    pub total: usize,
    pub document: Option<ConvertedDocument>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchConvertSummary {
    pub job_id: String,
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub cancelled: bool,
    pub documents: Vec<ConvertedDocument>,
    pub errors: Vec<BatchFileError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchFileError {
    pub path: String,
    pub filename: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChunkConfig {
    pub max_tokens: usize,
    pub overlap_tokens: usize,
    pub tokenizer: TokenizerMode,
    pub repeat_table_headers: bool,
    pub preserve_heading_context: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentChunk {
    pub index: usize,
    pub filename: String,
    pub title: String,
    pub heading_path: Vec<String>,
    pub source_document_id: String,
    pub source_filename: String,
    pub content: String,
    pub token_count: usize,
    pub char_count: usize,
    pub word_count: usize,
    pub oversized: bool,
    pub oversize_reason: Option<String>,
    pub page_references: Vec<u32>,
    pub repeated_table_header: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackDocumentInput {
    pub id: String,
    pub exclude_headings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackPreviewRequest {
    pub pack_name: String,
    pub documents: Vec<PackDocumentInput>,
    pub combine_documents: bool,
    pub include_full_document: bool,
    #[serde(default)]
    pub include_assets: bool,
    pub config: ChunkConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackStats {
    pub document_count: usize,
    pub chunk_count: usize,
    pub total_tokens: usize,
    pub average_chunk_tokens: usize,
    pub largest_chunk_tokens: usize,
    pub oversized_chunks: usize,
    #[serde(default)]
    pub asset_count: usize,
    pub tokenizer: String,
    pub is_approximate: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackPreview {
    pub pack_name: String,
    pub sanitized_folder_name: String,
    pub index_markdown: String,
    pub manifest_json: String,
    pub chunks: Vec<DocumentChunk>,
    pub stats: PackStats,
    pub warnings: Vec<String>,
    pub combined_full_markdown: Option<String>,
    #[serde(default)]
    pub assets: Vec<ExtractedAsset>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackExportRequest {
    pub preview_request: PackPreviewRequest,
    pub output_dir: String,
    pub export_zip: bool,
    pub export_folder: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackExportResult {
    pub id: String,
    pub pack_name: String,
    pub folder_path: Option<String>,
    pub zip_path: Option<String>,
    pub chunk_count: usize,
    pub total_tokens: usize,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextPackRecord {
    pub id: String,
    pub pack_name: String,
    pub folder_path: Option<String>,
    pub zip_path: Option<String>,
    pub document_count: usize,
    pub chunk_count: usize,
    pub total_tokens: usize,
    pub max_tokens_budget: usize,
    pub overlap_tokens: usize,
    pub tokenizer: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub default_output_dir: String,
    pub default_profile: ConversionProfile,
    pub default_tokenizer: TokenizerMode,
    pub default_chunk_budget: usize,
    pub default_overlap_tokens: usize,
    pub theme: String,
    pub write_individual_files: bool,
    pub overwrite_existing: bool,
    pub include_metadata_frontmatter: bool,
    pub recent_output_dirs: Vec<String>,
    #[serde(default)]
    pub ocr_enabled: bool,
    #[serde(default = "default_ocr_languages")]
    pub ocr_languages: Vec<String>,
    #[serde(default)]
    pub ocr_quality: OcrQuality,
    #[serde(default = "default_pdf_strategy")]
    pub default_pdf_strategy: PdfOcrStrategy,
    #[serde(default)]
    pub default_visual_mode: VisualMode,
    #[serde(default)]
    pub ocr_embedded_images: bool,
    #[serde(default = "default_true")]
    pub include_assets_in_packs: bool,
    #[serde(default = "default_ocr_dpi")]
    pub ocr_dpi: u32,
}

fn default_pdf_strategy() -> PdfOcrStrategy {
    PdfOcrStrategy::ScannedOnly
}

fn default_true() -> bool {
    true
}

fn default_ocr_dpi() -> u32 {
    200
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            default_output_dir: String::new(),
            default_profile: ConversionProfile::Clean,
            default_tokenizer: TokenizerMode::Cl100kBase,
            default_chunk_budget: 8000,
            default_overlap_tokens: 0,
            theme: "light".to_string(),
            write_individual_files: true,
            overwrite_existing: true,
            include_metadata_frontmatter: true,
            recent_output_dirs: Vec::new(),
            ocr_enabled: false,
            ocr_languages: default_ocr_languages(),
            ocr_quality: OcrQuality::Balanced,
            default_pdf_strategy: PdfOcrStrategy::ScannedOnly,
            default_visual_mode: VisualMode::TextOnly,
            ocr_embedded_images: false,
            include_assets_in_packs: true,
            ocr_dpi: 200,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardStats {
    pub total_documents: usize,
    pub total_packs: usize,
    pub total_output_tokens: usize,
    pub total_tokens_saved: isize,
    pub failed_count: usize,
    pub recent_documents: Vec<HistoryRecord>,
    pub recent_packs: Vec<ContextPackRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownAnalysis {
    pub tokens: TokenMetrics,
    pub headings: Vec<HeadingItem>,
    pub is_valid_utf8: bool,
    pub has_unclosed_fence: bool,
}
