use std::path::Path;

use crate::engine::ocr::{LocalOcrProvider, OcrRunConfig, TesseractLocalOcr};
use crate::engine::{ConverterEngine, EngineContext, EngineOutput, RawExtractedAsset};
use crate::error::{AppError, AppResult};
use crate::models::{ConversionReport, ConversionWarning, DocumentFormat, VisualMode, WarningSeverity};

pub struct ImageEngine;

impl ConverterEngine for ImageEngine {
    fn name(&self) -> &'static str {
        "md-forge/image"
    }

    fn version(&self) -> &'static str {
        env!("CARGO_PKG_VERSION")
    }

    fn supports(&self, format: DocumentFormat) -> bool {
        matches!(
            format,
            DocumentFormat::Png | DocumentFormat::Jpeg | DocumentFormat::Tiff
        )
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
        path: &Path,
        bytes: &[u8],
        _format: DocumentFormat,
        ctx: &EngineContext,
    ) -> AppResult<EngineOutput> {
        let dyn_img = image::load_from_memory(bytes)
            .map_err(|e| AppError::Conversion(format!("Invalid or unreadable image: {}", e)))?;
        let width = dyn_img.width();
        let height = dyn_img.height();

        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("image");
        let filename = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("image");

        let mut png_bytes = Vec::new();
        dyn_img
            .write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .map_err(|e| AppError::Conversion(format!("Failed encoding image to PNG: {}", e)))?;

        let mut warnings = Vec::new();
        let mut raw_assets = Vec::new();
        let mut sections = vec![format!("# {}", stem)];

        let include_visual = !matches!(ctx.visual_mode, VisualMode::TextOnly);
        let asset_name = "image-001.png".to_string();

        let mut ocr_text_opt: Option<String> = None;
        let mut ocr_conf_opt: Option<f32> = None;
        let mut ocr_duration_ms = 0u64;
        let mut ocr_languages_used = Vec::new();
        let mut ocr_engine_used: Option<String> = None;
        let mut ocr_pages = 0usize;
        let mut unrecoverable_pages = 0usize;

        if ctx.ocr.enabled {
            let provider = TesseractLocalOcr::new(
                ctx.resource_root.clone(),
                ctx.user_tessdata_dir.clone(),
            );
            let run_cfg = OcrRunConfig {
                languages: ctx.ocr.languages.clone(),
                quality: ctx.ocr.quality,
                psm: 3,
                use_cache: true,
                user_tessdata_dir: ctx.user_tessdata_dir.clone(),
                cache_db: ctx.cache_db.clone(),
            };
            let out = provider.ocr_image_bytes(&png_bytes, &run_cfg, ctx.cancel_flag.as_deref())?;
            ocr_duration_ms = out.duration_ms;
            ocr_languages_used = out.languages_used.clone();
            ocr_engine_used = Some(provider.name().to_string());
            ocr_conf_opt = out.mean_confidence;

            if out.word_count == 0 || out.text.trim().is_empty() {
                unrecoverable_pages = 1;
                warnings.push(ConversionWarning {
                    severity: WarningSeverity::Warning,
                    code: "OCR_NO_TEXT".to_string(),
                    message: format!(
                        "Local OCR ran on '{}' ({}) but detected no readable text.",
                        filename,
                        out.languages_used.join("+")
                    ),
                    page: Some(1),
                });
                sections.push("> *[No readable text detected by local OCR.]*".to_string());
            } else {
                ocr_pages = 1;
                let conf_str = out
                    .mean_confidence
                    .map(|c| format!(" | confidence: {:.1}%", c))
                    .unwrap_or_default();
                let cache_tag = if out.from_cache { " | cached" } else { "" };
                sections.push(format!(
                    "<!-- ocr: image | lang: {}{}{} -->\n\n{}",
                    out.languages_used.join("+"),
                    conf_str,
                    cache_tag,
                    out.text
                ));
                ocr_text_opt = Some(out.text);
            }
        } else {
            unrecoverable_pages = 1;
            warnings.push(ConversionWarning {
                severity: WarningSeverity::Info,
                code: "OCR_DISABLED_FOR_IMAGE".to_string(),
                message: "Local OCR is disabled (opt-in). Enable Local OCR to extract text from standalone images.".to_string(),
                page: Some(1),
            });
            sections.push(
                "> *[Image imported without OCR. Enable Local OCR in Converter settings to extract text.]*"
                    .to_string(),
            );
        }

        let mut image_refs = 0usize;
        if include_visual {
            sections.push(format!("![{}](assets/{})", stem, asset_name));
            image_refs = 1;
            raw_assets.push(RawExtractedAsset {
                filename: asset_name,
                mime_type: "image/png".to_string(),
                bytes: png_bytes,
                width,
                height,
                page_or_slide: Some(1),
                origin: filename.to_string(),
                is_full_page_render: false,
                ocr_text: ocr_text_opt,
                ocr_confidence: ocr_conf_opt,
            });
        }

        let markdown = sections.join("\n\n");
        let report = ConversionReport {
            total_pages: 1,
            native_text_pages: 0,
            ocr_pages,
            unrecoverable_pages,
            extracted_images_count: raw_assets.len(),
            image_references_count: image_refs,
            ocr_languages_used,
            ocr_engine: ocr_engine_used,
            average_ocr_confidence: ocr_conf_opt,
            ocr_duration_ms,
            warnings_count: warnings.len(),
            markdown_size_bytes: markdown.len(),
            estimated_tokens: 0,
        };

        Ok(EngineOutput {
            markdown,
            engine_name: if ocr_pages > 0 {
                "tesseract".to_string()
            } else {
                self.name().to_string()
            },
            engine_version: if ocr_pages > 0 {
                "5.5.6".to_string()
            } else {
                self.version().to_string()
            },
            warnings,
            pdf_inspection: None,
            archived_children: Vec::new(),
            raw_assets,
            conversion_report: Some(report),
        })
    }
}
