use once_cell::sync::Lazy;
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use regex::Regex;
use std::collections::BTreeSet;

use crate::files::slugify;
use crate::models::HeadingItem;

static PAGE_REF_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)(?:<!--\s*page\s+(\d+)\s*-->|^\s*#{1,6}\s+Page\s+(\d+)\b|^\s*---\s*Page\s+(\d+)\b)").expect("valid regex"));

static SLIDE_REF_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)(?:<!--\s*slide\s+(\d+)\s*-->|^\s*#{1,6}\s+Slide\s+(\d+)\b)").expect("valid regex"));

/// Extract headings with their level, clean text, 1-based line number, and slug.
pub fn extract_headings(markdown: &str) -> Vec<HeadingItem> {
    let mut headings = Vec::new();
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES;

    let parser = Parser::new_ext(markdown, opts).into_offset_iter();

    let mut current_level: Option<u8> = None;
    let mut current_text = String::new();
    let mut current_start_offset: usize = 0;

    // Precompute line starts for O(log n) offset -> line mapping
    let mut line_starts = vec![0usize];
    for (idx, b) in markdown.bytes().enumerate() {
        if b == b'\n' {
            line_starts.push(idx + 1);
        }
    }

    for (event, range) in parser {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                current_level = Some(heading_level_to_u8(level));
                current_text.clear();
                current_start_offset = range.start;
            }
            Event::Text(t) | Event::Code(t) if current_level.is_some() => {
                current_text.push_str(&t);
            }
            Event::SoftBreak | Event::HardBreak if current_level.is_some() => {
                current_text.push(' ');
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some(level) = current_level.take() {
                    let clean = current_text.trim().to_string();
                    if !clean.is_empty() {
                        let line = match line_starts.binary_search(&current_start_offset) {
                            Ok(i) => i + 1,
                            Err(i) => i,
                        };
                        headings.push(HeadingItem {
                            level,
                            slug: slugify(&clean),
                            text: clean,
                            line,
                        });
                    }
                    current_text.clear();
                }
            }
            _ => {}
        }
    }

    headings
}

fn heading_level_to_u8(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// Check whether a Markdown document has any unclosed fenced code block (``` or ~~~).
pub fn has_unclosed_code_fence(markdown: &str) -> bool {
    let mut open_char: Option<char> = None;
    let mut open_len: usize = 0;

    for line in markdown.lines() {
        let trimmed = line.trim_start();
        let fence_char = match trimmed.chars().next() {
            Some('`') => '`',
            Some('~') => '~',
            _ => continue,
        };
        let count = trimmed.chars().take_while(|c| *c == fence_char).count();
        if count < 3 {
            continue;
        }
        match open_char {
            None => {
                // Opening fence
                open_char = Some(fence_char);
                open_len = count;
            }
            Some(c) if c == fence_char && count >= open_len && trimmed[count..].trim().is_empty() => {
                // Closing fence
                open_char = None;
                open_len = 0;
            }
            _ => {}
        }
    }

    open_char.is_some()
}

/// Extract referenced page or slide numbers from Markdown markers (e.g. `<!-- page 3 -->` or `## Page 3`).
pub fn extract_page_references(markdown: &str) -> Vec<u32> {
    let mut refs = BTreeSet::new();
    for line in markdown.lines() {
        if let Some(caps) = PAGE_REF_RE.captures(line) {
            for idx in [1, 2, 3] {
                if let Some(m) = caps.get(idx) {
                    if let Ok(n) = m.as_str().parse::<u32>() {
                        refs.insert(n);
                    }
                }
            }
        }
        if let Some(caps) = SLIDE_REF_RE.captures(line) {
            for idx in [1, 2] {
                if let Some(m) = caps.get(idx) {
                    if let Ok(n) = m.as_str().parse::<u32>() {
                        refs.insert(n);
                    }
                }
            }
        }
    }
    refs.into_iter().collect()
}

/// Remove excluded sections by heading text (case-insensitive exact match) while keeping
/// the rest of the document intact. A heading removes itself and all subordinate content
/// until the next heading of equal or higher level.
pub fn exclude_headings(markdown: &str, excluded: &[String]) -> String {
    if excluded.is_empty() {
        return markdown.to_string();
    }
    let excluded_set: std::collections::HashSet<String> = excluded
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if excluded_set.is_empty() {
        return markdown.to_string();
    }

    let mut out = Vec::new();
    let mut skip_level: Option<u8> = None;
    let mut in_fence: Option<(char, usize)> = None;

    for line in markdown.lines() {
        // Track fenced code blocks so '#' comments inside code aren't mistaken for headings
        let trimmed_start = line.trim_start();
        if let Some(first @ ('`' | '~')) = trimmed_start.chars().next() {
            let count = trimmed_start.chars().take_while(|c| *c == first).count();
            if count >= 3 {
                match in_fence {
                    None => in_fence = Some((first, count)),
                    Some((c, len)) if c == first && count >= len && trimmed_start[count..].trim().is_empty() => {
                        in_fence = None;
                    }
                    _ => {}
                }
            }
        }

        if in_fence.is_none() {
            if let Some((level, text)) = parse_atx_heading(line) {
                if let Some(sl) = skip_level {
                    if level <= sl {
                        skip_level = None;
                    }
                }
                if skip_level.is_none() && excluded_set.contains(&text.to_ascii_lowercase()) {
                    skip_level = Some(level);
                    continue;
                }
            }
        }

        if skip_level.is_none() {
            out.push(line);
        }
    }

    out.join("\n")
}

/// Parse an ATX Markdown heading line (e.g., `## Section Title`) -> `(level, text)`.
pub fn parse_atx_heading(line: &str) -> Option<(u8, String)> {
    let trimmed = line.trim_start();
    if !trimmed.starts_with('#') {
        return None;
    }
    let level = trimmed.chars().take_while(|c| *c == '#').count();
    if level == 0 || level > 6 {
        return None;
    }
    let rest = &trimmed[level..];
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let text = rest.trim().trim_end_matches('#').trim().to_string();
    Some((level as u8, text))
}
