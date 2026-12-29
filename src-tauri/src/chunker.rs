use crate::files::slugify;
use crate::markdown::{extract_page_references, parse_atx_heading};
use crate::models::{ChunkConfig, DocumentChunk};
use crate::tokenizer::count_tokens;

#[derive(Debug, Clone)]
enum BlockKind {
    Heading { level: u8, title: String },
    Paragraph,
    List,
    Table { header: String, separator: String, rows: Vec<String> },
    CodeBlock,
    Other,
}

#[derive(Debug, Clone)]
struct Block {
    kind: BlockKind,
    text: String,
    heading_path: Vec<String>,
}

/// Chunk a Markdown document respecting Markdown structure:
/// 1. Heading hierarchy (tracks active breadcrumb path)
/// 2. Paragraphs
/// 3. Lists
/// 4. Tables (repeats table header + separator when split across chunks)
/// 5. Fenced code blocks (never splits inside a fence)
///
/// Guarantees:
/// - Never silently omits content.
/// - Reports oversized single blocks rather than truncating them.
/// - Zero overlap by default.
pub fn chunk_markdown(
    source_document_id: &str,
    source_filename: &str,
    markdown: &str,
    config: &ChunkConfig,
    start_chunk_index: usize,
) -> (Vec<DocumentChunk>, Vec<String>) {
    let mut warnings = Vec::new();
    let max_tokens = config.max_tokens.max(128);
    let overlap_tokens = config.overlap_tokens.min(max_tokens / 2);

    if markdown.trim().is_empty() {
        return (Vec::new(), warnings);
    }

    let blocks = parse_blocks(markdown);
    if blocks.is_empty() {
        return (Vec::new(), warnings);
    }

    let mut chunks: Vec<DocumentChunk> = Vec::new();
    let mut current_parts: Vec<String> = Vec::new();
    let mut current_tokens: usize = 0;
    let mut current_heading_path: Vec<String> = Vec::new();
    let mut current_title = String::new();
    let mut current_repeated_header = false;
    let mut prev_tail_for_overlap = String::new();

    let flush_chunk = |chunks: &mut Vec<DocumentChunk>,
                       parts: &mut Vec<String>,
                       heading_path: &[String],
                       title: &mut String,
                       repeated_header: &mut bool,
                       prev_tail: &mut String,
                       oversize_reason: Option<String>| {
        let joined = parts.join("\n\n").trim().to_string();
        if joined.is_empty() {
            parts.clear();
            title.clear();
            *repeated_header = false;
            return;
        }
        let tokens = count_tokens(&joined, config.tokenizer);
        let idx = start_chunk_index + chunks.len() + 1;
        let display_title = if !title.is_empty() {
            title.clone()
        } else if let Some(last) = heading_path.last() {
            last.clone()
        } else {
            format!("Part {}", idx)
        };
        let filename = format!("{:03}-{}.md", idx, slugify(&display_title));
        let page_refs = extract_page_references(&joined);
        let oversized = tokens > max_tokens || oversize_reason.is_some();

        // Save trailing context for optional overlap (only non-table/non-fence prose)
        *prev_tail = if overlap_tokens > 0 {
            select_overlap_tail(parts, overlap_tokens, config.tokenizer)
        } else {
            String::new()
        };

        chunks.push(DocumentChunk {
            index: idx,
            filename,
            title: display_title,
            heading_path: heading_path.to_vec(),
            source_document_id: source_document_id.to_string(),
            source_filename: source_filename.to_string(),
            char_count: joined.chars().count(),
            word_count: joined.split_whitespace().count(),
            token_count: tokens,
            content: joined,
            oversized,
            oversize_reason,
            page_references: page_refs,
            repeated_table_header: *repeated_header,
        });

        parts.clear();
        title.clear();
        *repeated_header = false;
    };

    let seed_context = |parts: &mut Vec<String>,
                        heading_path: &[String],
                        overlap_tail: &str,
                        upcoming_starts_with_heading: bool| -> usize {
        let mut seeded = String::new();
        if config.preserve_heading_context && !heading_path.is_empty() && !upcoming_starts_with_heading {
            let ctx = format!("<!-- context: {} -->\n{}", heading_path.join(" > "), render_context_heading(heading_path));
            seeded.push_str(&ctx);
        }
        if overlap_tokens > 0 && !overlap_tail.is_empty() {
            if !seeded.is_empty() {
                seeded.push_str("\n\n");
            }
            seeded.push_str(overlap_tail);
        }
        if !seeded.is_empty() {
            let t = count_tokens(&seeded, config.tokenizer);
            parts.push(seeded);
            t
        } else {
            0
        }
    };

    for block in blocks {
        let block_tokens = count_tokens(&block.text, config.tokenizer);
        let is_heading = matches!(block.kind, BlockKind::Heading { .. });

        // Prefer starting a new chunk on major heading boundaries when current chunk is already substantial
        if let BlockKind::Heading { level, ref title } = block.kind {
            if !current_parts.is_empty()
                && ((level <= 2 && current_tokens >= max_tokens / 3)
                    || current_tokens + block_tokens > max_tokens)
            {
                flush_chunk(
                    &mut chunks,
                    &mut current_parts,
                    &current_heading_path,
                    &mut current_title,
                    &mut current_repeated_header,
                    &mut prev_tail_for_overlap,
                    None,
                );
                current_tokens = 0;
            }
            if current_parts.is_empty() {
                current_title = title.clone();
                current_heading_path = block.heading_path.clone();
            }
        }

        // Handle tables that exceed remaining space or full budget by splitting rows & repeating headers
        if let BlockKind::Table {
            ref header,
            ref separator,
            ref rows,
        } = block.kind
        {
            if current_tokens + block_tokens > max_tokens {
                if !current_parts.is_empty() {
                    flush_chunk(
                        &mut chunks,
                        &mut current_parts,
                        &current_heading_path,
                        &mut current_title,
                        &mut current_repeated_header,
                        &mut prev_tail_for_overlap,
                        None,
                    );
                    current_tokens = 0;
                }

                if block_tokens <= max_tokens {
                    current_heading_path = block.heading_path.clone();
                    current_tokens = seed_context(&mut current_parts, &current_heading_path, "", false);
                    current_parts.push(block.text.clone());
                    current_tokens += block_tokens;
                    continue;
                }

                // Split table row-by-row with header repetition (accounting for context heading tokens)
                let header_block = format!("{}\n{}", header, separator);
                let header_tokens = count_tokens(&header_block, config.tokenizer);
                let ctx_overhead = if config.preserve_heading_context && !block.heading_path.is_empty() {
                    let preview_ctx = format!(
                        "<!-- context: {} -->\n{}",
                        block.heading_path.join(" > "),
                        render_context_heading(&block.heading_path)
                    );
                    count_tokens(&preview_ctx, config.tokenizer) + 2
                } else {
                    0
                };
                let effective_budget = max_tokens.saturating_sub(ctx_overhead).max(header_tokens + 1);
                let mut part_rows: Vec<String> = Vec::new();
                let mut part_tokens = header_tokens;
                let mut is_continued = false;

                for row in rows {
                    let row_tokens = count_tokens(row, config.tokenizer);
                    if !part_rows.is_empty() && part_tokens + row_tokens > effective_budget {
                        let table_text = format!("{}\n{}", header_block, part_rows.join("\n"));
                        current_heading_path = block.heading_path.clone();
                        let _ = seed_context(&mut current_parts, &current_heading_path, "", false);
                        if is_continued && config.repeat_table_headers {
                            current_repeated_header = true;
                        }
                        current_parts.push(table_text);
                        let reason = if part_tokens > max_tokens {
                            Some("Single table row exceeded token budget and was preserved intact.".to_string())
                        } else {
                            None
                        };
                        flush_chunk(
                            &mut chunks,
                            &mut current_parts,
                            &current_heading_path,
                            &mut current_title,
                            &mut current_repeated_header,
                            &mut prev_tail_for_overlap,
                            reason,
                        );
                        part_rows.clear();
                        part_tokens = if config.repeat_table_headers {
                            header_tokens
                        } else {
                            0
                        };
                        is_continued = true;
                    }
                    part_rows.push(row.clone());
                    part_tokens += row_tokens;
                }

                if !part_rows.is_empty() {
                    let table_text = if is_continued && !config.repeat_table_headers {
                        part_rows.join("\n")
                    } else {
                        format!("{}\n{}", header_block, part_rows.join("\n"))
                    };
                    current_heading_path = block.heading_path.clone();
                    current_tokens = seed_context(&mut current_parts, &current_heading_path, "", false);
                    if is_continued && config.repeat_table_headers {
                        current_repeated_header = true;
                    }
                    let t = count_tokens(&table_text, config.tokenizer);
                    current_parts.push(table_text);
                    current_tokens += t;
                }
                continue;
            }
        }

        // Avoid flushing an orphan single heading right before an oversized block;
        // keep the heading attached to its content block in the same chunk.
        let only_heading_so_far = current_parts.len() == 1
            && parse_atx_heading(&current_parts[0]).is_some();

        // Standard fit check
        if !current_parts.is_empty()
            && !(block_tokens > max_tokens && only_heading_so_far)
            && current_tokens + block_tokens > max_tokens
        {
            flush_chunk(
                &mut chunks,
                &mut current_parts,
                &current_heading_path,
                &mut current_title,
                &mut current_repeated_header,
                &mut prev_tail_for_overlap,
                None,
            );
            current_tokens = 0;
        }

        if current_parts.is_empty() {
            current_heading_path = block.heading_path.clone();
            if current_title.is_empty() {
                current_title = current_heading_path.last().cloned().unwrap_or_default();
            }
            if !is_heading {
                current_tokens = seed_context(
                    &mut current_parts,
                    &current_heading_path,
                    &prev_tail_for_overlap,
                    false,
                );
            }
        }

        // Single indivisible oversized block (e.g. long fenced code block or giant paragraph)
        if block_tokens > max_tokens && current_parts.len() <= 1 {
            let reason = match block.kind {
                BlockKind::CodeBlock => format!(
                    "Fenced code block ({} tokens) exceeds budget ({} tokens) and was preserved intact.",
                    block_tokens, max_tokens
                ),
                BlockKind::Table { .. } => format!(
                    "Table ({} tokens) exceeds budget ({} tokens) and was preserved intact.",
                    block_tokens, max_tokens
                ),
                _ => format!(
                    "Single content block ({} tokens) exceeds budget ({} tokens) and was preserved intact.",
                    block_tokens, max_tokens
                ),
            };
            warnings.push(format!("{} [{}]", reason, source_filename));
            current_parts.push(block.text);
            flush_chunk(
                &mut chunks,
                &mut current_parts,
                &current_heading_path,
                &mut current_title,
                &mut current_repeated_header,
                &mut prev_tail_for_overlap,
                Some(reason),
            );
            current_tokens = 0;
            continue;
        }

        current_parts.push(block.text);
        current_tokens += block_tokens;
    }

    if !current_parts.is_empty() {
        flush_chunk(
            &mut chunks,
            &mut current_parts,
            &current_heading_path,
            &mut current_title,
            &mut current_repeated_header,
            &mut prev_tail_for_overlap,
            None,
        );
    }

    (chunks, warnings)
}

fn render_context_heading(heading_path: &[String]) -> String {
    let last = heading_path.last().map(|s| s.as_str()).unwrap_or("Section");
    let level = heading_path.len().clamp(1, 6);
    format!("{} {}", "#".repeat(level), last)
}

fn select_overlap_tail(
    parts: &[String],
    budget: usize,
    tokenizer: crate::models::TokenizerMode,
) -> String {
    if budget == 0 || parts.is_empty() {
        return String::new();
    }
    let mut selected = Vec::new();
    let mut used = 0usize;
    for part in parts.iter().rev() {
        let trimmed = part.trim();
        // Avoid duplicating fenced code blocks or context comments as overlap
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") || trimmed.starts_with("<!-- context:") {
            continue;
        }
        let t = count_tokens(trimmed, tokenizer);
        if used + t > budget {
            break;
        }
        selected.push(trimmed.to_string());
        used += t;
    }
    selected.reverse();
    selected.join("\n\n")
}

/// Parse Markdown into structural blocks without ever splitting fenced code blocks or tables mid-row.
fn parse_blocks(markdown: &str) -> Vec<Block> {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut blocks = Vec::new();
    let mut heading_stack: Vec<(u8, String)> = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // 1. Fenced code block (``` or ~~~) — strictly preserved intact
        if let Some(fence_char) = trimmed.chars().next().filter(|c| *c == '`' || *c == '~') {
            let fence_len = trimmed.chars().take_while(|c| *c == fence_char).count();
            if fence_len >= 3 {
                let start = i;
                i += 1;
                while i < lines.len() {
                    let lt = lines[i].trim_start();
                    let lc = lt.chars().take_while(|c| *c == fence_char).count();
                    if lc >= fence_len && lt[lc..].trim().is_empty() {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                blocks.push(Block {
                    kind: BlockKind::CodeBlock,
                    text: lines[start..i].join("\n"),
                    heading_path: stack_titles(&heading_stack),
                });
                continue;
            }
        }

        // 2. ATX Heading
        if let Some((level, title)) = parse_atx_heading(line) {
            while let Some((top_lvl, _)) = heading_stack.last() {
                if *top_lvl >= level {
                    heading_stack.pop();
                } else {
                    break;
                }
            }
            heading_stack.push((level, title.clone()));
            blocks.push(Block {
                kind: BlockKind::Heading { level, title },
                text: line.to_string(),
                heading_path: stack_titles(&heading_stack),
            });
            i += 1;
            continue;
        }

        // 3. GFM Table (header row + delimiter row + body rows)
        if line.contains('|') && i + 1 < lines.len() && is_table_separator(lines[i + 1]) {
            let header = line.to_string();
            let separator = lines[i + 1].to_string();
            let mut rows = Vec::new();
            let start = i;
            i += 2;
            while i < lines.len() {
                let row_line = lines[i];
                if row_line.trim().is_empty() || !row_line.contains('|') {
                    break;
                }
                rows.push(row_line.to_string());
                i += 1;
            }
            blocks.push(Block {
                kind: BlockKind::Table {
                    header,
                    separator,
                    rows,
                },
                text: lines[start..i].join("\n"),
                heading_path: stack_titles(&heading_stack),
            });
            continue;
        }

        // 4. List block (consecutive bullet or numbered list lines, including indented continuations)
        if is_list_item(trimmed) {
            let start = i;
            i += 1;
            while i < lines.len() {
                let next = lines[i];
                let nt = next.trim();
                if nt.is_empty() {
                    break;
                }
                if is_list_item(nt) || next.starts_with("  ") || next.starts_with('\t') {
                    i += 1;
                } else {
                    break;
                }
            }
            blocks.push(Block {
                kind: BlockKind::List,
                text: lines[start..i].join("\n"),
                heading_path: stack_titles(&heading_stack),
            });
            continue;
        }

        // 5. Horizontal rule / HTML comment / blockquote
        if trimmed == "---" || trimmed == "***" || trimmed == "___" || trimmed.starts_with("<!--") {
            let start = i;
            if trimmed.starts_with("<!--") && !trimmed.contains("-->") {
                i += 1;
                while i < lines.len() {
                    let has_end = lines[i].contains("-->");
                    i += 1;
                    if has_end {
                        break;
                    }
                }
            } else {
                i += 1;
            }
            blocks.push(Block {
                kind: BlockKind::Other,
                text: lines[start..i].join("\n"),
                heading_path: stack_titles(&heading_stack),
            });
            continue;
        }

        // 6. Paragraph (until blank line, heading, fence, list, or table)
        let start = i;
        i += 1;
        while i < lines.len() {
            let next = lines[i];
            let nt = next.trim();
            if nt.is_empty()
                || parse_atx_heading(next).is_some()
                || nt.starts_with("```")
                || nt.starts_with("~~~")
                || is_list_item(nt)
                || (next.contains('|') && i + 1 < lines.len() && is_table_separator(lines[i + 1]))
            {
                break;
            }
            i += 1;
        }
        blocks.push(Block {
            kind: BlockKind::Paragraph,
            text: lines[start..i].join("\n"),
            heading_path: stack_titles(&heading_stack),
        });
    }

    blocks
}

fn stack_titles(stack: &[(u8, String)]) -> Vec<String> {
    stack.iter().map(|(_, t)| t.clone()).collect()
}

fn is_table_separator(line: &str) -> bool {
    let t = line.trim();
    if !t.contains('-') || !t.contains('|') {
        return false;
    }
    t.chars()
        .all(|c| c == '|' || c == '-' || c == ':' || c == ' ' || c == '\t')
}

fn is_list_item(trimmed: &str) -> bool {
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        return true;
    }
    if let Some(pos) = trimmed.find(". ").or_else(|| trimmed.find(") ")) {
        return pos > 0 && pos <= 4 && trimmed[..pos].chars().all(|c| c.is_ascii_digit());
    }
    false
}
