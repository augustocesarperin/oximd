use std::collections::BTreeMap;

use super::*;

pub fn render_structured_payload_markdown(
    kind: BlockKind,
    heading_level: Option<usize>,
    heading_line_count: usize,
    lines: &[StructuredLineRecord],
    table_grid: Option<&Vec<Vec<String>>>,
    code_font_known: bool,
) -> Vec<String> {
    let rendered = render_payload_lines(
        kind,
        heading_level,
        heading_line_count,
        lines,
        table_grid,
        code_font_known,
    );
    if kind == BlockKind::Code
        && (oximd_core::is_numbered_algorithm(lines.iter().map(|l| l.text.as_str()))
            || lines.iter().all(|l| is_logic_clause(&l.text)))
    {
        return rendered;
    }
    code_fences::vet_rendered_fences(rendered, kind == BlockKind::Code && set_in_code_font(lines))
}

fn render_payload_lines(
    kind: BlockKind,
    heading_level: Option<usize>,
    heading_line_count: usize,
    lines: &[StructuredLineRecord],
    table_grid: Option<&Vec<Vec<String>>>,
    code_font_known: bool,
) -> Vec<String> {
    if kind == BlockKind::Furniture {
        return Vec::new();
    }

    if kind != BlockKind::Code
        && kind != BlockKind::Heading
        && let Some(mixed) = render_box_drawing_mixed_block(lines)
    {
        return mixed;
    }
    if let Some(grid) = table_grid {
        return render_markdown_table(grid.as_slice());
    }

    if kind == BlockKind::Caption {
        return render_caption_block(lines);
    }

    if kind == BlockKind::Footnote {
        return render_footnote_block(lines);
    }

    if let (BlockKind::Paragraph, [line]) = (kind, lines)
        && is_email_line(&line.text)
    {
        return vec![line.text.trim().to_string(), String::new()];
    }

    if kind == BlockKind::Code
        && let Some(code) = render_code_kind_block(lines, code_font_known)
    {
        return code;
    }

    if kind != BlockKind::Heading
        && kind != BlockKind::List
        && !is_prose_quoting_code(lines, code_font_known)
        && let Some(code) = render_mixed_code_block(lines, code_font_known)
            .or_else(|| render_code_block(lines, code_font_known))
    {
        return code;
    }

    if let [line] = lines
        && is_plain_line_record(line)
    {
        return render_single_plain_line(kind, heading_level, line.text.as_str());
    }

    let among_prose = kind == BlockKind::List && open_with_a_bullet_of_the_text_font(lines);
    let rendered_lines: Vec<String> = lines
        .iter()
        .map(|line| render_line_or_text(line, among_prose))
        .filter(|line| !line.trim().is_empty())
        .collect();
    if rendered_lines.is_empty() {
        return Vec::new();
    }

    if kind != BlockKind::Heading
        && lines
            .iter()
            .any(|line| line.math_kind.as_deref() == Some("display"))
    {
        return render_mixed_math_block(lines);
    }

    if kind == BlockKind::Heading {
        return render_heading_with_tail(
            lines,
            heading_level.unwrap_or(2),
            heading_line_count,
            rendered_lines,
        );
    }

    let para = normalize_rendered_lines_text(&rendered_lines, kind);
    vec![para, String::new()]
}

fn render_code_kind_block(
    lines: &[StructuredLineRecord],
    code_font_known: bool,
) -> Option<Vec<String>> {
    if let Some(prose) = render_code_prompt_prose_artifact(lines) {
        return Some(prose);
    }
    if let Some(inline) = render_single_inline_code_word(lines) {
        return Some(inline);
    }
    if block_ends_with_prose_tail(lines)
        && let Some(mixed_code_block) = render_mixed_code_block(lines, code_font_known)
    {
        return Some(mixed_code_block);
    }
    let explicit = render_explicit_code_block(lines);
    if !explicit.is_empty() {
        return Some(explicit);
    }
    render_mixed_code_block(lines, code_font_known)
}

fn render_single_plain_line(
    kind: BlockKind,
    heading_level: Option<usize>,
    line_text: &str,
) -> Vec<String> {
    if kind == BlockKind::Heading {
        let heading_text = heading_markdown_from_text(line_text);
        if heading_text.is_empty() {
            return Vec::new();
        }
        let level = heading_level.unwrap_or(2);
        return vec![
            format!("{} {}", "#".repeat(level), heading_text),
            String::new(),
        ];
    }
    let para = normalize_simple_rendered_line_text(line_text, kind);
    if para.is_empty() {
        return Vec::new();
    }
    vec![para, String::new()]
}

fn render_heading_with_tail(
    lines: &[StructuredLineRecord],
    level: usize,
    heading_line_count: usize,
    rendered_lines: Vec<String>,
) -> Vec<String> {
    let heading_line = format!(
        "{} {}",
        "#".repeat(level),
        heading_text_from_structured_line_records(lines, heading_line_count)
    );
    let split_at = if heading_line_count > 0 {
        heading_line_count.min(rendered_lines.len())
    } else {
        rendered_lines.len()
    };

    if split_at >= rendered_lines.len() {
        return vec![heading_line, String::new()];
    }

    let tail_lines: Vec<String> = rendered_lines.into_iter().skip(split_at).collect();
    let para = normalize_rendered_lines_text(&tail_lines, BlockKind::Paragraph);
    let mut out = vec![heading_line, String::new()];
    if !para.trim().is_empty() {
        out.push(para);
        out.push(String::new());
    }
    out
}

fn render_box_drawing_mixed_block(lines: &[StructuredLineRecord]) -> Option<Vec<String>> {
    let may_be_a_table_row = |line: &&StructuredLineRecord| {
        line.text.contains(table_rendering::BOX_VERTICAL)
            || line
                .spans
                .iter()
                .any(|span| span.text.contains(table_rendering::BOX_VERTICAL))
    };
    lines.iter().filter(may_be_a_table_row).nth(1)?;
    if lines
        .iter()
        .any(|line| line.math_kind.as_deref() == Some("display"))
    {
        return None;
    }
    let rendered: Vec<String> = lines
        .iter()
        .map(render_structured_line_record_or_text)
        .filter(|line| !line.trim().is_empty())
        .collect();
    let pieces = table_rendering::extract_box_drawing_table_pieces(&rendered)?;
    let mut out = Vec::new();
    for piece in pieces {
        match piece {
            table_rendering::BoxDrawingPiece::Prose(prose_lines) => {
                let para = normalize_rendered_lines_text(&prose_lines, BlockKind::Paragraph);
                if !para.trim().is_empty() {
                    out.push(para);
                    out.push(String::new());
                }
            }
            table_rendering::BoxDrawingPiece::Table(grid) => {
                out.extend(render_markdown_table(grid.as_slice()));
            }
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

fn render_caption_block(lines: &[StructuredLineRecord]) -> Vec<String> {
    let rendered_lines: Vec<String> = lines
        .iter()
        .map(render_structured_line_record_or_text)
        .filter(|line| !line.trim().is_empty())
        .collect();
    let text = normalize_rendered_lines_text(&rendered_lines, BlockKind::Caption);
    let text = text.trim();
    let plain = text
        .strip_prefix('*')
        .and_then(|inner| inner.strip_suffix('*'))
        .filter(|inner| !inner.contains('*'))
        .map_or(text, str::trim);
    if plain.is_empty() {
        Vec::new()
    } else if plain.contains('*') {
        vec![plain.to_string(), String::new()]
    } else {
        vec![format!("*{plain}*"), String::new()]
    }
}

fn render_footnote_block(lines: &[StructuredLineRecord]) -> Vec<String> {
    let rendered_lines: Vec<String> = lines
        .iter()
        .map(render_structured_line_record_or_text)
        .filter(|line| !line.trim().is_empty())
        .collect();
    let text = normalize_rendered_lines_text(&rendered_lines, BlockKind::Footnote);
    if text.is_empty() {
        return Vec::new();
    }
    text.lines()
        .map(|line| format!("> {}", line.trim()))
        .chain(std::iter::once(String::new()))
        .collect()
}

fn render_structured_line_record_or_text(line: &StructuredLineRecord) -> String {
    render_line_or_text(line, false)
}

fn render_line_or_text(line: &StructuredLineRecord, among_prose: bool) -> String {
    let rendered = render_line(line, among_prose);
    if rendered.trim().is_empty() {
        line.text.trim().to_string()
    } else {
        rendered
    }
}

fn render_mixed_math_block(lines: &[StructuredLineRecord]) -> Vec<String> {
    let mut out = Vec::new();
    let mut paragraph_buffer = Vec::new();

    for line in lines {
        let rendered = render_structured_line_record(line);
        if rendered.trim().is_empty() {
            continue;
        }
        if line.math_kind.as_deref() == Some("display") {
            if !paragraph_buffer.is_empty() {
                let para = normalize_rendered_lines_text(&paragraph_buffer, BlockKind::Paragraph);
                if !para.trim().is_empty() {
                    out.push(para);
                    out.push(String::new());
                }
                paragraph_buffer.clear();
            }
            out.push(rendered);
            out.push(String::new());
        } else {
            paragraph_buffer.push(rendered);
        }
    }

    if !paragraph_buffer.is_empty() {
        let para = normalize_rendered_lines_text(&paragraph_buffer, BlockKind::Paragraph);
        if !para.trim().is_empty() {
            out.push(para);
            out.push(String::new());
        }
    }

    out
}

fn render_mixed_code_block(
    lines: &[StructuredLineRecord],
    code_font_known: bool,
) -> Option<Vec<String>> {
    let code_flags = mixed_code_flags(lines, code_font_known)?;
    let indents = listing_indents(lines);
    let mut out = Vec::new();
    let mut prose = Vec::new();
    let mut code = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let raw = line.text.trim_end();
        if raw.trim().is_empty() {
            if !code.is_empty() && code_on_both_sides(lines, &code_flags, index) {
                code.push(String::new());
            } else {
                flush_prose(&mut out, &mut prose);
                flush_code(&mut out, &mut code);
            }
            continue;
        }
        if code_flags[index] {
            flush_prose(&mut out, &mut prose);
            code.push(format!("{}{raw}", " ".repeat(indents[index])));
        } else {
            flush_code(&mut out, &mut code);
            let rendered = render_structured_line_record(line);
            if !rendered.trim().is_empty() {
                prose.push(rendered);
            }
        }
    }
    flush_prose(&mut out, &mut prose);
    flush_code(&mut out, &mut code);
    Some(out)
}

fn mixed_code_flags(lines: &[StructuredLineRecord], code_font_known: bool) -> Option<Vec<bool>> {
    if lines.is_empty()
        || lines
            .iter()
            .any(|line| line.math_kind.is_some() || line.math_tex.is_some())
    {
        return None;
    }
    let quoting = lines_quoting_code(lines, code_font_known);
    let signals = signals_of_lines(lines, &quoting);
    let written = || {
        lines
            .iter()
            .zip(&signals)
            .filter(|(line, _)| !line.text.trim().is_empty())
    };
    let base_code_count = written().filter(|(_, signals)| signals.is_code).count();
    let prose_count = written().count() - base_code_count;
    let continuation_count = written()
        .filter(|(line, _)| looks_like_code_continuation_line(line.text.trim_end()))
        .count();
    let base_code_flags: Vec<bool> = signals.iter().map(|signals| signals.is_code).collect();
    let mixed_anchor = base_code_count >= 2
        || (base_code_count >= 1
            && continuation_count > 0
            && lines.iter().any(|line| line_monospace_ratio(line) >= 0.6));
    if !mixed_anchor || prose_count == 0 {
        return None;
    }
    let code_flags = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let raw = line.text.trim_end();
            !raw.trim().is_empty()
                && !quoting[index]
                && (base_code_flags[index]
                    || (looks_like_code_continuation_line(raw)
                        && (base_code_flags[..index].contains(&true)
                            || base_code_flags[index + 1..].contains(&true))))
        })
        .collect();
    Some(code_flags)
}

fn signals_of_lines(lines: &[StructuredLineRecord], quoting: &[bool]) -> Vec<CodeLineSignals> {
    let mut signals: Vec<CodeLineSignals> = lines
        .iter()
        .zip(quoting)
        .map(|(line, &quotes_code)| {
            if quotes_code {
                CodeLineSignals::default()
            } else {
                code_line_signals(line.text.trim_end(), line_monospace_ratio(line))
            }
        })
        .collect();
    take_in_notation_beside_code(&mut signals);
    signals
}

fn is_prose_quoting_code(lines: &[StructuredLineRecord], code_font_known: bool) -> bool {
    let quoting = lines_quoting_code(lines, code_font_known);
    let mut written = lines
        .iter()
        .zip(&quoting)
        .filter(|(line, _)| !line.text.trim().is_empty());
    quoting.contains(&true)
        && written.all(|(line, &quotes_code)| quotes_code || line_monospace_ratio(line) == 0.0)
}

fn code_on_both_sides(lines: &[StructuredLineRecord], code_flags: &[bool], index: usize) -> bool {
    let written = |(line, _): &(&StructuredLineRecord, &bool)| !line.text.trim().is_empty();
    let prev_code = lines[..index]
        .iter()
        .zip(&code_flags[..index])
        .rev()
        .find(written)
        .is_some_and(|(_, flag)| *flag);
    let next_code = lines[index + 1..]
        .iter()
        .zip(&code_flags[index + 1..])
        .find(written)
        .is_some_and(|(_, flag)| *flag);
    prev_code && next_code
}

fn flush_prose(out: &mut Vec<String>, prose: &mut Vec<String>) {
    if prose.is_empty() {
        return;
    }
    let paragraph = normalize_rendered_lines_text(prose, BlockKind::Paragraph);
    if !paragraph.trim().is_empty() {
        out.push(paragraph);
        out.push(String::new());
    }
    prose.clear();
}

fn flush_code(out: &mut Vec<String>, code: &mut Vec<String>) {
    if code.is_empty() {
        return;
    }
    let open = code_fence_open(code.as_slice());
    let close = closing_fence(&open);
    out.push(open);
    out.append(code);
    out.push(close);
    out.push(String::new());
}

fn block_ends_with_prose_tail(lines: &[StructuredLineRecord]) -> bool {
    let Some(last) = lines.iter().rev().find(|line| !line.text.trim().is_empty()) else {
        return false;
    };
    let text = last.text.trim();
    if text.len() < 20 || !text.ends_with(['.', '!', '?']) {
        return false;
    }
    if text.contains(['{', '}', ';', '=', '<', '>']) {
        return false;
    }
    if !text.chars().next().is_some_and(char::is_uppercase)
        && !text
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_lowercase())
    {
        return false;
    }
    let alpha_words = text
        .split_whitespace()
        .filter(|word| word.chars().filter(char::is_ascii_alphabetic).count() >= 2)
        .count();
    alpha_words >= 5 && !code_line_signals(text, line_monospace_ratio(last)).is_code
}

fn render_single_inline_code_word(lines: &[StructuredLineRecord]) -> Option<Vec<String>> {
    let non_empty: Vec<&str> = lines
        .iter()
        .map(|line| line.text.trim())
        .filter(|text| !text.is_empty())
        .collect();
    let [word] = non_empty.as_slice() else {
        return None;
    };
    let is_single_plain_token = word.chars().count() <= 24
        && !word.contains(char::is_whitespace)
        && word.chars().any(|ch| ch.is_alphabetic())
        && word
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '.' | ':' | '-'));
    if !is_single_plain_token {
        return None;
    }
    Some(vec![format!("`{word}`"), String::new()])
}

fn render_explicit_code_block(lines: &[StructuredLineRecord]) -> Vec<String> {
    if lines.is_empty()
        || lines
            .iter()
            .any(|line| line.math_kind.is_some() || line.math_tex.is_some())
    {
        return Vec::new();
    }

    let rendered = lines
        .iter()
        .zip(listing_indents(lines))
        .map(|(line, indent)| match line.text.trim_end() {
            "" => String::new(),
            text => format!("{}{text}", " ".repeat(indent)),
        })
        .collect::<Vec<_>>();
    if rendered.iter().all(|line| line.trim().is_empty()) {
        return Vec::new();
    }

    let open = code_fence_open(rendered.as_slice());
    let close = closing_fence(&open);
    let mut out = Vec::with_capacity(rendered.len() + 3);
    out.push(open);
    out.extend(rendered);
    out.push(close);
    out.push(String::new());
    out
}

fn render_code_prompt_prose_artifact(lines: &[StructuredLineRecord]) -> Option<Vec<String>> {
    if lines.len() < 5 {
        return None;
    }

    let mut prompt_markers = 0usize;
    let mut prose_fragments = 0usize;
    let mut fragments = Vec::with_capacity(lines.len());

    for line in lines {
        if line.math_kind.is_some() || line.math_tex.is_some() {
            return None;
        }
        if line_monospace_ratio(line) >= 0.35 {
            return None;
        }

        let trimmed = line.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        if is_prompt_marker_only(trimmed) {
            prompt_markers += 1;
            fragments.push(trimmed.to_string());
            continue;
        }
        if looks_like_shell_command_signal(trimmed) {
            return None;
        }
        if has_structural_code_signal(trimmed) && !CODE_KEYWORD_RE.is_match(trimmed) {
            return None;
        }
        if !looks_like_prompt_prose_fragment(trimmed) {
            return None;
        }
        prose_fragments += 1;
        fragments.push(trimmed.to_string());
    }

    if prompt_markers == 0 || prose_fragments < 4 {
        return None;
    }

    let paragraph =
        normalize_simple_rendered_line_text(fragments.join(" ").as_str(), BlockKind::Paragraph);
    (!paragraph.is_empty()).then(|| vec![paragraph, String::new()])
}

fn is_prompt_marker_only(line: &str) -> bool {
    matches!(line.trim(), "$" | "#" | ">")
}

fn looks_like_prompt_prose_fragment(line: &str) -> bool {
    let alpha = line.chars().filter(|ch| ch.is_alphabetic()).count();
    if alpha == 0 {
        return false;
    }
    let symbolic = line
        .chars()
        .filter(|ch| !ch.is_alphanumeric() && !ch.is_whitespace())
        .count();
    alpha >= 2 && symbolic <= alpha / 2 + 3
}

fn render_code_block(lines: &[StructuredLineRecord], code_font_known: bool) -> Option<Vec<String>> {
    if lines.is_empty() {
        return None;
    }
    if lines
        .iter()
        .any(|line| line.math_kind.is_some() || line.math_tex.is_some())
    {
        return None;
    }

    let mut non_empty = 0usize;
    let mut code_lines = 0usize;
    let mut strong_lines = 0usize;
    let mut structural_lines = 0usize;
    let mut rendered: Vec<String> = Vec::with_capacity(lines.len());
    let indents = listing_indents(lines);
    let signals = signals_of_lines(lines, &lines_quoting_code(lines, code_font_known));

    for ((line, indent), signals) in lines.iter().zip(&indents).zip(&signals) {
        let raw = line.text.trim_end();
        if raw.trim().is_empty() {
            rendered.push(String::new());
            continue;
        }
        non_empty += 1;
        if has_structural_code_signal(raw.trim_start()) {
            structural_lines += 1;
        }
        code_lines += usize::from(signals.is_code);
        strong_lines += usize::from(signals.is_strong);
        rendered.push(format!("{}{raw}", " ".repeat(*indent)));
    }

    if non_empty < 2 {
        return None;
    }
    if structural_lines == 0 {
        return None;
    }
    let ratio = code_lines as f64 / non_empty as f64;
    if ratio < 0.6 && strong_lines < 2 {
        return None;
    }

    let open = code_fence_open(rendered.as_slice());
    let close = closing_fence(&open);
    let mut out = Vec::with_capacity(rendered.len() + 3);
    out.push(open);
    out.extend(rendered);
    out.push(close);
    out.push(String::new());
    Some(out)
}

pub fn listing_indents(lines: &[StructuredLineRecord]) -> Vec<usize> {
    let mut indents = vec![0; lines.len()];
    let written = lines.iter().filter(|line| !line.text.trim().is_empty());
    let numbered = written
        .clone()
        .filter(|line| {
            let text = line.text.trim_start();
            let digits = text.chars().take_while(char::is_ascii_digit).count();
            digits > 0 && !text[digits..].starts_with(|ch: char| ch.is_ascii_digit() || ch == '.')
        })
        .count();
    if numbered * 2 >= written.count().max(1) {
        return indents;
    }
    let Some(advance) = monospace_advance(lines) else {
        if lines.len() >= 4
            && lines
                .iter()
                .any(|l| super::starts_with_code_keyword(&l.text))
        {
            repeated_code_margins(lines, &mut indents);
        }
        return indents;
    };
    let listing_size = size_of_most_characters(lines);
    let own_size = |size: f64| {
        listing_size
            .is_some_and(|listing| (size - listing).abs() <= listing * LISTING_SIZE_TOLERANCE)
    };
    let origins: Vec<(usize, f64, f64, Option<f64>)> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| {
            !line.text.trim().is_empty()
                && (line_monospace_ratio(line) >= 0.5 || holds_a_remark(line))
        })
        .filter_map(|(index, line)| {
            let boxes = line.spans.iter().filter_map(|span| span.bbox);
            let left = boxes.clone().map(|bbox| bbox.0).reduce(f64::min)?;
            let top = boxes.map(|bbox| bbox.1).reduce(f64::min)?;
            let own_left = line
                .spans
                .iter()
                .filter(|span| !span.text.is_empty() && own_size(span.size))
                .filter_map(|span| span.bbox)
                .map(|bbox| bbox.0)
                .reduce(f64::min);
            Some((index, left, top, own_left))
        })
        .collect();
    let page_turns = origins
        .windows(2)
        .filter(|pair| pair[1].2 < pair[0].2)
        .map(|pair| pair[1].0);
    let mut bounds: Vec<usize> = std::iter::once(0).chain(page_turns).collect();
    bounds.push(usize::MAX);
    for segment in bounds.windows(2) {
        let members = || {
            origins
                .iter()
                .filter(|(index, ..)| (segment[0]..segment[1]).contains(index))
        };
        let Some(margin) = members()
            .filter_map(|&(.., own_left)| own_left)
            .reduce(f64::min)
            .or_else(|| members().map(|&(_, left, ..)| left).reduce(f64::min))
        else {
            continue;
        };
        for &(index, left, ..) in members() {
            let indent = ((left - margin) / advance).round() as usize;
            indents[index] = if indent > MAX_LISTING_INDENT {
                0
            } else {
                indent
            };
        }
    }
    indents
}

const MAX_LISTING_INDENT: usize = 40;

fn repeated_code_margins(lines: &[StructuredLineRecord], indents: &mut [usize]) {
    let Some(em) = size_of_most_characters(lines).filter(|em| *em > 0.) else {
        return;
    };
    let mut starts = Vec::with_capacity(lines.len());
    let mut pitches = Vec::with_capacity(lines.len());
    let mut last_top = f64::NEG_INFINITY;
    for (index, line) in lines.iter().enumerate() {
        if line.text.trim().is_empty() {
            continue;
        }
        let Some((left, top, _, _)) = line.spans.first().and_then(|s| s.bbox) else {
            return;
        };
        if top <= last_top
            || line.text.starts_with(char::is_whitespace)
            || !line.has_exact_positioned_text()
        {
            return;
        }
        last_top = top;
        starts.push((left, index));
        let cells = line.text.trim_end().chars().count();
        if cells >= 4
            && let Some((_, _, right, _)) = line.spans.last().and_then(|s| s.bbox)
        {
            let width = (right - left) / cells as f64;
            if (0.3 * em..=0.8 * em).contains(&width) {
                pitches.push(width);
            }
        }
    }
    if starts.len() < 4 {
        return;
    }
    starts.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let columns = || starts.chunk_by(|a, b| b.0 - a.0 < em);
    if columns().any(|c| c[c.len() - 1].0 - c[0].0 > em * 0.5) {
        return;
    }
    let center = |c: &[(f64, usize)]| (c[0].0 + c[c.len() - 1].0) / 2.;
    let mut groups = columns();
    let Some(first) = groups.next() else { return };
    let margin = center(first);
    let middle = pitches.len() / 2;
    let advance = if pitches.len() >= 3 {
        *pitches.select_nth_unstable_by(middle, f64::total_cmp).1
    } else {
        em * 0.5
    };
    let grid = if columns().any(|c| c.len() == 1) {
        let Some((depth, last)) = columns().enumerate().last() else {
            return;
        };
        let step = (center(last) - margin) / depth.max(1) as f64;
        if columns().take(2).any(|c| c.len() < 2)
            || pitches.len() < 3
            || columns()
                .enumerate()
                .any(|(i, c)| (center(c) - margin - i as f64 * step).abs() > 0.5 * advance)
        {
            return;
        }
        Some((step / advance).round() as usize)
    } else {
        None
    };
    for (i, column) in groups.enumerate() {
        let spaces = match grid {
            Some(step) => (i + 1).saturating_mul(step),
            None => ((center(column) - margin) / advance).round() as usize,
        };
        if spaces <= MAX_LISTING_INDENT {
            for &(_, index) in column {
                indents[index] = spaces;
            }
        }
    }
}

fn size_of_most_characters(lines: &[StructuredLineRecord]) -> Option<f64> {
    let mut chars_at: BTreeMap<i64, usize> = BTreeMap::new();
    for span in lines.iter().flat_map(|line| &line.spans) {
        let chars = span.text.chars().filter(|ch| !ch.is_whitespace()).count();
        if chars > 0 {
            *chars_at
                .entry((span.size * 10.0).round() as i64)
                .or_default() += chars;
        }
    }
    chars_at
        .into_iter()
        .max_by_key(|&(_, chars)| chars)
        .map(|(tenths, _)| tenths as f64 / 10.0)
}
const LISTING_SIZE_TOLERANCE: f64 = 0.05;

fn monospace_advance(lines: &[StructuredLineRecord]) -> Option<f64> {
    let mut advances: Vec<f64> = lines
        .iter()
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_monospace)
        .filter_map(|span| {
            let (left, _, right, _) = span.bbox?;
            let chars = span.text.trim_end().chars().count();
            (chars >= 2 && right > left).then_some((right - left) / chars as f64)
        })
        .collect();
    if advances.is_empty() {
        return None;
    }
    let middle = advances.len() / 2;
    let (_, advance, _) = advances.select_nth_unstable_by(middle, f64::total_cmp);
    Some(*advance)
}

pub(super) fn code_fence_open(lines: &[String]) -> String {
    let language = code_language::detect_code_language(lines.iter().map(String::as_str));
    format!(
        "{}{}",
        fence_enclosing(lines.iter().map(String::as_str)),
        language.map_or("", code_language::CodeLanguage::tag)
    )
}
