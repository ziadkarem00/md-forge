use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::HashMap;

use crate::models::ConversionProfile;

static MULTI_BLANK_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\n{3,}").expect("valid regex"));
static PAGE_NUM_ONLY_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)^\s*(?:page\s+\d+(?:\s+of\s+\d+)?|\d+\s*/\s*\d+)\s*$").expect("valid regex"));
static TRAILING_WS_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"[ \t]+$").expect("valid regex"));

pub struct CleanMetadata<'a> {
    pub filename: &'a str,
    pub source_format: &'a str,
    pub engine_name: &'a str,
    pub engine_version: &'a str,
    pub timestamp: &'a str,
    pub tokenizer: &'a str,
    pub estimated_tokens: usize,
    pub page_references: &'a [u32],
}

/// Apply the selected deterministic conversion profile to extracted Markdown.
/// Never invents content and never uses generative rewriting.
pub fn apply_profile(raw_markdown: &str, profile: ConversionProfile) -> (String, Vec<String>) {
    let normalized = normalize_line_endings(raw_markdown);
    match profile {
        ConversionProfile::Faithful => {
            // Preserve everything faithfully; only normalize CRLF -> LF and strip BOM.
            (normalized.trim_end().to_string(), Vec::new())
        }
        ConversionProfile::Clean => clean_markdown(&normalized),
        ConversionProfile::AiReady => {
            let (cleaned, notes) = clean_markdown(&normalized);
            (cleaned, notes)
        }
    }
}

/// Optionally prepend clean YAML frontmatter for AI-READY exports.
pub fn build_frontmatter(meta: &CleanMetadata<'_>, profile: ConversionProfile) -> String {
    let mut lines = Vec::new();
    lines.push("---".to_string());
    lines.push(format!("source: \"{}\"", escape_yaml(meta.filename)));
    lines.push(format!("format: {}", meta.source_format));
    lines.push(format!("profile: {}", profile.as_str()));
    lines.push(format!("converted_at: {}", meta.timestamp));
    lines.push(format!(
        "engine: \"{} {}\"",
        escape_yaml(meta.engine_name),
        escape_yaml(meta.engine_version)
    ));
    lines.push(format!("tokenizer: {}", meta.tokenizer));
    lines.push(format!("estimated_tokens: {}", meta.estimated_tokens));
    if !meta.page_references.is_empty() {
        let joined = meta
            .page_references
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(format!("page_references: [{}]", joined));
    }
    lines.push("---".to_string());
    lines.push(String::new());
    lines.join("\n")
}

fn escape_yaml(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn normalize_line_endings(input: &str) -> String {
    let without_bom = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    without_bom.replace("\r\n", "\n").replace('\r', "\n")
}

/// Deterministic SAFE cleaning:
/// - Trim trailing whitespace on lines (outside fenced code blocks)
/// - Normalize unicode non-breaking spaces and zero-width artifacts
/// - Remove soft-hyphen extraction artifacts
/// - Collapse 3+ consecutive blank lines into 2
/// - Remove repetitive extraction headers/footers ONLY when clearly repeated (>= 3 times)
///   and short (<= 90 chars), preserving page marker comments and real prose.
fn clean_markdown(input: &str) -> (String, Vec<String>) {
    let mut notes = Vec::new();

    // First pass: normalize characters & trailing whitespace outside code blocks
    let mut pass1 = Vec::new();
    let mut in_fence: Option<(char, usize)> = None;
    for line in input.lines() {
        let trimmed_start = line.trim_start();
        let mut is_fence_toggle = false;
        if let Some(first @ ('`' | '~')) = trimmed_start.chars().next() {
            let count = trimmed_start.chars().take_while(|c| *c == first).count();
            if count >= 3 {
                match in_fence {
                    None => {
                        in_fence = Some((first, count));
                        is_fence_toggle = true;
                    }
                    Some((c, len))
                        if c == first
                            && count >= len
                            && trimmed_start[count..].trim().is_empty() =>
                    {
                        in_fence = None;
                        is_fence_toggle = true;
                    }
                    _ => {}
                }
            }
        }

        if in_fence.is_some() || is_fence_toggle {
            pass1.push(line.to_string());
        } else {
            let cleaned = line
                .replace('\u{00A0}', " ")
                .replace('\u{200B}', "")
                .replace('\u{FEFF}', "")
                .replace('\u{00AD}', "");
            let trimmed_end = TRAILING_WS_RE.replace_all(&cleaned, "").into_owned();
            pass1.push(trimmed_end);
        }
    }

    // Second pass: detect repetitive short header/footer noise (>= 3 occurrences for page-number
    // footers matching PAGE_NUM_ONLY_RE, or >= 4 identical short non-structural lines).
    let mut line_counts: HashMap<String, usize> = HashMap::new();
    let mut page_num_footer_count = 0usize;
    let mut in_fence_scan: Option<(char, usize)> = None;
    for line in &pass1 {
        let trimmed_start = line.trim_start();
        if let Some(first @ ('`' | '~')) = trimmed_start.chars().next() {
            let count = trimmed_start.chars().take_while(|c| *c == first).count();
            if count >= 3 {
                match in_fence_scan {
                    None => in_fence_scan = Some((first, count)),
                    Some((c, len))
                        if c == first
                            && count >= len
                            && trimmed_start[count..].trim().is_empty() =>
                    {
                        in_fence_scan = None;
                    }
                    _ => {}
                }
                continue;
            }
        }
        if in_fence_scan.is_some() {
            continue;
        }
        let t = line.trim();
        if PAGE_NUM_ONLY_RE.is_match(t) {
            page_num_footer_count += 1;
        } else if is_candidate_running_header_footer(t) {
            *line_counts.entry(t.to_string()).or_insert(0) += 1;
        }
    }

    let strip_page_num_footers = page_num_footer_count >= 3;

    // Only drop identical non-structural running headers/footers that appear >= 4 times
    let noise_lines: std::collections::HashSet<String> = line_counts
        .into_iter()
        .filter(|(_, count)| *count >= 4)
        .map(|(line, _)| line)
        .collect();

    let mut removed_count = 0usize;
    let mut pass2 = Vec::with_capacity(pass1.len());
    let mut in_fence_filter: Option<(char, usize)> = None;
    let mut kept_once = std::collections::HashSet::new();

    for line in pass1 {
        let trimmed_start = line.trim_start();
        let mut toggled = false;
        if let Some(first @ ('`' | '~')) = trimmed_start.chars().next() {
            let count = trimmed_start.chars().take_while(|c| *c == first).count();
            if count >= 3 {
                match in_fence_filter {
                    None => {
                        in_fence_filter = Some((first, count));
                        toggled = true;
                    }
                    Some((c, len))
                        if c == first
                            && count >= len
                            && trimmed_start[count..].trim().is_empty() =>
                    {
                        in_fence_filter = None;
                        toggled = true;
                    }
                    _ => {}
                }
            }
        }
        if in_fence_filter.is_some() || toggled {
            pass2.push(line);
            continue;
        }

        let t = line.trim();
        if strip_page_num_footers && PAGE_NUM_ONLY_RE.is_match(t) {
            removed_count += 1;
            continue;
        }
        if noise_lines.contains(t) {
            // For non-page-number repeating headers/footers, keep the FIRST occurrence conservatively
            if kept_once.insert(t.to_string()) {
                pass2.push(line);
            } else {
                removed_count += 1;
            }
            continue;
        }

        pass2.push(line);
    }

    if removed_count > 0 {
        notes.push(format!(
            "Removed {} repetitive header/footer/page-number noise line(s).",
            removed_count
        ));
    }

    let joined = pass2.join("\n");
    let collapsed = MULTI_BLANK_RE.replace_all(&joined, "\n\n").into_owned();
    let final_text = collapsed.trim().to_string();

    (final_text, notes)
}

fn is_candidate_running_header_footer(t: &str) -> bool {
    if t.is_empty() || t.len() > 90 {
        return false;
    }
    // Never remove structural Markdown elements or HTML comments (like <!-- page N -->)
    if t.starts_with('#')
        || t.starts_with('|')
        || t.starts_with('-')
        || t.starts_with('*')
        || t.starts_with('>')
        || t.starts_with("<!--")
        || t.starts_with("![")
        || t.starts_with("```")
        || t.starts_with("~~~")
    {
        return false;
    }
    // Skip numbered list items like "1. First item"
    if let Some(dot_pos) = t.find(". ") {
        if dot_pos <= 3 && t[..dot_pos].chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
    }
    // Only consider short standalone lines or explicit page markers
    PAGE_NUM_ONLY_RE.is_match(t) || t.split_whitespace().count() <= 10
}
