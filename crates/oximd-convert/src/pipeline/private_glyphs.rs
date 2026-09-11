use std::collections::{HashMap, HashSet};

use oximd_core::StructuredPageRecord;

const LIGATURES: [&str; 20] = [
    "ff", "fi", "fl", "ffi", "ffl", "ft", "fft", "tt", "Th", "st", "ct", "fb", "fh", "fj", "fk",
    "ffb", "ffh", "ffj", "ffk", "ck",
];
const SHIFTED_ALPHABETS: [(char, u32); 2] = [('A', 26), ('0', 10)];
const MIN_WORDS_EXPLAINED: usize = 3;

fn is_private_use(ch: char) -> bool {
    ('\u{e000}'..='\u{f8ff}').contains(&ch)
}

#[derive(Default)]
struct GlyphEvidence {
    vocabulary: HashSet<String>,
    words_by_glyph: HashMap<char, HashSet<String>>,
    private_runs: HashSet<String>,
}

impl GlyphEvidence {
    fn of(pages: &[StructuredPageRecord]) -> Self {
        let mut evidence = Self::default();
        let lines = pages
            .iter()
            .flatten()
            .flat_map(|block| block.lines.iter().map(|line| line.text.as_str()));
        for text in lines {
            for token in text.split(|ch: char| !(ch.is_alphanumeric() || is_private_use(ch))) {
                evidence.add(token);
            }
        }
        evidence
    }

    fn add(&mut self, token: &str) {
        if token.is_empty() {
            return;
        }
        if !token.chars().any(is_private_use) {
            self.vocabulary.insert(token.to_lowercase());
            return;
        }
        if token.chars().all(is_private_use) {
            self.private_runs.insert(token.to_string());
            return;
        }
        if token.chars().any(char::is_alphabetic) {
            for glyph in token.chars().filter(|ch| is_private_use(*ch)) {
                self.words_by_glyph
                    .entry(glyph)
                    .or_default()
                    .insert(token.to_string());
            }
        }
    }

    fn knows(&self, word: &str) -> bool {
        self.vocabulary.contains(&word.to_lowercase())
    }

    fn decoding(&self) -> HashMap<char, String> {
        let mut decoded: HashMap<char, String> = self
            .words_by_glyph
            .iter()
            .filter_map(|(glyph, words)| {
                self.best_ligature(*glyph, words)
                    .map(|ligature| (*glyph, ligature.to_string()))
            })
            .collect();
        for (first, len) in SHIFTED_ALPHABETS {
            let open_runs: Vec<&String> = self
                .private_runs
                .iter()
                .filter(|run| !run.chars().any(|glyph| decoded.contains_key(&glyph)))
                .collect();
            let Some(offset) = self.best_shift(&open_runs, first, len) else {
                continue;
            };
            for glyph in open_runs.iter().flat_map(|run| run.chars()) {
                if let Some(ch) = shift(glyph, offset, first, len) {
                    decoded.entry(glyph).or_insert_with(|| ch.to_string());
                }
            }
        }
        decoded
    }

    fn best_ligature(&self, glyph: char, words: &HashSet<String>) -> Option<&'static str> {
        let scored = LIGATURES.iter().map(|ligature| {
            let explained = words
                .iter()
                .filter(|word| self.knows(&word.replace(glyph, ligature)))
                .count();
            (explained, *ligature)
        });
        clear_winner(scored)
    }

    fn best_shift(&self, runs: &[&String], first: char, len: u32) -> Option<u32> {
        let offsets: HashSet<u32> = runs
            .iter()
            .flat_map(|run| run.chars())
            .flat_map(|glyph| {
                (0..len).filter_map(move |k| (glyph as u32).checked_sub(first as u32 + k))
            })
            .collect();
        let scored = offsets.into_iter().map(|offset| {
            let explained = runs
                .iter()
                .filter(|run| run.chars().count() >= 2)
                .filter_map(|run| {
                    run.chars()
                        .map(|glyph| shift(glyph, offset, first, len))
                        .collect::<Option<String>>()
                })
                .filter(|word| self.knows(word))
                .count();
            (explained, offset)
        });
        clear_winner(scored)
    }
}

fn shift(glyph: char, offset: u32, first: char, len: u32) -> Option<char> {
    let position = (glyph as u32)
        .checked_sub(offset)?
        .checked_sub(first as u32)?;
    (position < len)
        .then(|| char::from_u32(first as u32 + position))
        .flatten()
}

fn clear_winner<T: Ord + Copy>(scored: impl Iterator<Item = (usize, T)>) -> Option<T> {
    let mut scored: Vec<(usize, T)> = scored.collect();
    scored.sort_by(|left, right| right.0.cmp(&left.0).then(left.1.cmp(&right.1)));
    let (best, winner) = *scored.first()?;
    let runner_up = scored.get(1).map_or(0, |second| second.0);
    (best >= MIN_WORDS_EXPLAINED && 2 * best >= 3 * runner_up).then_some(winner)
}

pub(super) fn decode_private_use_glyphs(pages: &mut [StructuredPageRecord]) {
    let decoded = GlyphEvidence::of(pages).decoding();
    if decoded.is_empty() {
        return;
    }
    for block in pages.iter_mut().flatten() {
        decode_text(&mut block.text, &decoded);
        for line in &mut block.raw_lines {
            decode_text(line, &decoded);
        }
        for line in &mut block.lines {
            decode_text(&mut line.text, &decoded);
            for span in &mut line.spans {
                decode_text(&mut span.text, &decoded);
            }
        }
        if let Some(grid) = block.table_grid.as_mut() {
            for cell in grid.iter_mut().flatten() {
                decode_text(cell, &decoded);
            }
        }
    }
}

fn decode_text(text: &mut String, decoded: &HashMap<char, String>) {
    if !text.chars().any(|ch| decoded.contains_key(&ch)) {
        return;
    }
    let mut out = String::with_capacity(text.len() + 8);
    for ch in text.chars() {
        match decoded.get(&ch) {
            Some(letters) => out.push_str(letters),
            None => out.push(ch),
        }
    }
    *text = out;
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_core::{StructuredBlockRecord, StructuredLineRecord, StructuredSpanRecord};

    fn paragraph(text: &str) -> StructuredBlockRecord {
        StructuredBlockRecord {
            index: 0,
            text: text.to_string(),
            raw_lines: vec![text.to_string()],
            line_sizes: vec![10.0],
            lines: vec![StructuredLineRecord {
                text: text.to_string(),
                spans: vec![StructuredSpanRecord {
                    text: text.to_string(),
                    size: 10.0,
                    bold: false,
                    italic: false,
                    is_monospace: false,
                    is_math: false,
                    bbox: None,
                }],
                math_kind: None,
                math_tex: None,
            }],
            bbox: None,
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        }
    }

    fn shifted(text: &str, offset: u32) -> String {
        text.chars()
            .map(|ch| char::from_u32(ch as u32 + offset).unwrap())
            .collect()
    }

    fn decoded(blocks: &[&str]) -> String {
        let mut pages = vec![blocks.iter().map(|text| paragraph(text)).collect()];
        decode_private_use_glyphs(&mut pages);
        let block = &pages[0][blocks.len() - 1];
        assert_eq!(block.raw_lines, std::slice::from_ref(&block.text));
        assert_eq!(block.lines[0].text, block.text);
        assert_eq!(block.lines[0].spans[0].text, block.text);
        block.text.clone()
    }

    #[test]
    fn a_private_ligature_glyph_is_read_as_the_letters_that_make_known_words() {
        let text = decoded(&[
            "A better letter was written in the pattern.",
            "The be\u{e03c}er le\u{e03c}er was wri\u{e03c}en as a pa\u{e03c}ern.",
        ]);
        assert_eq!(text, "The better letter was written as a pattern.");
    }

    #[test]
    fn private_small_capitals_and_figures_are_read_as_a_shifted_alphabet() {
        let caps = |word| shifted(word, 0xe010);
        let figures = |number| shifted(number, 0xe0e8);
        let last = format!(
            "The {} and {} files from {} hold {} and {} rows.",
            caps("HTML"),
            caps("PDF"),
            caps("MIT"),
            figures("206"),
            figures("40")
        );
        let text = decoded(&[
            "Write html, pdf or mit notes with 206 lines and 40 rows, 12 of them new.",
            &format!("A {} copy has {} lines.", caps("PDF"), figures("12")),
            &last,
        ]);
        assert_eq!(
            text,
            "The HTML and PDF files from MIT hold 206 and 40 rows."
        );
    }

    #[test]
    fn a_glyph_that_explains_too_few_words_is_left_alone() {
        let text = decoded(&[
            "A better letter.",
            "Press \u{f05a} or the be\u{e03c}er key.",
        ]);
        assert_eq!(text, "Press \u{f05a} or the be\u{e03c}er key.");
    }
}
