use std::path::Path;
use zip::ZipArchive;
use std::io::Cursor;

use crate::models::DocumentFormat;

/// Detect document format using magic bytes, container inspection (ZIP/OOXML/ODF/EPUB),
/// and file extension fallback. Never executes macros or scripts.
pub fn detect_format(path: &Path, bytes: &[u8]) -> DocumentFormat {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    // 1. PDF magic header: %PDF-
    if bytes.starts_with(b"%PDF-") || (bytes.len() >= 1024 && bytes[..1024].windows(5).any(|w| w == b"%PDF-")) {
        return DocumentFormat::Pdf;
    }

    // 2. RTF magic header: {\rtf
    if bytes.starts_with(b"{\\rtf") {
        return DocumentFormat::Rtf;
    }

    // 2b. Standalone raster image signatures (PNG, JPEG, TIFF)
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return DocumentFormat::Png;
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return DocumentFormat::Jpeg;
    }
    if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        return DocumentFormat::Tiff;
    }

    // 3. OLE2 Compound File Binary Format (DOC, XLS, PPT)
    // Inspect actual internal OLE2 stream names via anydoc so misnamed files are classified accurately.
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        if let Some(ad_fmt) = anydoc::Format::from_bytes(bytes) {
            return match ad_fmt {
                anydoc::Format::Excel => DocumentFormat::Xls,
                anydoc::Format::Ppt => DocumentFormat::Ppt,
                anydoc::Format::Doc => DocumentFormat::Doc,
                _ => DocumentFormat::Doc,
            };
        }
        return match ext.as_str() {
            "xls" | "xlt" => DocumentFormat::Xls,
            "ppt" | "pps" | "pot" => DocumentFormat::Ppt,
            _ => DocumentFormat::Doc,
        };
    }

    // 4. ZIP-based container (DOCX, DOCM, XLSX, XLSM, XLSB, PPTX, ODT, ODS, ODP, EPUB, or plain ZIP)
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") || bytes.starts_with(b"PK\x07\x08") {
        if let Some(detected) = inspect_zip_container(bytes, &ext) {
            return detected;
        }
        return match ext.as_str() {
            "docx" => DocumentFormat::Docx,
            "docm" => DocumentFormat::Docm,
            "xlsx" => DocumentFormat::Xlsx,
            "xlsm" => DocumentFormat::Xlsm,
            "xlsb" => DocumentFormat::Xlsb,
            "pptx" => DocumentFormat::Pptx,
            "odt" => DocumentFormat::Odt,
            "ods" => DocumentFormat::Ods,
            "odp" => DocumentFormat::Odp,
            "epub" => DocumentFormat::Epub,
            "zip" => DocumentFormat::Zip,
            _ => DocumentFormat::Zip,
        };
    }

    // 5. Extension-based detection for text/structured formats
    match ext.as_str() {
        "pdf" => DocumentFormat::Pdf,
        "docx" => DocumentFormat::Docx,
        "doc" => DocumentFormat::Doc,
        "docm" => DocumentFormat::Docm,
        "xlsx" => DocumentFormat::Xlsx,
        "xls" => DocumentFormat::Xls,
        "xlsm" => DocumentFormat::Xlsm,
        "xlsb" => DocumentFormat::Xlsb,
        "pptx" => DocumentFormat::Pptx,
        "ppt" => DocumentFormat::Ppt,
        "rtf" => DocumentFormat::Rtf,
        "odt" => DocumentFormat::Odt,
        "ods" => DocumentFormat::Ods,
        "odp" => DocumentFormat::Odp,
        "epub" => DocumentFormat::Epub,
        "csv" => DocumentFormat::Csv,
        "txt" | "log" => DocumentFormat::Txt,
        "html" | "htm" | "xhtml" => DocumentFormat::Html,
        "md" | "markdown" => DocumentFormat::Markdown,
        "json" => DocumentFormat::Json,
        "xml" => DocumentFormat::Xml,
        "zip" => DocumentFormat::Zip,
        "png" => DocumentFormat::Png,
        "jpg" | "jpeg" => DocumentFormat::Jpeg,
        "tif" | "tiff" => DocumentFormat::Tiff,
        _ => {
            // Content sniffing for extensionless text/markup files
            sniff_text_format(bytes)
        }
    }
}

/// Fast format hint from file extension alone (used when queuing files before reading full bytes).
pub fn detect_format_by_extension(path: &Path) -> DocumentFormat {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "pdf" => DocumentFormat::Pdf,
        "docx" => DocumentFormat::Docx,
        "doc" => DocumentFormat::Doc,
        "docm" => DocumentFormat::Docm,
        "xlsx" => DocumentFormat::Xlsx,
        "xls" => DocumentFormat::Xls,
        "xlsm" => DocumentFormat::Xlsm,
        "xlsb" => DocumentFormat::Xlsb,
        "pptx" => DocumentFormat::Pptx,
        "ppt" => DocumentFormat::Ppt,
        "rtf" => DocumentFormat::Rtf,
        "odt" => DocumentFormat::Odt,
        "ods" => DocumentFormat::Ods,
        "odp" => DocumentFormat::Odp,
        "epub" => DocumentFormat::Epub,
        "csv" => DocumentFormat::Csv,
        "txt" | "log" => DocumentFormat::Txt,
        "html" | "htm" | "xhtml" => DocumentFormat::Html,
        "md" | "markdown" => DocumentFormat::Markdown,
        "json" => DocumentFormat::Json,
        "xml" => DocumentFormat::Xml,
        "zip" => DocumentFormat::Zip,
        "png" => DocumentFormat::Png,
        "jpg" | "jpeg" => DocumentFormat::Jpeg,
        "tif" | "tiff" => DocumentFormat::Tiff,
        _ => DocumentFormat::Unknown,
    }
}

fn inspect_zip_container(bytes: &[u8], ext: &str) -> Option<DocumentFormat> {
    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor).ok()?;

    let mut has_word = false;
    let mut has_xl = false;
    let mut has_xl_bin = false;
    let mut has_ppt = false;
    let mut has_content_types = false;
    let mut has_vba = false;
    let mut is_epub = false;
    let mut mimetype_content = String::new();

    // Limit scan to avoid pathological zip files with tens of thousands of entries
    let max_entries = archive.len().min(200);
    for i in 0..max_entries {
        if let Ok(file) = archive.by_index(i) {
            let Ok(raw_name) = file.name() else { continue };
            let name = raw_name.to_ascii_lowercase();
            if name == "[content_types].xml" {
                has_content_types = true;
            } else if name.starts_with("word/") {
                has_word = true;
                if name.contains("vbaproject.bin") {
                    has_vba = true;
                }
            } else if name.starts_with("xl/") {
                has_xl = true;
                if name == "xl/workbook.bin" {
                    has_xl_bin = true;
                }
                if name.contains("vbaproject.bin") {
                    has_vba = true;
                }
            } else if name.starts_with("ppt/") {
                has_ppt = true;
            } else if name == "meta-inf/container.xml" {
                is_epub = true;
            } else if name == "mimetype" && file.size() < 256 {
                use std::io::Read;
                let mut buf = String::new();
                if file.take(256).read_to_string(&mut buf).is_ok() {
                    mimetype_content = buf.trim().to_ascii_lowercase();
                }
            }
        }
    }

    if mimetype_content.contains("application/epub+zip") || (is_epub && ext == "epub") {
        return Some(DocumentFormat::Epub);
    }
    if mimetype_content.contains("opendocument.text") {
        return Some(DocumentFormat::Odt);
    }
    if mimetype_content.contains("opendocument.spreadsheet") {
        return Some(DocumentFormat::Ods);
    }
    if mimetype_content.contains("opendocument.presentation") {
        return Some(DocumentFormat::Odp);
    }

    if has_content_types {
        if has_word {
            return Some(if has_vba || ext == "docm" {
                DocumentFormat::Docm
            } else {
                DocumentFormat::Docx
            });
        }
        if has_xl {
            if has_xl_bin || ext == "xlsb" {
                return Some(DocumentFormat::Xlsb);
            }
            return Some(if has_vba || ext == "xlsm" {
                DocumentFormat::Xlsm
            } else {
                DocumentFormat::Xlsx
            });
        }
        if has_ppt {
            return Some(DocumentFormat::Pptx);
        }
    }

    if ext == "zip" {
        return Some(DocumentFormat::Zip);
    }

    None
}

fn sniff_text_format(bytes: &[u8]) -> DocumentFormat {
    if bytes.is_empty() {
        return DocumentFormat::Unknown;
    }
    let sample_len = bytes.len().min(2048);
    let sample = match std::str::from_utf8(&bytes[..sample_len]) {
        Ok(s) => s.trim_start(),
        Err(_) => return DocumentFormat::Unknown,
    };
    let lower = sample.to_ascii_lowercase();
    if lower.starts_with("<!doctype html") || lower.starts_with("<html") {
        DocumentFormat::Html
    } else if lower.starts_with("<?xml") {
        DocumentFormat::Xml
    } else if (sample.starts_with('{') || sample.starts_with('[')) && serde_json::from_slice::<serde_json::Value>(bytes).is_ok() {
        DocumentFormat::Json
    } else {
        DocumentFormat::Unknown
    }
}
