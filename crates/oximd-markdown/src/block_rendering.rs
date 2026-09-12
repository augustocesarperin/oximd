use super::*;

pub fn render_structured_payload_markdown(
    kind: BlockKind,
    heading_level: Option<usize>,
    heading_line_count: usize,
    lines: &[StructuredLineRecord],
    table_grid: Option<&Vec<Vec<String>>>,
) -> Vec<String> {
    let rendered = render_payload_lines(kind, heading_level, heading_line_count, lines, table_grid);
    code_fences::vet_rendered_fences(rendered, kind == BlockKind::Code && set_in_code_font(lines))
}

fn render_payload_lines(
    kind: BlockKind,
    heading_level: Option<usize>,
    heading_line_count: usize,
    lines: &[StructuredLineRecord],
    table_grid: Option<&Vec<Vec<String>>>,
) -> Vec<String> {
    if kind == BlockKind::Furniture {
        return Vec::new();
    }

    if kind != BlockKind::Code && kind != BlockKind::Heading {
        if let Some(mixed) = render_box_drawing_mixed_block(lines) {
            return mixed;
        }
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

    if kind == BlockKind::Code {
        if let Some(prose) = render_code_prompt_prose_artifact(lines) {
            return prose;
        }

        if let Some(inline) = render_single_inline_code_word(lines) {
            return inline;
        }

        if block_ends_with_prose_tail(lines) {
            if let Some(mixed_code_block) = render_mixed_code_block(lines) {
                return mixed_code_block;
            }
        }
        let explicit = render_explicit_code_block(lines);
        if !explicit.is_empty() {
            return explicit;
        }

        if let Some(mixed_code_block) = render_mixed_code_block(lines) {
            return mixed_code_block;
        }
    }

    if kind != BlockKind::Heading && kind != BlockKind::List {
        if let Some(mixed_code_block) = render_mixed_code_block(lines) {
            return mixed_code_block;
        }
        if let Some(code_block) = render_code_block(lines) {
            return code_block;
        }
    }

    if lines.len() == 1 && is_plain_line_record(&lines[0]) {
        let line_text = lines[0].text.as_str();
        if kind == BlockKind::Heading {
            let level = heading_level.unwrap_or(2);
            let heading_text = heading_markdown_from_text(line_text);
            if heading_text.is_empty() {
                return Vec::new();
            }
            return vec![
                format!("{} {}", "#".repeat(level), heading_text),
                String::new(),
            ];
        }

        let para = normalize_simple_rendered_line_text(line_text, kind);
        if para.is_empty() {
            return Vec::new();
        }
        return vec![para, String::new()];
    }

    let rendered_lines: Vec<String> = lines
        .iter()
        .map(render_structured_line_record_or_text)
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
        let level = heading_level.unwrap_or(2);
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
        return out;
    }

    let para = normalize_rendered_lines_text(&rendered_lines, kind);
    vec![para, String::new()]
}

fn render_box_drawing_mixed_block(lines: &[StructuredLineRecord]) -> Option<Vec<String>> {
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
    let rendered = render_structured_line_record(line);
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

fn render_mixed_code_block(lines: &[StructuredLineRecord]) -> Option<Vec<String>> {
    if lines.is_empty()
        || lines
            .iter()
            .any(|line| line.math_kind.is_some() || line.math_tex.is_some())
    {
        return None;
    }

    let mut base_code_flags = Vec::with_capacity(lines.len());
    let mut codeish_flags = Vec::with_capacity(lines.len());
    let mut base_code_count = 0usize;
    let mut continuation_count = 0usize;
    let mut prose_count = 0usize;
    for line in lines {
        let raw = line.text.trim_end();
        if raw.trim().is_empty() {
            base_code_flags.push(false);
            continue;
        }
        let mono_ratio = line_monospace_ratio(line);
        let (is_code, _) = code_line_flags(raw, mono_ratio);
        if looks_like_code_continuation_line(raw) {
            continuation_count += 1;
        }
        if is_code {
            base_code_count += 1;
        } else {
            prose_count += 1;
        }
        base_code_flags.push(is_code);
    }

    let mixed_anchor = base_code_count >= 2
        || (base_code_count >= 1
            && continuation_count > 0
            && lines.iter().any(|line| line_monospace_ratio(line) >= 0.6));
    if !mixed_anchor || prose_count == 0 {
        return None;
    }

    for (index, line) in lines.iter().enumerate() {
        let raw = line.text.trim_end();
        let stripped = raw.trim();
        if stripped.is_empty() {
            codeish_flags.push(false);
            continue;
        }
        let previous_base = base_code_flags[..index]
            .iter()
            .rev()
            .copied()
            .find(|flag| *flag);
        let next_base = base_code_flags
            .iter()
            .skip(index + 1)
            .copied()
            .find(|flag| *flag);
        let codeish = base_code_flags[index]
            || (looks_like_code_continuation_line(raw)
                && (previous_base == Some(true) || next_base == Some(true)));
        codeish_flags.push(codeish);
    }

    let mut out = Vec::new();
    let mut prose_buffer = Vec::new();
    let mut code_buffer = Vec::new();
    let indents = listing_indents(lines);

    let flush_prose = |out: &mut Vec<String>, prose_buffer: &mut Vec<String>| {
        if prose_buffer.is_empty() {
            return;
        }
        let para = normalize_rendered_lines_text(prose_buffer, BlockKind::Paragraph);
        if !para.trim().is_empty() {
            out.push(para);
            out.push(String::new());
        }
        prose_buffer.clear();
    };

    let flush_code = |out: &mut Vec<String>, code_buffer: &mut Vec<String>| {
        if code_buffer.is_empty() {
            return;
        }
        let open = code_fence_open(code_buffer.as_slice());
        let close = closing_fence(&open);
        out.push(open);
        out.append(code_buffer);
        out.push(close);
        out.push(String::new());
    };

    for (index, line) in lines.iter().enumerate() {
        let raw = line.text.trim_end();
        let stripped = raw.trim();
        if stripped.is_empty() {
            let written = |(line, _): &(&StructuredLineRecord, &bool)| !line.text.trim().is_empty();
            let prev_code = lines[..index]
                .iter()
                .zip(&codeish_flags[..index])
                .rev()
                .find(written)
                .is_some_and(|(_, flag)| *flag);
            let next_code = lines[index + 1..]
                .iter()
                .zip(&codeish_flags[index + 1..])
                .find(written)
                .is_some_and(|(_, flag)| *flag);
            if !code_buffer.is_empty() && prev_code && next_code {
                code_buffer.push(String::new());
            } else {
                flush_prose(&mut out, &mut prose_buffer);
                flush_code(&mut out, &mut code_buffer);
            }
            continue;
        }

        if codeish_flags[index] {
            flush_prose(&mut out, &mut prose_buffer);
            code_buffer.push(format!("{}{raw}", " ".repeat(indents[index])));
        } else {
            flush_code(&mut out, &mut code_buffer);
            let rendered = render_structured_line_record(line);
            if !rendered.trim().is_empty() {
                prose_buffer.push(rendered);
            }
        }
    }

    flush_prose(&mut out, &mut prose_buffer);
    flush_code(&mut out, &mut code_buffer);
    Some(out)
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
    alpha_words >= 5 && !code_line_flags(text, line_monospace_ratio(last)).0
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

pub(super) fn render_code_block(lines: &[StructuredLineRecord]) -> Option<Vec<String>> {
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

    for (line, indent) in lines.iter().zip(&indents) {
        let raw = line.text.trim_end();
        if raw.trim().is_empty() {
            rendered.push(String::new());
            continue;
        }
        non_empty += 1;
        if has_structural_code_signal(raw.trim_start()) {
            structural_lines += 1;
        }
        let mono_ratio = line_monospace_ratio(line);
        let (is_code, is_strong) = code_line_flags(raw, mono_ratio);
        if is_code {
            code_lines += 1;
        }
        if is_strong {
            strong_lines += 1;
        }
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

fn listing_indents(lines: &[StructuredLineRecord]) -> Vec<usize> {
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
        return indents;
    };
    let origins: Vec<(usize, f64, f64)> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| !line.text.trim().is_empty() && line_monospace_ratio(line) >= 0.5)
        .filter_map(|(index, line)| {
            let boxes = line.spans.iter().filter_map(|span| span.bbox);
            let left = boxes.clone().map(|bbox| bbox.0).reduce(f64::min)?;
            let top = boxes.map(|bbox| bbox.1).reduce(f64::min)?;
            Some((index, left, top))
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
        let Some(margin) = members().map(|&(_, left, _)| left).reduce(f64::min) else {
            continue;
        };
        for &(index, left, _) in members() {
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

fn monospace_advance(lines: &[StructuredLineRecord]) -> Option<f64> {
    let mut advances: Vec<f64> = lines
        .iter()
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_monospace)
        .filter_map(|span| {
            let (left, _, right, _) = span.bbox?;
            let chars = span.text.trim_end().chars().count();
            (chars >= 2 && right > left).then(|| (right - left) / chars as f64)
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
