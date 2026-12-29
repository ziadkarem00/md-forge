pub mod anydoc_engine;
pub mod image_engine;
pub mod markup_engine;
pub mod ocr;
pub mod pdf_engine;
pub mod pdf_visual;
pub mod zip_engine;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use serde::Serialize;

use crate::db::Database;
use crate::detect::detect_format;
use crate::error::{AppError, AppResult};
use crate::models::{
    ConversionReport, ConversionWarning, DocumentFormat, OcrOptions, PdfInspection, VisualMode,
};

#[derive(Debug, Clone)]
pub struct RawExtractedAsset {
    pub filename: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub page_or_slide: Option<u32>,
    pub origin: String,
    pub is_full_page_render: bool,
    pub ocr_text: Option<String>,
    pub ocr_confidence: Option<f32>,
}

pub struct EngineContext {
    pub visual_mode: VisualMode,
    pub ocr: OcrOptions,
    pub resource_root: Option<PathBuf>,
    pub user_tessdata_dir: Option<PathBuf>,
    pub cache_db: Option<Arc<Database>>,
    pub cancel_flag: Option<Arc<AtomicBool>>,
}

impl Default for EngineContext {
    fn default() -> Self {
        Self {
            visual_mode: VisualMode::TextOnly,
            ocr: OcrOptions::default(),
            resource_root: None,
            user_tessdata_dir: None,
            cache_db: None,
            cancel_flag: None,
        }
    }
}

pub struct EngineOutput {
    pub markdown: String,
    pub engine_name: String,
    pub engine_version: String,
    pub warnings: Vec<ConversionWarning>,
    pub pdf_inspection: Option<PdfInspection>,
    pub archived_children: Vec<String>,
    pub raw_assets: Vec<RawExtractedAsset>,
    pub conversion_report: Option<ConversionReport>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineInfo {
    pub name: String,
    pub version: String,
    pub formats: Vec<String>,
    pub notes: String,
}

/// Modular abstraction allowing document conversion engines to be swapped independently.
pub trait ConverterEngine: Send + Sync {
    fn name(&self) -> &'static str;
    fn version(&self) -> &'static str;
    fn supports(&self, format: DocumentFormat) -> bool;
    fn convert_bytes(
        &self,
        path: &Path,
        bytes: &[u8],
        format: DocumentFormat,
    ) -> AppResult<EngineOutput>;

    fn convert_bytes_with_ctx(
        &self,
        path: &Path,
        bytes: &[u8],
        format: DocumentFormat,
        _ctx: &EngineContext,
    ) -> AppResult<EngineOutput> {
        self.convert_bytes(path, bytes, format)
    }
}

pub struct EngineRegistry {
    engines: Vec<Box<dyn ConverterEngine>>,
}

impl Default for EngineRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl EngineRegistry {
    pub fn new() -> Self {
        Self {
            engines: vec![
                Box::new(pdf_engine::PdfInspectorEngine::default()),
                Box::new(anydoc_engine::AnyDocEngine),
                Box::new(image_engine::ImageEngine),
                Box::new(markup_engine::MarkupEngine),
                Box::new(zip_engine::ZipArchiveEngine),
            ],
        }
    }

    pub fn convert_bytes(
        &self,
        path: &Path,
        bytes: &[u8],
    ) -> AppResult<(DocumentFormat, EngineOutput)> {
        self.convert_bytes_with_ctx(path, bytes, &EngineContext::default())
    }

    pub fn convert_bytes_with_ctx(
        &self,
        path: &Path,
        bytes: &[u8],
        ctx: &EngineContext,
    ) -> AppResult<(DocumentFormat, EngineOutput)> {
        if bytes.is_empty() {
            let fmt = detect_format(path, bytes);
            if !fmt.is_supported() {
                return Err(AppError::UnsupportedFormat(
                    path.file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("file")
                        .to_string(),
                ));
            }
            return Ok((
                fmt,
                EngineOutput {
                    markdown: String::new(),
                    engine_name: "md-forge".to_string(),
                    engine_version: env!("CARGO_PKG_VERSION").to_string(),
                    warnings: vec![ConversionWarning {
                        severity: crate::models::WarningSeverity::Warning,
                        code: "EMPTY_FILE".to_string(),
                        message: "Input file is empty (0 bytes); produced empty Markdown."
                            .to_string(),
                        page: None,
                    }],
                    pdf_inspection: None,
                    archived_children: Vec::new(),
                    raw_assets: Vec::new(),
                    conversion_report: None,
                },
            ));
        }

        let format = detect_format(path, bytes);
        if !format.is_supported() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("unknown");
            return Err(AppError::UnsupportedFormat(format!(
                "'.{}' is not a supported document format.",
                ext
            )));
        }

        for engine in &self.engines {
            if engine.supports(format) {
                let output = engine.convert_bytes_with_ctx(path, bytes, format, ctx)?;
                return Ok((format, output));
            }
        }

        Err(AppError::UnsupportedFormat(format!(
            "No conversion engine registered for '{}'",
            format.as_str()
        )))
    }

    pub fn engine_info(&self) -> Vec<EngineInfo> {
        vec![
            EngineInfo {
                name: "firecrawl/pdf-inspector".to_string(),
                version: "1.27".to_string(),
                formats: vec!["pdf".to_string()],
                notes: "Native PDF classification, reading-order extraction, table/column awareness, and scanned-page detection.".to_string(),
            },
            EngineInfo {
                name: "Tesseract OCR (bundled)".to_string(),
                version: "5.5.6".to_string(),
                formats: vec!["pdf (scanned/selected)", "png", "jpg", "tiff", "office images"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
                notes: "Opt-in local-only OCR engine (Apache-2.0) bundled with tessdata_fast English & Arabic models. TSV output preserves Unicode & confidence scores. Zero cloud calls.".to_string(),
            },
            EngineInfo {
                name: "PDFium (bundled)".to_string(),
                version: "chromium/8230".to_string(),
                formats: vec!["pdf page rendering".to_string()],
                notes: "Local PDF rasterizer via pdfium-render used for OCR page rendering and Full Visual Preservation mode.".to_string(),
            },
            EngineInfo {
                name: "firecrawl/anydoc".to_string(),
                version: "0.2.5".to_string(),
                formats: vec![
                    "docx", "doc", "docm", "xlsx", "xls", "xlsm", "xlsb", "pptx", "ppt", "rtf",
                    "odt", "ods", "odp", "epub", "csv",
                ]
                .into_iter()
                .map(String::from)
                .collect(),
                notes: "Pure Rust local Office, OpenDocument, RTF, EPUB, and CSV parser with embedded asset extraction. Macros are never executed.".to_string(),
            },
            EngineInfo {
                name: "md-forge/markup".to_string(),
                version: env!("CARGO_PKG_VERSION").to_string(),
                formats: vec!["html", "txt", "md", "json", "xml"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
                notes: "htmd for safe HTML-to-Markdown (scripts/styles stripped), chardetng + encoding_rs for plain text, serde_json for JSON, and quick-xml for XML.".to_string(),
            },
            EngineInfo {
                name: "md-forge/zip".to_string(),
                version: env!("CARGO_PKG_VERSION").to_string(),
                formats: vec!["zip".to_string()],
                notes: "Safe archive extraction with Zip Slip path-traversal protection and decompression limits; recursively converts supported entries.".to_string(),
            },
            EngineInfo {
                name: "tiktoken-rs".to_string(),
                version: "0.12".to_string(),
                formats: vec!["cl100k_base", "o200k_base", "approximate"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
                notes: "Local BPE tokenization for OpenAI reference encodings plus an explicit cross-model approximate estimator.".to_string(),
            },
        ]
    }
}
