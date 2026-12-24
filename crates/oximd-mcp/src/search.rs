use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

use oximd_core::{is_contents_title, is_index_title, plain_letters, writes_without_spaces};
use rayon::prelude::*;

use crate::document::{Block, Document, Kind, tokens_in};
use crate::pictures;
use crate::reading::MAX_BODY_BYTES;

const MAX_WORDS: usize = 32;
const MAX_PART_BYTES: usize = 12_000;
const MAX_PASSAGE_BYTES: usize = 700;
const MAX_HITS_OF_ONE_OF_MANY: usize = 2;
const TITLE_WEIGHT: f32 = 3.0;
const BM25_K1: f32 = 1.2;
const BM25_B: f32 = 0.75;
const MIN_LINES_OF_A_LIST_OF_PAGES: usize = 10;
const MIN_LETTERS_OF_A_STEM: usize = 3;
const FIRST_LETTERS: usize = 2;
const LETTERS_OF_THE_SAME_PASSAGE: usize = 120;

struct Query {
    stems: Vec<String>,
    as_written: Vec<String>,
    neighbours: Vec<(usize, usize)>,
}

struct Found {
    offset: usize,
    word: usize,
}

struct Part {
    document: usize,
    section: usize,
    range: Range<usize>,
    counts: Vec<f32>,
}

#[derive(Default)]
struct Tally {
    parts: usize,
    bytes: usize,
    parts_with: Vec<usize>,
    candidates: Vec<Part>,
}

pub(super) struct Hit {
    pub(super) path: PathBuf,
    pub(super) line: usize,
    pub(super) page: Option<usize>,
    pub(super) titles: String,
    pub(super) tokens: usize,
    pub(super) pictures: usize,
    pub(super) passage: String,
}

pub(super) struct Findings {
    pub(super) hits: Vec<Hit>,
    pub(super) nowhere: Vec<String>,
}

fn each_word<'a>(text: &'a str, mut found: impl FnMut(usize, &'a str)) {
    let mut start = None;
    let mut ideograph_before = None;
    for (at, ch) in text.char_indices().chain([(text.len(), ' ')]) {
        let is_an_ideograph = writes_without_spaces(ch) && ch.is_alphabetic();
        if is_an_ideograph || !ch.is_alphanumeric() {
            if let Some(from) = start.take() {
                found(from, &text[from..at]);
            }
        } else {
            start.get_or_insert(at);
        }
        if let Some(from) = ideograph_before.take_if(|_| is_an_ideograph) {
            found(from, &text[from..at + ch.len_utf8()]);
        }
        ideograph_before = is_an_ideograph.then_some(at);
    }
}

fn stem(word: &str) -> String {
    let mut stem = plain_letters(word);
    let mut drop_last = |is_an_ending: fn(&str) -> bool| {
        let is_long = stem.chars().nth(MIN_LETTERS_OF_A_STEM).is_some();
        (is_long && is_an_ending(&stem))
            .then(|| stem.pop())
            .is_some()
    };
    let is_a_plural = |word: &str| {
        word.ends_with('s') && !["ss", "us", "is"].iter().any(|end| word.ends_with(end))
    };
    drop_last(is_a_plural);
    drop_last(|word| word.ends_with('e'));
    drop_last(is_a_plural);
    let is_y_after_a_consonant = |word: &str| {
        let letter_before = word.chars().rev().nth(1);
        word.ends_with('y') && letter_before.is_some_and(|ch| !"aeiou".contains(ch))
    };
    if drop_last(is_y_after_a_consonant) {
        stem.push('i');
    }
    stem
}

impl Query {
    fn new(text: &str) -> Self {
        let mut stems: Vec<String> = Vec::new();
        let mut as_written = Vec::new();
        let mut neighbours = Vec::new();
        let mut before = None;
        each_word(text, |_, word| {
            let stem = stem(word);
            let at = stems.iter().position(|it| *it == stem).or_else(|| {
                let has_room = stems.len() < MAX_WORDS;
                has_room.then(|| {
                    stems.push(stem);
                    as_written.push(word.to_owned());
                    stems.len() - 1
                })
            });
            if let (Some(before), Some(at)) = (before, at)
                && !neighbours.contains(&(before, at))
            {
                neighbours.push((before, at));
            }
            before = at;
        });
        Self {
            stems,
            as_written,
            neighbours,
        }
    }

    fn position(&self, word: &str) -> Option<usize> {
        let opens_like = |stem: &String| {
            let (word, stem) = (word.as_bytes(), stem.as_bytes());
            let letters = stem.len().min(FIRST_LETTERS);
            word.get(..letters)
                .is_some_and(|first| first.eq_ignore_ascii_case(&stem[..letters]))
        };
        if word.is_ascii() && !self.stems.iter().any(opens_like) {
            return None;
        }
        let stem = stem(word);
        self.stems.iter().position(|it| *it == stem)
    }

    fn found_in(&self, text: &str) -> Vec<Found> {
        let mut found = Vec::new();
        let mut before = None;
        each_word(text, |offset, word| {
            let word = self.position(word);
            if let Some(word) = word {
                found.push(Found { offset, word });
            }
            if let (Some(before), Some(word)) = (before, word)
                && let Some(pair) = self.neighbours.iter().position(|&it| it == (before, word))
            {
                let word = self.stems.len() + pair;
                found.push(Found { offset, word });
            }
            before = word;
        });
        found
    }

    fn counts(&self, found: &[Found]) -> Vec<f32> {
        let mut counts = vec![0.0; self.stems.len() + self.neighbours.len()];
        for it in found {
            counts[it.word] += 1.0;
        }
        counts
    }
}

fn within<'a>(found: &'a [Found], range: &Range<usize>) -> &'a [Found] {
    let from = found.partition_point(|it| it.offset < range.start);
    let to = found.partition_point(|it| it.offset < range.end);
    &found[from..to.max(from)]
}

fn parts_of(document: &Document, body: Range<usize>) -> Vec<Range<usize>> {
    if body.len() <= MAX_PART_BYTES {
        return vec![body];
    }
    let mut parts: Vec<Range<usize>> = Vec::new();
    for block in document.blocks(body) {
        match parts.last_mut() {
            Some(part) if block.range.end - part.start <= MAX_PART_BYTES => {
                part.end = block.range.end;
            }
            _ => parts.push(block.range),
        }
    }
    parts
}

impl Tally {
    fn of(query: &Query, index: usize, document: &Document) -> Self {
        let found = query.found_in(document.text(document.whole()));
        let mut tally = Self {
            parts_with: vec![0; query.stems.len() + query.neighbours.len()],
            ..Self::default()
        };
        let mut empty_title_above = None;
        for (section, about) in document.sections().iter().enumerate() {
            let title = document.title_line(section);
            let body = title.end..about.own.end;
            let start = empty_title_above
                .filter(|&(level, _)| level < about.level)
                .map_or(title.start, |(_, start)| start);
            if document.is_blank(body.clone()) {
                empty_title_above = Some((about.level, start));
                continue;
            }
            empty_title_above = None;
            let in_title = query.counts(within(&found, &(start..title.end)));
            for range in parts_of(document, body) {
                tally.parts += 1;
                tally.bytes += range.len();
                let in_part = within(&found, &range);
                if in_part.is_empty() && in_title.iter().all(|&count| count == 0.0) {
                    continue;
                }
                let mut counts = query.counts(in_part);
                for (word, count) in counts.iter_mut().enumerate() {
                    *count += in_title[word] * TITLE_WEIGHT;
                    tally.parts_with[word] += usize::from(*count > 0.0);
                }
                tally.candidates.push(Part {
                    document: index,
                    section,
                    range,
                    counts,
                });
            }
        }
        tally
    }

    fn with(mut self, other: Self) -> Self {
        if self.parts_with.is_empty() {
            return other;
        }
        self.parts += other.parts;
        self.bytes += other.bytes;
        for (word, count) in other.parts_with.into_iter().enumerate() {
            self.parts_with[word] += count;
        }
        self.candidates.extend(other.candidates);
        self
    }

    fn rarities(&self) -> Vec<f32> {
        let rarity = |&holding: &usize| {
            let others = self.parts - holding;
            ((others as f32 + 0.5) / (holding as f32 + 0.5)).ln_1p()
        };
        self.parts_with.iter().map(rarity).collect()
    }

    fn score(&self, part: &Part, rarities: &[f32]) -> f32 {
        let usual_bytes = self.bytes as f32 / self.parts as f32;
        let length = 1.0 - BM25_B + BM25_B * part.range.len() as f32 / usual_bytes;
        let counted = part.counts.iter().zip(rarities);
        counted
            .map(|(count, rarity)| rarity * count * (BM25_K1 + 1.0) / (count + BM25_K1 * length))
            .sum()
    }
}

pub(super) fn search(
    paths: &[PathBuf],
    read: impl Fn(&PathBuf) -> Option<Document> + Sync,
    query: &str,
    limit: usize,
) -> Findings {
    let query = Query::new(query);
    let tally = paths
        .iter()
        .enumerate()
        .map(|(index, path)| (index, read(path)))
        .par_bridge()
        .filter_map(|(index, document)| Some(Tally::of(&query, index, &document?)))
        .reduce(Tally::default, Tally::with);
    let rarities = tally.rarities();
    let mut ranked: Vec<(f32, &Part)> = tally
        .candidates
        .iter()
        .map(|part| (tally.score(part, &rarities), part))
        .collect();
    ranked.sort_by(|(left, one), (right, other)| {
        let place = |part: &Part| (part.document, part.range.start);
        right
            .total_cmp(left)
            .then_with(|| place(one).cmp(&place(other)))
    });
    let mut documents: HashMap<usize, Option<Document>> = HashMap::new();
    let mut sections = HashSet::new();
    let mut hits_of: HashMap<usize, usize> = HashMap::new();
    let mut passages = HashSet::new();
    let mut hits = Vec::new();
    for (_, part) in ranked {
        if hits.len() == limit {
            break;
        }
        let of_this = hits_of.entry(part.document).or_default();
        let has_enough = paths.len() > 1 && *of_this == MAX_HITS_OF_ONE_OF_MANY;
        if has_enough || !sections.insert((part.document, part.section)) {
            continue;
        }
        let path = &paths[part.document];
        let document = documents.entry(part.document).or_insert_with(|| read(path));
        let Some(document) = document else {
            continue;
        };
        let titles = document.titles_above(part.section);
        let is_a_list_of_places = titles.iter().any(|title| is_index_title(title))
            || titles.last().is_some_and(|title| is_contents_title(title));
        if is_a_list_of_places || is_a_list_of_pages(document.text(part.range.clone())) {
            continue;
        }
        let hit = hit(&query, &rarities, document, part, path);
        let opening = plain_letters(&hit.passage);
        if passages.insert(
            opening
                .chars()
                .take(LETTERS_OF_THE_SAME_PASSAGE)
                .collect::<String>(),
        ) {
            *of_this += 1;
            hits.push(hit);
        }
    }
    let nowhere = query
        .as_written
        .iter()
        .zip(&tally.parts_with)
        .filter(|&(_, &parts)| parts == 0)
        .map(|(word, _)| word.clone())
        .collect();
    Findings { hits, nowhere }
}

fn is_a_list_of_pages(text: &str) -> bool {
    let is_an_entry =
        |line: &&str| line.ends_with(|ch: char| ch.is_ascii_digit()) && !line.starts_with('|');
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let entries = lines
        .iter()
        .copied()
        .filter(|line| is_an_entry(line))
        .count();
    entries >= MIN_LINES_OF_A_LIST_OF_PAGES && entries * 2 > lines.len()
}

fn hit(query: &Query, rarities: &[f32], document: &Document, part: &Part, path: &Path) -> Hit {
    let own = document.sections()[part.section].own.clone();
    let mut start = if own.len() <= MAX_BODY_BYTES {
        own.start
    } else {
        part.range.start
    };
    let weight = |text: &str| -> f32 {
        let counts = query.counts(&query.found_in(text));
        let counted = counts.iter().zip(rarities);
        counted
            .map(|(count, rarity)| rarity * count / (count + 1.0))
            .sum()
    };
    let blocks: Vec<Block> = document
        .blocks(part.range.clone())
        .into_iter()
        .filter(|block| matches!(block.kind, Kind::Text | Kind::Table | Kind::Code))
        .collect();
    let best = heaviest(
        blocks
            .iter()
            .map(|block| weight(document.text(block.range.clone()))),
    );
    let (at, passage) = best.map_or((start, String::new()), |best| {
        let block = &blocks[best];
        let text = document.text(block.range.clone());
        let (from, passage) = shortened(text, block.kind, weight);
        (block.range.start + from, passage)
    });
    if at > start + MAX_BODY_BYTES {
        start = at;
    }
    Hit {
        path: path.to_path_buf(),
        line: document.line_at(start),
        page: document.page_at(at),
        titles: document.path(part.section),
        tokens: tokens_in(&own),
        pictures: pictures::links_in(document.text(own)).len(),
        passage,
    }
}

fn heaviest(weights: impl Iterator<Item = f32>) -> Option<usize> {
    let heavier = |one: &(usize, f32), other: &(usize, f32)| match one.1.total_cmp(&other.1) {
        Ordering::Equal => other.0.cmp(&one.0),
        order => order,
    };
    weights.enumerate().max_by(heavier).map(|(at, _)| at)
}

fn shortened(text: &str, kind: Kind, weight: impl Fn(&str) -> f32) -> (usize, String) {
    let text = text.trim_end();
    if text.len() <= MAX_PASSAGE_BYTES {
        return (0, text.to_owned());
    }
    let pieces: Vec<&str> = if text.contains('\n') {
        text.split_inclusive('\n').collect()
    } else {
        text.split_inclusive(['.', '?', '!', ';', '。', '；'])
            .collect()
    };
    let best = heaviest(pieces.iter().map(|piece| weight(piece))).unwrap_or(0);
    let (mut from, mut to) = (best, best + 1);
    let mut bytes = pieces[best].len();
    loop {
        let below = pieces
            .get(to)
            .filter(|it| bytes + it.len() <= MAX_PASSAGE_BYTES);
        if let Some(piece) = below {
            bytes += piece.len();
            to += 1;
        }
        let above = from
            .checked_sub(1)
            .filter(|&at| bytes + pieces[at].len() <= MAX_PASSAGE_BYTES);
        if let Some(at) = above {
            bytes += pieces[at].len();
            from = at;
        }
        if below.is_none() && above.is_none() {
            break;
        }
    }
    let kept = pieces[from..to].concat();
    let end = kept.floor_char_boundary(MAX_PASSAGE_BYTES);
    let mut passage = String::new();
    if from > 0 {
        let names_the_columns = kind == Kind::Table && from > 1;
        passage.push_str(if names_the_columns { pieces[0] } else { "… " });
    }
    passage.push_str(kept[..end].trim());
    if to < pieces.len() || end < kept.len() {
        passage.push_str(" …");
    }
    let before: usize = pieces[..from].iter().map(|piece| piece.len()).sum();
    (before, passage)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn searched(texts: &[&str], query: &str) -> Findings {
        let paths: Vec<PathBuf> = (0..texts.len()).map(|at| at.to_string().into()).collect();
        let read = |path: &PathBuf| {
            let at: usize = path.to_str()?.parse().ok()?;
            Some(Document::new(texts[at].to_owned()))
        };
        search(&paths, read, query, 5)
    }

    fn found(texts: &[&str], query: &str) -> Vec<(String, usize, String)> {
        let hits = searched(texts, query).hits.into_iter();
        hits.map(|hit| (hit.path.display().to_string(), hit.line, hit.passage))
            .collect()
    }

    #[test]
    fn words_are_found_whatever_their_case_accents_and_plural() {
        let text = "# Um\n\nAs CERCAS de mem\u{f3}ria.\n\n# Dois\n\nOutra coisa.\n";
        for query in ["cerca", "Cercas", "memoria", "MEM\u{d3}RIA"] {
            assert_eq!(
                found(&[text], query),
                [("0".into(), 1, "As CERCAS de mem\u{f3}ria.".into())],
                "{query}"
            );
        }
        assert!(found(&[text], "cercado").is_empty());
        assert_eq!(searched(&[text], "cerca Barreiras").nowhere, ["Barreiras"]);
    }

    #[test]
    fn a_word_is_found_in_the_singular_and_in_the_plural() {
        for (one, many) in [
            ("key", "keys"),
            ("row", "rows"),
            ("box", "boxes"),
            ("entry", "entries"),
            ("class", "classes"),
            ("cache", "caches"),
            ("alias", "aliases"),
            ("process", "processes"),
            ("\u{e1}rvore", "\u{e1}rvores"),
        ] {
            for (text, query) in [(one, many), (many, one)] {
                let text = format!("# T\n\nHere: {text}.\n");
                assert_eq!(found(&[&text], query).len(), 1, "{query} in {text}");
            }
        }
        let text = "# T\n\nTry the status of the bus.\n";
        for query in ["trie", "statu", "bu", "th"] {
            assert!(found(&[text], query).is_empty(), "{query}");
        }
    }

    #[test]
    fn a_text_without_spaces_is_searched_by_pairs_of_signs() {
        let text = "# \u{4e00}\n\n\u{5185}\u{5b58}\u{6a21}\u{578b}\u{5f88}\u{96be}\u{3002}\n\n# \u{4e8c}\n\n\u{6a21}\u{5f0f}\u{3002}\n";
        let hits = found(&[text], "\u{6a21}\u{578b}");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].1, 1);
    }

    #[test]
    fn a_word_in_the_title_counts_more_and_a_title_with_nothing_under_it_is_no_place() {
        let text = "# Fences\n\n# Costs\n\nFences cost little, and so do the locks here.\n\n\
                    # Fences in use\n\nPut one between two stores, as the locks here do.\n";
        let lines: Vec<usize> = found(&[text], "fences").iter().map(|hit| hit.1).collect();
        assert_eq!(lines, [7, 3]);
        let text = "# Fences\n\n## Costs\n\nThey are cheap.\n";
        assert_eq!(found(&[text], "fences")[0].1, 3);
    }

    #[test]
    fn words_that_stand_together_as_asked_count_more() {
        let apart = "# Apart\n\nThe lock and the table, a page of one, the entry of another.\n\n";
        let together = "# Together\n\nThe page table holds an entry, and another holds the lock.\n";
        for text in [format!("{apart}{together}"), format!("{together}{apart}")] {
            assert!(
                found(&[&text], "page table")[0]
                    .2
                    .starts_with("The page table")
            );
        }
    }

    #[test]
    fn a_folder_gives_two_places_of_a_document_and_a_passage_once() {
        let same = "# Note\n\nA lock is held.\n";
        let many = "# A\n\nThe lock.\n\n# B\n\nOne lock.\n\n# C\n\nTwo locks.\n";
        let documents: Vec<String> = found(&[same, many, same], "lock")
            .into_iter()
            .map(|hit| hit.0)
            .collect();
        assert_eq!(documents.iter().filter(|it| *it == "1").count(), 2);
        assert_eq!(documents.len(), 3);
        assert_eq!(found(&[many], "lock").len(), 3);
    }

    #[test]
    fn contents_and_indexes_are_not_places() {
        let entries: String = (1..30)
            .map(|page| format!("lock {page}, {page}\n\n"))
            .collect();
        let text = format!("# Index\n\n{entries}# Locks\n\nA lock is held by one thread.\n");
        let hits = found(&[&text], "lock");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].2, "A lock is held by one thread.");
        let text = "# Contents\n\nLocks\n\n## Chapter 1\n\nA lock is held.\n";
        assert_eq!(found(&[text], "lock")[0].2, "A lock is held.");
        assert_eq!(found(&[text], "lock").len(), 1);
    }

    #[test]
    fn a_long_section_is_read_from_the_part_that_fits() {
        let filler = "Nothing of note stands in this line of the text.\n\n".repeat(900);
        let text = format!("# Long\n\n{filler}The fence stands here.\n\n{filler}");
        let hits = found(&[&text], "fence");
        let line = text[..text.find("The fence").unwrap()]
            .matches('\n')
            .count()
            + 1;
        assert_eq!(hits.len(), 1);
        assert!(hits[0].1 > 1 && hits[0].1 <= line, "{} {line}", hits[0].1);
        assert_eq!(hits[0].2, "The fence stands here.");
    }

    #[test]
    fn a_long_passage_is_cut_around_the_words() {
        let filler = "Nothing of note stands in this sentence. ".repeat(40);
        let sentence = "The fence orders two stores.";
        let text = format!("# Long\n\n{filler}{sentence} {filler}\n");
        let passage = &found(&[&text], "fence")[0].2;
        assert!(passage.starts_with("\u{2026} ") && passage.ends_with(" \u{2026}"));
        assert!(
            passage.contains(sentence) && passage.len() < 720,
            "{passage}"
        );

        let rows: String = (0..90).map(|row| format!("| {row} | stands |\n")).collect();
        let table = format!("# T\n\n| Row | What |\n| - | - |\n{rows}| 90 | fence |\n{rows}");
        let passage = &found(&[&table], "fence")[0].2;
        assert!(passage.starts_with("| Row | What |\n"), "{passage}");
        assert!(passage.contains("| 90 | fence |"), "{passage}");
    }

    #[test]
    fn a_place_far_inside_a_long_table_is_read_from_its_own_row() {
        let rows: String = (5..3000)
            .map(|line| format!("| {line} | stands |\n"))
            .collect();
        let text = format!("# T\n\n| Row | What |\n| - | - |\n{rows}| 3000 | fence |\n");
        let line = found(&[&text], "fence")[0].1;
        assert!((2950..=3000).contains(&line), "{line}");
    }
}
