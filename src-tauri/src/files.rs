use std::fs;
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

use crate::detect::detect_format_by_extension;
use crate::error::{AppError, AppResult};
use crate::models::QueuedFileInfo;

/// Maximum single file size accepted by default (250 MB).
pub const MAX_INPUT_FILE_BYTES: u64 = 250 * 1024 * 1024;

/// Maximum number of files collected in a single folder scan.
pub const MAX_FOLDER_SCAN_FILES: usize = 2000;

/// Validate that a source file path exists, is a regular file, and is readable.
pub fn validate_input_file(raw_path: &str) -> AppResult<PathBuf> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidPath("Path cannot be empty".to_string()));
    }
    if trimmed.contains('\0') {
        return Err(AppError::Security("Path contains null byte".to_string()));
    }
    let path = PathBuf::from(trimmed);
    let canonical = fs::canonicalize(&path)
        .map_err(|e| AppError::InvalidPath(format!("Cannot access '{}': {}", trimmed, e)))?;
    let meta = fs::metadata(&canonical)
        .map_err(|e| AppError::InvalidPath(format!("Cannot stat '{}': {}", trimmed, e)))?;
    if !meta.is_file() {
        return Err(AppError::InvalidPath(format!(
            "'{}' is not a regular file",
            trimmed
        )));
    }
    if meta.len() > MAX_INPUT_FILE_BYTES {
        return Err(AppError::Validation(format!(
            "'{}' exceeds maximum allowed size of {} MB",
            trimmed,
            MAX_INPUT_FILE_BYTES / (1024 * 1024)
        )));
    }
    Ok(canonical)
}

/// Validate and optionally create an output directory path.
pub fn validate_output_dir(raw_path: &str) -> AppResult<PathBuf> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidPath(
            "Output directory cannot be empty".to_string(),
        ));
    }
    if trimmed.contains('\0') {
        return Err(AppError::Security("Path contains null byte".to_string()));
    }
    let path = PathBuf::from(trimmed);
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(AppError::Security(
            "Output directory path must not contain '..' traversal segments".to_string(),
        ));
    }
    if !path.is_absolute() {
        return Err(AppError::InvalidPath(
            "Output directory must be an absolute path".to_string(),
        ));
    }
    if !path.exists() {
        fs::create_dir_all(&path).map_err(|e| {
            AppError::InvalidPath(format!("Cannot create output directory '{}': {}", trimmed, e))
        })?;
    }
    let canonical = fs::canonicalize(&path).map_err(|e| {
        AppError::InvalidPath(format!("Cannot resolve output directory '{}': {}", trimmed, e))
    })?;
    if !canonical.is_dir() {
        return Err(AppError::InvalidPath(format!(
            "'{}' is not a directory",
            trimmed
        )));
    }
    Ok(canonical)
}

/// Join a sanitized relative child path onto a verified base directory, guaranteeing
/// the resolved target stays strictly inside `base_dir`.
pub fn safe_join(base_dir: &Path, relative_name: &str) -> AppResult<PathBuf> {
    let sanitized = sanitize_filename(relative_name);
    if sanitized.is_empty() {
        return Err(AppError::Security("Invalid output filename".to_string()));
    }
    let target = base_dir.join(&sanitized);
    if let Some(parent) = target.parent() {
        if !parent.starts_with(base_dir) {
            return Err(AppError::Security(
                "Resolved output path escapes base directory".to_string(),
            ));
        }
    }
    Ok(target)
}

/// Sanitize a single filename or folder segment for Windows + POSIX safety.
/// Removes path separators, reserved characters, control chars, and Windows reserved device names.
pub fn sanitize_filename(input: &str) -> String {
    let base = input
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => '-',
            _ => c,
        })
        .collect::<String>();

    let collapsed = base
        .trim()
        .trim_matches('.')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    let cleaned = if collapsed.is_empty() {
        "document".to_string()
    } else {
        collapsed
    };

    // Guard against Windows reserved names (CON, PRN, AUX, NUL, COM1-9, LPT1-9)
    let upper_stem = cleaned
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    let is_reserved = matches!(
        upper_stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    let safe = if is_reserved {
        format!("_{}", cleaned)
    } else {
        cleaned
    };

    if safe.chars().count() > 120 {
        safe.chars().take(120).collect()
    } else {
        safe
    }
}

/// Produce a clean URL/filename slug for chunk filenames like `001-introduction.md`.
pub fn slugify(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut last_dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if ch.is_alphanumeric() {
            // Preserve unicode letters/digits conservatively or skip non-ascii for clean Windows filenames
            if !last_dash && !out.is_empty() {
                out.push('-');
                last_dash = true;
            }
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 64 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "section".to_string()
    } else {
        trimmed
    }
}

/// Return a sanitized stem from a source filename (e.g. "Q4 Report.docx" -> "Q4 Report").
pub fn file_stem_sanitized(filename: &str) -> String {
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("document");
    sanitize_filename(stem)
}

/// Write UTF-8 text atomically using a temporary file in the same directory and renaming.
pub fn write_text_atomic(target: &Path, content: &str) -> AppResult<()> {
    if let Some(parent) = target.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)?;
        }
    }
    let tmp_name = format!(
        ".{}.tmp-{}",
        target
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("mdforge"),
        uuid::Uuid::new_v4()
    );
    let tmp_path = target.with_file_name(tmp_name);
    fs::write(&tmp_path, content.as_bytes())?;
    if target.exists() {
        let _ = fs::remove_file(target);
    }
    if let Err(e) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(AppError::Io(e));
    }
    Ok(())
}

/// Inspect a list of file paths (or directories, scanned recursively) and return metadata for the UI queue.
pub fn inspect_input_paths(raw_paths: &[String]) -> AppResult<Vec<QueuedFileInfo>> {
    let mut results = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for raw in raw_paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.contains('\0') {
            continue;
        }
        let path = PathBuf::from(trimmed);
        if !path.exists() {
            continue;
        }
        if path.is_dir() {
            for entry in WalkDir::new(&path)
                .follow_links(false)
                .into_iter()
                .filter_map(|e| e.ok())
            {
                if results.len() >= MAX_FOLDER_SCAN_FILES {
                    break;
                }
                if entry.file_type().is_file() {
                    let p = entry.path();
                    if let Ok(canon) = fs::canonicalize(p) {
                        let key = canon.to_string_lossy().to_lowercase();
                        if seen.insert(key) {
                            results.push(build_queued_info(&canon));
                        }
                    }
                }
            }
        } else if path.is_file() {
            if let Ok(canon) = fs::canonicalize(&path) {
                let key = canon.to_string_lossy().to_lowercase();
                if seen.insert(key) {
                    results.push(build_queued_info(&canon));
                }
            }
        }
    }

    Ok(results)
}

fn build_queued_info(path: &Path) -> QueuedFileInfo {
    let filename = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string();
    let extension = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let format = detect_format_by_extension(path);
    let size_bytes = fs::metadata(path).map(|m| m.len()).unwrap_or(0);

    QueuedFileInfo {
        path: strip_windows_verbatim(path),
        filename,
        format,
        format_label: format.display_name().to_string(),
        supported: format.is_supported(),
        size_bytes,
        extension,
    }
}

/// Remove the Windows `\\?\` extended-length prefix for clean UI display when safe.
pub fn strip_windows_verbatim(path: &Path) -> String {
    let s = path.to_string_lossy().to_string();
    if let Some(stripped) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{}", stripped)
    } else if let Some(stripped) = s.strip_prefix(r"\\?\") {
        stripped.to_string()
    } else {
        s
    }
}

/// Compute a clean non-colliding output file path inside `output_dir`.
pub fn resolve_output_md_path(output_dir: &Path, source_filename: &str, overwrite: bool) -> AppResult<PathBuf> {
    let stem = file_stem_sanitized(source_filename);
    let candidate = safe_join(output_dir, &format!("{}.md", stem))?;
    if overwrite || !candidate.exists() {
        return Ok(candidate);
    }
    for i in 1..=9999 {
        let next = safe_join(output_dir, &format!("{}-{}.md", stem, i))?;
        if !next.exists() {
            return Ok(next);
        }
    }
    Err(AppError::Io(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "Too many colliding output filenames",
    )))
}

/// Default output folder under the user's Documents directory (`Documents/MD Forge Output`).
pub fn default_output_directory() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            return PathBuf::from(profile)
                .join("Documents")
                .join("MD Forge Output");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join("Documents").join("MD Forge Output");
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("Output")
}
