use std::collections::HashSet;
use std::io::Cursor;
use std::path::Path;

use anydoc::{ConvertError, Format};
use image::ImageFormat;

use crate::engine::ocr::{LocalOcrProvider, OcrRunConfig, TesseractLocalOcr};
use crate::engine::pdf_engine::PdfInspectorEngine;
use crate::engine::{ConverterEngine, EngineContext, EngineOutput, RawExtractedAsset};
use crate::error::{AppError, AppResult};
use crate::models::{
    ConversionReport, ConversionWarning, DocumentFormat, VisualMode, WarningSeverity,
};

pub struct AnyDocEngine;

impl AnyDocEngine {
    fn map_format(format: DocumentFormat) -> Option<Format> {
        match format {
            DocumentFormat::Doc => Some(Format::Doc),
            DocumentFormat::Docx | DocumentFormat::Docm => Some(Format::Docx),
            DocumentFormat::Odt => Some(Format::Odt),
            DocumentFormat::Ppt => Some(Format::Ppt),
            DocumentFormat::Pptx => Some(Format::Pptx),
            DocumentFormat::Rtf => Some(Format::Rtf),
            DocumentFormat::Epub => Some(Format::Epub),
            DocumentFormat::Xlsx
            | DocumentFormat::Xls
            | DocumentFormat::Xlsm
            | DocumentFormat::Xlsb => Some(Format::Excel),
            DocumentFormat::Ods => Some(Format::Ods),
            DocumentFormat::Odp => Some(Format::Odp),
            DocumentFormat::Csv => Some(Format::Csv),
            _ => None,
        }
    }

    fn map_error(e: ConvertError) -> AppError {
        match e {
            ConvertError::Unsupported(msg) => AppError::UnsupportedFormat(msg),
            ConvertError::Encrypted => {
                AppError::Conversion("Document is encrypted or password-protected.".to_string())
            }
            ConvertError::NeedsOcr { pages, page_count } => AppError::Conversion(format!(
                "Pages {:?} of {} require OCR.",
                pages, page_count
            )),
            ConvertError::Malformed { part: Some(p), detail } => {
                AppError::Conversion(format!("Malformed document ({}): {}", p, detail))
            }
            ConvertError::Malformed { part: None, detail } => {
                AppError::Conversion(format!("Malformed document: {}", detail))
            }
            ConvertError::ResourceLimit { limit, detail } => {
                AppError::Security(format!("Safety limit exceeded ({}): {}", limit, detail))
            }
            ConvertError::MissingPart { part } => {
                AppError::Conversion(format!("Missing required document part: {}", part))
            }
            ConvertError::Io(io) => AppError::Io(io),
            other => AppError::Conversion(other.to_string()),
        }
    }

    fn is_supported_image_mime(mime: &str) -> bool {
        matches!(
            mime.to_ascii_lowercase().as_str(),
            "image/png"
                | "image/jpeg"
                | "image/jpg"
                | "image/gif"
                | "image/bmp"
                | "image/webp"
                | "image/tiff"
        )
    }

    fn parse_slide_or_page_hint(origin: &str) -> Option<u32> {
        let lower = origin.to_ascii_lowercase();
        for marker in ["slide", "page", "image"] {
            if let Some(pos) = lower.find(marker) {
                let digits: String = lower[pos + marker.len()..]
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(n) = digits.parse::<u32>() {
                    if n > 0 {
                        return Some(n);
                    }
                }
            }
        }
        None
    }
}

impl ConverterEngine for AnyDocEngine {
    fn name(&self) -> &'static str {
        "anydoc"
    }

    fn version(&self) -> &'static str {
        "0.2.5"
    }

    fn supports(&self, format: DocumentFormat) -> bool {
        Self::map_format(format).is_some()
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
        format: DocumentFormat,
        ctx: &EngineContext,
    ) -> AppResult<EngineOutput> {
        let ad_format = Self::map_format(format).ok_or_else(|| {
            AppError::UnsupportedFormat(format!("Unsupported by anydoc: {}", format.as_str()))
        })?;

        let mut warnings = Vec::new();
        if matches!(format, DocumentFormat::Docm | DocumentFormat::Xlsm) {
            warnings.push(ConversionWarning {
                severity: WarningSeverity::Info,
                code: "MACROS_IGNORED".to_string(),
                message: "Macro-enabled Office container detected; VBA macros were never executed."
                    .to_string(),
                page: None,
            });
        }

        let mut markdown = anydoc::to_markdown_bytes(bytes, ad_format).map_err(Self::map_error)?;
        let mut raw_assets: Vec<RawExtractedAsset> = Vec::new();
        let mut image_refs = 0usize;
        let mut ocr_langs_used: HashSet<String> = HashSet::new();
        let mut ocr_conf_sum = 0.0f64;
        let mut ocr_conf_count = 0usize;
        let mut ocr_duration_ms = 0u64;
        let mut ocr_ran_count = 0usize;

        let want_visuals = !matches!(ctx.visual_mode, VisualMode::TextOnly);
        let want_image_ocr = ctx.ocr.enabled && ctx.ocr.ocr_embedded_images;

        if want_visuals || want_image_ocr {
            if let Ok(doc) = anydoc::to_document(bytes, ad_format) {
                let ocr_provider = TesseractLocalOcr::new(
                    ctx.resource_root.clone(),
                    ctx.user_tessdata_dir.clone(),
                );
                let mut asset_sections = Vec::new();
                let mut img_idx = 0u32;

                for asset in &doc.assets {
                    if !Self::is_supported_image_mime(&asset.media_type) {
                        continue;
                    }
                    let Ok(dyn_img) = image::load_from_memory(&asset.bytes) else {
                        continue;
                    };
                    if dyn_img.width() < 24 || dyn_img.height() < 24 {
                        continue;
                    }
                    let mut png_bytes = Vec::new();
                    if dyn_img
                        .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
                        .is_err()
                    {
                        continue;
                    }

                    img_idx += 1;
                    let fname = format!("image-{:03}.png", img_idx);
                    let page_hint = Self::parse_slide_or_page_hint(&asset.origin_part);

                    let mut ocr_text_opt: Option<String> = None;
                    let mut ocr_conf_opt: Option<f32> = None;

                    if want_image_ocr && ocr_provider.is_available() {
                        let run_cfg = OcrRunConfig {
                            languages: ctx.ocr.languages.clone(),
                            quality: ctx.ocr.quality,
                            psm: 3,
                            use_cache: true,
                            user_tessdata_dir: ctx.user_tessdata_dir.clone(),
                            cache_db: ctx.cache_db.clone(),
                        };
                        match ocr_provider.ocr_image_bytes(
                            &png_bytes,
                            &run_cfg,
                            ctx.cancel_flag.as_deref(),
                        ) {
                            Ok(ocr_out) => {
                                ocr_duration_ms += ocr_out.duration_ms;
                                for l in &ocr_out.languages_used {
                                    ocr_langs_used.insert(l.clone());
                                }
                                if ocr_out.word_count > 0 && !ocr_out.text.trim().is_empty() {
                                    let unique =
                                        PdfInspectorEngine::merge_native_and_ocr(&markdown, &ocr_out.text);
                                    if !unique.is_empty() {
                                        ocr_ran_count += 1;
                                        ocr_conf_opt = ocr_out.mean_confidence;
                                        if let Some(c) = ocr_out.mean_confidence {
                                            ocr_conf_sum += c as f64;
                                            ocr_conf_count += 1;
                                        }
                                        ocr_text_opt = Some(unique);
                                    }
                                }
                            }
                            Err(AppError::Cancelled) => return Err(AppError::Cancelled),
                            Err(e) => {
                                warnings.push(ConversionWarning {
                                    severity: WarningSeverity::Warning,
                                    code: "OCR_IMAGE_FAILED".to_string(),
                                    message: format!(
                                        "OCR failed on embedded image '{}': {}",
                                        asset.origin_part, e
                                    ),
                                    page: page_hint,
                                });
                            }
                        }
                    }

                    if want_visuals {
                        let mut sec = format!(
                            "![Embedded image {} ({})](assets/{})",
                            img_idx, asset.origin_part, fname
                        );
                        image_refs += 1;
                        if let Some(ref ot) = ocr_text_opt {
                            let conf_str = ocr_conf_opt
                                .map(|c| format!(" | confidence: {:.1}%", c))
                                .unwrap_or_default();
                            sec.push_str(&format!(
                                "\n\n<!-- ocr: {}{} -->\n\n{}",
                                fname, conf_str, ot
                            ));
                        }
                        asset_sections.push(sec);
                        raw_assets.push(RawExtractedAsset {
                            filename: fname,
                            mime_type: "image/png".to_string(),
                            bytes: png_bytes,
                            width: dyn_img.width(),
                            height: dyn_img.height(),
                            page_or_slide: page_hint,
                            origin: asset.origin_part.clone(),
                            is_full_page_render: false,
                            ocr_text: ocr_text_opt,
                            ocr_confidence: ocr_conf_opt,
                        });
                    } else if let Some(ref ot) = ocr_text_opt {
                        let conf_str = ocr_conf_opt
                            .map(|c| format!(" | confidence: {:.1}%", c))
                            .unwrap_or_default();
                        asset_sections.push(format!(
                            "<!-- ocr: {}{} -->\n\n{}",
                            asset.origin_part, conf_str, ot
                        ));
                    }
                }

                if !asset_sections.is_empty() {
                    if !markdown.trim().is_empty() {
                        markdown.push_str("\n\n---\n\n");
                    }
                    markdown.push_str("## Embedded Visual Assets\n\n");
                    markdown.push_str(&asset_sections.join("\n\n"));
                }
            }
        }

        if markdown.trim().is_empty() {
            warnings.push(ConversionWarning {
                severity: WarningSeverity::Warning,
                code: "EMPTY_EXTRACTION".to_string(),
                message: "No textual content could be extracted from this document.".to_string(),
                page: None,
            });
        }

        let avg_conf = if ocr_conf_count > 0 {
            Some(((ocr_conf_sum / ocr_conf_count as f64) * 10.0).round() as f32 / 10.0)
        } else {
            None
        };
        let mut langs_vec: Vec<String> = ocr_langs_used.into_iter().collect();
        langs_vec.sort();

        let report = if !raw_assets.is_empty() || ocr_ran_count > 0 {
            Some(ConversionReport {
                total_pages: 0,
                native_text_pages: 0,
                ocr_pages: ocr_ran_count,
                unrecoverable_pages: 0,
                extracted_images_count: raw_assets.len(),
                image_references_count: image_refs,
                ocr_languages_used: langs_vec,
                ocr_engine: if ocr_ran_count > 0 {
                    Some("tesseract 5.5.6".to_string())
                } else {
                    None
                },
                average_ocr_confidence: avg_conf,
                ocr_duration_ms,
                warnings_count: warnings.len(),
                markdown_size_bytes: markdown.len(),
                estimated_tokens: 0,
            })
        } else {
            None
        };

        Ok(EngineOutput {
            markdown,
            engine_name: self.name().to_string(),
            engine_version: self.version().to_string(),
            warnings,
            pdf_inspection: None,
            archived_children: Vec::new(),
            raw_assets,
            conversion_report: report,
        })
    }
}
