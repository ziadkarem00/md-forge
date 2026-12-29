use chrono::Utc;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::chunker::chunk_markdown;
use crate::error::{AppError, AppResult};
use crate::files::{sanitize_filename, write_text_atomic};
use crate::markdown::exclude_headings;
use crate::models::{
    ConvertedDocument, DocumentChunk, ExtractedAsset, PackExportRequest, PackExportResult,
    PackPreview, PackPreviewRequest, PackStats,
};

static IMG_LINK_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"!\[([^\]]*)\]\((?:\.\./)?assets/([^)\s]+)\)").expect("valid regex"));

/// Replace `![alt](assets/foo.png)` with `![alt](../assets/foo.png)` for chunk files inside `chunks/`.
fn rewrite_links_for_chunks(md: &str) -> String {
    IMG_LINK_RE
        .replace_all(md, "![$1](../assets/$2)")
        .into_owned()
}

/// Replace `![alt](assets/foo.png)` with text-only placeholder so zero broken image links remain.
fn strip_asset_links(md: &str) -> String {
    IMG_LINK_RE
        .replace_all(md, |caps: &regex::Captures<'_>| {
            let alt = caps.get(1).map(|m| m.as_str()).unwrap_or("image");
            let label = if alt.trim().is_empty() { "image" } else { alt.trim() };
            format!("*[Visual asset omitted (text-only pack): {}]*", label)
        })
        .into_owned()
}

/// Build an in-memory preview of an AI Context Pack from the selected converted documents.
/// Supports optional inclusion of extracted visual assets with collision-safe namespacing
/// and automatic relative link rewriting (`../assets/` inside `chunks/`, `assets/` at root).
pub fn build_pack_preview(
    request: &PackPreviewRequest,
    docs: &[(ConvertedDocument, Vec<String>)],
) -> AppResult<PackPreview> {
    if docs.is_empty() {
        return Err(AppError::Validation(
            "Select at least one converted document to build a context pack.".to_string(),
        ));
    }

    let raw_name = if request.pack_name.trim().is_empty() {
        if docs.len() == 1 {
            Path::new(&docs[0].0.filename)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("context-pack")
                .to_string()
        } else {
            "md-forge-pack".to_string()
        }
    } else {
        request.pack_name.trim().to_string()
    };

    let base_sanitized = sanitize_filename(&raw_name);
    let sanitized_folder_name = if base_sanitized.ends_with("_AI_Pack") {
        base_sanitized
    } else {
        format!("{}_AI_Pack", base_sanitized)
    };

    let mut all_chunks: Vec<DocumentChunk> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut full_parts: Vec<String> = Vec::new();
    let mut source_manifest = Vec::new();
    let mut used_asset_names: HashSet<String> = HashSet::new();
    let mut pack_assets: Vec<ExtractedAsset> = Vec::new();

    // Helper: process one document's markdown and assets (namespacing collisions across multi-doc packs)
    let multi_doc = docs.len() > 1;
    let process_doc_assets = |doc_idx: usize,
                              doc: &ConvertedDocument,
                              md: String,
                              used: &mut HashSet<String>,
                              collected: &mut Vec<ExtractedAsset>,
                              warnings: &mut Vec<String>|
     -> String {
        if !request.include_assets {
            return strip_asset_links(&md);
        }
        if doc.assets.is_empty() {
            return md;
        }

        let mut rename_map: HashMap<String, String> = HashMap::new();
        for asset in &doc.assets {
            let candidate = if multi_doc && used.contains(&asset.filename.to_ascii_lowercase()) {
                format!("doc{:02}-{}", doc_idx + 1, asset.filename)
            } else {
                asset.filename.clone()
            };
            let mut final_name = sanitize_filename(&candidate);
            let mut counter = 2usize;
            while !used.insert(final_name.to_ascii_lowercase()) {
                final_name = sanitize_filename(&format!("doc{:02}-{}-{}", doc_idx + 1, counter, asset.filename));
                counter += 1;
            }
            rename_map.insert(asset.filename.clone(), final_name.clone());

            let src_path = Path::new(&asset.absolute_path);
            if !src_path.is_file() {
                warnings.push(format!(
                    "Asset '{}' for '{}' is missing on disk and was skipped.",
                    asset.filename, doc.filename
                ));
                continue;
            }

            let mut cloned = asset.clone();
            cloned.filename = final_name.clone();
            cloned.relative_path = format!("assets/{}", final_name);
            collected.push(cloned);
        }

        // Rewrite asset links inside markdown to match namespaced filenames
        let rewritten = IMG_LINK_RE
            .replace_all(&md, |caps: &regex::Captures<'_>| {
                let alt = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                let orig = caps.get(2).map(|m| m.as_str()).unwrap_or("");
                let mapped = rename_map.get(orig).map(|s| s.as_str()).unwrap_or(orig);
                format!("![{}](assets/{})", alt, mapped)
            })
            .into_owned();
        rewritten
    };

    if request.combine_documents {
        let mut combined_md = String::new();
        for (idx, (doc, excluded)) in docs.iter().enumerate() {
            let filtered = exclude_headings(&doc.markdown, excluded);
            let with_assets = process_doc_assets(
                idx,
                doc,
                filtered,
                &mut used_asset_names,
                &mut pack_assets,
                &mut warnings,
            );
            if idx > 0 {
                combined_md.push_str("\n\n---\n\n");
            }
            combined_md.push_str(&format!("# Document: {}\n\n", doc.filename));
            combined_md.push_str(&with_assets);
            full_parts.push(format!("# Document: {}\n\n{}", doc.filename, with_assets));
            source_manifest.push(build_source_entry(doc, excluded));
        }

        let (chunks, w) = chunk_markdown(
            "combined",
            &sanitized_folder_name,
            &combined_md,
            &request.config,
            0,
        );
        all_chunks.extend(chunks);
        warnings.extend(w);
    } else {
        for (idx, (doc, excluded)) in docs.iter().enumerate() {
            let filtered = exclude_headings(&doc.markdown, excluded);
            let with_assets = process_doc_assets(
                idx,
                doc,
                filtered,
                &mut used_asset_names,
                &mut pack_assets,
                &mut warnings,
            );
            full_parts.push(format!("# Document: {}\n\n{}", doc.filename, with_assets));
            source_manifest.push(build_source_entry(doc, excluded));

            let (chunks, w) = chunk_markdown(
                &doc.id,
                &doc.filename,
                &with_assets,
                &request.config,
                all_chunks.len(),
            );
            all_chunks.extend(chunks);
            warnings.extend(w);
        }
    }

    // Keep only assets actually referenced by surviving chunks (so excluded headings don't bloat the pack!)
    if request.include_assets && !pack_assets.is_empty() {
        let mut referenced: HashSet<String> = HashSet::new();
        for c in &mut all_chunks {
            for caps in IMG_LINK_RE.captures_iter(&c.content) {
                if let Some(m) = caps.get(2) {
                    referenced.insert(m.as_str().to_string());
                }
            }
            c.content = rewrite_links_for_chunks(&c.content);
        }
        pack_assets.retain(|a| referenced.contains(&a.filename));
    } else {
        pack_assets.clear();
    }

    if all_chunks.is_empty() {
        warnings.push("No non-empty content remained after exclusions.".to_string());
    }

    let total_tokens: usize = all_chunks.iter().map(|c| c.token_count).sum();
    let largest_chunk_tokens = all_chunks.iter().map(|c| c.token_count).max().unwrap_or(0);
    let average_chunk_tokens = if all_chunks.is_empty() {
        0
    } else {
        total_tokens / all_chunks.len()
    };
    let oversized_chunks = all_chunks.iter().filter(|c| c.oversized).count();

    let stats = PackStats {
        document_count: docs.len(),
        chunk_count: all_chunks.len(),
        total_tokens,
        average_chunk_tokens,
        largest_chunk_tokens,
        oversized_chunks,
        asset_count: pack_assets.len(),
        tokenizer: request.config.tokenizer.as_str().to_string(),
        is_approximate: !request.config.tokenizer.is_exact_for_reference(),
    };

    let created_at = Utc::now().to_rfc3339();
    let index_markdown =
        render_index_md(&raw_name, &stats, &all_chunks, docs, &pack_assets, &created_at);

    let chunk_manifest: Vec<serde_json::Value> = all_chunks
        .iter()
        .map(|c| {
            json!({
                "index": c.index,
                "path": format!("chunks/{}", c.filename),
                "title": c.title,
                "headingPath": c.heading_path,
                "sourceDocumentId": c.source_document_id,
                "sourceFilename": c.source_filename,
                "tokens": c.token_count,
                "chars": c.char_count,
                "words": c.word_count,
                "oversized": c.oversized,
                "oversizeReason": c.oversize_reason,
                "repeatedTableHeader": c.repeated_table_header,
                "pageReferences": c.page_references,
            })
        })
        .collect();

    let asset_manifest: Vec<serde_json::Value> = pack_assets
        .iter()
        .map(|a| {
            json!({
                "filename": a.filename,
                "path": a.relative_path,
                "mimeType": a.mime_type,
                "sizeBytes": a.size_bytes,
                "width": a.width,
                "height": a.height,
                "pageOrSlide": a.page_or_slide,
                "origin": a.origin,
                "isFullPageRender": a.is_full_page_render,
            })
        })
        .collect();

    let manifest_obj = json!({
        "schemaVersion": "1.1",
        "generator": "MD Forge",
        "generatorVersion": env!("CARGO_PKG_VERSION"),
        "packName": raw_name,
        "folderName": sanitized_folder_name,
        "createdAt": created_at,
        "mode": if request.combine_documents { "combined" } else { "per-document" },
        "includeAssets": request.include_assets,
        "chunking": {
            "maxTokens": request.config.max_tokens,
            "overlapTokens": request.config.overlap_tokens,
            "repeatTableHeaders": request.config.repeat_table_headers,
            "preserveHeadingContext": request.config.preserve_heading_context,
        },
        "tokenizer": {
            "name": request.config.tokenizer.as_str(),
            "isApproximate": !request.config.tokenizer.is_exact_for_reference(),
            "note": if request.config.tokenizer.is_exact_for_reference() {
                "Reference BPE token count computed locally with tiktoken-rs."
            } else {
                "Cross-model approximate estimate; not an exact provider token count."
            }
        },
        "stats": {
            "documentCount": stats.document_count,
            "chunkCount": stats.chunk_count,
            "assetCount": stats.asset_count,
            "totalTokens": stats.total_tokens,
            "averageChunkTokens": stats.average_chunk_tokens,
            "largestChunkTokens": stats.largest_chunk_tokens,
            "oversizedChunks": stats.oversized_chunks,
        },
        "includeFullDocument": request.include_full_document,
        "warnings": warnings,
        "sources": source_manifest,
        "chunks": chunk_manifest,
        "assets": asset_manifest,
    });

    let manifest_json = serde_json::to_string_pretty(&manifest_obj)?;
    let combined_full_markdown = if request.include_full_document {
        Some(full_parts.join("\n\n---\n\n"))
    } else {
        None
    };

    Ok(PackPreview {
        pack_name: raw_name,
        sanitized_folder_name,
        index_markdown,
        manifest_json,
        chunks: all_chunks,
        stats,
        warnings,
        combined_full_markdown,
        assets: pack_assets,
    })
}

fn build_source_entry(doc: &ConvertedDocument, excluded: &[String]) -> serde_json::Value {
    json!({
        "id": doc.id,
        "filename": doc.filename,
        "sourceFormat": doc.format.as_str(),
        "profile": doc.profile.as_str(),
        "engine": doc.engine_name,
        "engineVersion": doc.engine_version,
        "convertedAt": doc.created_at,
        "sha256": doc.sha256,
        "pageReferences": doc.page_references,
        "excludedHeadings": excluded,
        "warningsCount": doc.warnings.len(),
        "extractedAssetsCount": doc.assets.len(),
    })
}

fn render_index_md(
    pack_name: &str,
    stats: &PackStats,
    chunks: &[DocumentChunk],
    docs: &[(ConvertedDocument, Vec<String>)],
    assets: &[ExtractedAsset],
    created_at: &str,
) -> String {
    let mut lines = Vec::new();
    lines.push(format!("# AI Context Pack — {}", pack_name));
    lines.push(String::new());
    lines.push(format!(
        "> Generated locally by **MD Forge v{}** on `{}`",
        env!("CARGO_PKG_VERSION"),
        created_at
    ));
    lines.push(String::new());
    lines.push("## Overview".to_string());
    lines.push(String::new());
    lines.push("| Metric | Value |".to_string());
    lines.push("| --- | --- |".to_string());
    lines.push(format!("| Source Documents | {} |", stats.document_count));
    lines.push(format!("| Chunks | {} |", stats.chunk_count));
    lines.push(format!("| Included Visual Assets | {} |", stats.asset_count));
    lines.push(format!(
        "| Tokenizer | `{}` ({}) |",
        stats.tokenizer,
        if stats.is_approximate {
            "approximate estimate"
        } else {
            "exact reference BPE"
        }
    ));
    lines.push(format!("| Total Estimated Tokens | {} |", stats.total_tokens));
    lines.push(format!(
        "| Average Chunk Tokens | {} |",
        stats.average_chunk_tokens
    ));
    lines.push(format!(
        "| Largest Chunk Tokens | {} |",
        stats.largest_chunk_tokens
    ));
    if stats.oversized_chunks > 0 {
        lines.push(format!(
            "| Oversized Chunks (Preserved Intact) | {} |",
            stats.oversized_chunks
        ));
    }
    lines.push(String::new());
    lines.push("## Source Documents".to_string());
    lines.push(String::new());
    lines.push("| Document | Format | Profile | Engine | Pages/Slides |".to_string());
    lines.push("| --- | --- | --- | --- | --- |".to_string());
    for (doc, _) in docs {
        let refs = if doc.page_references.is_empty() {
            "—".to_string()
        } else {
            doc.page_references
                .iter()
                .take(12)
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        lines.push(format!(
            "| `{}` | `{}` | `{}` | {} {} | {} |",
            doc.filename,
            doc.format.as_str(),
            doc.profile.as_str(),
            doc.engine_name,
            doc.engine_version,
            refs
        ));
    }
    lines.push(String::new());
    lines.push("## Chunks".to_string());
    lines.push(String::new());
    lines.push("| # | File | Title | Source | Tokens | Notes |".to_string());
    lines.push("| --- | --- | --- | --- | --- | --- |".to_string());
    for c in chunks {
        let mut notes = Vec::new();
        if c.oversized {
            notes.push("oversized");
        }
        if c.repeated_table_header {
            notes.push("table header repeated");
        }
        let note_str = if notes.is_empty() {
            "—".to_string()
        } else {
            notes.join(", ")
        };
        lines.push(format!(
            "| {:03} | [chunks/{}](chunks/{}) | {} | `{}` | {} | {} |",
            c.index, c.filename, c.filename, c.title, c.source_filename, c.token_count, note_str
        ));
    }

    if !assets.is_empty() {
        lines.push(String::new());
        lines.push("## Visual Assets".to_string());
        lines.push(String::new());
        lines.push("| File | Dimensions | Origin | Page/Slide |".to_string());
        lines.push("| --- | --- | --- | --- |".to_string());
        for a in assets {
            let page_str = a
                .page_or_slide
                .map(|p| p.to_string())
                .unwrap_or_else(|| "—".to_string());
            lines.push(format!(
                "| [{}]({}) | {}×{} | {} | {} |",
                a.relative_path, a.relative_path, a.width, a.height, a.origin, page_str
            ));
        }
    }

    lines.push(String::new());
    lines.join("\n")
}

/// Export a built AI Context Pack to a folder and/or a ZIP archive preserving exact structure:
/// `<sanitized_folder_name>/INDEX.md`, `manifest.json`, `chunks/*.md`, optional `FULL_DOCUMENT.md`,
/// and optional `assets/*.png`.
pub fn export_pack(
    request: &PackExportRequest,
    preview: &PackPreview,
    output_dir: &Path,
) -> AppResult<PackExportResult> {
    if !request.export_folder && !request.export_zip {
        return Err(AppError::Validation(
            "Select at least one export target (folder or ZIP archive).".to_string(),
        ));
    }

    let created_at = Utc::now().to_rfc3339();
    let folder_name = &preview.sanitized_folder_name;
    let mut folder_path_out: Option<String> = None;
    let mut zip_path_out: Option<String> = None;

    let include_assets = request.preview_request.include_assets && !preview.assets.is_empty();

    if request.export_folder {
        let pack_dir = output_dir.join(folder_name);
        if !pack_dir.starts_with(output_dir) {
            return Err(AppError::Security("Pack path escapes output directory".to_string()));
        }
        let chunks_dir = pack_dir.join("chunks");
        fs::create_dir_all(&chunks_dir)?;

        write_text_atomic(&pack_dir.join("INDEX.md"), &preview.index_markdown)?;
        write_text_atomic(&pack_dir.join("manifest.json"), &preview.manifest_json)?;
        if let Some(full) = &preview.combined_full_markdown {
            write_text_atomic(&pack_dir.join("FULL_DOCUMENT.md"), full)?;
        }
        for chunk in &preview.chunks {
            let chunk_file = chunks_dir.join(sanitize_filename(&chunk.filename));
            if !chunk_file.starts_with(&chunks_dir) {
                return Err(AppError::Security("Chunk filename escapes chunks directory".to_string()));
            }
            write_text_atomic(&chunk_file, &chunk.content)?;
        }

        if include_assets {
            let assets_dir = pack_dir.join("assets");
            fs::create_dir_all(&assets_dir)?;
            for asset in &preview.assets {
                let src = Path::new(&asset.absolute_path);
                let safe_name = sanitize_filename(&asset.filename);
                let dst = assets_dir.join(&safe_name);
                if !dst.starts_with(&assets_dir) {
                    return Err(AppError::Security("Asset path escapes assets directory".to_string()));
                }
                if !src.is_file() {
                    return Err(AppError::NotFound(format!(
                        "Referenced asset '{}' is missing at '{}'",
                        asset.filename, asset.absolute_path
                    )));
                }
                fs::copy(src, &dst)?;
            }
        }

        folder_path_out = Some(crate::files::strip_windows_verbatim(&pack_dir));
    }

    if request.export_zip {
        let zip_file_path: PathBuf = output_dir.join(format!("{}.zip", folder_name));
        if !zip_file_path.starts_with(output_dir) {
            return Err(AppError::Security("ZIP path escapes output directory".to_string()));
        }
        let file = File::create(&zip_file_path)?;
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        let prefix = folder_name.as_str();
        zip.start_file(format!("{}/INDEX.md", prefix), options)
            .map_err(|e| AppError::Archive(e.to_string()))?;
        zip.write_all(preview.index_markdown.as_bytes())?;

        zip.start_file(format!("{}/manifest.json", prefix), options)
            .map_err(|e| AppError::Archive(e.to_string()))?;
        zip.write_all(preview.manifest_json.as_bytes())?;

        if let Some(full) = &preview.combined_full_markdown {
            zip.start_file(format!("{}/FULL_DOCUMENT.md", prefix), options)
                .map_err(|e| AppError::Archive(e.to_string()))?;
            zip.write_all(full.as_bytes())?;
        }

        for chunk in &preview.chunks {
            let safe_name = sanitize_filename(&chunk.filename);
            zip.start_file(format!("{}/chunks/{}", prefix, safe_name), options)
                .map_err(|e| AppError::Archive(e.to_string()))?;
            zip.write_all(chunk.content.as_bytes())?;
        }

        if include_assets {
            for asset in &preview.assets {
                let src = Path::new(&asset.absolute_path);
                if !src.is_file() {
                    return Err(AppError::NotFound(format!(
                        "Referenced asset '{}' is missing at '{}'",
                        asset.filename, asset.absolute_path
                    )));
                }
                let bytes = fs::read(src)?;
                let safe_name = sanitize_filename(&asset.filename);
                zip.start_file(format!("{}/assets/{}", prefix, safe_name), options)
                    .map_err(|e| AppError::Archive(e.to_string()))?;
                zip.write_all(&bytes)?;
            }
        }

        zip.finish().map_err(|e| AppError::Archive(e.to_string()))?;
        zip_path_out = Some(crate::files::strip_windows_verbatim(&zip_file_path));
    }

    Ok(PackExportResult {
        id: uuid::Uuid::new_v4().to_string(),
        pack_name: preview.pack_name.clone(),
        folder_path: folder_path_out,
        zip_path: zip_path_out,
        chunk_count: preview.stats.chunk_count,
        total_tokens: preview.stats.total_tokens,
        created_at,
    })
}
