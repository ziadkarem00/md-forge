use std::io::{Cursor, Read};
use std::path::{Component, Path};
use zip::ZipArchive;

use crate::engine::{ConverterEngine, EngineOutput, EngineRegistry};
use crate::error::{AppError, AppResult};
use crate::models::{ConversionWarning, DocumentFormat, WarningSeverity};

const MAX_ARCHIVE_ENTRIES: usize = 200;
const MAX_SINGLE_ENTRY_BYTES: u64 = 50 * 1024 * 1024;
const MAX_TOTAL_UNCOMPRESSED_BYTES: u64 = 150 * 1024 * 1024;

pub struct ZipArchiveEngine;

impl ConverterEngine for ZipArchiveEngine {
    fn name(&self) -> &'static str {
        "md-forge/zip"
    }

    fn version(&self) -> &'static str {
        env!("CARGO_PKG_VERSION")
    }

    fn supports(&self, format: DocumentFormat) -> bool {
        matches!(format, DocumentFormat::Zip)
    }

    fn convert_bytes(
        &self,
        path: &Path,
        bytes: &[u8],
        _format: DocumentFormat,
    ) -> AppResult<EngineOutput> {
        let cursor = Cursor::new(bytes);
        let mut archive = ZipArchive::new(cursor)
            .map_err(|e| AppError::Archive(format!("Invalid or corrupted ZIP archive: {}", e)))?;

        if archive.len() > MAX_ARCHIVE_ENTRIES {
            return Err(AppError::Security(format!(
                "ZIP archive contains {} entries, exceeding safety limit of {}.",
                archive.len(),
                MAX_ARCHIVE_ENTRIES
            )));
        }

        let archive_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("archive.zip");

        let sub_registry = EngineRegistry::new();
        let mut sections = vec![format!("# Archive: {}", archive_name)];
        let mut warnings = Vec::new();
        let mut archived_children = Vec::new();
        let mut total_read: u64 = 0;

        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| AppError::Archive(format!("Failed reading archive entry #{}: {}", i, e)))?;

            if entry.is_dir() {
                continue;
            }

            let entry_name = entry
                .name()
                .map_err(|e| AppError::Archive(format!("Invalid entry name at #{}: {}", i, e)))?
                .to_string();

            // Guard against Zip Slip / path traversal entries
            if is_unsafe_archive_path(&entry_name) {
                warnings.push(ConversionWarning {
                    severity: WarningSeverity::Warning,
                    code: "ZIP_PATH_SKIPPED".to_string(),
                    message: format!("Skipped unsafe archive path '{}'.", entry_name),
                    page: None,
                });
                continue;
            }

            // Skip macOS metadata clutter
            if entry_name.starts_with("__MACOSX/") || entry_name.ends_with(".DS_Store") {
                continue;
            }

            // Prevent nested zip bombs by skipping nested ZIPs explicitly
            let entry_path = Path::new(&entry_name);
            let is_nested_zip = entry_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("zip"))
                .unwrap_or(false);
            if is_nested_zip {
                warnings.push(ConversionWarning {
                    severity: WarningSeverity::Info,
                    code: "NESTED_ZIP_SKIPPED".to_string(),
                    message: format!("Skipped nested ZIP archive '{}'.", entry_name),
                    page: None,
                });
                continue;
            }

            // Zip-bomb decompression guard
            let declared_size = entry.size();
            if declared_size > MAX_SINGLE_ENTRY_BYTES {
                warnings.push(ConversionWarning {
                    severity: WarningSeverity::Warning,
                    code: "ZIP_ENTRY_TOO_LARGE".to_string(),
                    message: format!(
                        "Skipped '{}' (exceeds {} MB uncompressed limit).",
                        entry_name,
                        MAX_SINGLE_ENTRY_BYTES / (1024 * 1024)
                    ),
                    page: None,
                });
                continue;
            }

            let mut buf = Vec::new();
            let remaining = MAX_TOTAL_UNCOMPRESSED_BYTES.saturating_sub(total_read);
            let cap = remaining.min(MAX_SINGLE_ENTRY_BYTES) + 1;
            entry
                .by_ref()
                .take(cap)
                .read_to_end(&mut buf)
                .map_err(|e| AppError::Archive(format!("Error reading '{}': {}", entry_name, e)))?;

            if buf.len() as u64 >= cap {
                return Err(AppError::Security(format!(
                    "Archive decompression limit ({} MB) exceeded while reading '{}'.",
                    MAX_TOTAL_UNCOMPRESSED_BYTES / (1024 * 1024),
                    entry_name
                )));
            }
            total_read += buf.len() as u64;

            match sub_registry.convert_bytes(entry_path, &buf) {
                Ok((_fmt, output)) => {
                    archived_children.push(entry_name.clone());
                    for w in output.warnings {
                        warnings.push(ConversionWarning {
                            severity: w.severity,
                            code: w.code,
                            message: format!("[{}] {}", entry_name, w.message),
                            page: w.page,
                        });
                    }
                    sections.push(format!(
                        "## {}\n\n{}",
                        entry_name,
                        output.markdown.trim()
                    ));
                }
                Err(AppError::UnsupportedFormat(_)) => {
                    warnings.push(ConversionWarning {
                        severity: WarningSeverity::Info,
                        code: "ZIP_UNSUPPORTED_ENTRY".to_string(),
                        message: format!("Skipped unsupported entry '{}' inside archive.", entry_name),
                        page: None,
                    });
                }
                Err(e) => {
                    warnings.push(ConversionWarning {
                        severity: WarningSeverity::Warning,
                        code: "ZIP_ENTRY_FAILED".to_string(),
                        message: format!("Failed converting '{}': {}", entry_name, e),
                        page: None,
                    });
                }
            }
        }

        if archived_children.is_empty() {
            warnings.push(ConversionWarning {
                severity: WarningSeverity::Warning,
                code: "ZIP_NO_SUPPORTED_DOCS".to_string(),
                message: "No supported documents were found inside this ZIP archive.".to_string(),
                page: None,
            });
        }

        Ok(EngineOutput {
            markdown: sections.join("\n\n---\n\n"),
            engine_name: self.name().to_string(),
            engine_version: self.version().to_string(),
            warnings,
            pdf_inspection: None,
            archived_children,
            raw_assets: Vec::new(),
            conversion_report: None,
        })
    }
}

fn is_unsafe_archive_path(entry_name: &str) -> bool {
    if entry_name.contains('\0') {
        return true;
    }
    let path = Path::new(entry_name);
    path.is_absolute()
        || path.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
}
