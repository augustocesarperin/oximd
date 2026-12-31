use oximd_core::{
    BlockRole, MathKind, StructuredBlockRecord, StructuredDocumentRecord, StructuredLineRecord,
    StructuredSpanRecord, first_relation, first_sign, is_binary_operator, is_list_marker_glyph,
    is_relation, last_sign, number_blocks,
};
use oximd_markdown::code_line_signals;
use rayon::prelude::*;

use super::tables::page_fragments::block_reads_as_code;
use super::tables::positioned_tables::looks_table_like_numeric_row;
use crate::pipeline::compile::block_semantics::code::document_sets_code_in_monospace;
use crate::pipeline::compile::{footnote_links, listings};
use crate::pipeline::text_signals::detect_math_signal;

const MATH_SIGNS: &str = "=+-*/<>^_()[]{}±×÷";

pub(crate) fn contains_explicit_latex(text: &str) -> bool {
    has_paired_latex_dollar_delimiters(text)
        || text.contains("\\(")
        || text.contains("\\)")
        || text.contains("\\[")
        || text.contains("\\]")
        || (text.contains("\\begin{") && text.contains('}'))
}

fn has_paired_latex_dollar_delimiters(text: &str) -> bool {
    let mut previous = None;
    for (end, _) in text.match_indices('$') {
        if text[..end].ends_with('\\') {
            continue;
        }
        let Some(start) = previous.replace(end + 1) else {
            continue;
        };
        let inner = &text[start..end];
        if inner.is_empty() {
            return true;
        }
        if !inner.starts_with(|c: char| c.is_whitespace() || c.is_ascii_digit())
            && !inner.ends_with(char::is_whitespace)
            && !text[end + 1..].starts_with(|c: char| c.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

pub(crate) fn is_explicit_math_line(text: &str) -> bool {
    contains_explicit_latex(text)
        || text.contains(['∫', '∑', '√', '≤', '≥'])
        || text.contains(['=', '^']) && math_density(text) >= 0.25
}

pub(crate) fn math_density(text: &str) -> f64 {
    let visible = text.chars().filter(|ch| !ch.is_whitespace());
    let (math, all) = visible.fold((0, 0), |(math, all), ch| {
        let is_math = ch.is_ascii_digit() || MATH_SIGNS.contains(ch);
        (math + usize::from(is_math), all + 1)
    });
    math as f64 / all.max(1) as f64
}

fn looks_math_heavy_inline(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && detect_math_signal(trimmed)
        && (contains_explicit_latex(trimmed) || math_density(trimmed) >= 0.30)
}

fn is_display_candidate(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with("$$") && trimmed.ends_with("$$") {
        return true;
    }
    contains_explicit_latex(trimmed) && math_density(trimmed) >= 0.35 && trimmed.len() <= 120
}

fn is_delimited_display_math(text: &str) -> bool {
    [("$$", "$$"), ("\\[", "\\]")].iter().any(|(open, close)| {
        text.strip_prefix(open)
            .and_then(|rest| rest.strip_suffix(close))
            .is_some_and(|body| !body.trim().is_empty() && !body.contains(open))
    })
}

fn without_brackets(display: &str) -> &str {
    let body = display.strip_prefix("\\[");
    body.and_then(|body| body.strip_suffix("\\]"))
        .map_or(display, str::trim)
}

pub(crate) fn superscript_digit(c: char) -> char {
    const DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    c.to_digit(10).map_or(c, |d| DIGITS[d as usize])
}

fn closes_arithmetic_group(spans: &[oximd_core::StructuredSpanRecord]) -> bool {
    let mut chars = spans.iter().rev().flat_map(|s| s.text.chars().rev());
    if chars.next() != Some(')') {
        return false;
    }
    let mut operator = false;
    let mut operand = false;
    for c in chars {
        match c {
            '(' => return operator && operand,
            '+' | '−' | '×' | '÷' | '±' if operand => {
                operator = true;
                operand = false;
            }
            c if c.is_alphanumeric() => operand = true,
            c if c.is_whitespace() => {}
            _ => return false,
        }
    }
    false
}

fn write_exponents_in_plain_text(block: &mut StructuredBlockRecord) {
    let mut updated = false;
    for (line, raw) in block.lines.iter_mut().zip(&mut block.raw_lines) {
        if line.math_kind.is_some() {
            continue;
        }
        let mut changed = false;
        for i in 1..line.spans.len() {
            let base = &line.spans[i - 1];
            let raised = &line.spans[i];
            if base.is_math
                || base.is_monospace
                || raised.is_monospace
                || !footnote_links::is_raised_mark(base, raised)
                || (!base.text.as_bytes().last().is_some_and(u8::is_ascii_digit)
                    && !closes_arithmetic_group(&line.spans[..i]))
            {
                continue;
            }
            let number = raised.text.trim_end();
            let digits = number.strip_prefix(['-', '−', '+']).unwrap_or(number);
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            if !changed && !line.has_exact_positioned_text() {
                break;
            }
            line.spans[i].text = raised
                .text
                .chars()
                .map(|c| match c {
                    '−' | '-' => '⁻',
                    '+' => '⁺',
                    _ => superscript_digit(c),
                })
                .collect();
            changed = true;
        }
        if changed {
            line.text = line.spans.iter().map(|s| s.text.as_str()).collect();
            *raw = line.text.trim().to_owned();
            updated = true;
        }
    }
    if updated {
        block.text = block.raw_lines.join("\n");
    }
}

pub(crate) fn annotate_math_document_records(
    pages: StructuredDocumentRecord,
) -> StructuredDocumentRecord {
    let code_font_known = document_sets_code_in_monospace(&pages);
    pages
        .into_par_iter()
        .map(|mut page| {
            listings::separate_clauses(&mut page);
            let is_prose: Vec<bool> = (0..page.len())
                .map(|at| {
                    let lines = &page[at].lines;
                    lines.iter().any(|line| begins_another_sentence(&line.text))
                        || lines.iter().any(oximd_markdown::opens_with_words)
                            && !stands_apart(&page, at)
                })
                .collect();
            for (block, is_prose) in page.iter_mut().zip(is_prose) {
                if block.table_grid.is_some()
                    || block.role == Some(BlockRole::Code)
                    || code_font_known && oximd_markdown::set_in_code_font(&block.lines)
                    || oximd_markdown::is_email_line(&block.text)
                {
                    continue;
                }
                if !is_prose && is_display_math_block(block) {
                    for line in &mut block.lines {
                        if let Some(tex) = oximd_markdown::display_tex(line) {
                            line.math_kind = Some(MathKind::Display);
                            line.math_tex = Some(tex);
                        }
                    }
                    continue;
                }
                let set_apart = formulas_set_apart(block);
                for (line, &set_apart) in block.lines.iter_mut().zip(&set_apart) {
                    if let Some(tex) = set_apart
                        .then(|| oximd_markdown::display_tex(line))
                        .flatten()
                    {
                        line.math_kind = Some(MathKind::Display);
                        line.math_tex = Some(tex);
                    }
                }
                join_broken_formulas(block);
                let code_like = block_reads_as_code(block);
                if !code_like {
                    write_exponents_in_plain_text(block);
                }
                for line in block
                    .lines
                    .iter_mut()
                    .filter(|line| line.math_kind.is_none())
                {
                    let raw = line.text.trim();
                    if raw.is_empty() {
                        continue;
                    }
                    let line_mono_ratio = oximd_markdown::line_monospace_ratio(line);
                    let kind = if line_mono_ratio < 0.6 && is_delimited_display_math(raw) {
                        Some(MathKind::Display)
                    } else if code_like {
                        None
                    } else {
                        math_kind_of_line(raw, line_mono_ratio)
                    };
                    if let Some(kind) = kind {
                        line.math_kind = Some(kind);
                        line.math_tex =
                            (kind == MathKind::Display).then(|| without_brackets(raw).to_string());
                    }
                }
            }
            join_numbered_equations(&mut page);
            join_display_rows(&mut page);
            page
        })
        .collect()
}

pub(crate) fn rejoin_broken_formulas(pages: &mut StructuredDocumentRecord) {
    pages
        .par_iter_mut()
        .flat_map(|page| page.par_iter_mut())
        .filter(|block| block.table_grid.is_none() && block.role != Some(BlockRole::Code))
        .for_each(join_broken_formulas);
}

fn begins_another_sentence(line: &str) -> bool {
    line.match_indices(". ").any(|(at, _)| {
        let mut word = line[at + 2..].trim_start().chars();
        word.next().is_some_and(char::is_uppercase) && word.next().is_some_and(char::is_lowercase)
    })
}

fn stands_apart(page: &[StructuredBlockRecord], at: usize) -> bool {
    let Some(own) = page[at].bbox else {
        return false;
    };
    let size = page[at].line_sizes.first().copied().unwrap_or_default();
    let nearby =
        at.saturating_sub(NEIGHBOURING_BLOCKS)..page.len().min(at + 1 + NEIGHBOURING_BLOCKS);
    let mut wider = page[nearby]
        .iter()
        .filter(|other| other.table_grid.is_none())
        .filter_map(|other| other.bbox)
        .filter(|other| other.0 < own.2 && own.0 < other.2 && other.2 - other.0 > own.2 - own.0)
        .peekable();
    wider.peek().is_some() && wider.all(|other| own.0 - other.0 >= size)
}

const NEIGHBOURING_BLOCKS: usize = 3;

fn join_broken_formulas(block: &mut StructuredBlockRecord) {
    let mut joined = false;
    let mut at = 1;
    while at < block.lines.len() {
        if !rejoin_formula(block, at) {
            at += 1;
            continue;
        }
        joined = true;
        if block.lines[at].text.trim().is_empty() {
            block.take_line(at);
        } else {
            at += 1;
        }
    }
    if joined {
        block.text = block.raw_lines.join("\n");
    }
}

fn rejoin_formula(block: &mut StructuredBlockRecord, at: usize) -> bool {
    if !has_a_raw_line_each(block) {
        return false;
    }
    let (above, below) = block.lines.split_at_mut(at);
    let (above, below) = (&mut above[at - 1], &mut below[0]);
    if above.math_kind.is_some() || below.math_kind.is_some() {
        return false;
    }
    let margin = below.bbox().map(|bbox| bbox.0);
    let inked = |span: &StructuredSpanRecord| !span.text.trim().is_empty();
    let head = above.spans.iter_mut().rev().find(|span| inked(span));
    let tail = below.spans.iter().position(inked);
    let (Some(head), Some(tail)) = (head, tail) else {
        return false;
    };
    let rest = &mut below.spans[tail];
    let Some(open) = &mut head.tex else {
        return false;
    };
    let is_arrow = |ch: char| matches!(ch, '\u{2190}'..='\u{21FF}' | '\u{27F5}'..='\u{27FF}');
    let goes_on = !ends_in_a_stop(open)
        && (ends_in_an_operator(open)
            || rest.tex.as_deref().is_some_and(|below| {
                leaves_an_operand(open)
                    || first_sign(below).is_some_and(is_relation)
                    || open.ends_with(':') && rest.text.contains(is_arrow)
            }));
    if !goes_on {
        return false;
    }
    let (tex, text) = match &rest.tex {
        Some(_) => {
            let end = tail
                + below.spans[tail..]
                    .iter()
                    .take_while(|span| span.tex.is_some())
                    .count();
            let formulas: Vec<StructuredSpanRecord> = below.spans.drain(tail..end).collect();
            let tex: Vec<&str> = formulas
                .iter()
                .filter_map(|span| span.tex.as_deref())
                .collect();
            let text = formulas.iter().map(|span| span.text.as_str()).collect();
            (tex.join(" "), text)
        }
        None => {
            let text = rest.text.trim_start();
            let Some(end) = leading_numbers(text) else {
                return false;
            };
            let numbers = text[..end].to_string();
            rest.text = text[end..].to_string();
            (oximd_core::tex_of_text(&numbers), numbers)
        }
    };
    open.push(' ');
    open.push_str(&tex);
    head.text.truncate(head.text.trim_end().len());
    head.text.push_str(&text);
    let mut left = below.spans.iter_mut().find_map(|span| span.bbox.as_mut());
    if let (Some(bbox), Some(margin)) = (&mut left, margin) {
        bbox.0 = bbox.0.min(margin);
    }
    for (line, raw) in [above, below]
        .into_iter()
        .zip(&mut block.raw_lines[at - 1..])
    {
        line.text = line.spans.iter().map(|span| span.text.as_str()).collect();
        *raw = line.text.trim().to_owned();
    }
    true
}

fn leaves_an_operand(tex: &str) -> bool {
    ends_in_an_operator(tex) || !ends_in_a_stop(tex) && open_brackets(tex) > 0
}

fn ends_in_an_operator(tex: &str) -> bool {
    last_sign(tex).is_some_and(|(at, sign)| at > 0 && joins_operands(sign))
}

fn ends_in_a_stop(tex: &str) -> bool {
    let tex = tex.trim_end();
    tex.ends_with('.') && !tex.ends_with("..")
}

fn open_brackets(tex: &str) -> i32 {
    tex.char_indices()
        .map(|(at, ch)| match ch {
            '[' if ends_an_interval(tex, at) => -1,
            '(' | '[' | '{' => 1,
            ')' | ']' | '}' => -1,
            _ => 0,
        })
        .sum()
}

fn ends_an_interval(tex: &str, bracket: usize) -> bool {
    let (before, after) = (&tex[..bracket], tex[bracket + 1..].trim_start());
    let is_sized = ["\\big", "\\Big", "\\bigg", "\\Bigg"]
        .iter()
        .any(|size| before.ends_with(size));
    !is_sized
        && before.contains([',', ';'])
        && (after.is_empty() || after.starts_with(['.', ',', ';', ':']))
}

fn leading_numbers(text: &str) -> Option<usize> {
    let is_part =
        |ch: char| ch.is_ascii_digit() || matches!(ch, ' ' | '.' | ',') || joins_operands(ch);
    let reach = text.find(|ch| !is_part(ch)).unwrap_or(text.len());
    let reach = text[..reach].find(", ").unwrap_or(reach);
    let ends_in_a_word = text[reach..].starts_with(char::is_alphanumeric);
    let end = if ends_in_a_word {
        text[..reach].rfind(' ')?
    } else {
        reach
    };
    let numbers = text[..end].trim_end_matches(|ch: char| !ch.is_ascii_digit());
    text.starts_with(|ch: char| ch.is_ascii_digit())
        .then_some(numbers.len())
}

fn has_a_raw_line_each(block: &StructuredBlockRecord) -> bool {
    let lines = block.lines.len();
    block.raw_lines.len() == lines && block.line_sizes.len() == lines
}

fn joins_operands(sign: char) -> bool {
    is_relation(sign) || is_binary_operator(sign)
}

fn join_display_rows(page: &mut Vec<StructuredBlockRecord>) {
    let count = page.len();
    let mut open = None;
    let mut at = (0, 0);
    while let Some(block) = page.get(at.0) {
        let Some(line) = block.lines.get(at.1) else {
            at = (at.0 + 1, 0);
            continue;
        };
        let joined =
            open.filter(|_| has_a_raw_line_each(block))
                .and_then(|(block, row): (usize, usize)| {
                    let above: &StructuredBlockRecord = &page[block];
                    let tex = aligned_tex(&above.lines[row], line)?;
                    has_a_raw_line_each(above).then_some((block, row, tex))
                });
        let Some((above, row, tex)) = joined else {
            open = Some(at);
            at.1 += 1;
            continue;
        };
        let spans = line.spans.clone();
        page[at.0].take_line(at.1);
        let bbox = if page[at.0].lines.is_empty() {
            page.remove(at.0).bbox
        } else {
            None
        };
        let block = &mut page[above];
        let line = &mut block.lines[row];
        if let Some(last) = line.spans.last_mut() {
            last.text.push(' ');
        }
        line.spans.extend(spans);
        line.text = line.spans.iter().map(|span| span.text.as_str()).collect();
        line.math_tex = Some(tex);
        block.raw_lines[row] = line.text.trim().to_owned();
        block.text = block.raw_lines.join("\n");
        block.bbox = block
            .bbox
            .into_iter()
            .chain(bbox)
            .reduce(oximd_core::bbox_union);
    }
    if count != page.len() {
        number_blocks(page);
    }
}

fn aligned_tex(above: &StructuredLineRecord, below: &StructuredLineRecord) -> Option<String> {
    let display = |line: &StructuredLineRecord| line.math_kind == Some(MathKind::Display);
    if !display(above) || !display(below) {
        return None;
    }
    let (body, number) = split_tag(above.math_tex.as_deref()?);
    let (row, own_number) = split_tag(below.math_tex.as_deref()?);
    if body.starts_with('$') || row.starts_with('$') || (number.is_some() && own_number.is_some()) {
        return None;
    }
    let (start, end) = ("\\begin{aligned}", "\\end{aligned}");
    let aligned = body
        .strip_prefix(start)
        .and_then(|body| body.strip_suffix(end));
    if !goes_on(aligned.unwrap_or(body), row) {
        return None;
    }
    let rows = match aligned {
        Some(rows) => rows.to_string(),
        None => {
            let (operand, relation) = body.split_at(first_relation(body).unwrap_or(0));
            format!("{operand}&{relation}")
        }
    };
    let number = number.or(own_number).unwrap_or_default();
    Some(format!("{start}{rows}\\\\&{row}{end}{number}"))
}

fn goes_on(above: &str, below: &str) -> bool {
    leaves_an_operand(above) || first_sign(below).is_some_and(opens_a_row)
}

fn opens_a_row(sign: char) -> bool {
    sign != '\u{2212}' && joins_operands(sign)
}

fn split_tag(tex: &str) -> (&str, Option<&str>) {
    match tex.rfind("\\tag{").filter(|_| tex.ends_with('}')) {
        Some(at) => (tex[..at].trim_end(), Some(&tex[at..])),
        None => (tex, None),
    }
}

fn join_numbered_equations(page: &mut Vec<StructuredBlockRecord>) {
    let mut at = 0;
    let count = page.len();
    while at + 2 < page.len() {
        let Some(tex) = joined_tex(&page[at], &page[at + 1], &page[at + 2]) else {
            at += 1;
            continue;
        };
        let mut tag = page.remove(at + 1);
        let mut below = page.remove(at + 1);
        let above = &mut page[at];
        let line = &mut above.lines[0];
        let tail = &mut below.lines[0];
        line.math_tex = Some(tex);
        line.spans.append(&mut tail.spans);
        if let Some(last) = line.spans.last_mut() {
            last.text.push(' ');
        }
        line.spans.append(&mut tag.lines[0].spans);
        line.text = format!("{}{} {}", line.text, tail.text, tag.text);
        above.raw_lines = vec![line.text.clone()];
        above.text = line.text.clone();
        above.bbox = [above.bbox, tag.bbox, below.bbox]
            .into_iter()
            .flatten()
            .reduce(oximd_core::bbox_union);
        at += 1;
    }
    if count != page.len() {
        number_blocks(page);
    }
}

fn joined_tex(
    a: &StructuredBlockRecord,
    tag: &StructuredBlockRecord,
    b: &StructuredBlockRecord,
) -> Option<String> {
    let number = tag.text.trim();
    if !is_formula_number(number)
        || [a, tag, b].iter().any(|part| {
            part.lines.len() != 1
                || part.table_grid.is_some()
                || part.role.is_some()
                || part.lines[0].text != part.text
        })
    {
        return None;
    }
    let (top, mark, bottom) = (a.bbox?, tag.bbox?, b.bbox?);
    let size = a.line_sizes.first().copied()?;
    let gap = mark.0 - top.2.max(bottom.2);
    if !(gap > 0.
        && gap < size * 14.
        && top.3 < mark.3
        && mark.3 < bottom.3
        && bottom.3 - top.3 <= 2.2 * size
        && bottom.0 < top.2
        && bottom.2 > top.0)
    {
        return None;
    }
    let mut depth = 0;
    let mut tex = String::new();
    for (i, part) in [a, b].iter().enumerate() {
        let line = &part.lines[0];
        let body = line.math_tex.as_deref()?;
        if line.math_kind != Some(MathKind::Display) || body.contains("\\tag") {
            return None;
        }
        for ch in part.text.chars() {
            match ch {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            if depth < 0 {
                return None;
            }
        }
        if i == 0 && depth == 0 {
            return None;
        }
        tex.push_str(body);
    }
    (depth == 0).then(|| format!("{tex}\\tag{{{}}}", &number[1..number.len() - 1]))
}

fn is_display_math_block(block: &StructuredBlockRecord) -> bool {
    if !(1..=DISPLAY_MAX_LINES + 1).contains(&block.lines.len())
        || block.lines.first().is_some_and(opens_a_list_item)
        || block
            .lines
            .iter()
            .any(|line| quotes_code(line) || lists_figures(line))
    {
        return false;
    }
    let rows = block
        .lines
        .iter()
        .filter(|line| !is_formula_number(line.text.trim()));
    let count = rows.clone().count();
    if count == 0 || count > DISPLAY_MAX_LINES {
        return false;
    }
    let (math, all) = rows
        .map(oximd_markdown::math_share)
        .fold((0, 0), |(math, all), (m, a)| (math + m, all + a));
    all >= DISPLAY_MIN_CHARS && math as f64 >= all as f64 * DISPLAY_MIN_MATH_SHARE
}

fn formulas_set_apart(block: &StructuredBlockRecord) -> Vec<bool> {
    let extents: Vec<Option<(f64, f64)>> = block
        .lines
        .iter()
        .map(|line| {
            let boxes = line.spans.iter().filter_map(|span| span.bbox);
            boxes
                .map(|bbox| (bbox.0, bbox.2))
                .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
        })
        .collect();
    let text = extents
        .iter()
        .flatten()
        .copied()
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
    let lines = &block.lines;
    let is_a_row: Vec<bool> = lines.iter().map(is_only_a_formula).collect();
    let mut above_goes_on = false;
    let mut set_apart: Vec<bool> = lines
        .iter()
        .zip(extents)
        .zip(&is_a_row)
        .map(|((line, extent), is_a_row)| {
            let is_set_apart = !above_goes_on && is_set_apart(line, extent, text);
            above_goes_on = !is_set_apart && !is_a_row && ends_in_an_open_formula(line);
            is_set_apart
        })
        .collect();
    let is_joined = |at: usize| {
        let tex = |span: &'_ StructuredSpanRecord| span.tex.clone();
        let above = lines[at - 1].spans.iter().rev().find_map(tex);
        let below = lines[at].spans.iter().find_map(tex);
        above
            .zip(below)
            .is_some_and(|(above, below)| goes_on(&above, &below))
    };
    for at in (1..lines.len()).rev() {
        set_apart[at - 1] |= set_apart[at] && is_a_row[at - 1] && is_joined(at);
    }
    for at in 1..lines.len() {
        set_apart[at] |= set_apart[at - 1] && is_a_row[at] && is_joined(at);
    }
    set_apart
}

fn is_only_a_formula(line: &StructuredLineRecord) -> bool {
    let is_a_stop = |span: &StructuredSpanRecord| matches!(span.text.trim(), "" | "," | "." | ";");
    line.spans.iter().any(|span| span.tex.is_some())
        && line
            .spans
            .iter()
            .all(|span| span.tex.is_some() || is_a_stop(span))
}

pub(crate) fn ends_in_an_open_formula(line: &StructuredLineRecord) -> bool {
    let last = line.spans.iter().rfind(|span| !span.text.trim().is_empty());
    last.and_then(|span| span.tex.as_deref())
        .is_some_and(leaves_an_operand)
}

fn is_set_apart(
    line: &StructuredLineRecord,
    extent: Option<(f64, f64)>,
    text: Option<(f64, f64)>,
) -> bool {
    let (Some((left, right)), Some((start, end))) = (text, extent) else {
        return false;
    };
    if opens_a_list_item(line) || quotes_code(line) || lists_figures(line) {
        return false;
    }
    let size = line.spans.iter().map(|span| span.size).fold(0.0, f64::max);
    let mut words = line.text.split_whitespace();
    let opens = words.next().filter(|word| is_formula_number(word));
    let closes = words.next_back().filter(|word| is_formula_number(word));
    let number = opens.or(closes).map_or(0, |word| word.chars().count());
    let (math, all) = oximd_markdown::math_share(line);
    let all = all.saturating_sub(number);
    if line.text.contains('⁄') && line.text.contains('=') && math >= all && all >= DISPLAY_MIN_CHARS
    {
        return true;
    }
    let (before, after) = (start - left, right - end);
    let is_numbered = opens.is_some() || closes.is_some();
    let is_centred = (before - after).abs() <= CENTRED_MAX_OFFSET_EM * size;
    all >= DISPLAY_MIN_CHARS
        && math as f64 >= all as f64 * DISPLAY_MIN_MATH_SHARE
        && (opens.is_some() || before >= size)
        && (closes.is_some() || after >= size)
        && (is_numbered || is_centred || !oximd_markdown::opens_with_words(line))
}

fn lists_figures(line: &StructuredLineRecord) -> bool {
    let text: String = line
        .spans
        .iter()
        .map(|span| match span.tex {
            Some(_) => "\u{FFFC}",
            None => span.text.as_str(),
        })
        .collect();
    let words: Vec<&str> = text.split_whitespace().collect();
    words
        .windows(2)
        .any(|pair| pair.iter().all(|word| is_a_figure(word)))
        || words.iter().all(|word| is_a_figure(word))
}

fn is_a_figure(word: &str) -> bool {
    let number = word.trim_start_matches(['-', '\u{2212}', '\u{2013}', '+']);
    number.contains(|ch: char| ch.is_ascii_digit())
        && number
            .chars()
            .all(|ch| ch.is_ascii_digit() || matches!(ch, '.' | ','))
}

fn quotes_code(line: &StructuredLineRecord) -> bool {
    line.spans.iter().any(|span| {
        span.is_monospace && span.tex.is_none() && span.text.contains(char::is_alphabetic)
    })
}

fn opens_a_list_item(line: &StructuredLineRecord) -> bool {
    let text = line.text.trim_start();
    if text
        .strip_prefix(is_list_marker_glyph)
        .is_some_and(|item| item.starts_with(char::is_alphabetic))
    {
        return true;
    }
    let mut words = text.split_whitespace();
    let (Some(mark), Some(item)) = (words.next(), words.next()) else {
        return false;
    };
    let is_in_a_formula = line.spans.first().is_some_and(|span| span.is_math);
    !item.starts_with(opens_a_row)
        && (is_a_bullet(mark) || is_an_item_label(mark) && !is_in_a_formula)
}

fn is_a_bullet(mark: &str) -> bool {
    let mut signs = mark.chars();
    signs
        .next()
        .is_some_and(|sign| is_list_marker_glyph(sign) || matches!(sign, '\u{2013}' | '\u{2014}'))
        && signs.next().is_none()
}

fn is_an_item_label(word: &str) -> bool {
    let Some(label) = word.strip_suffix(['.', ')']) else {
        return false;
    };
    let is_a_number = matches!(label.len(), 1 | 2) && label.bytes().all(|b| b.is_ascii_digit());
    let letters = label.strip_prefix('(').unwrap_or(label);
    let is_a_letter = letters.len() == 1 && letters.bytes().all(|b| b.is_ascii_lowercase());
    let is_roman = !letters.is_empty() && letters.chars().all(|ch| "ivx".contains(ch));
    is_a_number || is_a_letter || is_roman
}

fn is_formula_number(word: &str) -> bool {
    word.strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
        .is_some_and(|number| {
            number.len() <= MAX_FORMULA_NUMBER
                && number.contains(|ch: char| ch.is_ascii_digit())
                && number
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-'))
        })
}

const MAX_FORMULA_NUMBER: usize = 7;
const DISPLAY_MAX_LINES: usize = 3;
const DISPLAY_MIN_CHARS: usize = 4;
const DISPLAY_MIN_MATH_SHARE: f64 = 0.6;
const CENTRED_MAX_OFFSET_EM: f64 = 2.0;

fn math_kind_of_line(raw: &str, line_mono_ratio: f64) -> Option<MathKind> {
    let code = code_line_signals(raw, line_mono_ratio);
    if code.is_code || code.is_strong || looks_table_like_numeric_row(raw) {
        None
    } else if is_display_candidate(raw) {
        Some(MathKind::Display)
    } else if contains_explicit_latex(raw) || looks_math_heavy_inline(raw) {
        Some(MathKind::Inline)
    } else {
        None
    }
}

#[cfg(test)]
mod dollar_tests {
    use super::contains_explicit_latex;

    #[test]
    fn mathematical_steps_do_not_turn_an_explicit_listing_into_an_equation() {
        use oximd_core::{BlockRole, StructuredBlockRecord, StructuredLineRecord};
        let mut block = StructuredBlockRecord {
            role: Some(BlockRole::Code),
            ..Default::default()
        };
        for text in [
            "1: procedure",
            "2:   if g[w_i] < p_i then",
            "$$x = y$$",
            "3: end",
        ] {
            block.lines.push(StructuredLineRecord {
                text: text.into(),
                ..Default::default()
            });
            block.raw_lines.push(text.into());
            block.line_sizes.push(10.);
        }
        block.text = block.raw_lines.join("\n");
        let pages = super::annotate_math_document_records(vec![vec![block.clone()]]);
        assert_eq!(pages[0][0], block);
    }

    #[test]
    fn the_tag_between_halves_of_an_equation_goes_after_it() {
        use oximd_core::{StructuredBlockRecord, StructuredLineRecord, StructuredSpanRecord};
        let line = |text: &str, x: f64, y: f64, math: bool| {
            let bbox = (x, y, x + text.len() as f64 * 5., y + 10.);
            StructuredBlockRecord {
                text: text.into(),
                bbox: Some(bbox),
                raw_lines: vec![text.into()],
                line_sizes: vec![10.],
                lines: vec![StructuredLineRecord {
                    text: text.into(),
                    spans: vec![StructuredSpanRecord {
                        text: text.into(),
                        bbox: Some(bbox),
                        size: 10.,
                        is_math: math,
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            }
        };
        let pages = super::annotate_math_document_records(vec![
            vec![
                line("x = f(a,", 50., 30., true),
                line("(4)", 180., 37., false),
                line("b + c)", 70., 44., true),
            ],
            vec![
                line("x = a", 50., 30., true),
                line("(5)", 180., 37., false),
                line("y = b", 70., 44., true),
            ],
        ]);
        assert_eq!(pages[0].len(), 1);
        let joined = &pages[0][0];
        assert!(joined.lines_in_step());
        assert!(joined.lines[0].has_exact_positioned_text());
        assert_eq!(
            joined.lines[0].math_tex.as_deref(),
            Some("x=f(a,b+c)\\tag{4}")
        );
        assert_eq!(pages[1].len(), 3);
    }

    #[test]
    fn an_equation_tag_is_not_a_fourth_row() {
        use oximd_core::{StructuredBlockRecord, StructuredLineRecord, StructuredSpanRecord};
        let mut block = StructuredBlockRecord {
            lines: ["=a⁄b", "(A.6)", "=2x", "=y"]
                .map(|s| StructuredLineRecord {
                    text: s.into(),
                    spans: vec![StructuredSpanRecord {
                        text: s.into(),
                        is_math: !s.starts_with('('),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        };
        assert!(super::is_display_math_block(&block));
        block.lines[1] = block.lines[0].clone();
        assert!(!super::is_display_math_block(&block));
    }

    #[test]
    fn prices_and_shell_variables_are_not_math() {
        assert!(!contains_explicit_latex(
            "Prices rose from $5 to $10 last year"
        ));
        assert!(!contains_explicit_latex("Set $PATH and $HOME first"));
        assert!(contains_explicit_latex("where $x^2$ grows"));
        assert!(contains_explicit_latex("$$a + b$$"));
    }

    #[test]
    fn only_a_whole_line_between_display_delimiters_is_display_math() {
        use super::is_delimited_display_math;
        assert!(is_delimited_display_math("$$\\int_0^1 f(x) \\, dx$$"));
        assert!(is_delimited_display_math("\\[ a^2 + b^2 \\]"));
        assert!(!is_delimited_display_math("$$"));
        assert!(!is_delimited_display_math("echo $$"));
        assert!(!is_delimited_display_math("$$a$$ and $$b$$"));
    }

    #[test]
    fn a_display_printed_in_brackets_loses_them() {
        use oximd_core::{StructuredBlockRecord, StructuredLineRecord};
        let printed = "\\[ a^2 + b^2 = c^2 \\]";
        let block = StructuredBlockRecord {
            text: printed.into(),
            raw_lines: vec![printed.into()],
            line_sizes: vec![10.],
            lines: vec![StructuredLineRecord {
                text: printed.into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let pages = super::annotate_math_document_records(vec![vec![block]]);
        let line = &pages[0][0].lines[0];
        assert_eq!(line.math_kind, Some(oximd_core::MathKind::Display));
        assert_eq!(line.math_tex.as_deref(), Some("a^2 + b^2 = c^2"));
    }
}
