use std::collections::HashSet;

use oximd_core::{
    BlockRole, StructuredBlockRecord, StructuredLineRecord, StructuredPageRecord,
    StructuredSpanRecord, bbox_union, starts_with_list_marker,
};
use oximd_markdown::{HYPHENS, Vocabulary, hyphen_hangs_before, opens_a_word};

const SAME_SIZE_TOLERANCE: f64 = 0.05;

pub(crate) fn vocabulary_of(pages: &[StructuredPageRecord]) -> Vocabulary {
    Vocabulary::of_lines(
        pages
            .iter()
            .flatten()
            .filter(|block| holds_words(block))
            .flat_map(|block| &block.lines)
            .filter(|line| !is_formula(line))
            .map(|line| line.text.as_str()),
    )
}

fn holds_words(block: &StructuredBlockRecord) -> bool {
    match block.role {
        Some(BlockRole::Code) => false,
        Some(BlockRole::Math) => block.lines.iter().any(is_formula),
        _ => true,
    }
}

fn is_formula(line: &StructuredLineRecord) -> bool {
    line.math_kind.is_some() || line.math_tex.is_some()
}

fn ends_with_attached_hyphen(text: &str) -> bool {
    let mut chars = text.chars().rev();
    chars.next().is_some_and(|ch| HYPHENS.contains(&ch))
        && chars.next().is_some_and(|ch| !ch.is_whitespace())
}

fn goes_on_after_slash(line: &str, next: &str, is_set_apart: bool) -> bool {
    let is_number = |word: &str| word.chars().all(|ch| ch.is_ascii_digit());
    let Some(word) = line
        .trim_end()
        .strip_suffix('/')
        .and_then(|line| line.rsplit(char::is_whitespace).next())
    else {
        return false;
    };
    let token = next.split_whitespace().next().unwrap_or_default();
    let token = token.trim_end_matches(|ch: char| !ch.is_alphanumeric());
    let is_pair = !word.contains('/') && (is_number(token) || !is_number(word));
    let is_path = !is_number(word) && (is_set_apart || token.contains(['/', '.', '_']));
    let is_new_path = token.contains('/') && token.split('/').next() == word.split('/').next();
    word.ends_with(char::is_alphanumeric)
        && token.starts_with(opens_a_word)
        && !token.contains("://")
        && !is_new_path
        && (is_pair || is_path)
}

fn word_after_sign(line: &StructuredLineRecord, next: &StructuredLineRecord) -> Option<String> {
    let is_drawn = |span: &&StructuredSpanRecord| !span.text.trim().is_empty();
    let last = line.spans.iter().rfind(is_drawn)?;
    let first = next.spans.iter().find(is_drawn)?;
    let is_same_print = last.is_monospace == first.is_monospace && last.italic == first.italic;
    let is_one_word = first.text.split_whitespace().count() == 1;
    let is_set_apart = is_one_word && (last.is_monospace || last.italic);
    let token = next.text.split_whitespace().next()?;
    let name = line.text.trim_end().strip_suffix('-').unwrap_or_default();
    let is_open_name = last.is_monospace
        && name.ends_with(char::is_alphanumeric)
        && token.starts_with(opens_a_word)
        && !hyphen_hangs_before(&next.text);
    let goes_on = is_open_name || goes_on_after_slash(&line.text, &next.text, is_set_apart);
    (is_same_print && goes_on).then(|| token.to_string())
}

fn word_that_opens_with_a_formula(line: &StructuredLineRecord) -> Option<String> {
    let first = line
        .spans
        .iter()
        .position(|span| !span.text.trim().is_empty())?;
    line.spans[first].tex.as_ref()?;
    let mut word = String::new();
    for span in &line.spans[first..] {
        let text = if word.is_empty() {
            span.text.trim_start()
        } else {
            &span.text
        };
        let end = match span.tex {
            Some(_) => text.trim_end().len(),
            None => text.find(char::is_whitespace).unwrap_or(text.len()),
        };
        word.push_str(&text[..end]);
        if end < text.len() {
            break;
        }
    }
    Some(word)
}

fn join_cell_breaks(text: &str, vocabulary: &Vocabulary) -> String {
    let mut lines = text.split('\n');
    let mut out = lines.next().unwrap_or_default().to_string();
    for line in lines {
        match vocabulary.cut_word(&out, line) {
            Some(cut) => {
                attach_tail(&mut out, "", cut.keeps_hyphen);
                out.push_str(line.trim_start());
            }
            None if ends_with_attached_hyphen(&out) && !hyphen_hangs_before(line)
                || goes_on_after_slash(&out, line, false) =>
            {
                out.push_str(line.trim_start());
            }
            None => {
                out.push('\n');
                out.push_str(line);
            }
        }
    }
    out
}

pub(crate) fn join_line_end_hyphens(pages: &mut [StructuredPageRecord]) -> usize {
    let vocabulary = vocabulary_of(pages);
    let mut joined = 0;
    for block in pages.iter_mut().flatten() {
        if !holds_words(block) {
            if block.role == Some(BlockRole::Code)
                && block
                    .lines
                    .iter()
                    .any(|l| ends_with_attached_hyphen(&l.text))
                && oximd_core::is_numbered_algorithm(block.lines.iter().map(|l| l.text.as_str()))
            {
                joined += join_wrapped_steps(block, &vocabulary);
            }
            continue;
        }
        if let Some(grid) = block.table_grid.as_mut() {
            for cell in grid.iter_mut().flatten() {
                *cell = join_cell_breaks(cell, &vocabulary);
            }
            continue;
        }
        if block.role == Some(BlockRole::Table) {
            continue;
        }
        let mut index = 1;
        while index < block.lines.len() {
            if is_formula(&block.lines[index - 1]) || is_formula(&block.lines[index]) {
                index += 1;
                continue;
            }
            let (line, next) = (&block.lines[index - 1], &block.lines[index]);
            let word_end = match word_that_opens_with_a_formula(next) {
                Some(word) => (ends_with_attached_hyphen(line.text.trim_end())
                    || goes_on_after_slash(&line.text, &next.text, false))
                .then_some((word, true)),
                None => vocabulary
                    .cut_word(&line.text, &next.text)
                    .map(|cut| (cut.rest, cut.keeps_hyphen))
                    .or_else(|| Some((word_after_sign(line, next)?, true))),
            };
            if let Some((rest, keeps_sign)) = word_end {
                let lines_before = block.lines.len();
                if move_word_end_up(block, index, &rest, keeps_sign) {
                    joined += 1;
                }
                if block.lines.len() < lines_before {
                    continue;
                }
            }
            index += 1;
        }
    }
    joined
}

fn join_wrapped_steps(block: &mut StructuredBlockRecord, vocabulary: &Vocabulary) -> usize {
    let aligned = block.raw_lines.len() == block.lines.len();
    let mut joined = 0;
    for index in (1..block.lines.len()).rev() {
        let (before, after) = block.lines.split_at_mut(index);
        let (line, next) = (&mut before[index - 1], &mut after[0]);
        if !next.text.starts_with(char::is_whitespace)
            || !vocabulary.confirms_join(&line.text, &next.text)
        {
            continue;
        }
        let (Some(last), Some(first)) = (line.spans.last_mut(), next.spans.first_mut()) else {
            continue;
        };
        if !last.text.trim_end().ends_with(HYPHENS) || last.is_monospace || first.is_monospace {
            continue;
        }
        attach_tail(&mut line.text, next.text.trim_start(), false);
        attach_tail(&mut last.text, "", false);
        first
            .text
            .drain(..first.text.len() - first.text.trim_start().len());
        line.spans.append(&mut next.spans);
        next.text.clear();
        settle_lines(block, index, aligned);
        joined += 1;
    }
    joined
}

fn attach_tail(text: &mut String, tail: &str, keep: bool) {
    text.truncate(text.trim_end().len());
    if !keep {
        text.pop();
    }
    text.push_str(tail);
}

fn drop_leading_word(text: &mut String, word: &str) -> bool {
    let start = text.len() - text.trim_start().len();
    if !text[start..].starts_with(word) {
        return false;
    }
    let rest = text[start + word.len()..].trim_start().len();
    text.drain(..text.len() - rest);
    true
}

fn take_leading_word(
    spans: &mut Vec<StructuredSpanRecord>,
    word: &str,
) -> Option<Vec<StructuredSpanRecord>> {
    let joined: String = spans.iter().map(|span| span.text.as_str()).collect();
    let after = joined.trim_start().strip_prefix(word)?;
    if ends_inside_a_formula(spans, joined.len() - after.len()) {
        return None;
    }
    let mut skip = joined.len() - after.trim_start().len();
    let mut pieces = Vec::new();
    for span in spans.iter_mut() {
        let cut = skip.min(span.text.len());
        let taken: String = span.text.drain(..cut).collect();
        if !taken.trim().is_empty() {
            pieces.push(StructuredSpanRecord {
                text: taken.trim().to_string(),
                ..span.clone()
            });
        }
        skip -= cut;
        if skip == 0 {
            break;
        }
    }
    spans.retain(|span| !span.text.is_empty());
    Some(pieces)
}

fn ends_inside_a_formula(spans: &[StructuredSpanRecord], mut length: usize) -> bool {
    for span in spans {
        if length < span.text.trim_end().len() {
            return length > 0 && span.tex.is_some();
        }
        length = length.saturating_sub(span.text.len());
    }
    false
}

fn take_word_from(
    line: &mut StructuredLineRecord,
    word: &str,
) -> Option<Vec<StructuredSpanRecord>> {
    let mut rest = line.text.clone();
    if !drop_leading_word(&mut rest, word) {
        return None;
    }
    let pieces = take_leading_word(&mut line.spans, word)?;
    line.text = rest;
    Some(pieces)
}

fn is_set_alike(piece: &StructuredSpanRecord, next: &StructuredSpanRecord) -> bool {
    piece.tex.is_none()
        && next.tex.is_none()
        && (piece.size - next.size).abs() <= SAME_SIZE_TOLERANCE
        && (piece.bold, piece.italic, piece.is_monospace)
            == (next.bold, next.italic, next.is_monospace)
}

fn end_last_word(spans: &mut Vec<StructuredSpanRecord>, pieces: &[StructuredSpanRecord]) {
    let mut runs = pieces.chunk_by(is_set_alike).peekable();
    let Some(last) = spans.last_mut() else {
        return;
    };
    let word = runs
        .next_if(|run| last.tex.is_none() && run[0].tex.is_none())
        .unwrap_or_default();
    last.text
        .extend(word.iter().map(|piece| piece.text.as_str()));
    let edge = match word.last() {
        Some(piece) => piece.bbox.map(|bbox| (bbox.2, bbox.3)),
        None => pieces[0].bbox.map(|bbox| (bbox.0, bbox.3)),
    };
    let shift = last
        .bbox
        .zip(edge)
        .map(|(line, (x, y))| (line.2 - x, line.3 - y));
    spans.extend(runs.map(|run| {
        let bbox = run.iter().filter_map(|piece| piece.bbox).reduce(bbox_union);
        StructuredSpanRecord {
            text: run.iter().map(|piece| piece.text.as_str()).collect(),
            bbox: bbox.zip(shift).map(|((left, top, right, bottom), (x, y))| {
                (left + x, top + y, right + x, bottom + y)
            }),
            ..run[0].clone()
        }
    }));
}

fn move_word_end_up(
    block: &mut StructuredBlockRecord,
    index: usize,
    token: &str,
    keep: bool,
) -> bool {
    let aligned = block.raw_lines.len() == block.lines.len();
    let (upper, lower) = block.lines.split_at_mut(index);
    let (Some(previous), Some(current)) = (upper.last_mut(), lower.first_mut()) else {
        return false;
    };
    let ends_open = |text: &str| text.ends_with(HYPHENS) || text.ends_with('/');
    let Some(sign_at) = previous
        .spans
        .iter()
        .rposition(|span| !span.text.trim().is_empty())
        .filter(|&at| ends_open(previous.spans[at].text.trim_end()))
    else {
        return false;
    };
    let Some(word_end) = take_word_from(current, token) else {
        return false;
    };

    previous.spans.truncate(sign_at + 1);
    attach_tail(&mut previous.spans[sign_at].text, "", keep);
    end_last_word(&mut previous.spans, &word_end);
    attach_tail(&mut previous.text, token, keep);
    settle_lines(block, index, aligned);
    true
}

fn settle_lines(block: &mut StructuredBlockRecord, index: usize, aligned: bool) {
    let line_emptied = block.lines[index].text.is_empty();
    if line_emptied {
        block.lines.remove(index);
        if aligned {
            block.raw_lines.remove(index);
        }
        if aligned && block.line_sizes.len() > index {
            block.line_sizes.remove(index);
        }
    }
    if aligned {
        block.raw_lines[index - 1] = block.lines[index - 1].text.clone();
        if !line_emptied {
            block.raw_lines[index] = block.lines[index].text.clone();
        }
        block.text = block.raw_lines.join("\n");
    }
}

fn is_identifier_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

pub(crate) fn join_line_end_code_splits(pages: &mut [StructuredPageRecord]) -> usize {
    let identifiers: HashSet<String> = pages
        .iter()
        .flatten()
        .flat_map(|block| block.lines.iter().flat_map(|line| code_of(&line.spans)))
        .flat_map(|code| {
            code.split(|ch: char| !is_identifier_char(ch))
                .filter(|token| !token.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect();
    let mut joined = 0;
    for block in pages
        .iter_mut()
        .flatten()
        .filter(|block| holds_words(block) && block.table_grid.is_none())
    {
        let mut index = 1;
        while index < block.lines.len() {
            let word = split_identifier_tail(&block.lines[index - 1], &block.lines[index])
                .filter(|split| identifiers.contains(&format!("{}{}", split.head, split.tail)))
                .map(|split| split.word);
            if let Some(word) = word {
                let lines_before = block.lines.len();
                if move_code_end_up(block, index, &word) {
                    joined += 1;
                }
                if block.lines.len() < lines_before {
                    continue;
                }
            }
            index += 1;
        }
    }
    joined
}

fn code_of(spans: &[StructuredSpanRecord]) -> impl Iterator<Item = String> + '_ {
    spans
        .chunk_by(|span, next| span.is_monospace && next.is_monospace)
        .filter(|run| run[0].is_monospace)
        .map(|run| run.iter().map(|span| span.text.as_str()).collect())
}

struct IdentifierSplit {
    head: String,
    tail: String,
    word: String,
}

fn split_identifier_tail(
    previous: &StructuredLineRecord,
    current: &StructuredLineRecord,
) -> Option<IdentifierSplit> {
    let is_shown = |span: &StructuredSpanRecord| !span.text.trim().is_empty();
    let last = previous.spans.iter().rposition(is_shown)?;
    let first = current.spans.iter().position(is_shown)?;
    if !previous.spans[last].is_monospace || !current.spans[first].is_monospace {
        return None;
    }
    let before = code_of(&previous.spans[..=last]).last()?;
    let after = code_of(&current.spans[first..]).next()?;
    let head = before.rsplit(|ch: char| !is_identifier_char(ch)).next()?;
    let tail = after
        .trim_start()
        .split(|ch: char| !is_identifier_char(ch))
        .next()?;
    let line = current.text.trim_start();
    let mut word = line.split_whitespace().next()?;
    if starts_with_list_marker(line[word.len()..].trim_start()) {
        word = after.split_whitespace().next()?;
    }
    (!head.is_empty() && !tail.is_empty()).then(|| IdentifierSplit {
        head: head.to_string(),
        tail: tail.to_string(),
        word: word.to_string(),
    })
}

fn move_code_end_up(block: &mut StructuredBlockRecord, index: usize, word: &str) -> bool {
    let aligned = block.raw_lines.len() == block.lines.len();
    let (upper, lower) = block.lines.split_at_mut(index);
    let (Some(previous), Some(current)) = (upper.last_mut(), lower.first_mut()) else {
        return false;
    };
    let Some(last) = previous
        .spans
        .iter()
        .rposition(|span| !span.text.trim().is_empty())
    else {
        return false;
    };
    let Some(word_end) = take_word_from(current, word) else {
        return false;
    };
    previous.spans.truncate(last + 1);
    end_last_word(&mut previous.spans, &word_end);
    attach_tail(&mut previous.text, word, true);
    settle_lines(block, index, aligned);
    true
}

#[cfg(test)]
mod tests;
