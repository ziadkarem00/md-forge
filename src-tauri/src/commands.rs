use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;

use crate::detect::detect_format_by_extension;
use crate::engine::ocr::TesseractLocalOcr;
use crate::engine::pdf_engine::PdfInspectorEngine;
use crate::engine::{EngineContext, EngineInfo, EngineRegistry};
use crate::error::{AppError, AppResult};
use crate::files::{
    inspect_input_paths, sanitize_filename, strip_windows_verbatim, validate_output_dir,
    write_text_atomic,
};
use crate::markdown::{extract_headings, extract_page_references, has_unclosed_code_fence};
use crate::models::{
    AppSettings, BatchConvertRequest, BatchConvertSummary, BatchFileError, BatchProgressEvent,
    ContextPackRecord, ConvertedDocument, DashboardStats, DocumentFormat, HistoryRecord,
    MarkdownAnalysis, OcrEngineStatus, OcrOptions, OcrQuality, PackExportRequest,
    PackExportResult, PackPreview, PackPreviewRequest, PdfOcrStrategy, QueuedFileInfo,
    TokenizerMode,
};
use crate::packager::{build_pack_preview, export_pack};
use crate::pipeline::{convert_file, ConvertOptions};
use crate::state::AppState;
use crate::tokenizer::compute_metrics;

#[tauri::command]
pub fn get_dashboard_stats(state: State<'_, AppState>) -> AppResult<DashboardStats> {
    state.db.dashboard_stats()
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppResult<AppSettings> {
    state.db.load_settings()
}

#[tauri::command]
pub fn save_settings(state: State<'_, AppState>, settings: AppSettings) -> AppResult<AppSettings> {
    if !settings.default_output_dir.trim().is_empty() {
        let _ = validate_output_dir(&settings.default_output_dir)?;
    }
    state.db.save_settings(&settings)?;
    state.db.load_settings()
}

#[tauri::command]
pub fn get_engine_info() -> Vec<EngineInfo> {
    EngineRegistry::new().engine_info()
}

#[tauri::command]
pub fn get_ocr_status(state: State<'_, AppState>) -> AppResult<OcrEngineStatus> {
    let provider = TesseractLocalOcr::new(
        state.resource_root.clone(),
        Some(state.user_tessdata_dir()),
    );
    let cache_entries = state.db.count_ocr_cache().unwrap_or(0);
    Ok(provider.status(cache_entries))
}

#[tauri::command]
pub fn clear_ocr_cache(state: State<'_, AppState>) -> AppResult<usize> {
    state.db.clear_ocr_cache()
}

#[tauri::command]
pub fn open_user_tessdata_dir(app: AppHandle, state: State<'_, AppState>) -> AppResult<String> {
    let dir = state.user_tessdata_dir();
    if !dir.exists() {
        fs::create_dir_all(&dir)?;
    }
    let clean = strip_windows_verbatim(&dir);
    app.opener()
        .reveal_item_in_dir(&dir)
        .map_err(|e| AppError::Io(std::io::Error::other(e.to_string())))?;
    Ok(clean)
}

#[tauri::command]
pub fn get_document_asset_data_url(
    state: State<'_, AppState>,
    doc_id: String,
    filename: String,
) -> AppResult<String> {
    let safe_id = sanitize_filename(&doc_id);
    let raw_file = filename
        .trim()
        .trim_start_matches("../")
        .trim_start_matches("assets/");
    let safe_name = sanitize_filename(raw_file);
    let base_dir = state.assets_root().join(&safe_id);
    let target = base_dir.join(&safe_name);

    let canon_base = fs::canonicalize(&base_dir)
        .map_err(|_| AppError::NotFound("Document assets directory not found.".to_string()))?;
    let canon_target = fs::canonicalize(&target)
        .map_err(|_| AppError::NotFound(format!("Asset '{}' not found.", safe_name)))?;

    if !canon_target.starts_with(&canon_base) {
        return Err(AppError::Security("Asset path traversal blocked.".to_string()));
    }

    let bytes = fs::read(&canon_target)?;
    let mime = match canon_target
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("tif") | Some("tiff") => "image/tiff",
        _ => "image/png",
    };

    Ok(format!(
        "data:{};base64,{}",
        mime,
        BASE64_STANDARD.encode(&bytes)
    ))
}

#[tauri::command]
pub fn open_source_document(app: AppHandle, path: String) -> AppResult<()> {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(AppError::InvalidPath("Path cannot be empty".to_string()));
    }
    let p = Path::new(trimmed);
    if !p.is_file() {
        return Err(AppError::NotFound(format!(
            "Original source file not found: {}",
            trimmed
        )));
    }
    app.opener()
        .open_path(trimmed, None::<&str>)
        .map_err(|e| AppError::Io(std::io::Error::other(e.to_string())))
}

#[tauri::command]
pub fn inspect_paths(paths: Vec<String>) -> AppResult<Vec<QueuedFileInfo>> {
    inspect_input_paths(&paths)
}

#[tauri::command]
pub async fn start_batch_convert(
    app: AppHandle,
    state: State<'_, AppState>,
    request: BatchConvertRequest,
) -> AppResult<BatchConvertSummary> {
    if request.paths.is_empty() {
        return Err(AppError::Validation("No files queued for conversion.".to_string()));
    }

    let settings = state.db.load_settings()?;
    let output_dir_str = if request.output_dir.trim().is_empty() {
        settings.default_output_dir.clone()
    } else {
        request.output_dir.clone()
    };

    let validated_output_dir = if request.write_individual_files {
        let d = validate_output_dir(&output_dir_str)?;
        let _ = state
            .db
            .push_recent_output_dir(&strip_windows_verbatim(&d));
        Some(d)
    } else {
        None
    };

    let cancel_flag = state.register_job(&request.job_id);
    let db = state.db.clone();
    let assets_root = state.assets_root();
    let resource_root = state.resource_root.clone();
    let user_tessdata_dir = state.user_tessdata_dir();
    let job_id = request.job_id.clone();
    let paths = request.paths.clone();
    let total = paths.len();
    let profile = request.profile;
    let tokenizer = request.tokenizer;
    let write_files = request.write_individual_files;
    let overwrite = request.overwrite_existing;
    let include_fm = settings.include_metadata_frontmatter;
    let visual_mode = request.visual_mode;
    let ocr_opts = request.ocr.clone();

    let summary = tokio::task::spawn_blocking(move || {
        let mut documents = Vec::new();
        let mut errors = Vec::new();
        let mut cancelled = false;
        let mut used_stems_in_batch = std::collections::HashSet::<String>::new();

        for (idx, path) in paths.into_iter().enumerate() {
            let filename = Path::new(&path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("file")
                .to_string();

            if cancel_flag.load(Ordering::SeqCst) {
                cancelled = true;
                let _ = app.emit(
                    "batch-progress",
                    BatchProgressEvent {
                        job_id: job_id.clone(),
                        path,
                        filename,
                        status: "cancelled".to_string(),
                        index: idx + 1,
                        total,
                        document: None,
                        error: Some("Cancelled by user".to_string()),
                    },
                );
                continue;
            }

            let _ = app.emit(
                "batch-progress",
                BatchProgressEvent {
                    job_id: job_id.clone(),
                    path: path.clone(),
                    filename: filename.clone(),
                    status: "processing".to_string(),
                    index: idx + 1,
                    total,
                    document: None,
                    error: None,
                },
            );

            // Within a single batch, avoid silently overwriting an earlier output from a
            // different source folder that shares the same filename stem.
            let stem_key = crate::files::file_stem_sanitized(&filename).to_ascii_lowercase();
            let effective_overwrite = if used_stems_in_batch.insert(stem_key) {
                overwrite
            } else {
                false
            };

            let opts = ConvertOptions {
                profile,
                tokenizer,
                output_dir: validated_output_dir.as_deref(),
                write_individual_file: write_files,
                overwrite_existing: effective_overwrite,
                include_metadata_frontmatter: include_fm,
                visual_mode,
                ocr: ocr_opts.clone(),
                assets_root: Some(&assets_root),
                resource_root: resource_root.clone(),
                user_tessdata_dir: Some(user_tessdata_dir.clone()),
                cache_db: Some(db.clone()),
                cancel_flag: Some(cancel_flag.clone()),
            };

            match convert_file(&path, &opts) {
                Ok(doc) => {
                    let _ = db.upsert_document(&doc);
                    let _ = app.emit(
                        "batch-progress",
                        BatchProgressEvent {
                            job_id: job_id.clone(),
                            path,
                            filename,
                            status: "completed".to_string(),
                            index: idx + 1,
                            total,
                            document: Some(doc.clone()),
                            error: None,
                        },
                    );
                    documents.push(doc);
                }
                Err(crate::error::AppError::Cancelled) => {
                    cancelled = true;
                    let _ = app.emit(
                        "batch-progress",
                        BatchProgressEvent {
                            job_id: job_id.clone(),
                            path,
                            filename,
                            status: "cancelled".to_string(),
                            index: idx + 1,
                            total,
                            document: None,
                            error: Some("Cancelled by user".to_string()),
                        },
                    );
                }
                Err(err) => {
                    let msg = err.to_string();
                    let fmt = detect_format_by_extension(Path::new(&path));
                    let _ = db.record_failure(&path, &filename, fmt, profile, tokenizer, &msg);
                    let _ = app.emit(
                        "batch-progress",
                        BatchProgressEvent {
                            job_id: job_id.clone(),
                            path: path.clone(),
                            filename: filename.clone(),
                            status: "failed".to_string(),
                            index: idx + 1,
                            total,
                            document: None,
                            error: Some(msg.clone()),
                        },
                    );
                    errors.push(BatchFileError {
                        path,
                        filename,
                        error: msg,
                    });
                }
            }
        }

        BatchConvertSummary {
            job_id,
            total,
            succeeded: documents.len(),
            failed: errors.len(),
            cancelled,
            documents,
            errors,
        }
    })
    .await
    .map_err(|e| AppError::Internal(format!("Background worker failed: {}", e)))?;

    state.remove_job(&request.job_id);
    Ok(summary)
}

#[tauri::command]
pub async fn retry_pdf_page_ocr(
    state: State<'_, AppState>,
    doc_id: String,
    page: u32,
    languages: Vec<String>,
    quality: OcrQuality,
    tokenizer: TokenizerMode,
) -> AppResult<ConvertedDocument> {
    let mut doc = state.db.get_document(&doc_id)?;
    if doc.format != DocumentFormat::Pdf {
        return Err(AppError::Validation(
            "Per-page OCR retry is only available for PDF documents.".to_string(),
        ));
    }
    let pdf_path = doc.source_path.clone();
    let resource_root = state.resource_root.clone();
    let user_tessdata_dir = state.user_tessdata_dir();
    let db = state.db.clone();

    let ocr_out = tokio::task::spawn_blocking(move || {
        let bytes = fs::read(&pdf_path).map_err(|e| {
            AppError::InvalidPath(format!("Cannot read source PDF '{}': {}", pdf_path, e))
        })?;
        let ctx = EngineContext {
            visual_mode: doc.visual_mode,
            ocr: OcrOptions {
                enabled: true,
                languages,
                quality,
                pdf_strategy: PdfOcrStrategy::ManualPages,
                manual_pages: vec![page],
                ocr_embedded_images: false,
                dpi_override: None,
            },
            resource_root,
            user_tessdata_dir: Some(user_tessdata_dir),
            cache_db: Some(db),
            cancel_flag: None,
        };
        PdfInspectorEngine::ocr_single_page(&bytes, page, &ctx)
    })
    .await
    .map_err(|e| AppError::Internal(format!("OCR retry task failed: {}", e)))??;

    // Update page section in Markdown
    let marker = format!("<!-- page {} -->", page);
    let conf_str = ocr_out
        .mean_confidence
        .map(|c| format!(" | confidence: {:.1}%", c))
        .unwrap_or_default();
    let ocr_block = format!(
        "<!-- ocr: page {} | lang: {}{} -->\n\n{}",
        page,
        ocr_out.languages_used.join("+"),
        conf_str,
        if ocr_out.text.trim().is_empty() {
            "> *[No readable text found on retry.]*".to_string()
        } else {
            ocr_out.text.trim().to_string()
        }
    );

    if let Some(start_idx) = doc.markdown.find(&marker) {
        let after_marker = start_idx + marker.len();
        let next_page_pos = doc.markdown[after_marker..]
            .find("\n\n---\n\n<!-- page ")
            .map(|rel| after_marker + rel);
        let replacement = format!("{}\n\n{}", marker, ocr_block);
        let mut updated = String::new();
        updated.push_str(&doc.markdown[..start_idx]);
        updated.push_str(&replacement);
        if let Some(end_idx) = next_page_pos {
            updated.push_str(&doc.markdown[end_idx..]);
        }
        doc.markdown = updated;
    } else {
        doc.markdown = format!("{}\n\n---\n\n{}\n\n{}", doc.markdown.trim_end(), marker, ocr_block);
    }

    if let Some(ref mut insp) = doc.pdf_inspection {
        if ocr_out.word_count > 0 {
            insp.ocr_performed = true;
            insp.scanned_pages.retain(|p| *p != page);
        }
        if let Some(pr) = insp.pages.iter_mut().find(|p| p.page == page) {
            if ocr_out.word_count > 0 {
                pr.ocr_applied = true;
                pr.needs_ocr = false;
                pr.ocr_confidence = ocr_out.mean_confidence;
            }
        }
    }

    if let Some(ref mut report) = doc.conversion_report {
        if ocr_out.word_count > 0 {
            report.ocr_engine = Some("tesseract 5.5.6".to_string());
            for l in &ocr_out.languages_used {
                if !report.ocr_languages_used.contains(l) {
                    report.ocr_languages_used.push(l.clone());
                }
            }
            report.ocr_duration_ms += ocr_out.duration_ms;
            if let Some(ref insp) = doc.pdf_inspection {
                report.ocr_pages = insp.pages.iter().filter(|p| p.ocr_applied).count();
                let confs: Vec<f32> = insp
                    .pages
                    .iter()
                    .filter_map(|p| p.ocr_confidence)
                    .collect();
                if !confs.is_empty() {
                    let sum: f32 = confs.iter().sum();
                    report.average_ocr_confidence = Some(((sum / confs.len() as f32) * 10.0).round() / 10.0);
                }
            }
        }
    }

    let tokens = compute_metrics(&doc.raw_markdown, &doc.markdown, &doc.markdown, tokenizer);
    doc.headings = extract_headings(&doc.markdown);
    doc.page_references = extract_page_references(&doc.markdown);
    doc.markdown_size_bytes = doc.markdown.len();
    doc.tokens = tokens;
    if let Some(ref mut report) = doc.conversion_report {
        report.markdown_size_bytes = doc.markdown_size_bytes;
        report.estimated_tokens = doc.tokens.final_tokens;
    }
    doc.updated_at = chrono::Utc::now().to_rfc3339();
    state.db.upsert_document(&doc)?;
    Ok(doc)
}

#[tauri::command]
pub fn cancel_batch_job(state: State<'_, AppState>, job_id: String) -> bool {
    state.cancel_job(&job_id)
}

#[tauri::command]
pub fn list_documents(state: State<'_, AppState>, limit: Option<usize>) -> AppResult<Vec<HistoryRecord>> {
    state.db.list_documents(limit.unwrap_or(200).min(1000))
}

#[tauri::command]
pub fn get_document(state: State<'_, AppState>, id: String) -> AppResult<ConvertedDocument> {
    state.db.get_document(&id)
}

#[tauri::command]
pub fn save_document_markdown(
    state: State<'_, AppState>,
    id: String,
    markdown: String,
    tokenizer: TokenizerMode,
) -> AppResult<ConvertedDocument> {
    let mut doc = state.db.get_document(&id)?;
    let tokens = compute_metrics(&doc.raw_markdown, &markdown, &markdown, tokenizer);
    doc.headings = extract_headings(&markdown);
    doc.page_references = extract_page_references(&markdown);
    doc.markdown_size_bytes = markdown.len();
    doc.markdown = markdown;
    doc.tokens = tokens;
    if let Some(ref mut report) = doc.conversion_report {
        report.markdown_size_bytes = doc.markdown_size_bytes;
        report.estimated_tokens = doc.tokens.final_tokens;
        report.image_references_count = crate::pipeline::count_asset_references(&doc.markdown);
    }
    doc.updated_at = chrono::Utc::now().to_rfc3339();
    state.db.upsert_document(&doc)?;
    Ok(doc)
}

#[tauri::command]
pub fn export_markdown_file(target_path: String, content: String) -> AppResult<String> {
    let trimmed = target_path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(AppError::InvalidPath("Invalid export path.".to_string()));
    }
    let path = Path::new(trimmed);
    if !path.is_absolute() {
        return Err(AppError::InvalidPath("Export path must be absolute.".to_string()));
    }
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(AppError::Security(
            "Export path must not contain '..' traversal.".to_string(),
        ));
    }
    write_text_atomic(path, &content)?;
    Ok(trimmed.to_string())
}

#[tauri::command]
pub fn delete_document(state: State<'_, AppState>, id: String) -> AppResult<()> {
    let safe_id = sanitize_filename(&id);
    let assets_dir = state.assets_root().join(&safe_id);
    if assets_dir.is_dir() && assets_dir.starts_with(state.assets_root()) {
        let _ = fs::remove_dir_all(&assets_dir);
    }
    state.db.delete_document(&id)
}

#[tauri::command]
pub fn analyze_markdown(
    markdown: String,
    original_markdown: String,
    tokenizer: TokenizerMode,
) -> MarkdownAnalysis {
    let tokens = compute_metrics(&original_markdown, &markdown, &markdown, tokenizer);
    let headings = extract_headings(&markdown);
    let has_unclosed_fence = has_unclosed_code_fence(&markdown);
    MarkdownAnalysis {
        tokens,
        headings,
        is_valid_utf8: true,
        has_unclosed_fence,
    }
}

#[tauri::command]
pub fn preview_context_pack(
    state: State<'_, AppState>,
    request: PackPreviewRequest,
) -> AppResult<PackPreview> {
    let mut loaded = Vec::with_capacity(request.documents.len());
    for item in &request.documents {
        let doc = state.db.get_document(&item.id)?;
        loaded.push((doc, item.exclude_headings.clone()));
    }
    build_pack_preview(&request, &loaded)
}

#[tauri::command]
pub fn export_context_pack(
    state: State<'_, AppState>,
    request: PackExportRequest,
) -> AppResult<PackExportResult> {
    let out_dir = validate_output_dir(&request.output_dir)?;
    let mut loaded = Vec::with_capacity(request.preview_request.documents.len());
    for item in &request.preview_request.documents {
        let doc = state.db.get_document(&item.id)?;
        loaded.push((doc, item.exclude_headings.clone()));
    }
    let preview = build_pack_preview(&request.preview_request, &loaded)?;
    let result = export_pack(&request, &preview, &out_dir)?;

    let _ = state
        .db
        .push_recent_output_dir(&strip_windows_verbatim(&out_dir));
    let _ = state.db.record_context_pack(&ContextPackRecord {
        id: result.id.clone(),
        pack_name: result.pack_name.clone(),
        folder_path: result.folder_path.clone(),
        zip_path: result.zip_path.clone(),
        document_count: preview.stats.document_count,
        chunk_count: preview.stats.chunk_count,
        total_tokens: preview.stats.total_tokens,
        max_tokens_budget: request.preview_request.config.max_tokens,
        overlap_tokens: request.preview_request.config.overlap_tokens,
        tokenizer: request.preview_request.config.tokenizer.as_str().to_string(),
        created_at: result.created_at.clone(),
    });

    Ok(result)
}

#[tauri::command]
pub fn list_context_packs(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> AppResult<Vec<ContextPackRecord>> {
    state.db.list_context_packs(limit.unwrap_or(50).min(500))
}

#[tauri::command]
pub fn delete_context_pack(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.db.delete_context_pack(&id)
}

#[tauri::command]
pub fn clear_history(state: State<'_, AppState>) -> AppResult<()> {
    let assets_root = state.assets_root();
    if assets_root.is_dir() {
        let _ = fs::remove_dir_all(&assets_root);
    }
    state.db.clear_history()
}

#[tauri::command]
pub fn clear_all_data(state: State<'_, AppState>) -> AppResult<AppSettings> {
    let assets_root = state.assets_root();
    if assets_root.is_dir() {
        let _ = fs::remove_dir_all(&assets_root);
    }
    state.db.clear_all_data()?;
    state.db.load_settings()
}

#[tauri::command]
pub fn reveal_path(app: AppHandle, path: String) -> AppResult<()> {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(AppError::InvalidPath("Path cannot be empty".to_string()));
    }
    let p = Path::new(trimmed);
    if !p.exists() {
        return Err(AppError::NotFound(format!("Path does not exist: {}", trimmed)));
    }
    app.opener()
        .reveal_item_in_dir(p)
        .map_err(|e| AppError::Io(std::io::Error::other(e.to_string())))
}
