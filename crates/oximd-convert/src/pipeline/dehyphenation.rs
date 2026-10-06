use std::collections::HashSet;

use oximd_core::{
    StructuredBlockRecord, StructuredLineRecord, StructuredPageRecord, StructuredSpanRecord,
};

const HYPHENS: [char; 3] = ['-', '\u{2010}', '\u{AD}'];
const SOFT_HYPHEN: char = '\u{AD}';
const TIED_PRONOUNS: [&str; 7] = ["se", "lo", "la", "los", "las", "lhe", "lhes"];
const MIN_TIED_PRONOUNS: usize = 3;
const COMPOUND_PARTICLES: [&str; 6] = ["of", "in", "on", "up", "to", "by"];

#[derive(Default)]
pub(super) struct Vocabulary {
    words: HashSet<String>,
    compounds: HashSet<String>,
    compound_parts: HashSet<String>,
    tied_pronouns: HashSet<String>,
}

impl Vocabulary {
    pub(super) fn of(pages: &[StructuredPageRecord]) -> Self {
        let mut vocabulary = Self::default();
        let mut after_break = false;
        for block in pages.iter().flatten().filter(|block| holds_words(block)) {
            for line in &block.lines {
                let tokens: Vec<&str> = line.text.split_whitespace().collect();
                let ends_in_break = line.text.trim_end().ends_with(HYPHENS);
                let last = tokens.len().saturating_sub(1);
                for (index, token) in tokens.iter().enumerate() {
                    if (index == 0 && after_break) || (index == last && ends_in_break) {
                        continue;
                    }
                    vocabulary.add(token.trim_matches(|ch: char| !ch.is_alphanumeric()));
                }
                after_break = ends_in_break;
            }
        }
        vocabulary
    }

    fn add(&mut self, token: &str) {
        let camel_case = token
            .chars()
            .zip(token.chars().skip(1))
            .any(|(left, right)| left.is_lowercase() && right.is_uppercase());
        if camel_case || token.is_empty() {
            return;
        }
        if token.chars().all(char::is_alphabetic) {
            self.words.insert(token.to_lowercase());
            return;
        }
        let parts: Vec<String> = token.split(HYPHENS).map(str::to_lowercase).collect();
        let all_words = parts
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(char::is_alphabetic));
        if parts.len() < 2 || !all_words {
            return;
        }
        if let [verb, pronoun] = parts.as_slice() {
            if TIED_PRONOUNS.contains(&pronoun.as_str()) && verb.chars().count() >= 2 {
                self.tied_pronouns.insert(format!("{verb}-{pronoun}"));
            }
        }
        for pair in parts.windows(2) {
            self.compounds.insert(format!("{}-{}", pair[0], pair[1]));
        }
        self.compound_parts.extend(parts);
    }

    pub(super) fn is_word(&self, word: &str) -> bool {
        self.words.contains(word) || self.compound_parts.contains(word)
    }

    fn join_breaks(&self, text: &str) -> String {
        let mut lines = text.split('\n');
        let mut out = lines.next().unwrap_or_default().to_string();
        for line in lines {
            match line_end_break(&out, line) {
                Some(found) => {
                    let keep = self.keeps_hyphen(&found);
                    attach_tail(&mut out, "", keep);
                    out.push_str(line.trim_start());
                }
                None if ends_with_attached_hyphen(&out) => out.push_str(line.trim_start()),
                None => {
                    out.push('\n');
                    out.push_str(line);
                }
            }
        }
        out
    }

    fn keeps_hyphen(&self, found: &Break) -> bool {
        let (head, tail) = (found.head.to_lowercase(), found.tail.to_lowercase());
        if found.soft || self.words.contains(&format!("{head}{tail}")) {
            return false;
        }
        if self.compounds.contains(&format!("{head}-{tail}")) {
            return true;
        }
        let acronym = found.head.chars().count() >= 2 && found.head.chars().all(char::is_uppercase);
        let tail_word = (tail.chars().count() >= 3 && self.is_word(&tail))
            || COMPOUND_PARTICLES.contains(&tail.as_str());
        let both_words = self.is_word(&head) && tail_word;
        acronym
            || (both_words && (found.chained || head.chars().count() >= 3))
            || self.ties_a_pronoun(&head, &tail)
    }

    fn ties_a_pronoun(&self, head: &str, tail: &str) -> bool {
        let stressed_end = head.ends_with(['á', 'é', 'ê', 'í', 'ô']) && tail.starts_with('l');
        let known_verb = head.chars().count() >= 3 && self.words.contains(head);
        self.tied_pronouns.len() >= MIN_TIED_PRONOUNS
            && TIED_PRONOUNS.contains(&tail)
            && (stressed_end || known_verb)
    }
}

fn holds_words(block: &StructuredBlockRecord) -> bool {
    !matches!(block.semantic_role.as_deref(), Some("code" | "math"))
}

struct Break {
    head: String,
    tail: String,
    token: String,
    soft: bool,
    chained: bool,
}

fn ends_with_attached_hyphen(text: &str) -> bool {
    let mut chars = text.chars().rev();
    chars.next().is_some_and(|ch| HYPHENS.contains(&ch))
        && chars.next().is_some_and(|ch| !ch.is_whitespace())
}

fn line_end_break(line: &str, next: &str) -> Option<Break> {
    let line = line.trim_end();
    let hyphen = line.chars().next_back().filter(|ch| HYPHENS.contains(ch))?;
    let word = line[..line.len() - hyphen.len_utf8()]
        .rsplit(char::is_whitespace)
        .next()
        .unwrap_or_default()
        .trim_start_matches(|ch: char| !ch.is_alphanumeric());
    if !word
        .chars()
        .all(|ch| ch.is_alphabetic() || HYPHENS.contains(&ch))
    {
        return None;
    }
    let head = word.rsplit(HYPHENS).next().unwrap_or_default();
    let token = next.split_whitespace().next().unwrap_or_default();
    let tail: String = token.chars().take_while(|ch| ch.is_alphabetic()).collect();
    (head.chars().count() >= 2 && tail.chars().next().is_some_and(char::is_lowercase)).then(|| {
        Break {
            head: head.to_string(),
            tail,
            token: token.to_string(),
            soft: hyphen == SOFT_HYPHEN,
            chained: head.len() < word.len(),
        }
    })
}

pub(super) fn join_line_end_hyphens(pages: &mut [StructuredPageRecord]) -> usize {
    let vocabulary = Vocabulary::of(pages);
    let mut joined = 0;
    for block in pages
        .iter_mut()
        .flatten()
        .filter(|block| holds_words(block))
    {
        if let Some(grid) = block.table_grid.as_mut() {
            for cell in grid.iter_mut().flatten() {
                *cell = vocabulary.join_breaks(cell);
            }
            continue;
        }
        if block.semantic_role.as_deref() == Some("table") {
            continue;
        }
        let mut index = 1;
        while index < block.lines.len() {
            if let Some(found) =
                line_end_break(&block.lines[index - 1].text, &block.lines[index].text)
            {
                let keep = vocabulary.keeps_hyphen(&found);
                let lines_before = block.lines.len();
                if move_word_end_up(block, index, &found.token, keep) {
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

fn drop_leading_word_from_spans(spans: &mut Vec<StructuredSpanRecord>, word: &str) -> bool {
    let joined: String = spans.iter().map(|span| span.text.as_str()).collect();
    let leading = joined.len() - joined.trim_start().len();
    let Some(after) = joined[leading..].strip_prefix(word) else {
        return false;
    };
    let mut skip = joined.len() - after.trim_start().len();
    for span in spans.iter_mut() {
        let cut = skip.min(span.text.len());
        span.text.drain(..cut);
        skip -= cut;
        if skip == 0 {
            break;
        }
    }
    spans.retain(|span| !span.text.is_empty());
    true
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
    let Some(hyphen_span) = previous
        .spans
        .iter_mut()
        .rev()
        .find(|span| !span.text.trim().is_empty())
        .filter(|span| span.text.trim_end().ends_with(HYPHENS))
    else {
        return false;
    };
    let mut rest = current.text.clone();
    if !drop_leading_word(&mut rest, token)
        || !drop_leading_word_from_spans(&mut current.spans, token)
    {
        return false;
    }

    attach_tail(&mut hyphen_span.text, token, keep);
    attach_tail(&mut previous.text, token, keep);
    current.text = rest;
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
    let mut rest = current.text.clone();
    if !drop_leading_word(&mut rest, token)
        || !drop_leading_word_from_spans(&mut current.spans, token)
    {
        return false;
    }
    code_span.text.push_str(token);
    attach_tail(&mut previous.text, token, true);
    current.text = rest;
    settle_lines(block, index, aligned);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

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
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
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

    fn block_of(lines: Vec<StructuredLineRecord>, role: Option<&str>) -> StructuredBlockRecord {
        let raw_lines: Vec<String> = lines.iter().map(|line| line.text.clone()).collect();
        StructuredBlockRecord {
            text: raw_lines.join("\n"),
            line_sizes: vec![10.0; lines.len()],
            raw_lines,
            lines,
            semantic_role: role.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn an_identifier_split_at_the_line_end_is_joined_when_the_book_spells_it_whole() {
        let listing = block_of(
            vec![mixed_line(vec![code_span("go printSum(&a, &b)")])],
            Some("code"),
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
            Some("code"),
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
        code.semantic_role = Some("code".to_string());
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
