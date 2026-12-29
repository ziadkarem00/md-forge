use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::Ordering;

use pdf_inspector::{
    detect_pdf_type_mem_with_config, extract_pages_markdown_mem, DetectionConfig, PdfError,
    PdfType, ScanStrategy,
};

use crate::engine::ocr::{LocalOcrProvider, OcrRunConfig, TesseractLocalOcr};
use crate::engine::pdf_visual::{extract_pdf_images_by_page, render_pdf_page_png};
use crate::engine::{ConverterEngine, EngineContext, EngineOutput, RawExtractedAsset};
use crate::error::{AppError, AppResult};
use crate::models::{
    ConversionReport, ConversionWarning, DocumentFormat, PdfInspection, PdfOcrStrategy,
    PdfPageReport, VisualMode, WarningSeverity,
};

/// Minimum non-whitespace characters expected on a page before flagging it as low-text.
const LOW_TEXT_THRESHOLD_CHARS: usize = 25;

#[derive(Default)]
pub struct PdfInspectorEngine;

impl PdfInspectorEngine {
    fn map_error(e: PdfError) -> AppError {
        match e {
            PdfError::Encrypted => {
                AppError::Conversion("PDF is encrypted or password-protected.".to_string())
            }
            PdfError::NotAPdf(msg) => AppError::Conversion(format!("Invalid PDF file: {}", msg)),
            PdfError::InvalidStructure => {
                AppError::Conversion("PDF has invalid or corrupted internal structure.".to_string())
            }
            PdfError::Parse(msg) => AppError::Conversion(format!("PDF parse error: {}", msg)),
            PdfError::Io(io) => AppError::Io(io),
        }
    }

    fn pdf_type_label(t: PdfType) -> &'static str {
        match t {
            PdfType::TextBased => "TextBased",
            PdfType::Scanned => "Scanned",
            PdfType::ImageBased => "ImageBased",
            PdfType::Mixed => "Mixed",
        }
    }

    /// Normalize text into lowercase word tokens preserving Latin and Arabic (`\u{0600}..=\u{06FF}`).
    pub fn normalize_tokens(text: &str) -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric() && !('\u{0600}'..='\u{06FF}').contains(&c))
            .filter(|w| w.chars().count() >= 2)
            .map(|w| w.to_lowercase())
            .collect()
    }

    /// Merge native PDF text with OCR text for the same page without discarding native text
    /// and without duplicating lines that are already present in the native text layer.
    pub fn merge_native_and_ocr(native_text: &str, ocr_text: &str) -> String {
        let native_trimmed = native_text.trim();
        let ocr_trimmed = ocr_text.trim();
        if native_trimmed.is_empty() {
            return ocr_trimmed.to_string();
        }
        if ocr_trimmed.is_empty() {
            return String::new();
        }

        let native_token_set: HashSet<String> =
            Self::normalize_tokens(native_trimmed).into_iter().collect();

        let mut unique_lines = Vec::new();
        for line in ocr_trimmed.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                if !unique_lines.is_empty() && unique_lines.last() != Some(&String::new()) {
                    unique_lines.push(String::new());
                }
                continue;
            }
            let tokens = Self::normalize_tokens(trimmed);
            if tokens.is_empty() {
                continue;
            }
            let overlap = tokens
                .iter()
                .filter(|t| native_token_set.contains(*t))
                .count();
            let ratio = overlap as f32 / tokens.len() as f32;
            // Skip OCR lines that are >= 75% already present in native text
            if ratio < 0.75 {
                unique_lines.push(trimmed.to_string());
            }
        }

        unique_lines.join("\n").trim().to_string()
    }

    /// Run local OCR on a single PDF page (used both in batch conversion and per-page retry).
    pub fn ocr_single_page(
        pdf_bytes: &[u8],
        page_num: u32,
        ctx: &EngineContext,
    ) -> AppResult<crate::engine::ocr::OcrOutput> {
        let dpi = ctx
            .ocr
            .dpi_override
            .unwrap_or_else(|| ctx.ocr.quality.default_dpi())
            .clamp(96, 350);

        let rendered = render_pdf_page_png(pdf_bytes, page_num, dpi, ctx.resource_root.as_deref())?;
        let provider =
            TesseractLocalOcr::new(ctx.resource_root.clone(), ctx.user_tessdata_dir.clone());
        let run_cfg = OcrRunConfig {
            languages: ctx.ocr.languages.clone(),
            quality: ctx.ocr.quality,
            psm: 3,
            use_cache: true,
            user_tessdata_dir: ctx.user_tessdata_dir.clone(),
            cache_db: ctx.cache_db.clone(),
        };
        provider.ocr_image_bytes(&rendered.png_bytes, &run_cfg, ctx.cancel_flag.as_deref())
    }
}

impl ConverterEngine for PdfInspectorEngine {
    fn name(&self) -> &'static str {
        "pdf-inspector"
    }

    fn version(&self) -> &'static str {
        "1.27"
    }

    fn supports(&self, format: DocumentFormat) -> bool {
        matches!(format, DocumentFormat::Pdf)
    }

    fn convert_bytes(
        &self,
        path: &Path,
        bytes: &[u8],
        format: DocumentFormat,
    ) -> AppResult<EngineOutput> {
        self.convert_bytes_with_ctx(path, bytes, format, &EngineContext::default())
    }

    fn convert_bytes_with_ctx(
        &self,
        _path: &Path,
        bytes: &[u8],
        _format: DocumentFormat,
        ctx: &EngineContext,
    ) -> AppResult<EngineOutput> {
        // 1. Full-document scan classification (no early exit so mixed/scanned pages are accurate)
        let mut cfg = DetectionConfig::default();
        cfg.strategy = ScanStrategy::Full;
        let detection = detect_pdf_type_mem_with_config(bytes, cfg).map_err(Self::map_error)?;

        // 2. Per-page Markdown extraction preserving reading order, tables, columns, and OCR signals
        let extraction = extract_pages_markdown_mem(bytes, None).map_err(Self::map_error)?;

        // 3. Extract embedded images via `lopdf` when needed for classification or visual preservation
        let extract_images = !matches!(ctx.visual_mode, VisualMode::TextOnly);
        let embedded_by_page = extract_pdf_images_by_page(bytes);

        let mut warnings = Vec::new();
        let mut page_reports = Vec::new();
        let mut scanned_pages = Vec::new();
        let mut low_text_pages = Vec::new();
        let mut unrecoverable_pages = 0usize;
        let mut native_text_pages = 0usize;
        let mut ocr_pages_count = 0usize;
        let mut ocr_performed = false;
        let mut total_ocr_duration_ms = 0u64;
        let mut ocr_conf_sum = 0.0f64;
        let mut ocr_conf_count = 0usize;
        let mut ocr_langs_used: HashSet<String> = HashSet::new();
        let mut raw_assets: Vec<RawExtractedAsset> = Vec::new();
        let mut image_references_count = 0usize;

        let ocr_provider =
            TesseractLocalOcr::new(ctx.resource_root.clone(), ctx.user_tessdata_dir.clone());
        let ocr_ready = ctx.ocr.enabled && ocr_provider.is_available();
        let effective_strategy = if ctx.ocr.enabled {
            ctx.ocr.pdf_strategy
        } else {
            PdfOcrStrategy::NativeOnly
        };

        if ctx.ocr.enabled
            && !matches!(ctx.ocr.pdf_strategy, PdfOcrStrategy::NativeOnly)
            && !ocr_provider.is_available()
        {
            warnings.push(ConversionWarning {
                severity: WarningSeverity::Warning,
                code: "OCR_UNAVAILABLE".to_string(),
                message: "Local OCR was requested, but bundled Tesseract OCR is unavailable. Falling back to native text only.".to_string(),
                page: None,
            });
        }

        let manual_set: HashSet<u32> = ctx.ocr.manual_pages.iter().copied().collect();

        let mut reason_map: HashMap<u32, Vec<String>> = HashMap::new();
        for (p, r) in &detection.ocr_reasons_by_page {
            reason_map.insert(*p, r.clone());
        }
        for entry in &extraction.ocr_reasons_by_page {
            reason_map
                .entry(entry.page)
                .or_default()
                .extend(entry.reasons.iter().cloned());
        }

        let mut sections: Vec<String> = Vec::new();
        let total_pages = extraction.pages.len().max(detection.page_count as usize);

        let dpi = ctx
            .ocr
            .dpi_override
            .unwrap_or_else(|| ctx.ocr.quality.default_dpi())
            .clamp(96, 350);

        for pm in &extraction.pages {
            if ctx
                .cancel_flag
                .as_ref()
                .is_some_and(|f| f.load(Ordering::SeqCst))
            {
                return Err(AppError::Cancelled);
            }

            let page_num = pm.page + 1;
            let native_trimmed = pm.markdown.trim();
            let non_ws_chars = native_trimmed.chars().filter(|c| !c.is_whitespace()).count();
            let reasons = reason_map.get(&page_num).cloned().unwrap_or_default();
            let page_images = embedded_by_page.get(&page_num);
            let embedded_count = page_images.map(|v| v.len()).unwrap_or(0);

            let flagged_ocr = pm.needs_ocr
                || reasons.iter().any(|r| {
                    matches!(
                        r.as_str(),
                        "scanned"
                            | "no_text"
                            | "vector_text"
                            | "invisible_text_layer"
                            | "suspected_garbled_text"
                    )
                });
            let is_low_text = !flagged_ocr && non_ws_chars < LOW_TEXT_THRESHOLD_CHARS;

            // Smart 5-state classification
            let classification = if flagged_ocr {
                if embedded_count > 0 && non_ws_chars == 0 {
                    "image-based".to_string()
                } else {
                    "ocr-required".to_string()
                }
            } else if is_low_text {
                if embedded_count > 0 && non_ws_chars == 0 {
                    "image-based".to_string()
                } else {
                    "low-text".to_string()
                }
            } else if embedded_count > 0 {
                "mixed".to_string()
            } else {
                "text-based".to_string()
            };

            let should_ocr = ocr_ready
                && match effective_strategy {
                    PdfOcrStrategy::NativeOnly => false,
                    PdfOcrStrategy::ScannedOnly => {
                        flagged_ocr || is_low_text || (non_ws_chars == 0 && embedded_count > 0)
                    }
                    PdfOcrStrategy::AllPages => true,
                    PdfOcrStrategy::ManualPages => manual_set.contains(&page_num),
                };

            let mut page_parts: Vec<String> = Vec::new();
            let mut page_ocr_applied = false;
            let mut page_ocr_conf: Option<f32> = None;
            let mut page_has_content = false;

            if !native_trimmed.is_empty() {
                page_parts.push(native_trimmed.to_string());
                page_has_content = true;
            }

            if should_ocr {
                match Self::ocr_single_page(bytes, page_num, ctx) {
                    Ok(ocr_out) => {
                        total_ocr_duration_ms += ocr_out.duration_ms;
                        for l in &ocr_out.languages_used {
                            ocr_langs_used.insert(l.clone());
                        }
                        if ocr_out.word_count > 0 && !ocr_out.text.trim().is_empty() {
                            let merged = if native_trimmed.is_empty() {
                                ocr_out.text.trim().to_string()
                            } else {
                                Self::merge_native_and_ocr(native_trimmed, &ocr_out.text)
                            };

                            if !merged.is_empty() {
                                page_ocr_applied = true;
                                ocr_performed = true;
                                ocr_pages_count += 1;
                                page_ocr_conf = ocr_out.mean_confidence;
                                if let Some(c) = ocr_out.mean_confidence {
                                    ocr_conf_sum += c as f64;
                                    ocr_conf_count += 1;
                                }
                                let conf_str = ocr_out
                                    .mean_confidence
                                    .map(|c| format!(" | confidence: {:.1}%", c))
                                    .unwrap_or_default();
                                let cache_str = if ocr_out.from_cache { " | cached" } else { "" };
                                page_parts.push(format!(
                                    "<!-- ocr: page {} | lang: {}{}{} -->\n\n{}",
                                    page_num,
                                    ocr_out.languages_used.join("+"),
                                    conf_str,
                                    cache_str,
                                    merged
                                ));
                                page_has_content = true;
                            } else if !native_trimmed.is_empty() {
                                // Native text already covered the OCR output cleanly (no duplication)
                                page_ocr_applied = true;
                                ocr_performed = true;
                                ocr_pages_count += 1;
                                page_ocr_conf = ocr_out.mean_confidence;
                            }
                        } else {
                            warnings.push(ConversionWarning {
                                severity: WarningSeverity::Warning,
                                code: "OCR_NO_TEXT".to_string(),
                                message: format!(
                                    "Local OCR ran on page {} ({}) but recovered no readable text.",
                                    page_num,
                                    ocr_out.languages_used.join("+")
                                ),
                                page: Some(page_num),
                            });
                        }
                    }
                    Err(AppError::Cancelled) => return Err(AppError::Cancelled),
                    Err(e) => {
                        warnings.push(ConversionWarning {
                            severity: WarningSeverity::Warning,
                            code: "OCR_PAGE_FAILED".to_string(),
                            message: format!("OCR failed on page {}: {}", page_num, e),
                            page: Some(page_num),
                        });
                    }
                }
            }

            if !page_ocr_applied {
                if flagged_ocr {
                    scanned_pages.push(page_num);
                } else if is_low_text {
                    low_text_pages.push(page_num);
                } else {
                    native_text_pages += 1;
                }
            } else if !native_trimmed.is_empty() && !flagged_ocr && !is_low_text {
                native_text_pages += 1;
            }

            if !page_has_content {
                unrecoverable_pages += 1;
                if page_ocr_applied || should_ocr {
                    page_parts.push(format!(
                        "> *[Page {}: No recoverable text found after local OCR.]*",
                        page_num
                    ));
                } else if flagged_ocr || is_low_text {
                    page_parts.push(format!(
                        "> *[Page {}: Scanned or image-only page — no native text layer extracted. Local OCR was not performed.]*",
                        page_num
                    ));
                }
            }

            // Visual Preservation: extract embedded images and optionally full-page render
            let mut saved_on_page = 0usize;
            if extract_images {
                if let Some(imgs) = page_images {
                    for img in imgs {
                        let fname = format!("page-{:03}-image-{:03}.png", page_num, img.index_on_page);
                        page_parts.push(format!(
                            "![Page {} image {}](assets/{})",
                            page_num, img.index_on_page, fname
                        ));
                        image_references_count += 1;
                        saved_on_page += 1;
                        raw_assets.push(RawExtractedAsset {
                            filename: fname,
                            mime_type: "image/png".to_string(),
                            bytes: img.png_bytes.clone(),
                            width: img.width,
                            height: img.height,
                            page_or_slide: Some(page_num),
                            origin: img.origin.clone(),
                            is_full_page_render: false,
                            ocr_text: None,
                            ocr_confidence: None,
                        });
                    }
                }

                if matches!(ctx.visual_mode, VisualMode::FullVisual) {
                    match render_pdf_page_png(bytes, page_num, dpi.min(180), ctx.resource_root.as_deref()) {
                        Ok(rendered) => {
                            let fname = format!("page-{:03}-full.png", page_num);
                            page_parts.push(format!(
                                "![Page {} visual reference](assets/{})",
                                page_num, fname
                            ));
                            image_references_count += 1;
                            saved_on_page += 1;
                            raw_assets.push(RawExtractedAsset {
                                filename: fname,
                                mime_type: "image/png".to_string(),
                                bytes: rendered.png_bytes,
                                width: rendered.width,
                                height: rendered.height,
                                page_or_slide: Some(page_num),
                                origin: format!("page {} full visual render ({} DPI)", page_num, dpi.min(180)),
                                is_full_page_render: true,
                                ocr_text: None,
                                ocr_confidence: None,
                            });
                        }
                        Err(e) => {
                            warnings.push(ConversionWarning {
                                severity: WarningSeverity::Warning,
                                code: "PDF_RENDER_FAILED".to_string(),
                                message: format!("Could not render page {} visual reference: {}", page_num, e),
                                page: Some(page_num),
                            });
                        }
                    }
                }
            }

            if !page_parts.is_empty() {
                sections.push(format!(
                    "<!-- page {} -->\n\n{}",
                    page_num,
                    page_parts.join("\n\n")
                ));
            }

            page_reports.push(PdfPageReport {
                page: page_num,
                classification,
                char_count: non_ws_chars,
                needs_ocr: flagged_ocr && !page_ocr_applied,
                confidence: Some(detection.confidence),
                ocr_applied: page_ocr_applied,
                ocr_confidence: page_ocr_conf,
                image_count: embedded_count.max(saved_on_page),
            });
        }

        if !scanned_pages.is_empty() && !ocr_performed {
            let reason_summary = if scanned_pages.len() == total_pages && total_pages > 0 {
                format!(
                    "All {} page(s) appear scanned or image-only without usable native text. Local OCR was NOT performed.",
                    total_pages
                )
            } else {
                format!(
                    "Page(s) {} appear scanned, image-only, or have unreliable font encoding. Local OCR was NOT performed.",
                    format_page_list(&scanned_pages)
                )
            };
            warnings.push(ConversionWarning {
                severity: WarningSeverity::Warning,
                code: "PDF_NEEDS_OCR".to_string(),
                message: reason_summary,
                page: scanned_pages.first().copied(),
            });
        }

        if !low_text_pages.is_empty() {
            warnings.push(ConversionWarning {
                severity: WarningSeverity::Info,
                code: "PDF_LOW_TEXT".to_string(),
                message: format!(
                    "Page(s) {} yielded fewer than {} non-whitespace characters.",
                    format_page_list(&low_text_pages),
                    LOW_TEXT_THRESHOLD_CHARS
                ),
                page: low_text_pages.first().copied(),
            });
        }

        if !extraction.pages_with_tables.is_empty() {
            warnings.push(ConversionWarning {
                severity: WarningSeverity::Info,
                code: "PDF_TABLES_DETECTED".to_string(),
                message: format!(
                    "Detected table layout on page(s) {}; verify column alignment in Markdown Studio.",
                    format_page_list(&extraction.pages_with_tables)
                ),
                page: extraction.pages_with_tables.first().copied(),
            });
        }

        if !extraction.pages_with_columns.is_empty() {
            warnings.push(ConversionWarning {
                severity: WarningSeverity::Info,
                code: "PDF_MULTI_COLUMN".to_string(),
                message: format!(
                    "Detected multi-column layout on page(s) {}; reading order preserved best-effort.",
                    format_page_list(&extraction.pages_with_columns)
                ),
                page: extraction.pages_with_columns.first().copied(),
            });
        }

        let pdf_type = if (!scanned_pages.is_empty() || ocr_pages_count > 0) && native_text_pages > 0 {
            "Mixed".to_string()
        } else if !scanned_pages.is_empty() && native_text_pages == 0 && ocr_pages_count == 0 {
            if matches!(detection.pdf_type, PdfType::ImageBased) {
                "ImageBased".to_string()
            } else {
                "Scanned".to_string()
            }
        } else if ocr_pages_count > 0 && native_text_pages == 0 {
            "Scanned (OCR)".to_string()
        } else {
            Self::pdf_type_label(detection.pdf_type).to_string()
        };

        let markdown = sections.join("\n\n---\n\n");
        let avg_conf = if ocr_conf_count > 0 {
            Some(((ocr_conf_sum / ocr_conf_count as f64) * 10.0).round() as f32 / 10.0)
        } else {
            None
        };
        let mut langs_vec: Vec<String> = ocr_langs_used.into_iter().collect();
        langs_vec.sort();

        let report = ConversionReport {
            total_pages,
            native_text_pages,
            ocr_pages: ocr_pages_count,
            unrecoverable_pages,
            extracted_images_count: raw_assets.len(),
            image_references_count,
            ocr_languages_used: langs_vec,
            ocr_engine: if ocr_performed {
                Some("tesseract 5.5.6".to_string())
            } else {
                None
            },
            average_ocr_confidence: avg_conf,
            ocr_duration_ms: total_ocr_duration_ms,
            warnings_count: warnings.len(),
            markdown_size_bytes: markdown.len(),
            estimated_tokens: 0,
        };

        Ok(EngineOutput {
            markdown,
            engine_name: self.name().to_string(),
            engine_version: self.version().to_string(),
            warnings,
            pdf_inspection: Some(PdfInspection {
                pdf_type,
                total_pages,
                text_pages: native_text_pages,
                scanned_pages,
                low_text_pages,
                ocr_performed,
                pages: page_reports,
            }),
            archived_children: Vec::new(),
            raw_assets,
            conversion_report: Some(report),
        })
    }
}

fn format_page_list(pages: &[u32]) -> String {
    if pages.len() <= 10 {
        pages
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        let head = pages[..8]
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        format!("{} (+{} more)", head, pages.len() - 8)
    }
}
