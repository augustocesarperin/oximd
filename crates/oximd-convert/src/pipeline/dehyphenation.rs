use std::collections::HashSet;

use oximd_core::{
    BlockRole, StructuredBlockRecord, StructuredLineRecord, StructuredPageRecord,
    StructuredSpanRecord, bbox_union, starts_with_list_marker,
};
use oximd_markdown::{HYPHENS, Vocabulary, hyphen_hangs_before, opens_a_word};

const SAME_SIZE_TOLERANCE: f64 = 0.05;

pub(super) fn vocabulary_of(pages: &[StructuredPageRecord]) -> Vocabulary {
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

pub(super) fn join_line_end_hyphens(pages: &mut [StructuredPageRecord]) -> usize {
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

pub(super) fn join_line_end_code_splits(pages: &mut [StructuredPageRecord]) -> usize {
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
mod tests {
    use super::*;
    use oximd_core::MathKind;

    fn span(text: &str) -> StructuredSpanRecord {
        StructuredSpanRecord {
            text: text.to_string(),
            size: 10.0,
            bold: false,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: None,
            tex: None,
        }
    }

    fn paragraph(lines: &[&str]) -> StructuredBlockRecord {
        paragraph_of_spans(&lines.iter().map(|line| vec![*line]).collect::<Vec<_>>())
    }

    fn paragraph_of_spans(lines: &[Vec<&str>]) -> StructuredBlockRecord {
        let texts: Vec<String> = lines.iter().map(|spans| spans.concat()).collect();
        StructuredBlockRecord {
            index: 0,
            text: texts.join("\n"),
            raw_lines: texts.clone(),
            line_sizes: vec![10.0; lines.len()],
            lines: lines
                .iter()
                .zip(&texts)
                .map(|(spans, text)| StructuredLineRecord {
                    text: text.clone(),
                    spans: spans.iter().map(|text| span(text)).collect(),
                    math_kind: None,
                    math_tex: None,
                })
                .collect(),
            bbox: None,
            ..Default::default()
        }
    }

    fn joined_text(blocks: Vec<StructuredBlockRecord>) -> Vec<String> {
        let mut pages = vec![blocks];
        join_line_end_hyphens(&mut pages);
        pages
            .remove(0)
            .into_iter()
            .map(|block| block.text)
            .collect()
    }

    #[test]
    fn only_a_confirmed_word_joins_an_unnumbered_algorithm_continuation() {
        let mut algorithm = paragraph(&[
            "1: Input: a prepro-",
            "   cessor for data",
            "2: x ← start-",
            "   offset",
            "3: y ← next-",
            "4: return y",
        ]);
        algorithm.role = Some(BlockRole::Code);
        let mut pages = vec![vec![paragraph(&["Use a preprocessor."]), algorithm]];
        assert_eq!(join_line_end_hyphens(&mut pages), 1);
        let block = &pages[0][1];
        assert_eq!(
            block.raw_lines,
            [
                "1: Input: a preprocessor for data",
                "2: x ← start-",
                "   offset",
                "3: y ← next-",
                "4: return y"
            ]
        );
        assert_eq!(block.text, block.raw_lines.join("\n"));
        assert_eq!(block.lines.len(), block.line_sizes.len());
        assert_eq!(
            block.lines[0]
                .spans
                .iter()
                .map(|s| s.text.as_str())
                .collect::<String>(),
            block.raw_lines[0]
        );
    }

    fn code_span(text: &str) -> StructuredSpanRecord {
        StructuredSpanRecord {
            is_monospace: true,
            ..span(text)
        }
    }

    fn mixed_line(spans: Vec<StructuredSpanRecord>) -> StructuredLineRecord {
        StructuredLineRecord {
            text: spans.iter().map(|span| span.text.as_str()).collect(),
            spans,
            ..Default::default()
        }
    }

    fn block_of(
        lines: Vec<StructuredLineRecord>,
        role: Option<BlockRole>,
    ) -> StructuredBlockRecord {
        let raw_lines: Vec<String> = lines.iter().map(|line| line.text.clone()).collect();
        StructuredBlockRecord {
            text: raw_lines.join("\n"),
            line_sizes: vec![10.0; lines.len()],
            raw_lines,
            lines,
            role,
            ..Default::default()
        }
    }

    #[test]
    fn an_identifier_split_at_the_line_end_is_joined_when_the_book_spells_it_whole() {
        let listing = block_of(
            vec![mixed_line(vec![code_span("go printSum(&a, &b)")])],
            Some(BlockRole::Code),
        );
        let prose = block_of(
            vec![
                mixed_line(vec![span("our first call to "), code_span("print")]),
                mixed_line(vec![code_span("Sum"), span(" locks "), code_span("a")]),
                mixed_line(vec![span("and the "), code_span("Mutex")]),
                mixed_line(vec![code_span("Lock"), span(" waits.")]),
            ],
            None,
        );
        let mut pages = vec![vec![listing, prose]];

        join_line_end_code_splits(&mut pages);

        assert_eq!(
            pages[0][1].raw_lines,
            [
                "our first call to printSum",
                "locks a",
                "and the Mutex",
                "Lock waits."
            ]
        );
    }

    #[test]
    fn a_name_drawn_in_pieces_is_joined_whole_with_the_letters_after_it() {
        let listing = block_of(
            vec![mixed_line(vec![
                code_span("Reader.__"),
                code_span("init__(self)"),
            ])],
            Some(BlockRole::Code),
        );
        let prose = block_of(
            vec![
                mixed_line(vec![span("which calls "), code_span("Reader.__")]),
                mixed_line(vec![
                    code_span("in"),
                    code_span("it__"),
                    span(". Once it ends"),
                ]),
            ],
            None,
        );
        let mut pages = vec![vec![listing, prose]];
        assert_eq!(join_line_end_code_splits(&mut pages), 1);
        assert_eq!(
            pages[0][1].raw_lines,
            ["which calls Reader.__init__.", "Once it ends"]
        );
        let code: Vec<(&str, bool)> = pages[0][1].lines[0]
            .spans
            .iter()
            .map(|span| (span.text.as_str(), span.is_monospace))
            .collect();
        assert_eq!(
            code,
            [
                ("which calls ", false),
                ("Reader.__init__", true),
                (".", false)
            ]
        );
    }

    #[test]
    fn a_space_drawn_after_half_a_name_does_not_keep_it_apart() {
        let listing = block_of(
            vec![mixed_line(vec![code_span("total_rows = 1")])],
            Some(BlockRole::Code),
        );
        let prose = block_of(
            vec![
                mixed_line(vec![span("It adds "), code_span("total"), code_span(" ")]),
                mixed_line(vec![span(" "), code_span("_rows"), span(" to them")]),
            ],
            None,
        );
        let mut pages = vec![vec![listing, prose]];
        assert_eq!(join_line_end_code_splits(&mut pages), 1);
        assert_eq!(pages[0][1].raw_lines, ["It adds total_rows", "to them"]);
    }

    #[test]
    fn the_rest_of_a_name_leaves_no_dash_that_would_open_an_item() {
        let listing = block_of(
            vec![mixed_line(vec![code_span("total_rows = 1")])],
            Some(BlockRole::Code),
        );
        let prose = block_of(
            vec![
                mixed_line(vec![span("It adds them ("), code_span("total_")]),
                mixed_line(vec![code_span("rows"), span(") - once a day")]),
            ],
            None,
        );
        let mut pages = vec![vec![listing, prose]];
        assert_eq!(join_line_end_code_splits(&mut pages), 1);
        assert_eq!(
            pages[0][1].raw_lines,
            ["It adds them (total_rows", ") - once a day"]
        );
    }

    #[test]
    fn a_number_drawn_in_two_pieces_ends_no_identifier() {
        let listing = block_of(
            vec![mixed_line(vec![code_span("push $0x188")])],
            Some(BlockRole::Code),
        );
        let lines = vec![
            mixed_line(vec![code_span("push $0x18")]),
            mixed_line(vec![code_span("8"), code_span("048303: e9")]),
        ];
        let mut pages = vec![vec![listing, block_of(lines, None)]];
        assert_eq!(join_line_end_code_splits(&mut pages), 0);
        assert_eq!(pages[0][1].raw_lines, ["push $0x18", "8048303: e9"]);
    }

    #[test]
    fn the_whole_code_token_moves_up_with_the_rest_of_the_identifier() {
        let listing = block_of(
            vec![mixed_line(vec![code_span("import gettext")])],
            Some(BlockRole::Code),
        );
        let prose = block_of(
            vec![
                mixed_line(vec![span("Call "), code_span("get")]),
                mixed_line(vec![code_span("text.gettext"), span(" to translate.")]),
            ],
            None,
        );
        let mut pages = vec![vec![listing, prose]];

        join_line_end_code_splits(&mut pages);

        assert_eq!(
            pages[0][1].raw_lines,
            ["Call gettext.gettext", "to translate."]
        );
        assert_eq!(
            pages[0][1].lines[0]
                .spans
                .last()
                .map(|span| span.text.as_str()),
            Some("gettext.gettext")
        );
    }

    fn formula(text: &str, tex: &str) -> StructuredSpanRecord {
        StructuredSpanRecord {
            is_math: true,
            tex: Some(tex.to_string()),
            ..span(text)
        }
    }

    #[test]
    fn a_formula_after_a_hyphen_moves_up_whole() {
        let mut pages = vec![vec![
            block_of(
                vec![
                    mixed_line(vec![span("every such depth-")]),
                    mixed_line(vec![formula("2k + 1", "2k+1"), span(", as we saw")]),
                ],
                None,
            ),
            block_of(
                vec![
                    mixed_line(vec![span("the size of the sam-")]),
                    mixed_line(vec![span("ple"), formula("x + 1", "^{x+1}"), span(" is")]),
                ],
                None,
            ),
            paragraph(&["Take one sample."]),
        ]];
        join_line_end_hyphens(&mut pages);
        let page = &pages[0];
        assert_eq!(page[0].raw_lines, ["every such depth-2k + 1,", "as we saw"]);
        let moved: Vec<(&str, Option<&str>)> = (page[0].lines[0].spans.iter())
            .map(|span| (span.text.as_str(), span.tex.as_deref()))
            .collect();
        assert_eq!(
            moved,
            [
                ("every such depth-", None),
                ("2k + 1", Some("2k+1")),
                (",", None)
            ]
        );
        assert_eq!(page[1].raw_lines, ["the size of the sam-", "plex + 1 is"]);
    }

    #[test]
    fn a_word_split_at_the_line_end_is_joined_in_any_language() {
        assert_eq!(
            joined_text(vec![paragraph(&[
                "A conversão preserva a estru-",
                "tura do documento original.",
            ])]),
            ["A conversão preserva a estrutura\ndo documento original."]
        );
    }

    #[test]
    fn a_compound_the_document_writes_with_a_hyphen_keeps_it() {
        assert_eq!(
            joined_text(vec![
                paragraph(&["This is a well-known result about trees."]),
                paragraph(&["The proof is well-", "known and short."]),
            ])[1],
            "The proof is well-known\nand short."
        );
    }

    #[test]
    fn a_pronoun_tied_to_a_verb_keeps_its_hyphen_at_the_line_end() {
        let text = joined_text(vec![
            paragraph(&["O valor torna visível; usa-se aqui, lê-se ali e pode-se testar."]),
            paragraph(&["Basta usá-lo, vê-la e movê-los."]),
            paragraph(&[
                "O programa torna-",
                "se lento e isso vai ajudá-",
                "lo quando a clas-",
                "se e a tabe-",
                "la forem grandes.",
            ]),
        ]);
        assert_eq!(
            text[2],
            "O programa torna-se\nlento e isso vai ajudá-lo\nquando a classe\ne a tabela\nforem grandes."
        );
    }

    #[test]
    fn a_word_end_that_spells_an_article_is_still_joined() {
        assert_eq!(
            joined_text(vec![
                paragraph(&["Plans of class-a, type-a and grade-o are what we ship."]),
                paragraph(&["The are-", "as of the map are wide."]),
            ])[1],
            "The areas\nof the map are wide."
        );
    }

    #[test]
    fn an_english_word_that_ends_like_a_pronoun_is_still_joined() {
        assert_eq!(
            joined_text(vec![
                paragraph(&["The ten rules apply to every verb."]),
                paragraph(&["It is in the past ten-", "se and that is all."]),
            ])[1],
            "It is in the past tense\nand that is all."
        );
    }

    #[test]
    fn halves_that_are_words_of_the_document_keep_the_hyphen() {
        let text = joined_text(vec![
            paragraph(&["Each page maps to the worst result of a base case."]),
            paragraph(&[
                "It builds a query-to-",
                "page index for the worst-",
                "case input of an object-ori-",
                "ented parser and the MIT-",
                "licensed tools.",
            ]),
        ]);
        assert_eq!(
            text[1],
            "It builds a query-to-page\nindex for the worst-case\ninput of an object-oriented\nparser and the MIT-licensed\ntools."
        );
    }

    #[test]
    fn identifiers_and_compound_prefixes_count_as_evidence_the_right_way() {
        let text = joined_text(vec![
            paragraph(&[
                "Submit the form with the SubmitForm action; an alkyl group and the encoders",
                "follow the cross-attention pass.",
            ]),
            paragraph(&[
                "A submit-",
                "form action feeds the cross-",
                "encoders and the alkyl-",
                "ed chain, ed. by hand.",
            ]),
        ]);
        assert_eq!(
            text[1],
            "A submit-form\naction feeds the cross-encoders\nand the alkyled\nchain, ed. by hand."
        );
    }

    #[test]
    fn a_word_and_a_particle_keep_the_hyphen_between_them() {
        assert_eq!(
            joined_text(vec![
                paragraph(&["Nobody had heard the unheard rhythm."]),
                paragraph(&["Control or unheard-", "of liberty?"]),
            ])[1],
            "Control or unheard-of\nliberty?"
        );
    }

    #[test]
    fn a_hyphen_beside_a_digit_a_lone_letter_or_a_capital_stays_in_its_word() {
        let text = joined_text(vec![paragraph(&[
            "Each 64-",
            "bit word of the B-",
            "tree goes to the RISC-",
            "V core, not to the IA-",
            "32 one, and a 32-",
            "or 64-bit sub-",
            "SELECT runs.",
        ])]);
        assert_eq!(
            text[0],
            "Each 64-bit\nword of the B-tree\ngoes to the RISC-V\ncore, not to the IA-32\none, and a 32-\nor 64-bit sub-SELECT\nruns."
        );
    }

    #[test]
    fn the_sign_a_document_writes_only_at_line_ends_was_put_there_to_cut_words() {
        let text = joined_text(vec![
            paragraph(&["A well-known tool sets the line and the height."]),
            paragraph(&[
                "The Java\u{2010}",
                "Script file over\u{2010}",
                "runs its line-",
                "height, says docs.exam\u{2010}",
                "ple.org.",
            ]),
        ]);
        assert_eq!(
            text[1],
            "The JavaScript\nfile overruns\nits line-height,\nsays docs.example.org."
        );
    }

    #[test]
    fn the_sign_a_document_also_writes_inside_its_lines_is_its_hyphen() {
        let text = joined_text(vec![
            paragraph(&["A higher\u{2010}order function costs more."]),
            paragraph(&["It is a multi\u{2010}", "Line one."]),
        ]);
        assert_eq!(text[1], "It is a multi\u{2010}Line\none.");
    }

    #[test]
    fn a_soft_hyphen_after_a_lone_letter_or_before_a_digit_is_left_alone() {
        let text = joined_text(vec![paragraph(&[
            "An L\u{AD}",
            "attributed grammar, for ex\u{AD}",
            "2 ample.",
        ])]);
        assert_eq!(
            text[0],
            "An L\u{AD}\nattributed grammar, for ex\u{AD}\n2 ample."
        );
    }

    #[test]
    fn a_word_goes_on_after_a_slash_at_the_line_end() {
        let text = joined_text(vec![paragraph(&[
            "Read and/",
            "or write the I/",
            "O log under /var/",
            "log/app.log; the /etc/",
            "folder stays, as note 7/",
            "says.",
        ])]);
        assert_eq!(
            text[0],
            "Read and/or\nwrite the I/O\nlog under /var/log/app.log;\nthe /etc/\nfolder stays, as note 7/\nsays."
        );
        let mut paths = paragraph_of_spans(&[
            vec!["Open ", "src/"],
            vec!["blog", " or ", "src/"],
            vec!["below it."],
        ]);
        for (line, at) in [(0, 1), (1, 0), (1, 2)] {
            paths.lines[line].spans[at].is_monospace = true;
        }
        assert_eq!(
            joined_text(vec![paths]),
            ["Open src/blog\nor src/\nbelow it."]
        );
        let mut note = paragraph(&["Look under /etc/", "before you go on."]);
        for line in &mut note.lines {
            line.spans[0].italic = true;
        }
        assert_eq!(
            joined_text(vec![note]),
            ["Look under /etc/\nbefore you go on."]
        );
    }

    #[test]
    fn folders_listed_one_below_the_other_are_no_single_path() {
        let folders = ["cmd/", "cmd/api/", "cmd/cli/", "cmd/cli/command"];
        assert_eq!(joined_text(vec![paragraph(&folders)]), [folders.join("\n")]);
        let mut program = paragraph_of_spans(&[vec!["Copy ", "/audio/"], vec!["audio", " there."]]);
        program.lines[0].spans[1].is_monospace = true;
        program.lines[1].spans[0].is_monospace = true;
        assert_eq!(joined_text(vec![program]), ["Copy /audio/audio\nthere."]);
    }

    #[test]
    fn a_word_is_joined_the_way_the_document_mostly_writes_it() {
        let text = joined_text(vec![
            paragraph(&["A built-in type and a built-in cast, by builtin."]),
            paragraph(&["The database, a database and one data-base."]),
            paragraph(&["Every built-", "in type of the data-", "base."]),
        ]);
        assert_eq!(text[2], "Every built-in\ntype of the database.");
    }

    #[test]
    fn a_number_under_a_cut_word_is_not_its_second_half() {
        let text = joined_text(vec![paragraph(&[
            "The bench-",
            "15,16 mark of the mid-",
            "1980s that LeNet-",
            "5 passed.",
        ])]);
        assert_eq!(
            text[0],
            "The bench-\n15,16 mark of the mid-1980s\nthat LeNet-5\npassed."
        );
    }

    #[test]
    fn a_number_belongs_to_the_word_when_the_document_or_the_word_says_so() {
        let text = joined_text(vec![
            paragraph(&["Enter virtual-8086 mode."]),
            paragraph(&["Leave virtual-", "8086 mode, take the 3-to-", "8 decoder."]),
        ]);
        assert_eq!(
            text[1],
            "Leave virtual-8086\nmode, take the 3-to-8\ndecoder."
        );
    }

    #[test]
    fn a_name_in_the_code_font_goes_on_after_its_hyphen() {
        for (lines, in_code, joined) in [
            (["add-", "1 of page"], [true, false], "add-\n1 of page"),
            (["add-", "1 of page"], [true, true], "add-1\nof page"),
            (
                ["armv7-none-", "eabi here"],
                [true, true],
                "armv7-none-eabi\nhere",
            ),
            (
                ["--snip--", "99) of page"],
                [true, true],
                "--snip--\n99) of page",
            ),
        ] {
            let mut name = paragraph(&lines);
            for (line, is_monospace) in name.lines.iter_mut().zip(in_code) {
                line.spans[0].is_monospace = is_monospace;
            }
            assert_eq!(joined_text(vec![name]), [joined]);
        }
    }

    #[test]
    fn a_note_under_an_address_or_a_number_in_a_drawing_goes_on_nothing() {
        for lines in [
            ["\u{b3}http://example.org/", "\u{b9}\u{2074}/#notes"],
            ["4/", "4/5 3/6"],
        ] {
            assert_eq!(joined_text(vec![paragraph(&lines)]), [lines.join("\n")]);
        }
    }

    #[test]
    fn a_name_in_code_is_whole_when_the_document_writes_it_so() {
        let text = joined_text(vec![
            paragraph(&["Call nextDayOfWeek() or wake_up_later() of LLaMA3 here."]),
            paragraph(&["The OFFCORE_RSP and an off-core count."]),
            paragraph(&[
                "Then nextDay-",
                "OfWeek returns, wake_up_la-",
                "ter waits for OFF-",
                "CORE_RSP, LLaMA-",
                "3 and std::han-",
                "dler fails.",
            ]),
        ]);
        assert_eq!(
            text[2],
            "Then nextDayOfWeek\nreturns, wake_up_later\nwaits for OFFCORE_RSP,\nLLaMA-3\nand std::han-\ndler fails."
        );
    }

    #[test]
    fn a_word_after_a_dash_or_a_slash_is_joined_like_any_other() {
        let text = joined_text(vec![
            paragraph(&["Institutional and copyrighted works."]),
            paragraph(&[
                "Our corporate/insti-",
                "tutional data\u{2014}copy-",
                "righted books.",
            ]),
        ]);
        assert_eq!(
            text[1],
            "Our corporate/institutional\ndata\u{2014}copyrighted\nbooks."
        );
    }

    #[test]
    fn an_address_or_a_path_that_breaks_at_its_hyphen_keeps_it() {
        let text = joined_text(vec![paragraph(&[
            "See https://example.org/docs/remote-",
            "calls.html, sent as application/x-www-form-",
            "urlencoded text.",
        ])]);
        assert_eq!(
            text[0],
            "See https://example.org/docs/remote-calls.html,\nsent as application/x-www-form-urlencoded\ntext."
        );
    }

    #[test]
    fn a_word_cut_in_capitals_is_whole_when_the_document_writes_it_so() {
        let text = joined_text(vec![
            paragraph(&["The introduction is short."]),
            paragraph(&["INTRO-", "DUCTION TO THE DOUBLE-", "PRECISION FORMAT"]),
        ]);
        assert_eq!(text[1], "INTRODUCTION\nTO THE DOUBLE-PRECISION\nFORMAT");
    }

    #[test]
    fn a_compound_in_capitals_that_the_document_writes_with_a_hyphen_keeps_it() {
        let text = joined_text(vec![
            paragraph(&["The AS-PATH, or aspath in the logs, lists the networks."]),
            paragraph(&["The first field is AS-", "PATH here."]),
        ]);
        assert_eq!(text[1], "The first field is AS-PATH\nhere.");
    }

    #[test]
    fn a_hyphen_that_hangs_before_a_joining_word_cuts_no_word() {
        let text = joined_text(vec![
            paragraph(&["The pre-test ran first; each single line or pair and all of them count."]),
            paragraph(&[
                "It compares the pre-",
                "and post-test scores, in one-",
                "or two-word answers, from mid-",
                "to late-summer runs.",
            ]),
            paragraph(&["Os exames pré-", "e pós-operatórios."]),
        ]);
        assert_eq!(
            text[1],
            "It compares the pre-\nand post-test scores, in one-\nor two-word answers, from mid-\nto late-summer runs."
        );
        assert_eq!(text[2], "Os exames pré-\ne pós-operatórios.");
    }

    #[test]
    fn a_joining_word_inside_a_compound_or_at_the_end_of_a_word_is_still_joined() {
        let text = joined_text(vec![
            paragraph(&["A minor change; drag and drop it, as the manual says how to."]),
            paragraph(&[
                "The mi-",
                "nor edition explains drag-",
                "and-drop in a how-",
                "to manual.",
            ]),
        ]);
        assert_eq!(
            text[1],
            "The minor\nedition explains drag-and-drop\nin a how-to\nmanual."
        );
    }

    #[test]
    fn a_word_end_opening_the_next_block_is_not_a_word() {
        let text = joined_text(vec![
            paragraph(&["Closures capture each variable by the least demand-"]),
            paragraph(&["ing mode that still compiles."]),
            paragraph(&["The borrow is the least demand-", "ing choice."]),
        ]);
        assert_eq!(text[2], "The borrow is the least demanding\nchoice.");
    }

    #[test]
    fn broken_halves_are_not_evidence_of_words() {
        assert_eq!(
            joined_text(vec![paragraph(&[
                "One pro-",
                "cess reads and the other pro-",
                "cess writes.",
            ])]),
            ["One process\nreads and the other process\nwrites."]
        );
    }

    #[test]
    fn a_spelling_the_document_also_writes_whole_is_joined() {
        assert_eq!(
            joined_text(vec![
                paragraph(&["Setting up a mail-box is easy; every mailbox has a quota."]),
                paragraph(&["Each user gets one mail-", "box per project."]),
            ])[1],
            "Each user gets one mailbox\nper project."
        );
    }

    #[test]
    fn word_ends_split_across_glyph_runs_are_moved_whole() {
        let mut pages = vec![vec![paragraph_of_spans(&[
            vec!["Each queue belongs to ", "a pro-", " "],
            vec!["ce", "ss", " ow", "ns it."],
        ])]];
        join_line_end_hyphens(&mut pages);
        let block = &pages[0][0];
        assert_eq!(block.text, "Each queue belongs to a process\nowns it.");
        let spans: Vec<&str> = block.lines[1]
            .spans
            .iter()
            .map(|span| span.text.as_str())
            .collect();
        assert_eq!(spans, ["ow", "ns it."]);
        assert_eq!(block.lines[0].spans[1].text, "a process");
    }

    #[test]
    fn the_mark_of_a_note_after_a_broken_word_stays_a_raised_mark() {
        let placed = |text: &str, size: f64, left: f64, right: f64, baseline: f64| {
            let bbox = Some((left, baseline - size, right, baseline));
            StructuredSpanRecord {
                size,
                bbox,
                ..span(text)
            }
        };
        let lines = vec![
            mixed_line(vec![placed(
                "It calls the decorated func-",
                10.0,
                72.0,
                432.0,
                110.0,
            )]),
            mixed_line(vec![
                placed("tion).", 10.0, 72.0, 98.0, 122.0),
                placed("2", 6.0, 98.0, 101.0, 118.0),
                placed(" The next one waits.", 10.0, 101.0, 200.0, 122.0),
            ]),
        ];
        let mut pages = vec![vec![paragraph(&["One function."]), block_of(lines, None)]];
        join_line_end_hyphens(&mut pages);
        let line = &pages[0][1].lines[0];
        assert_eq!(line.text, "It calls the decorated function).2");
        let texts: Vec<&str> = line.spans.iter().map(|span| span.text.as_str()).collect();
        assert_eq!(texts, ["It calls the decorated function).", "2"]);
        assert!(crate::pipeline::footnote_links::is_raised_mark(
            &line.spans[0],
            &line.spans[1]
        ));
    }

    #[test]
    fn a_unit_broken_after_its_slash_is_joined_beside_a_formula() {
        let formula = |text: &str, tex: &str| StructuredSpanRecord {
            is_math: true,
            tex: Some(tex.to_string()),
            ..span(text)
        };
        let joined = |above: Vec<StructuredSpanRecord>, below: Vec<StructuredSpanRecord>| {
            let lines = vec![mixed_line(above), mixed_line(below)];
            let mut pages = vec![vec![block_of(lines, None)]];
            join_line_end_hyphens(&mut pages);
            let written = |span: &StructuredSpanRecord| match &span.tex {
                Some(tex) => format!("${tex}$"),
                None => span.text.clone(),
            };
            let lines = pages[0][0].lines.iter();
            lines
                .map(|line| line.spans.iter().map(written).collect())
                .collect::<Vec<String>>()
        };
        let above = vec![span("a dose of "), formula("10 μg/", "10~\\mu\\mathrm{g}/")];
        assert_eq!(
            joined(above, vec![span("ml of water")]),
            ["a dose of $10~\\mu\\mathrm{g}/$ml", "of water"]
        );
        let below = vec![formula("μl", "\\mu\\mathrm{l}"), span(" of water")];
        assert_eq!(
            joined(vec![span("a dose of 5 mg/")], below),
            ["a dose of 5 mg/$\\mu\\mathrm{l}$", "of water"]
        );
    }

    #[test]
    fn the_whole_word_moves_with_its_punctuation_and_suffixes() {
        assert_eq!(
            joined_text(vec![paragraph(&[
                "Only the pro-",
                "cess's owner may signal it, says the Addi-",
                "son-Wesley edition.",
            ])]),
            ["Only the process's\nowner may signal it, says the Addison-Wesley\nedition."]
        );
    }

    #[test]
    fn a_pair_inside_a_longer_compound_keeps_its_hyphen() {
        assert_eq!(
            joined_text(vec![
                paragraph(&["The set-user-ID bit is cleared."]),
                paragraph(&["A program with the set-", "user-ID bit runs as its owner."]),
            ])[1],
            "A program with the set-user-ID\nbit runs as its owner."
        );
    }

    #[test]
    fn a_line_holding_only_the_word_end_is_folded_away() {
        assert_eq!(
            joined_text(vec![paragraph(&[
                "The parser keeps the indenta-",
                "tion",
                "of every line."
            ])]),
            ["The parser keeps the indentation\nof every line."]
        );
    }

    #[test]
    fn table_cells_follow_the_same_vocabulary() {
        let mut table = paragraph(&["Field | Meaning"]);
        table.table_grid = Some(vec![
            vec![
                "prev_priority".to_string(),
                "Low on mem-\nory reclaiming".to_string(),
            ],
            vec!["flags".to_string(), "a well-\nknown default".to_string()],
        ]);
        let mut pages = vec![vec![
            paragraph(&["The well-known flags come first."]),
            table,
        ]];
        join_line_end_hyphens(&mut pages);
        let grid = pages[0][1].table_grid.clone().unwrap();
        assert_eq!(grid[0][1], "Low on memory reclaiming");
        assert_eq!(grid[1][1], "a well-known default");
    }

    #[test]
    fn a_hyphen_that_hangs_in_a_cell_keeps_its_break() {
        let mut table = paragraph(&["Field | Meaning"]);
        table.table_grid = Some(vec![vec!["pre-\nand post-test".to_string()]]);
        let mut pages = vec![vec![table]];
        join_line_end_hyphens(&mut pages);
        assert_eq!(
            pages[0][0].table_grid.as_ref().unwrap()[0][0],
            "pre-\nand post-test"
        );
    }

    #[test]
    fn prose_between_display_equations_still_joins_its_broken_words() {
        let mut block = paragraph(&[
            "a-",
            "b=1",
            "The neighbouring sam-",
            "ples are well separated.",
            "x = y-",
            "z",
        ]);
        block.role = Some(BlockRole::Math);
        for line in [0, 1, 4, 5] {
            block.lines[line].math_kind = Some(MathKind::Display);
            block.lines[line].math_tex = Some(block.lines[line].text.clone());
        }
        assert_eq!(
            joined_text(vec![block]),
            ["a-\nb=1\nThe neighbouring samples\nare well separated.\nx = y-\nz"]
        );
    }

    #[test]
    fn code_is_left_alone() {
        let mut code = paragraph(&["let total = count -", "offset;"]);
        code.role = Some(BlockRole::Code);
        assert_eq!(joined_text(vec![code])[0], "let total = count -\noffset;");
        assert_eq!(
            joined_text(vec![paragraph(&["It calls std::han-", "dler on failure."])]),
            ["It calls std::han-\ndler on failure."]
        );
    }

    #[test]
    fn a_cell_break_that_is_not_a_word_stays_glued() {
        let mut table = paragraph(&["Flag | Effect"]);
        table.table_grid = Some(vec![vec!["O_SYNC-\non write".to_string()]]);
        let mut pages = vec![vec![table]];
        join_line_end_hyphens(&mut pages);
        assert_eq!(
            pages[0][0].table_grid.as_ref().unwrap()[0][0],
            "O_SYNC-on write"
        );
    }
}
