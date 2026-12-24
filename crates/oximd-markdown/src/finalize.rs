use super::*;

const ORPHAN_MAX_CHARS: usize = 45;

pub fn finalize_markdown_output(markdown: &str, is_compact: bool) -> String {
    let text = defragment_orphans_text(markdown, ORPHAN_MAX_CHARS);
    let text = promote_bold_heading_leads(&text);
    let text = normalize_plain_markdown_lines(&sanitize_c1_control_text(&text));
    let text = map_prose_lines(&text, tighten_space_before_punctuation);
    let text = fence_code_blocks(&text);
    let text = drop_code_fences_in_backmatter_index(&text);
    let mut text = unwrap_plain_hard_break_runs(&text);
    if is_compact {
        text = compact_markdown_for_ai(&text);
    }
    let text = normalize_markdown_heading_lines(text.trim());
    let text = map_prose_lines(&text, escape_tilde_fence);
    part_blocks_with_one_blank_line(text.trim())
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
