use std::path::Path;

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use htmd::HtmlToMarkdownBuilder;
use quick_xml::events::Event;
use quick_xml::Reader;

use crate::engine::{ConverterEngine, EngineOutput};
use crate::error::{AppError, AppResult};
use crate::models::{ConversionWarning, DocumentFormat, WarningSeverity};

pub struct MarkupEngine;

impl MarkupEngine {
    fn decode_text(bytes: &[u8]) -> (String, Option<ConversionWarning>) {
        // UTF-8 fast path (strip BOM if present)
        let stripped = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        if let Ok(s) = std::str::from_utf8(stripped) {
            return (s.to_string(), None);
        }

        // UTF-16 LE / BE BOM
        if bytes.starts_with(&[0xFF, 0xFE]) {
            let (decoded, _, _) = encoding_rs::UTF_16LE.decode(&bytes[2..]);
            return (
                decoded.into_owned(),
                Some(ConversionWarning {
                    severity: WarningSeverity::Info,
                    code: "ENCODING_DETECTED".to_string(),
                    message: "Decoded input from UTF-16LE.".to_string(),
                    page: None,
                }),
            );
        }
        if bytes.starts_with(&[0xFE, 0xFF]) {
            let (decoded, _, _) = encoding_rs::UTF_16BE.decode(&bytes[2..]);
            return (
                decoded.into_owned(),
                Some(ConversionWarning {
                    severity: WarningSeverity::Info,
                    code: "ENCODING_DETECTED".to_string(),
                    message: "Decoded input from UTF-16BE.".to_string(),
                    page: None,
                }),
            );
        }

        let mut detector = EncodingDetector::new(Iso2022JpDetection::Allow);
        detector.feed(bytes, true);
        let encoding = detector.guess(None, Utf8Detection::Allow);
        let (decoded, _, had_errors) = encoding.decode(bytes);
        let note = if had_errors {
            format!(
                "Decoded input using '{}' with replacement characters for invalid byte sequences.",
                encoding.name()
            )
        } else {
            format!("Decoded non-UTF-8 input using '{}'.", encoding.name())
        };
        (
            decoded.into_owned(),
            Some(ConversionWarning {
                severity: if had_errors {
                    WarningSeverity::Warning
                } else {
                    WarningSeverity::Info
                },
                code: "ENCODING_DETECTED".to_string(),
                message: note,
                page: None,
            }),
        )
    }

    fn convert_html(html: &str) -> AppResult<String> {
        let converter = HtmlToMarkdownBuilder::new()
            .skip_tags(vec!["script", "style", "noscript", "svg", "template"])
            .scripting_enabled(true)
            .build();
        converter
            .convert(html)
            .map_err(|e| AppError::Conversion(format!("HTML conversion failed: {}", e)))
    }

    fn convert_json(text: &str, filename: &str) -> AppResult<String> {
        let value: serde_json::Value = serde_json::from_str(text)
            .map_err(|e| AppError::Conversion(format!("Invalid JSON: {}", e)))?;
        let pretty = serde_json::to_string_pretty(&value)?;

        let mut md = format!("# {}\n\n", filename);
        match &value {
            serde_json::Value::Object(map) => {
                md.push_str(&format!(
                    "Top-level JSON object with **{}** key(s): {}\n\n",
                    map.len(),
                    map.keys()
                        .take(15)
                        .map(|k| format!("`{}`", k))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            serde_json::Value::Array(arr) => {
                md.push_str(&format!("Top-level JSON array with **{}** item(s).\n\n", arr.len()));
            }
            _ => {}
        }
        md.push_str("```json\n");
        md.push_str(&pretty);
        md.push_str("\n```\n");
        Ok(md)
    }

    fn convert_xml(text: &str, filename: &str) -> AppResult<(String, Vec<ConversionWarning>)> {
        // Safely validate XML syntax with quick-xml (never resolves external entities / XXE)
        let mut reader = Reader::from_str(text);
        reader.config_mut().trim_text(true);
        let mut buf = Vec::new();
        let mut element_count = 0usize;
        let mut root_tag: Option<String> = None;

        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(e)) => {
                    element_count += 1;
                    if root_tag.is_none() {
                        root_tag = Some(e.name().as_ref().to_string());
                    }
                }
                Ok(Event::Empty(e)) => {
                    element_count += 1;
                    if root_tag.is_none() {
                        root_tag = Some(e.name().as_ref().to_string());
                    }
                }
                Ok(Event::Eof) => break,
                Err(e) => {
                    return Err(AppError::Conversion(format!(
                        "Invalid XML at position {}: {}",
                        reader.error_position(),
                        e
                    )));
                }
                _ => {}
            }
            buf.clear();
        }

        let mut md = format!("# {}\n\n", filename);
        if let Some(root) = root_tag {
            md.push_str(&format!(
                "Root element: `<{}>` · Total elements: **{}**\n\n",
                root, element_count
            ));
        }
        md.push_str("```xml\n");
        md.push_str(text.trim());
        md.push_str("\n```\n");
        Ok((md, Vec::new()))
    }
}

impl ConverterEngine for MarkupEngine {
    fn name(&self) -> &'static str {
        "md-forge/markup"
    }

    fn version(&self) -> &'static str {
        env!("CARGO_PKG_VERSION")
    }

    fn supports(&self, format: DocumentFormat) -> bool {
        matches!(
            format,
            DocumentFormat::Html
                | DocumentFormat::Txt
                | DocumentFormat::Markdown
                | DocumentFormat::Json
                | DocumentFormat::Xml
        )
    }

    fn convert_bytes(
        &self,
        path: &Path,
        bytes: &[u8],
        format: DocumentFormat,
    ) -> AppResult<EngineOutput> {
        let filename = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("document");
        let (text, encoding_warning) = Self::decode_text(bytes);
        let mut warnings = Vec::new();
        if let Some(w) = encoding_warning {
            warnings.push(w);
        }

        let (markdown, engine_name, engine_version) = match format {
            DocumentFormat::Html => {
                warnings.push(ConversionWarning {
                    severity: WarningSeverity::Info,
                    code: "HTML_SCRIPTS_STRIPPED".to_string(),
                    message: "Scripts, styles, and templates were stripped during HTML conversion."
                        .to_string(),
                    page: None,
                });
                (Self::convert_html(&text)?, "htmd", "0.8.1")
            }
            DocumentFormat::Txt => (text, "md-forge/text", env!("CARGO_PKG_VERSION")),
            DocumentFormat::Markdown => (text, "md-forge/markdown", env!("CARGO_PKG_VERSION")),
            DocumentFormat::Json => (
                Self::convert_json(&text, filename)?,
                "serde_json",
                "1.0",
            ),
            DocumentFormat::Xml => {
                let (md, w) = Self::convert_xml(&text, filename)?;
                warnings.extend(w);
                (md, "quick-xml", "0.43")
            }
            _ => {
                return Err(AppError::UnsupportedFormat(format!(
                    "Unsupported by MarkupEngine: {}",
                    format.as_str()
                )))
            }
        };

        Ok(EngineOutput {
            markdown,
            engine_name: engine_name.to_string(),
            engine_version: engine_version.to_string(),
            warnings,
            pdf_inspection: None,
            archived_children: Vec::new(),
            raw_assets: Vec::new(),
            conversion_report: None,
        })
    }
}
