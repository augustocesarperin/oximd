use super::*;

fn timed_finalize_pass<T>(name: &str, f: impl FnOnce() -> T) -> T {
    if !oximd_core::phase_timings_are_shown() {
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

pub fn finalize_markdown_output(
    markdown: &str,
    defragment_short: bool,
    orphan_max_len: usize,
    compact_for_ai: bool,
) -> String {
    let mut text = markdown.to_string();
    if defragment_short && may_have_orphan_fragment(text.as_str(), orphan_max_len) {
        text = timed_finalize_pass("defragment_orphans", || {
            defragment_orphans_text(&text, orphan_max_len)
        });
    }
    if may_have_promotable_bold_heading_leads(text.as_str()) {
        text = timed_finalize_pass("bold_heading_leads", || promote_bold_heading_leads(&text));
    }
    let sanitized = timed_finalize_pass("sanitize_c1", || sanitize_c1_control_text(&text));
    let prose_normalized = timed_finalize_pass("normalize_plain", || {
        normalize_plain_markdown_lines(&sanitized)
    });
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
    let fenced = if may_have_plain_hard_break_run(fenced.as_str()) {
        unwrap_plain_hard_break_runs(&fenced)
    } else {
        fenced
    };
    let compacted = if compact_for_ai {
        compact_markdown_for_ai(&fenced)
    } else {
        fenced
    };
    let headed = normalize_markdown_heading_lines(compacted.trim());
    let escaped = if headed.contains("~~~") {
        code_fences::map_prose_lines(&headed, escape_tilde_fence)
    } else {
        headed
    };
    part_blocks_with_one_blank_line(escaped.trim())
}

fn part_blocks_with_one_blank_line(text: &str) -> String {
    let mut fences = CodeFences::default();
    let mut after_a_blank = false;
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| {
            let is_blank = !fences.classify(line).is_code() && line.trim().is_empty();
            let is_another = is_blank && after_a_blank;
            after_a_blank = is_blank;
            !is_another
        })
        .collect();
    lines.join("\n")
}

fn escape_tilde_fence(line: &str) -> std::borrow::Cow<'_, str> {
    let body = line.trim_start();
    if body.starts_with("~~~") {
        std::borrow::Cow::Owned(format!("{}\\{body}", &line[..line.len() - body.len()]))
    } else {
        std::borrow::Cow::Borrowed(line)
    }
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
            && !starts_with_list_marker(trimmed)
        {
            return true;
        }
        previous_blank = false;
        previous_line_seen = true;
    }
    false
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
    text.lines()
        .any(|line| code_line_signals(line, 0.0).is_code)
}

fn may_have_plain_hard_break_run(text: &str) -> bool {
    let mut run = 0usize;
    let mut fences = CodeFences::default();
    for line in text.lines() {
        let trimmed = line.trim();
        if fences.classify(line).is_code()
            || trimmed.is_empty()
            || !is_plain_markdown_reflow_candidate(trimmed)
        {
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
