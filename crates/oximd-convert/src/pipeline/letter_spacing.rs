use std::ops::Range;

use oximd_core::{
    BlockRole, StructuredBlockRecord, StructuredLineRecord, StructuredPageRecord,
    StructuredSpanRecord,
};
use oximd_markdown::Vocabulary;

use super::dehyphenation::vocabulary_of;

const MIN_SPACED_LETTERS: usize = 4;
const MIN_SPACED_LETTERS_IN_A_SPACED_LINE: usize = 3;
const MAX_FRAGMENT_LETTERS: usize = 4;
const MIN_LONG_WORD_LETTERS: usize = 4;
const MIN_ALPHABETICAL_LETTERS: usize = 3;
const MAX_WORD_BYTES: usize = 40;

pub(super) fn close_up_letter_spaced_words(pages: &mut [StructuredPageRecord]) -> usize {
    if !pages.iter().flatten().any(may_hold_spaced_letters) {
        return 0;
    }
    let vocabulary = vocabulary_of(pages);
    pages
        .iter_mut()
        .flatten()
        .filter(|block| may_hold_spaced_letters(block))
        .map(|block| close_up_block(block, &vocabulary))
        .sum()
}

fn may_hold_spaced_letters(block: &StructuredBlockRecord) -> bool {
    let single_letter = |piece: &&str| {
        let mut chars = piece.chars();
        chars.next().is_some_and(char::is_alphabetic) && chars.next().is_none()
    };
    block.table_grid.is_none()
        && !matches!(
            block.role,
            Some(BlockRole::Code | BlockRole::Math | BlockRole::Table)
        )
        && block
            .raw_lines
            .iter()
            .any(|line| line.split(' ').filter(single_letter).count() + 1 >= MIN_SPACED_LETTERS)
}

fn close_up_block(block: &mut StructuredBlockRecord, vocabulary: &Vocabulary) -> usize {
    if block.raw_lines.len() != block.lines.len() || block.text != block.raw_lines.join("\n") {
        return 0;
    }
    let mut closed = 0;
    for (line, raw) in block.lines.iter_mut().zip(block.raw_lines.iter_mut()) {
        if *raw == line.text && close_up_line(line, vocabulary) {
            raw.clone_from(&line.text);
            closed += 1;
        }
    }
    if closed > 0 {
        block.text = block.raw_lines.join("\n");
    }
    closed
}

fn close_up_line(line: &mut StructuredLineRecord, vocabulary: &Vocabulary) -> bool {
    let spans_text: String = line.spans.iter().map(|span| span.text.as_str()).collect();
    if !line.spans.is_empty() && spans_text != line.text {
        return false;
    }
    let fixed = fixed_width_ranges(&line.spans);
    let gaps = closable_gaps(&line.text, vocabulary, |run| {
        !fixed
            .iter()
            .any(|range| range.start < run.end && run.start < range.end)
    });
    if gaps.is_empty() {
        return false;
    }
    for &at in gaps.iter().rev() {
        line.text.remove(at);
    }
    remove_gaps_from_spans(&mut line.spans, &gaps);
    true
}

fn qualifier<'a>(text: &'a str, at: usize, sep: &str) -> Option<(&'a str, &'a str)> {
    let delim = |c: char| !c.is_ascii_alphanumeric() && c != '_';
    let scope = text[..at].rsplit(delim).next()?;
    let member = text[at + sep.len()..].split(delim).next()?;
    let letter = |c: char| c.is_ascii_alphabetic() || c == '_';
    (scope.starts_with(letter) && member.starts_with(letter)).then_some((scope, member))
}

pub(super) fn rejoin_scanned_scopes(
    pages: &mut [StructuredPageRecord],
    signals: &[oximd_core::PageSignals],
) {
    use std::collections::{HashMap, HashSet};
    let scanned = |s: &oximd_core::PageSignals| s.text_from_ocr || s.image_coverage >= 0.9;
    let lines = || {
        pages
            .iter()
            .zip(signals)
            .filter(|(_, s)| scanned(s))
            .flat_map(|(page, _)| page)
            .flat_map(|b| &b.raw_lines)
    };
    if !lines().any(|line| line.contains(": :")) {
        return;
    }
    let mut names: HashMap<&str, HashSet<&str>> = HashMap::new();
    for text in lines() {
        for (pos, sep) in text.match_indices("::") {
            if let Some((prefix, member)) = qualifier(text, pos, sep) {
                names.entry(prefix).or_default().insert(member);
            }
        }
    }
    let mut scopes = HashSet::new();
    for text in lines() {
        for (pos, sep) in text.match_indices(": :") {
            if let Some((prefix, member)) = qualifier(text, pos, sep)
                && names
                    .get(prefix)
                    .is_some_and(|words| words.len() >= 2 && words.contains(member))
            {
                scopes.insert(prefix.to_owned());
            }
        }
    }
    if scopes.is_empty() {
        return;
    }
    for (page, _) in pages.iter_mut().zip(signals).filter(|(_, s)| scanned(s)) {
        for block in page {
            if !block.text.contains(": :")
                || block.table_grid.is_some()
                || block.raw_lines.len() != block.lines.len()
                || !block.lines_in_step()
            {
                continue;
            }
            let mut changed = false;
            for (line, raw) in block.lines.iter_mut().zip(&mut block.raw_lines) {
                if !raw.contains(": :") || raw.contains(['"', '\'', '\x60']) || line.text != *raw {
                    continue;
                }
                let gaps: Vec<_> = raw
                    .match_indices(": :")
                    .filter_map(|(pos, sep)| {
                        let (scope, _) = qualifier(raw, pos, sep)?;
                        scopes.contains(scope).then_some(pos + 1)
                    })
                    .collect();
                if gaps.is_empty()
                    || !line
                        .spans
                        .iter()
                        .flat_map(|span| span.text.bytes())
                        .eq(raw.bytes())
                {
                    continue;
                }
                for &gap in gaps.iter().rev() {
                    raw.remove(gap);
                }
                line.text.clone_from(raw);
                remove_gaps_from_spans(&mut line.spans, &gaps);
                changed = true;
            }
            if changed {
                block.text = block.raw_lines.join("\n");
            }
        }
    }
}

fn fixed_width_ranges(spans: &[StructuredSpanRecord]) -> Vec<Range<usize>> {
    let mut start = 0;
    let mut ranges = Vec::new();
    for span in spans {
        let end = start + span.text.len();
        if span.is_monospace || span.is_math {
            ranges.push(start..end);
        }
        start = end;
    }
    ranges
}

fn remove_gaps_from_spans(spans: &mut Vec<StructuredSpanRecord>, gaps: &[usize]) {
    let mut start = 0;
    for span in spans.iter_mut() {
        let end = start + span.text.len();
        for &at in gaps.iter().rev().filter(|&&at| (start..end).contains(&at)) {
            span.text.remove(at - start);
        }
        start = end;
    }
    spans.retain(|span| !span.text.is_empty());
}

struct Fragment<'a> {
    start: usize,
    piece: &'a str,
    letters: &'a str,
    opens: bool,
    closes: bool,
}

impl Fragment<'_> {
    fn end(&self) -> usize {
        self.start + self.piece.len()
    }

    fn is_single_letter(&self) -> bool {
        self.letters.chars().count() == 1
    }
}

fn fragment(start: usize, piece: &str) -> Option<Fragment<'_>> {
    let letters = piece.trim_matches(|ch: char| !ch.is_alphanumeric());
    let at = piece.find(letters)?;
    ((1..=MAX_FRAGMENT_LETTERS).contains(&letters.chars().count())
        && letters.chars().all(char::is_alphabetic))
    .then_some(Fragment {
        start,
        piece,
        letters,
        opens: at > 0,
        closes: at + letters.len() < piece.len(),
    })
}

fn runs_of_fragments(
    text: &str,
    in_prose: impl Fn(Range<usize>) -> bool,
) -> Vec<Vec<Fragment<'_>>> {
    let mut runs: Vec<Vec<Fragment>> = Vec::new();
    let mut open = false;
    let mut start = 0;
    for piece in text.split(' ') {
        let found = fragment(start, piece).filter(|found| in_prose(found.start..found.end()));
        start += piece.len() + 1;
        let Some(found) = found else {
            open = false;
            continue;
        };
        let continues = open && !found.opens;
        open = !found.closes;
        match runs.last_mut().filter(|_| continues) {
            Some(run) => run.push(found),
            None => runs.push(vec![found]),
        }
    }
    runs
}

fn closable_gaps(
    text: &str,
    vocabulary: &Vocabulary,
    in_prose: impl Fn(Range<usize>) -> bool,
) -> Vec<usize> {
    let mut gaps = Vec::new();
    let mut short_runs = Vec::new();
    for run in runs_of_fragments(text, in_prose) {
        match closable_run(&run, vocabulary) {
            Some(found) => gaps.extend(found),
            None => short_runs.push(run),
        }
    }
    if !gaps.is_empty() {
        for run in short_runs {
            let letters: String = run.iter().map(|fragment| fragment.letters).collect();
            if run.len() >= MIN_SPACED_LETTERS_IN_A_SPACED_LINE
                && run.iter().all(Fragment::is_single_letter)
                && reads_as_a_word(&letters.to_lowercase(), vocabulary)
            {
                gaps.extend(run[..run.len() - 1].iter().map(Fragment::end));
            }
        }
        gaps.sort_unstable();
    }
    gaps
}

fn closable_run(run: &[Fragment], vocabulary: &Vocabulary) -> Option<Vec<usize>> {
    let first = run.iter().position(Fragment::is_single_letter)?;
    let last = run.iter().rposition(Fragment::is_single_letter)? + 1;
    let stretch = first
        + run[first..]
            .iter()
            .take_while(|fragment| fragment.is_single_letter())
            .count();
    [
        (0, run.len()),
        (0, last),
        (first, run.len()),
        (first, last),
        (first, stretch),
    ]
    .into_iter()
    .find_map(|(from, to)| gaps_inside_words(&run[from..to], vocabulary))
}

fn gaps_inside_words(fragments: &[Fragment], vocabulary: &Vocabulary) -> Option<Vec<usize>> {
    let singles = fragments
        .iter()
        .filter(|fragment| fragment.is_single_letter())
        .count();
    let letters: Vec<char> = fragments
        .iter()
        .flat_map(|fragment| fragment.letters.chars())
        .collect();
    let set_in_capitals = letters.iter().all(|ch| ch.is_uppercase());
    if singles < MIN_SPACED_LETTERS
        || singles * 2 < fragments.len()
        || !(set_in_capitals || (singles == fragments.len() && one_case_style(&letters)))
    {
        return None;
    }
    let ends = word_ends(fragments, vocabulary)?;
    let gaps: Vec<usize> = fragments[..fragments.len() - 1]
        .iter()
        .enumerate()
        .filter(|(index, _)| !ends.contains(&(index + 1)))
        .map(|(_, fragment)| fragment.end())
        .collect();
    (!gaps.is_empty()).then_some(gaps)
}

fn one_case_style(letters: &[char]) -> bool {
    let lower = |letters: &[char]| letters.iter().all(|ch| ch.is_lowercase());
    lower(letters) || (letters[0].is_uppercase() && lower(&letters[1..]))
}

fn word_ends(fragments: &[Fragment], vocabulary: &Vocabulary) -> Option<Vec<usize>> {
    let mut best: Vec<Option<Vec<usize>>> = vec![None; fragments.len() + 1];
    best[0] = Some(Vec::new());
    for start in 0..fragments.len() {
        let Some(prefix) = best[start].clone() else {
            continue;
        };
        let mut word = String::new();
        for end in start + 1..=fragments.len() {
            word.push_str(&fragments[end - 1].letters.to_lowercase());
            if word.len() > MAX_WORD_BYTES {
                break;
            }
            let shorter = best[end]
                .as_ref()
                .is_none_or(|known| known.len() > prefix.len() + 1);
            if shorter && reads_as_a_word(&word, vocabulary) {
                best[end] = Some(prefix.iter().copied().chain([end]).collect());
            }
        }
    }
    let ends = best.pop().flatten()?;
    let mut from = 0;
    let lengths: Vec<usize> = ends
        .iter()
        .map(|&end| {
            let word = &fragments[from..end];
            from = end;
            word.iter()
                .map(|fragment| fragment.letters.chars().count())
                .sum()
        })
        .collect();
    let is_long = |length: &&usize| **length >= MIN_LONG_WORD_LETTERS;
    let in_long_words: usize = lengths.iter().filter(is_long).sum();
    let long = lengths.iter().filter(is_long).count();
    let lone = lengths.iter().filter(|&&length| length == 1).count();
    (in_long_words * 2 >= lengths.iter().sum() && lone <= long).then_some(ends)
}

fn reads_as_a_word(word: &str, vocabulary: &Vocabulary) -> bool {
    let codes: Vec<u32> = word.chars().map(u32::from).collect();
    let alphabetical = codes.len() >= MIN_ALPHABETICAL_LETTERS
        && codes.windows(2).all(|pair| pair[1] == pair[0] + 1);
    !alphabetical && vocabulary.is_word(word)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(text: &str, monospace: bool) -> StructuredSpanRecord {
        StructuredSpanRecord {
            text: text.to_string(),
            size: 10.0,
            bold: false,
            italic: false,
            is_monospace: monospace,
            is_math: false,
            bbox: None,
            tex: None,
        }
    }

    fn block(lines: &[&str]) -> StructuredBlockRecord {
        StructuredBlockRecord {
            text: lines.join("\n"),
            raw_lines: lines.iter().map(|line| line.to_string()).collect(),
            line_sizes: vec![10.0; lines.len()],
            lines: lines
                .iter()
                .map(|line| StructuredLineRecord {
                    text: line.to_string(),
                    spans: vec![span(line, false)],
                    math_kind: None,
                    math_tex: None,
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn scanned_scope_repairs_need_an_unbroken_peer() {
        let source = block(&[
            "lib::Item lib::Record",
            "lib: :Item foo: :Item lib: :Pair",
            "print(\"lib: :Pair\")",
        ]);
        let mut pages = vec![vec![source.clone()], vec![source.clone()]];
        let mut signals = [
            oximd_core::PageSignals::default(),
            oximd_core::PageSignals::default(),
        ];
        signals[0].image_coverage = 1.0;
        rejoin_scanned_scopes(&mut pages, &signals);
        assert_eq!(pages[0][0].lines[1].text, "lib::Item foo: :Item lib::Pair");
        assert_eq!(pages[0][0].lines[1].spans[0].text, pages[0][0].raw_lines[1]);
        assert_eq!(pages[0][0].lines[2].text, source.lines[2].text);
        assert_eq!(pages[1][0].text, source.text);
    }

    fn closed_up(spaced: StructuredBlockRecord, prose: &str) -> StructuredBlockRecord {
        let mut pages = vec![vec![spaced, block(&[prose])]];
        close_up_letter_spaced_words(&mut pages);
        pages[0].remove(0)
    }

    #[test]
    fn letters_spaced_apart_close_up_into_a_word_the_book_uses() {
        let label = closed_up(block(&["N O T E"]), "Take note of the reply.");

        assert_eq!(label.text, "NOTE");
        assert_eq!(label.raw_lines, ["NOTE"]);
        assert_eq!(label.lines[0].text, "NOTE");
        assert_eq!(label.lines[0].spans[0].text, "NOTE");
    }

    #[test]
    fn spaced_letters_close_up_before_the_short_words_that_follow_them() {
        let label = closed_up(
            block(&["N O T E In a white box test, it"]),
            "Take note of the reply.",
        );

        assert_eq!(label.text, "NOTE In a white box test, it");
    }

    #[test]
    fn a_spaced_title_splits_into_the_words_the_book_uses() {
        let titles = closed_up(
            block(&[
                "B R I E F C O N T E N T S",
                "H I S T O R Y A N D S T A N D A R D S",
                "N o t e",
            ]),
            "A brief note on the contents, the history and the standards.",
        );

        assert_eq!(titles.text, "BRIEF CONTENTS\nHISTORY AND STANDARDS\nNote");
    }

    #[test]
    fn single_letters_that_spell_no_word_of_the_book_stay_apart() {
        let letters = ["A B C D", "x y z w", "I I I I", "c M c M", "N O T"];
        let kept = closed_up(
            block(&letters),
            "Points A and B lie on the line, not on the curve.",
        );

        assert_eq!(kept.raw_lines, letters);
    }

    #[test]
    fn a_spaced_title_with_some_letters_set_tight_still_closes_up() {
        let titles = closed_up(
            block(&[
                "P R O G R A M E XE C U T I O N",
                "S Y S T E M V M E S S A G E Q U E U E S",
                "F I L E I / O B U F F E R I N G",
                "E X P L O I TA TION",
                "A B O U T T H E C D",
                "F U N D A M E N T A L S O F T C P / IP",
            ]),
            "The execution of a program reads a file; the system message queues do buffering. \
             The fundamentals of exploitation are about the TCP stack on the CD.",
        );

        assert_eq!(
            titles.raw_lines,
            [
                "PROGRAM EXECUTION",
                "SYSTEM V MESSAGE QUEUES",
                "FILE I / O BUFFERING",
                "EXPLOITATION",
                "ABOUT THE CD",
                "FUNDAMENTALS OF TCP / IP",
            ]
        );
    }

    #[test]
    fn a_code_word_inside_a_spaced_title_does_not_stop_it_from_closing_up() {
        let mut title = block(&["C A S T I N G T H E NULL P O I N T E R"]);
        title.lines[0].spans = vec![
            span("C A S T I N G T H E ", false),
            span("NULL", true),
            span(" P O I N T E R", false),
        ];

        let title = closed_up(title, "Casting the pointer is not portable.");

        assert_eq!(title.text, "CASTING THE NULL POINTER");
        let spans: Vec<&str> = title.lines[0]
            .spans
            .iter()
            .map(|span| span.text.as_str())
            .collect();
        assert_eq!(spans, ["CASTING THE ", "NULL", " POINTER"]);
    }

    #[test]
    fn a_word_after_a_spaced_one_does_not_stop_it_from_closing_up() {
        let title = closed_up(
            block(&["S I G N A L S IN C"]),
            "The kernel sends signals in order.",
        );

        assert_eq!(title.text, "SIGNALS IN C");
    }

    #[test]
    fn labels_in_alphabetical_order_stay_apart_even_when_the_book_joins_them() {
        let labels = ["A B C D", "A B C D E F"];
        let kept = closed_up(block(&labels), "The register ABCD holds the pair EF.");

        assert_eq!(kept.raw_lines, labels);
    }

    #[test]
    fn letters_spaced_out_in_code_stay_apart() {
        let mut spaced = block(&["say h e l l o"]);
        spaced.lines[0].spans = vec![span("say ", false), span("h e l l o", true)];

        let kept = closed_up(spaced, "The shell prints hello.");

        assert_eq!(kept.text, "say h e l l o");
    }
}
