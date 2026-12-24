use std::collections::HashSet;

use oximd_core::{
    BlockRole, StructuredBlockRecord, StructuredLineRecord, StructuredPageRecord,
    StructuredSpanRecord, bbox_union,
};
use oximd_markdown::{HYPHENS, Vocabulary, hyphen_hangs_before};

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

fn join_cell_breaks(text: &str, vocabulary: &Vocabulary) -> String {
    let mut lines = text.split('\n');
    let mut out = lines.next().unwrap_or_default().to_string();
    for line in lines {
        match vocabulary.cut_word(&out, line) {
            Some(cut) => {
                attach_tail(&mut out, "", cut.keeps_hyphen);
                out.push_str(line.trim_start());
            }
            None if ends_with_attached_hyphen(&out) && !hyphen_hangs_before(line) => {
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
            if let Some(cut) =
                vocabulary.cut_word(&block.lines[index - 1].text, &block.lines[index].text)
            {
                let lines_before = block.lines.len();
                if move_word_end_up(block, index, &cut.rest, cut.keeps_hyphen) {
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
    (piece.size - next.size).abs() <= SAME_SIZE_TOLERANCE
        && (piece.bold, piece.italic, piece.is_monospace)
            == (next.bold, next.italic, next.is_monospace)
}

fn end_last_word(spans: &mut Vec<StructuredSpanRecord>, pieces: &[StructuredSpanRecord]) {
    let mut runs = pieces.chunk_by(is_set_alike);
    let (Some(last), Some(word)) = (spans.last_mut(), runs.next()) else {
        return;
    };
    last.text
        .extend(word.iter().map(|piece| piece.text.as_str()));
    let shift = last
        .bbox
        .zip(word.last().and_then(|piece| piece.bbox))
        .map(|(line, next)| (line.2 - next.2, line.3 - next.3));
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
    let Some(hyphen_at) = previous
        .spans
        .iter()
        .rposition(|span| !span.text.trim().is_empty())
        .filter(|&at| previous.spans[at].text.trim_end().ends_with(HYPHENS))
    else {
        return false;
    };
    let Some(word_end) = take_word_from(current, token) else {
        return false;
    };

    previous.spans.truncate(hyphen_at + 1);
    attach_tail(&mut previous.spans[hyphen_at].text, "", keep);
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
        .flat_map(|block| block.lines.iter().flat_map(|line| &line.spans))
        .filter(|span| span.is_monospace)
        .flat_map(|span| span.text.split(|ch: char| !is_identifier_char(ch)))
        .filter(|token| !token.is_empty())
        .map(str::to_string)
        .collect();
    let mut joined = 0;
    for block in pages
        .iter_mut()
        .flatten()
        .filter(|block| holds_words(block) && block.table_grid.is_none())
    {
        let mut index = 1;
        while index < block.lines.len() {
            let token = split_identifier_tail(&block.lines[index - 1], &block.lines[index])
                .filter(|split| identifiers.contains(&format!("{}{}", split.head, split.tail)))
                .map(|split| split.token);
            if let Some(token) = token {
                let lines_before = block.lines.len();
                if move_code_end_up(block, index, &token) {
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

struct IdentifierSplit {
    head: String,
    tail: String,
    token: String,
}

fn split_identifier_tail(
    previous: &StructuredLineRecord,
    current: &StructuredLineRecord,
) -> Option<IdentifierSplit> {
    let last = previous
        .spans
        .iter()
        .rev()
        .find(|span| !span.text.trim().is_empty())?;
    let first = current
        .spans
        .iter()
        .find(|span| !span.text.trim().is_empty())?;
    if !last.is_monospace || !first.is_monospace || last.text.ends_with(char::is_whitespace) {
        return None;
    }
    let head_len: usize = last
        .text
        .chars()
        .rev()
        .take_while(|&ch| is_identifier_char(ch))
        .map(char::len_utf8)
        .sum();
    let head = &last.text[last.text.len() - head_len..];
    let token = first.text.split_whitespace().next().unwrap_or_default();
    let tail: String = token
        .chars()
        .take_while(|&ch| is_identifier_char(ch))
        .collect();
    (!head.is_empty() && !tail.is_empty()).then(|| IdentifierSplit {
        head: head.to_string(),
        tail,
        token: token.to_string(),
    })
}

fn move_code_end_up(block: &mut StructuredBlockRecord, index: usize, token: &str) -> bool {
    let aligned = block.raw_lines.len() == block.lines.len();
    let (upper, lower) = block.lines.split_at_mut(index);
    let (Some(previous), Some(current)) = (upper.last_mut(), lower.first_mut()) else {
        return false;
    };
    let Some(code_span) = previous
        .spans
        .iter_mut()
        .rev()
        .find(|span| !span.text.trim().is_empty())
    else {
        return false;
    };
    if take_word_from(current, token).is_none() {
        return false;
    }
    code_span.text.push_str(token);
    attach_tail(&mut previous.text, token, true);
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
    fn capitals_digits_and_code_are_left_alone() {
        assert_eq!(
            joined_text(vec![paragraph(&[
                "The pre-",
                "Columbian era began.",
                "UTF-",
                "8 text, sent by e-",
                "mail.",
            ])]),
            ["The pre-\nColumbian era began.\nUTF-\n8 text, sent by e-\nmail."]
        );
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
