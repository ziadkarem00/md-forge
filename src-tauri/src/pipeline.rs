use chrono::Utc;
use once_cell::sync::Lazy;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use crate::cleaner::{apply_profile, build_frontmatter, CleanMetadata};
use crate::db::Database;
use crate::engine::{EngineContext, EngineRegistry};
use crate::error::AppResult;
use crate::files::{
    file_stem_sanitized, resolve_output_md_path, sanitize_filename, strip_windows_verbatim,
    validate_input_file, validate_output_dir, write_text_atomic,
};
use crate::markdown::{extract_headings, extract_page_references};
use crate::models::{
    ConversionProfile, ConversionReport, ConversionWarning, ConvertedDocument, ExtractedAsset,
    OcrOptions, TokenizerMode, VisualMode, WarningSeverity,
};
use crate::tokenizer::compute_metrics;

static ASSET_REF_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"!\[[^\]]*\]\((?:\.\./)?assets/([^)\s]+)\)").expect("valid regex"));

pub struct ConvertOptions<'a> {
    pub profile: ConversionProfile,
    pub tokenizer: TokenizerMode,
    pub output_dir: Option<&'a Path>,
    pub write_individual_file: bool,
    pub overwrite_existing: bool,
    pub include_metadata_frontmatter: bool,
    pub visual_mode: VisualMode,
    pub ocr: OcrOptions,
    pub assets_root: Option<&'a Path>,
    pub resource_root: Option<PathBuf>,
    pub user_tessdata_dir: Option<PathBuf>,
    pub cache_db: Option<Arc<Database>>,
    pub cancel_flag: Option<Arc<AtomicBool>>,
}

impl<'a> ConvertOptions<'a> {
    pub fn simple(profile: ConversionProfile, tokenizer: TokenizerMode) -> Self {
        Self {
            profile,
            tokenizer,
            output_dir: None,
            write_individual_file: false,
            overwrite_existing: true,
            include_metadata_frontmatter: false,
            visual_mode: VisualMode::TextOnly,
            ocr: OcrOptions::default(),
            assets_root: None,
            resource_root: None,
            user_tessdata_dir: None,
            cache_db: None,
            cancel_flag: None,
        }
    }
}

/// Count how many Markdown image references point to `assets/...`.
pub fn count_asset_references(markdown: &str) -> usize {
    ASSET_REF_RE.find_iter(markdown).count()
}

/// Execute the full local conversion pipeline for a single validated file path:
/// read -> sha256 -> detect -> engine convert (with optional OCR & visual extraction)
/// -> persist assets -> profile clean -> optional frontmatter -> token metrics
/// -> finalize ConversionReport -> optional atomic `.md` (+ `assets/`) export.
pub fn convert_file(
    raw_path: &str,
    opts: &ConvertOptions<'_>,
) -> AppResult<ConvertedDocument> {
    let canonical = validate_input_file(raw_path)?;
    let bytes = fs::read(&canonical)?;
    let original_size_bytes = bytes.len() as u64;
    let filename = canonical
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("document")
        .to_string();

    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let sha256 = hex::encode(hasher.finalize());

    let doc_id = uuid::Uuid::new_v4().to_string();
    let registry = EngineRegistry::new();
    let ctx = EngineContext {
        visual_mode: opts.visual_mode,
        ocr: opts.ocr.clone(),
        resource_root: opts.resource_root.clone(),
        user_tessdata_dir: opts.user_tessdata_dir.clone(),
        cache_db: opts.cache_db.clone(),
        cancel_flag: opts.cancel_flag.clone(),
    };

    let (format, engine_out) = registry.convert_bytes_with_ctx(&canonical, &bytes, &ctx)?;

    // Persist extracted visual assets under `<assets_root>/<doc_id>/`
    let mut persisted_assets: Vec<ExtractedAsset> = Vec::new();
    if !engine_out.raw_assets.is_empty() {
        let managed_root = opts
            .assets_root
            .map(|p| p.to_path_buf())
            .or_else(|| opts.output_dir.map(|d| d.join(".mdforge-assets")))
            .unwrap_or_else(|| std::env::temp_dir().join("md-forge-assets"));
        let doc_assets_dir = managed_root.join(&doc_id);
        fs::create_dir_all(&doc_assets_dir)?;

        for raw in engine_out.raw_assets {
            let safe_name = sanitize_filename(&raw.filename);
            let target_path = doc_assets_dir.join(&safe_name);
            if !target_path.starts_with(&doc_assets_dir) {
                continue;
            }
            fs::write(&target_path, &raw.bytes)?;
            persisted_assets.push(ExtractedAsset {
                id: uuid::Uuid::new_v4().to_string(),
                filename: safe_name.clone(),
                relative_path: format!("assets/{}", safe_name),
                absolute_path: strip_windows_verbatim(&target_path),
                mime_type: raw.mime_type,
                size_bytes: raw.bytes.len() as u64,
                width: raw.width,
                height: raw.height,
                page_or_slide: raw.page_or_slide,
                origin: raw.origin,
                is_full_page_render: raw.is_full_page_render,
                ocr_text: raw.ocr_text,
                ocr_confidence: raw.ocr_confidence,
            });
        }
    }

    let raw_markdown = engine_out.markdown;
    let (cleaned_markdown, clean_notes) = apply_profile(&raw_markdown, opts.profile);

    let mut warnings: Vec<ConversionWarning> = engine_out.warnings;
    for note in clean_notes {
        warnings.push(ConversionWarning {
            severity: WarningSeverity::Info,
            code: "CLEANING_NOTE".to_string(),
            message: note,
            page: None,
        });
    }

    let page_references = extract_page_references(&cleaned_markdown);
    let timestamp = Utc::now().to_rfc3339();

    let preliminary_tokens =
        compute_metrics(&raw_markdown, &cleaned_markdown, &cleaned_markdown, opts.tokenizer);

    let final_markdown = if matches!(opts.profile, ConversionProfile::AiReady)
        && opts.include_metadata_frontmatter
    {
        let fm = build_frontmatter(
            &CleanMetadata {
                filename: &filename,
                source_format: format.as_str(),
                engine_name: &engine_out.engine_name,
                engine_version: &engine_out.engine_version,
                timestamp: &timestamp,
                tokenizer: opts.tokenizer.as_str(),
                estimated_tokens: preliminary_tokens.final_tokens,
                page_references: &page_references,
            },
            opts.profile,
        );
        format!("{}{}", fm, cleaned_markdown)
    } else {
        cleaned_markdown.clone()
    };

    let tokens = compute_metrics(&raw_markdown, &cleaned_markdown, &final_markdown, opts.tokenizer);
    let headings = extract_headings(&final_markdown);
    let markdown_size_bytes = final_markdown.len();
    let image_ref_count = count_asset_references(&final_markdown);

    let conversion_report = {
        let mut r = engine_out
            .conversion_report
            .unwrap_or_else(|| ConversionReport {
                total_pages: engine_out
                    .pdf_inspection
                    .as_ref()
                    .map(|p| p.total_pages)
                    .unwrap_or(0),
                native_text_pages: engine_out
                    .pdf_inspection
                    .as_ref()
                    .map(|p| p.text_pages)
                    .unwrap_or(0),
                ocr_pages: 0,
                unrecoverable_pages: 0,
                extracted_images_count: persisted_assets.len(),
                image_references_count: image_ref_count,
                ocr_languages_used: Vec::new(),
                ocr_engine: None,
                average_ocr_confidence: None,
                ocr_duration_ms: 0,
                warnings_count: warnings.len(),
                markdown_size_bytes,
                estimated_tokens: tokens.final_tokens,
            });
        r.extracted_images_count = persisted_assets.len();
        r.image_references_count = image_ref_count;
        r.warnings_count = warnings.len();
        r.markdown_size_bytes = markdown_size_bytes;
        r.estimated_tokens = tokens.final_tokens;
        Some(r)
    };

    let output_path = if opts.write_individual_file {
        if let Some(dir) = opts.output_dir {
            let valid_dir = validate_output_dir(&dir.to_string_lossy())?;
            if !persisted_assets.is_empty() {
                // Keep document Markdown + assets/ folder co-located so relative links resolve on disk
                let stem = file_stem_sanitized(&filename);
                let mut doc_dir = valid_dir.join(&stem);
                if !opts.overwrite_existing && doc_dir.exists() {
                    for i in 1..=9999 {
                        let cand = valid_dir.join(format!("{}-{}", stem, i));
                        if !cand.exists() {
                            doc_dir = cand;
                            break;
                        }
                    }
                }
                let out_assets_dir = doc_dir.join("assets");
                fs::create_dir_all(&out_assets_dir)?;
                for asset in &persisted_assets {
                    let src = Path::new(&asset.absolute_path);
                    let dst = out_assets_dir.join(sanitize_filename(&asset.filename));
                    if src.is_file() && dst.starts_with(&out_assets_dir) {
                        let _ = fs::copy(src, dst);
                    }
                }
                let target = doc_dir.join(format!("{}.md", stem));
                write_text_atomic(&target, &final_markdown)?;
                Some(strip_windows_verbatim(&target))
            } else {
                let target = resolve_output_md_path(&valid_dir, &filename, opts.overwrite_existing)?;
                write_text_atomic(&target, &final_markdown)?;
                Some(strip_windows_verbatim(&target))
            }
        } else {
            None
        }
    } else {
        None
    };

    Ok(ConvertedDocument {
        id: doc_id,
        source_path: strip_windows_verbatim(&canonical),
        filename,
        format,
        original_size_bytes,
        markdown_size_bytes,
        output_path,
        profile: opts.profile,
        engine_name: engine_out.engine_name,
        engine_version: engine_out.engine_version,
        raw_markdown,
        markdown: final_markdown,
        tokens,
        warnings,
        pdf_inspection: engine_out.pdf_inspection,
        headings,
        page_references,
        created_at: timestamp.clone(),
        updated_at: timestamp,
        sha256,
        archived_children: engine_out.archived_children,
        visual_mode: opts.visual_mode,
        assets: persisted_assets,
        conversion_report,
    })
}
