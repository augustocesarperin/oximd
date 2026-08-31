use super::*;

#[derive(Clone, Copy, Default)]
pub(in crate::pipeline) struct PageDocumentContextNative {
    pub(in crate::pipeline) probable_toc: bool,
    pub(in crate::pipeline) probable_front_matter: bool,
}

pub(in crate::pipeline) fn is_explicit_contents_heading_native(text: &str) -> bool {
    matches!(
        compact_heading_signal_text_native(text).as_str(),
        "contents" | "tableofcontents" | "briefcontents" | "contentsindetail"
    )
}

fn count_dot_leader_runs_native(text: &str) -> usize {
    let mut runs = 0usize;
    let mut current = 0usize;
    for ch in text.chars() {
        if ch == '.' {
            current += 1;
        } else {
            if current >= 4 {
                runs += 1;
            }
            current = 0;
        }
    }
    if current >= 4 {
        runs += 1;
    }
    runs
}

pub(in crate::pipeline) fn looks_dense_toc_line_native(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    if normalized.is_empty() {
        return false;
    }
    let lower = normalized.to_ascii_lowercase();
    let keyword_hits = [
        "chapter ",
        "appendix ",
        "bibliography",
        "index",
        "preface",
        "brief contents",
        "contents in detail",
    ]
    .into_iter()
    .filter(|needle| lower.contains(needle))
    .count();
    let pageish_hits = normalized
        .split_whitespace()
        .filter(|token| {
            let compact: String = token
                .chars()
                .filter(|ch| ch.is_ascii_alphanumeric())
                .collect();
            !compact.is_empty()
                && compact.chars().count() <= 8
                && compact.chars().all(|ch| {
                    ch.is_ascii_digit()
                        || matches!(ch.to_ascii_lowercase(), 'i' | 'v' | 'x' | 'l' | 'c')
                })
        })
        .count();
    let dot_runs = count_dot_leader_runs_native(text);
    dot_runs >= 3 || (dot_runs >= 1 && keyword_hits >= 2) || (dot_runs >= 2 && pageish_hits >= 2)
}

pub(in crate::pipeline) fn looks_tocish_line_native(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    if normalized.is_empty() {
        return false;
    }
    if looks_dense_toc_line_native(normalized.as_str()) {
        return true;
    }
    if normalized.chars().count() > 90 {
        return false;
    }
    if STRUCT_URLISH_RE.is_match(&normalized)
        || STRUCT_ISBN_RE.is_match(&normalized)
        || normalized.contains('|')
    {
        return false;
    }
    let lower = normalized.to_ascii_lowercase();
    let words = normalized.split_whitespace().count();
    if is_explicit_contents_heading_native(&normalized)
        || lower.starts_with("chapter ")
        || lower.starts_with("part ")
        || lower.starts_with("appendix ")
        || matches!(
            lower.as_str(),
            "forward"
                | "foreword"
                | "preface"
                | "introduction"
                | "afterword"
                | "acknowledgments"
                | "acknowledgements"
        )
        || looks_numbered_heading_normalized_native(&normalized)
    {
        return true;
    }
    if looks_like_sentence_native(&normalized) {
        return false;
    }
    (normalized.chars().any(|ch| ch.is_ascii_digit()) && words <= 14) || words <= 4
}

pub(in crate::pipeline) fn looks_fused_toc_block_native(block: &StructuredBlockRecord) -> bool {
    let lines = block_lines(block);
    if lines.len() < 4 {
        return false;
    }

    let first = normalize_spaces(&lines[0]);
    if !is_explicit_contents_heading_native(&first) {
        return false;
    }

    let tail = &lines[1..];
    let tocish_lines = tail
        .iter()
        .filter(|line| looks_tocish_line_native(line))
        .count();
    let sentence_like_lines = tail
        .iter()
        .filter(|line| !looks_tocish_line_native(line) && looks_like_sentence_native(line))
        .count();
    let short_lines = tail
        .iter()
        .filter(|line| normalize_spaces(line).chars().count() <= 90)
        .count();

    tocish_lines >= 3
        && short_lines * 2 >= tail.len().max(1)
        && sentence_like_lines * 4 <= tail.len().max(1)
}

const TOC_MIN_ENTRIES: usize = 5;

fn is_probable_toc_page_native(page: &StructuredPageRecord) -> bool {
    let mut lines = 0usize;
    let mut references = Vec::new();
    for line in page.iter().flat_map(|block| &block.raw_lines) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        lines += 1;
        references.extend(oximd_markdown::page_reference(line));
    }
    let climbing = references
        .windows(2)
        .filter(|pair| pair[0] <= pair[1])
        .count();
    references.len() >= TOC_MIN_ENTRIES
        && references.len() * 2 >= lines
        && climbing * 3 >= (references.len() - 1) * 2
}

fn is_probable_front_matter_page_native(
    page_index: usize,
    page: &StructuredPageRecord,
    semantics: &[BlockSemanticsNative],
) -> bool {
    if page_index == 0 || page_index > 10 || page.is_empty() || page.len() != semantics.len() {
        return false;
    }
    if page.len() > 8 {
        return false;
    }
    if semantics.iter().any(|semantics| {
        matches!(
            semantics.kind,
            BlockKind::Table | BlockKind::List | BlockKind::Code
        )
    }) {
        return false;
    }
    let mut total_chars = 0usize;
    let mut short_blocks = 0usize;
    let mut sentence_blocks = 0usize;
    let mut front_heading = false;
    for (block, semantics) in page.iter().zip(semantics.iter()) {
        let text = normalize_spaces(block.text.as_str());
        if text.is_empty() {
            continue;
        }
        let char_count = text.chars().count();
        total_chars += char_count;
        if char_count <= 90 {
            short_blocks += 1;
        }
        if looks_like_sentence_native(text.as_str()) {
            sentence_blocks += 1;
        }
        if semantics.kind == BlockKind::Heading {
            let upper = text.to_uppercase();
            if matches!(
                upper.as_str(),
                "ABOUT"
                    | "PREFACE"
                    | "FOREWORD"
                    | "INTRODUCTION"
                    | "ACKNOWLEDGMENTS"
                    | "ACKNOWLEDGEMENTS"
                    | "CONTENTS"
                    | "INDEX"
                    | "GLOSSARY"
            ) {
                front_heading = true;
            }
        }
    }
    total_chars <= 320
        && short_blocks * 2 >= page.len().max(1)
        && sentence_blocks <= 4
        && (front_heading || total_chars <= 240)
}

pub(in crate::pipeline) fn is_compact_toc_list_block_native(
    block: &StructuredBlockRecord,
    semantics: &BlockSemanticsNative,
) -> bool {
    if semantics.kind != BlockKind::List || block.lines.len() < 3 {
        return false;
    }
    let bullet_lines = block
        .lines
        .iter()
        .filter(|line| line.text.trim_start().starts_with("- "))
        .count();
    let dotted_lines = block
        .lines
        .iter()
        .filter(|line| line.text.contains(" ... "))
        .count();
    bullet_lines >= 3 && dotted_lines >= 2
}

pub(in crate::pipeline) fn normalize_page_semantics_for_document_context_native(
    page: &StructuredPageRecord,
    page_semantics: &mut [BlockSemanticsNative],
    scale: PageHeadingScaleNative,
) {
    for (block, semantics) in page.iter().zip(page_semantics.iter_mut()) {
        if let Some(normalized) =
            normalize_leading_mixed_heading_block_native(block, semantics, scale)
        {
            *semantics = normalized;
        }
    }
    mark_notes_at_the_foot_of_the_page(page, page_semantics, scale.page_body_size);
}

fn mark_notes_at_the_foot_of_the_page(
    page: &StructuredPageRecord,
    page_semantics: &mut [BlockSemanticsNative],
    page_body_size: f64,
) {
    let is_small = |block: &StructuredBlockRecord| {
        average_positive_line_size(&block.line_sizes, page_body_size) <= page_body_size * 0.92
    };
    let lowest_body_top = page
        .iter()
        .zip(page_semantics.iter())
        .filter(|(block, semantics)| {
            matches!(semantics.kind, BlockKind::Paragraph | BlockKind::List) && !is_small(block)
        })
        .filter_map(|(block, _)| block.bbox.map(|bbox| bbox.1))
        .reduce(f64::max);
    let Some(lowest_body_top) = lowest_body_top else {
        return;
    };
    let mut after_a_note = false;
    for (block, semantics) in page.iter().zip(page_semantics.iter_mut()) {
        let below_the_body = block.bbox.is_some_and(|bbox| bbox.1 > lowest_body_top);
        let opens_a_note =
            opens_with_a_note_mark(&block.text) && block.text.contains(['.', '!', '?', ';', ':']);
        if semantics.kind == BlockKind::Paragraph
            && below_the_body
            && is_small(block)
            && (opens_a_note || after_a_note)
        {
            *semantics = BlockSemanticsNative {
                kind: BlockKind::Footnote,
                heading_level: None,
                heading_text: None,
                heading_line_count: 0,
                heading_source: None,
            };
        }
        after_a_note = semantics.kind == BlockKind::Footnote;
    }
}

pub(in crate::pipeline) fn page_document_context_native(
    page_index: usize,
    page: &StructuredPageRecord,
    page_semantics: &[BlockSemanticsNative],
) -> PageDocumentContextNative {
    PageDocumentContextNative {
        probable_toc: is_probable_toc_page_native(page),
        probable_front_matter: is_probable_front_matter_page_native(
            page_index,
            page,
            page_semantics,
        ),
    }
}

pub(in crate::pipeline) fn page_has_explicit_toc_cluster_native(
    page_index: usize,
    page: &StructuredPageRecord,
) -> bool {
    if page_index > 16 || page.len() < 3 {
        return false;
    }
    let mut seen_heading = false;
    let mut entry_score = 0usize;
    for block in page {
        if structured_block_is_toc_heading(block) {
            seen_heading = true;
            continue;
        }
        if !seen_heading {
            continue;
        }
        let score = structured_block_toc_entry_score(block);
        if score == 0 {
            if entry_score == 0 && structured_block_is_front_matter_page_label(block) {
                continue;
            }
            break;
        }
        entry_score += score;
        if entry_score >= 2 {
            return true;
        }
    }
    false
}

fn opens_with_a_note_mark(text: &str) -> bool {
    let mut words = text.split_whitespace();
    let (Some(mark), Some(word)) = (words.next(), words.next()) else {
        return false;
    };
    let number = mark
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(mark);
    let numbered = (1..=3).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit());
    (numbered || matches!(mark, "*" | "†" | "‡"))
        && word.starts_with(|ch: char| ch.is_alphabetic() || matches!(ch, '"' | '“' | '‘'))
}
