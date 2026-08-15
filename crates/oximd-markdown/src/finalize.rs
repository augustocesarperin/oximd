use super::*;

pub fn finalize_markdown_output(
    markdown: &str,
    defragment_short: bool,
    orphan_max_len: usize,
) -> String {
    finalize_markdown_output_with_options(
        markdown,
        defragment_short,
        orphan_max_len,
        FinalizeMarkdownOptions::default(),
    )
}

pub fn repair_plain_text_for_structured_output(text: &str) -> String {
    let mut repaired_lines = Vec::new();
    for line in text.lines() {
        repaired_lines.push(normalize_spaces(&tighten_punctuation_spacing(line)));
    }
    repaired_lines.join("\n")
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FinalizeMarkdownOptions {
    pub compact_for_ai: bool,
    pub large_document_scale: bool,
}

fn timed_finalize_pass<T>(name: &str, f: impl FnOnce() -> T) -> T {
    static ENABLED: LazyLock<bool> =
        LazyLock::new(|| std::env::var_os("OXIMD_PHASE_TIMINGS").is_some());
    if !*ENABLED {
        return f();
    }
    let started = std::time::Instant::now();
    let value = f();
    let elapsed = started.elapsed().as_millis();
    if elapsed > 0 {
        eprintln!("[oximd-timing] render.{name}: {elapsed} ms");
    }
    value
}

pub fn finalize_markdown_output_with_options(
    markdown: &str,
    defragment_short: bool,
    orphan_max_len: usize,
    options: FinalizeMarkdownOptions,
) -> String {
    let mut text = timed_finalize_pass("collapse_blank_runs", || {
        collapse_markdown_blank_runs(markdown)
    });
    if defragment_short && may_have_orphan_fragment(text.as_str(), orphan_max_len) {
        text = timed_finalize_pass("defragment_orphans", || {
            defragment_orphans_text(&text, orphan_max_len)
        });
    }
    if may_have_fragmented_markdown_heading_runs(text.as_str()) {
        text = timed_finalize_pass("heading_runs", || {
            repair_fragmented_markdown_heading_runs(&text)
        });
    }
    if may_have_leading_markdown_heading_continuation(text.as_str()) {
        text = timed_finalize_pass("heading_continuations", || {
            merge_leading_markdown_heading_continuations(&text)
        });
    }
    if may_have_promotable_bold_heading_leads(text.as_str()) {
        text = timed_finalize_pass("bold_heading_leads", || promote_bold_heading_leads(&text));
    }
    if may_have_false_tabular_heading_runs(text.as_str()) {
        text = timed_finalize_pass("false_tabular_headings", || {
            compact_false_tabular_heading_runs(&text)
        });
    }
    let filtered = if may_have_finalize_footer_noise(text.as_str()) {
        text.lines()
            .filter(|line| {
                let trimmed = line.trim();
                !(trimmed != "---" && FINALIZE_FOOTER_RE.is_match(trimmed))
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        text
    };
    let sanitized = timed_finalize_pass("sanitize_c1", || sanitize_c1_control_text(&filtered));
    let prose_normalized = timed_finalize_pass("normalize_plain_1", || {
        normalize_plain_markdown_lines(&sanitized)
    });
    let prose_normalized = if may_have_bookish_markdown_artifacts(prose_normalized.as_str()) {
        timed_finalize_pass("bookish_artifacts", || {
            cleanup_bookish_markdown_artifacts(&prose_normalized)
        })
    } else {
        prose_normalized
    };
    let prose_normalized = if may_have_sparse_markdown_fragment_run(prose_normalized.as_str()) {
        collapse_sparse_markdown_fragment_runs(&prose_normalized)
    } else {
        prose_normalized
    };
    let prose_normalized = if options.large_document_scale {
        timed_finalize_pass("merge_fragmented_1", || {
            normalize_plain_markdown_lines(&merge_fragmented_plain_markdown_blocks(
                &prose_normalized,
            ))
        })
    } else if may_have_fragmented_plain_markdown_blocks(prose_normalized.as_str()) {
        timed_finalize_pass("merge_fragmented_1", || {
            normalize_plain_markdown_lines(&merge_fragmented_plain_markdown_blocks(
                &prose_normalized,
            ))
        })
    } else {
        prose_normalized
    };
    let collapsed = if may_have_space_before_punctuation(prose_normalized.as_str()) {
        code_fences::map_prose_lines(&prose_normalized, tighten_space_before_punctuation)
    } else {
        prose_normalized
    };
    let fenced = if may_have_code_fence_candidates(collapsed.as_str()) {
        timed_finalize_pass("fence_code_blocks", || fence_code_blocks(&collapsed))
    } else {
        collapsed
    };
    let fenced = if fenced.contains("```") {
        timed_finalize_pass("unfence_passes", || {
            let fenced = tidy_fenced_blocks(&fenced);
            drop_code_fences_in_backmatter_index(&fenced)
        })
    } else {
        fenced
    };
    let fenced = if may_have_sparse_markdown_fragment_run(fenced.as_str()) {
        collapse_sparse_markdown_fragment_runs(&fenced)
    } else {
        fenced
    };
    let fenced = if may_have_plain_hard_break_run(fenced.as_str()) {
        unwrap_plain_hard_break_runs(&fenced)
    } else {
        fenced
    };
    let fenced = if may_have_fragmented_plain_markdown_blocks(fenced.as_str())
        && !options.large_document_scale
    {
        timed_finalize_pass("merge_fragmented_2", || {
            normalize_plain_markdown_lines(&merge_fragmented_plain_markdown_blocks(&fenced))
        })
    } else {
        fenced
    };
    let compacted = if options.compact_for_ai {
        compact_markdown_for_ai(&fenced)
    } else {
        fenced
    };
    let repaired = if compacted.contains("```") {
        repair_unbalanced_code_fences(&compacted)
    } else {
        compacted
    };
    let polished = if !options.large_document_scale
        && may_have_polish_markdown_candidates(repaired.as_str())
    {
        timed_finalize_pass("polish_readability", || {
            polish_markdown_for_ai_readability(&repaired)
        })
    } else {
        repaired
    };
    let normalized = if !options.large_document_scale
        && may_need_plain_markdown_normalization(polished.as_str())
    {
        timed_finalize_pass("normalize_plain_2", || {
            normalize_plain_markdown_lines(&polished)
        })
    } else {
        polished
    };
    let normalized = if may_have_markdown_heading_page_prefix(normalized.as_str()) {
        strip_page_prefix_from_markdown_headings(&normalized)
    } else {
        normalized
    };
    let normalized = normalize_markdown_heading_lines(&normalized);
    let normalized = if may_have_markdown_heading_word_continuation(normalized.as_str()) {
        repair_markdown_heading_word_continuations(&normalized)
    } else {
        normalized
    };
    let normalized = if may_have_leading_plain_title_continuation(normalized.as_str()) {
        merge_leading_plain_title_continuation(&normalized)
    } else {
        normalized
    };
    let normalized = normalized.trim().to_string();
    let normalized = merge_adjacent_markdown_heading_label_runs(&normalized);
    let normalized = normalize_fused_markdown_bullet_lines(&normalized);
    normalize_markdown_heading_lines(&normalized)
        .trim()
        .to_string()
}

fn may_have_orphan_fragment(text: &str, max_len: usize) -> bool {
    let mut previous_blank = false;
    let mut previous_line_seen = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            previous_blank = previous_line_seen;
            previous_line_seen = true;
            continue;
        }
        if previous_blank
            && trimmed.chars().count() <= max_len
            && !trimmed.starts_with('#')
            && trimmed != "---"
            && !is_list_line_text(trimmed)
            && !STRUCT_LIST_RE.is_match(trimmed)
        {
            return true;
        }
        previous_blank = false;
        previous_line_seen = true;
    }
    false
}

fn may_have_fragmented_markdown_heading_runs(text: &str) -> bool {
    let mut previous_heading: Option<(usize, String)> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((level, body)) = parse_markdown_heading_line(trimmed) else {
            previous_heading = None;
            continue;
        };
        if let Some((previous_level, previous_body)) = previous_heading.as_ref() {
            if *previous_level == level
                && should_merge_markdown_heading_fragments(previous_body.as_str(), body)
            {
                return true;
            }
        }
        previous_heading = Some((level, body.trim().to_string()));
    }
    false
}

fn may_have_leading_plain_title_continuation(text: &str) -> bool {
    let mut blocks = text
        .split("\n\n")
        .map(str::trim)
        .filter(|block| !block.is_empty());
    let Some(first) = blocks.next() else {
        return false;
    };
    let Some(second) = blocks.next() else {
        return false;
    };
    let Some((_, body)) = parse_markdown_heading_line(first) else {
        return false;
    };
    body.split_whitespace().last().is_some_and(|last| {
        matches!(
            last.to_ascii_lowercase().as_str(),
            "and" | "&" | "de" | "da" | "do" | "dos" | "das" | "for" | "of" | "to" | "with"
        )
    }) && second.lines().count() == 1
        && parse_markdown_heading_line(second).is_none()
}

fn may_have_leading_markdown_heading_continuation(text: &str) -> bool {
    let mut blocks = text
        .split("\n\n")
        .map(str::trim)
        .filter(|block| !block.is_empty());
    let Some(first) = blocks.next() else {
        return false;
    };
    let Some(second) = blocks.next() else {
        return false;
    };
    let Some((first_level, first_body)) = parse_markdown_heading_line(first) else {
        return false;
    };
    let Some((second_level, second_body)) = parse_markdown_heading_line(second) else {
        return false;
    };
    first_level == second_level
        && looks_heading_continuation_fragment(
            normalize_heading_markdown(first_body).as_str(),
            normalize_heading_markdown(second_body).as_str(),
        )
}

fn may_have_promotable_bold_heading_leads(text: &str) -> bool {
    text.contains("**")
        && text.lines().any(|line| {
            let trimmed = line.trim();
            let Some((title, _)) = split_leading_bold_heading(trimmed) else {
                return false;
            };
            is_promotable_bold_heading(normalize_heading_markdown(&title).as_str())
        })
}

fn may_have_false_tabular_heading_runs(text: &str) -> bool {
    let mut run = 0usize;
    for block in text
        .split("\n\n")
        .map(str::trim)
        .filter(|block| !block.is_empty())
    {
        if let Some((_, body)) = parse_markdown_heading_line(block) {
            if is_short_tabular_heading_label(body) {
                run += 1;
                if run >= 3 {
                    return true;
                }
                continue;
            }
        }
        run = 0;
    }
    false
}

fn may_have_finalize_footer_noise(text: &str) -> bool {
    text.contains("--") || text.contains("- -")
}

fn may_have_bookish_markdown_artifacts(text: &str) -> bool {
    text.lines().any(|line| {
        let trimmed = line.trim();
        FRONT_MATTER_HEADER_PAGE_LINE_RE.is_match(trimmed)
            || FRONT_MATTER_PAGE_HEADER_PREFIX_RE.is_match(trimmed)
            || FRONT_MATTER_PAGE_HEADER_SUFFIX_RE.is_match(trimmed)
            || FOOTER_PAGE_LABEL_RE.is_match(trimmed)
            || is_isolated_front_matter_page_marker_line(trimmed)
            || is_front_matter_running_header_line(trimmed)
            || DECORATIVE_RULE_RE.is_match(trimmed)
            || is_short_running_heading_fragment(trimmed)
    })
}

fn may_have_sparse_markdown_fragment_run(text: &str) -> bool {
    let mut in_code_fence = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence || trimmed.is_empty() {
            continue;
        }
        if sparse_markdown_fragment_text(trimmed).is_some() {
            return true;
        }
    }
    false
}

fn may_have_fragmented_plain_markdown_blocks(text: &str) -> bool {
    let mut previous: Option<&str> = None;
    let mut pending_blank = false;
    let mut in_code_fence = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            previous = None;
            pending_blank = false;
            continue;
        }
        if in_code_fence {
            continue;
        }
        if trimmed.is_empty() {
            pending_blank = true;
            continue;
        }
        if pending_blank
            && previous.is_some_and(|candidate| {
                merge_plain_markdown_fragments(candidate, trimmed).is_some()
            })
        {
            return true;
        }
        previous = Some(trimmed);
        pending_blank = false;
    }
    false
}

fn may_have_space_before_punctuation(text: &str) -> bool {
    let mut previous_space = false;
    for ch in text.chars() {
        if matches!(ch, ',' | '.' | ';' | ':' | '?' | '!') && previous_space {
            return true;
        }
        previous_space = matches!(ch, ' ' | '\t');
    }
    false
}

fn may_have_code_fence_candidates(text: &str) -> bool {
    text.lines().any(|line| code_line_flags(line, 0.0).0)
}

fn may_have_plain_hard_break_run(text: &str) -> bool {
    let mut run = 0usize;
    let mut in_code_fence = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            run = 0;
            continue;
        }
        if in_code_fence || trimmed.is_empty() || !is_plain_markdown_reflow_candidate(trimmed) {
            run = 0;
            continue;
        }
        run += 1;
        if run >= 2 {
            return true;
        }
    }
    false
}

fn may_have_polish_markdown_candidates(text: &str) -> bool {
    text.contains("```")
        || text
            .lines()
            .take(3)
            .any(|line| line.trim_start().starts_with("**"))
        || may_need_plain_markdown_normalization(text)
}

fn may_need_plain_markdown_normalization(text: &str) -> bool {
    text.lines().any(|line| {
        let trimmed = line.trim();
        !(trimmed.is_empty()
            || trimmed.starts_with('|')
            || trimmed.starts_with('#')
            || trimmed.starts_with('>')
            || is_markdown_bullet_list_item(trimmed))
            && may_have_common_prose_spacing_issue(trimmed)
    })
}

fn may_have_common_prose_spacing_issue(text: &str) -> bool {
    text.contains("  ")
        || text.contains("howmany")
        || text.contains("Howmany")
        || text.contains("start$. with")
        || text.contains("$ s")
        || text.contains("and#")
        || text.contains("convention:$")
        || text.contains("Commandline")
        || text.contains("commandline")
        || text.contains("suc has")
        || text.contains(" sthe")
        || text.contains(" san")
        || text.contains(" sin")
        || text.contains(" sone")
        || text.contains("atleast")
        || text.contains("TheC")
        || text.contains("bitprogram")
        || text.contains("arithmetic a lly")
        || text.contains("**")
        || text.contains(" -")
        || text.contains("- ")
        || text.contains('\'')
        || text.contains('"')
        || text.contains('(')
        || text.chars().any(is_special_spacing_character)
        || has_leader_dot_run(text)
        || has_sentence_punctuation_without_space(text)
        || has_alpha_token_repair_candidate(text)
}

fn has_leader_dot_run(text: &str) -> bool {
    let mut run = 0usize;
    for ch in text.chars() {
        if is_leader_dot(ch) {
            run += 1;
            if run >= 4 {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

fn has_sentence_punctuation_without_space(text: &str) -> bool {
    let mut chars = text.chars();
    let Some(mut previous) = chars.next() else {
        return false;
    };
    for current in chars {
        if matches!(previous, '.' | '!' | '?') && current.is_ascii_alphabetic() {
            return true;
        }
        previous = current;
    }
    false
}

fn has_alpha_token_repair_candidate(text: &str) -> bool {
    text.split_whitespace().any(|token| {
        let (_, core, suffix) = split_token_affixes(token);
        if core.len() < 4 || !core.chars().all(|ch| ch.is_ascii_alphabetic()) {
            return false;
        }
        core.starts_with('I')
            || core.eq("z")
            || core.contains("Rust")
            || core.contains("GitHub")
            || core.contains("Chapter")
            || core.contains("Section")
            || core.to_ascii_lowercase().contains("thatwas")
            || core.to_ascii_lowercase().contains("willbe")
            || core.to_ascii_lowercase().contains("usedto")
            || core.to_ascii_lowercase().contains("upto")
            || core.to_ascii_lowercase().contains("nowwe")
            || core.to_ascii_lowercase().starts_with("the")
            || core.to_ascii_lowercase().starts_with("high")
            || core.to_ascii_lowercase().starts_with("low")
            || suffix.starts_with('-')
    })
}
