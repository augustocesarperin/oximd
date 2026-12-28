use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::io;
use std::ops::Range;
use std::rc::Rc;

use oximd_core::{is_contents_title, is_index_title, plain_letters};

use crate::document::{Block, Document, Kind, tokens_in};
use crate::index::{Found, Index, Part, Text, Version};
use crate::pictures;
use crate::reading::MAX_BODY_BYTES;
use crate::words::{each_word, stem};

const MAX_WORDS: usize = 32;
const MAX_PASSAGE_BYTES: usize = 700;
const MIN_LIKENESS_OF_A_WORK: f32 = 0.2;
const MIN_LIKENESS_OF_A_COPY: f32 = 0.6;
const WEIGHT_OF_THE_NEXT_OF_A_WORK: f32 = 0.8;
const WEIGHT_OF_A_WORSE_COPY: f32 = 0.8;
const TITLE_WEIGHT: f32 = 3.0;
const BM25_K1: f32 = 1.2;
const BM25_B: f32 = 0.75;
const MIN_LINES_OF_A_LIST_OF_PAGES: usize = 10;
const FIRST_LETTERS: usize = 2;
const WORDS_IN_A_ROW: usize = 3;
const MIN_REPEATED: f32 = 0.6;

struct Query {
    stems: Vec<String>,
    as_written: Vec<String>,
    neighbours: Vec<(usize, usize)>,
}

struct Candidate<'a> {
    text: usize,
    part: &'a Part,
    counts: Vec<f32>,
}

struct Tally<'a> {
    index: &'a Index,
    parts: usize,
    parts_with: Vec<usize>,
    candidates: Vec<Candidate<'a>>,
}

pub(super) struct Hit {
    pub(super) name: String,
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
        let mut place = 0;
        each_word(text, |_, word| {
            found.extend(self.position(word).map(|word| Found { place, word }));
            place += 1;
        });
        self.with_neighbours(found)
    }

    fn with_neighbours(&self, mut found: Vec<Found>) -> Vec<Found> {
        for at in 1..found.len() {
            let (before, it) = (found[at - 1], found[at]);
            let pair = self
                .neighbours
                .iter()
                .position(|&pair| pair == (before.word, it.word));
            if let Some(pair) = pair.filter(|_| before.place + 1 == it.place) {
                let word = self.stems.len() + pair;
                found.push(Found { word, ..it });
            }
        }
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

fn within<'a>(found: &'a [Found], words: &Range<usize>) -> &'a [Found] {
    let from = found.partition_point(|it| it.place < words.start);
    let to = found.partition_point(|it| it.place < words.end);
    &found[from..to.max(from)]
}

impl<'a> Tally<'a> {
    fn of(query: &Query, index: &'a Index) -> io::Result<Self> {
        let candidates = index.in_each_text_with(&query.stems, |number, text, found| {
            let mut found = query.with_neighbours(found);
            found.sort_by_key(|it| it.place);
            let parts = text.parts.iter().filter_map(|part| {
                let in_part = within(&found, &part.words);
                let in_title = within(&found, &part.title_words);
                (!in_part.is_empty() || !in_title.is_empty()).then(|| {
                    let mut counts = query.counts(in_part);
                    for (count, in_title) in counts.iter_mut().zip(query.counts(in_title)) {
                        *count += in_title * TITLE_WEIGHT;
                    }
                    Candidate {
                        text: number,
                        part,
                        counts,
                    }
                })
            });
            parts.collect()
        })?;
        let mut parts_with = vec![0; query.stems.len() + query.neighbours.len()];
        for candidate in &candidates {
            for (with, &count) in parts_with.iter_mut().zip(&candidate.counts) {
                *with += usize::from(count > 0.0);
            }
        }
        Ok(Self {
            index,
            parts: index.texts().iter().map(|text| text.parts.len()).sum(),
            parts_with,
            candidates,
        })
    }

    fn rarities(&self) -> Vec<f32> {
        let rarity = |&holding: &usize| {
            let others = self.parts - holding;
            ((others as f32 + 0.5) / (holding as f32 + 0.5)).ln_1p()
        };
        self.parts_with.iter().map(rarity).collect()
    }

    fn scores(&self, rarities: &[f32]) -> Vec<f32> {
        let texts = self.index.texts();
        let parts = texts.iter().flat_map(|text| &text.parts);
        let bytes_of_parts: usize = parts.map(|part| part.range.len()).sum();
        let bytes_of_texts: usize = texts.iter().map(|text| text.length).sum();
        let usual_part = bytes_of_parts as f32 / self.parts as f32;
        let usual_text = bytes_of_texts as f32 / texts.len() as f32;
        let mut scores = Vec::with_capacity(self.candidates.len());
        for candidates in self
            .candidates
            .chunk_by(|one, other| one.text == other.text)
        {
            let mut counts = vec![0.0; rarities.len()];
            for candidate in candidates {
                for (count, in_part) in counts.iter_mut().zip(&candidate.counts) {
                    *count += in_part;
                }
            }
            let length = texts[candidates[0].text].length as f32 / usual_text;
            let of_the_text = score(&counts, rarities, length);
            scores.extend(candidates.iter().map(|Candidate { part, counts, .. }| {
                of_the_text + score(counts, rarities, part.range.len() as f32 / usual_part)
            }));
        }
        scores
    }
}

fn score(counts: &[f32], rarities: &[f32], length: f32) -> f32 {
    let length = 1.0 - BM25_B + BM25_B * length;
    let counted = counts.iter().zip(rarities);
    counted
        .map(|(count, rarity)| rarity * count * (BM25_K1 + 1.0) / (count + BM25_K1 * length))
        .sum()
}

struct Works<'a> {
    texts: &'a [Text],
    shown: Vec<usize>,
    weights: HashMap<usize, (f32, usize)>,
}

pub(super) fn is_a_copy(text: &Text, other: &Text) -> bool {
    text.sketch.likeness(&other.sketch) >= MIN_LIKENESS_OF_A_COPY
}

impl Works<'_> {
    fn has_a_better_copy(&self, text: usize) -> bool {
        let this = &self.texts[text];
        self.texts
            .iter()
            .any(|other| other.titles() > 2 * this.titles() && is_a_copy(this, other))
    }

    fn weight(&mut self, text: usize) -> f32 {
        if self.texts.len() == 1 {
            return 1.0;
        }
        let (mut weight, compared) = self.weights.get(&text).copied().unwrap_or_else(|| {
            let is_worse = self.has_a_better_copy(text);
            let weight = if is_worse {
                WEIGHT_OF_A_WORSE_COPY
            } else {
                1.0
            };
            (weight, 0)
        });
        for &shown in &self.shown[compared..] {
            let likeness = self.texts[shown].sketch.likeness(&self.texts[text].sketch);
            if shown == text || likeness >= MIN_LIKENESS_OF_A_WORK {
                weight *= WEIGHT_OF_THE_NEXT_OF_A_WORK;
            }
        }
        self.weights.insert(text, (weight, self.shown.len()));
        weight
    }
}

fn rows_of_words(passage: &str) -> HashSet<String> {
    let mut words = Vec::new();
    each_word(passage, |_, word| words.push(plain_letters(word)));
    let row = words.len().clamp(1, WORDS_IN_A_ROW);
    words.windows(row).map(|words| words.join(" ")).collect()
}

fn repeats(shown: &HashSet<String>, passage: &HashSet<String>) -> bool {
    let fewest = shown.len().min(passage.len());
    let repeated = shown.intersection(passage).count();
    fewest > 0 && repeated as f32 >= fewest as f32 * MIN_REPEATED
}

pub(super) fn search(
    index: &Index,
    read: impl Fn(&Version) -> Option<Rc<Document>>,
    query: &str,
    limit: usize,
) -> io::Result<Findings> {
    let query = Query::new(query);
    let tally = Tally::of(&query, index)?;
    let rarities = tally.rarities();
    let scores = tally.scores(&rarities);
    let mut queue: BinaryHeap<(u32, Reverse<usize>)> = scores
        .iter()
        .enumerate()
        .map(|(at, score)| (score.to_bits(), Reverse(at)))
        .collect();
    let mut works = Works {
        texts: index.texts(),
        shown: Vec::new(),
        weights: HashMap::new(),
    };
    let mut documents = HashMap::new();
    let mut sections = HashSet::new();
    let mut passages: Vec<HashSet<String>> = Vec::new();
    let mut hits = Vec::new();
    while hits.len() < limit
        && let Some((score, Reverse(at))) = queue.pop()
    {
        let Candidate { text, part, .. } = &tally.candidates[at];
        let now = (scores[at] * works.weight(*text)).to_bits();
        if now < score {
            queue.push((now, Reverse(at)));
            continue;
        }
        let document = documents.entry(*text).or_insert_with(|| {
            let text = &index.texts()[*text];
            read(&text.version).filter(|document| text.is_of(document))
        });
        let Some(document) = document else {
            continue;
        };
        if !sections.insert((*text, part.section)) {
            continue;
        }
        let titles = document.titles_above(part.section);
        let is_a_list_of_places = titles.iter().any(|title| is_index_title(title))
            || titles.last().is_some_and(|title| is_contents_title(title));
        if is_a_list_of_places || is_a_list_of_pages(document.text(part.range.clone())) {
            continue;
        }
        let name = &index.texts()[*text].version.name;
        let hit = hit(&query, &rarities, document, name, part);
        let rows = rows_of_words(&hit.passage);
        if passages.iter().any(|shown| repeats(shown, &rows)) {
            continue;
        }
        passages.push(rows);
        works.shown.push(*text);
        hits.push(hit);
    }
    let nowhere = query
        .as_written
        .iter()
        .zip(&tally.parts_with)
        .filter(|&(_, &parts)| parts == 0)
        .map(|(word, _)| word.clone())
        .collect();
    Ok(Findings { hits, nowhere })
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

fn hit(query: &Query, rarities: &[f32], document: &Document, name: &str, part: &Part) -> Hit {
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
        name: name.to_owned(),
        line: document.line_at(start),
        page: document.page_at(at),
        titles: document.path(part.section),
        tokens: tokens_in(&own),
        pictures: pictures::links_in(document.text(own)).len(),
        passage,
    }
}

pub(super) fn passage_with(
    words: &str,
    document: &Document,
    within: Range<usize>,
) -> (usize, String) {
    let query = Query::new(words);
    let weight = |text: &str| -> f32 {
        let counts = query.counts(&query.found_in(text));
        counts.iter().map(|count| count.min(1.0)).sum()
    };
    let [first, last] = [within.start, within.end]
        .map(|at| document.sections()[document.section_at(at)].own.clone());
    let mut blocks = document.blocks(first.start..last.end);
    blocks.retain(|block| block.range.start <= within.end && block.range.end > within.start);
    let texts = || {
        blocks
            .iter()
            .map(|block| document.text(block.range.clone()))
    };
    let Some(best) = heaviest(texts().map(weight)) else {
        return (within.start, String::new());
    };
    let block = &blocks[best];
    let text = document.text(block.range.clone());
    let (from, passage) = shortened(text, block.kind, weight);
    (block.range.start + from, passage)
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
        let named = |at: usize| Version {
            name: format!("{at:03}"),
            ..Version::default()
        };
        let indexes: Vec<Index> = texts
            .iter()
            .enumerate()
            .map(|(at, text)| Index::of(named(at), &Document::new((*text).to_owned())))
            .collect();
        let index = Index::merged(&indexes, |_| true).unwrap();
        let read = |version: &Version| {
            let at: usize = version.name.parse().ok()?;
            Some(Rc::new(Document::new(texts[at].to_owned())))
        };
        search(&index, read, query, 5).unwrap()
    }

    fn found(texts: &[&str], query: &str) -> Vec<(usize, usize, String)> {
        let hits = searched(texts, query).hits.into_iter();
        hits.map(|hit| (hit.name.parse().unwrap(), hit.line, hit.passage))
            .collect()
    }

    #[test]
    fn words_are_found_whatever_their_case_accents_and_plural() {
        let text = "# Um\n\nAs CERCAS de mem\u{f3}ria.\n\n# Dois\n\nOutra coisa.\n";
        for query in ["cerca", "Cercas", "memoria", "MEM\u{d3}RIA"] {
            assert_eq!(
                found(&[text], query),
                [(0, 1, "As CERCAS de mem\u{f3}ria.".into())],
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

    fn texts_in(texts: &[&str], query: &str) -> Vec<usize> {
        found(texts, query).iter().map(|hit| hit.0).collect()
    }

    #[test]
    fn a_passage_is_shown_once_and_every_place_of_a_text_can_be() {
        let same = "# Note\n\nA lock is held.\n";
        let many = "# A\n\nThe lock.\n\n# B\n\nOne lock.\n\n# C\n\nTwo locks.\n";
        let mut texts = texts_in(&[same, many, same], "lock");
        texts.sort_unstable();
        assert_eq!(texts, [0, 1, 1, 1]);
        assert_eq!(found(&[many], "lock").len(), 3);
    }

    #[test]
    fn a_place_with_no_passage_repeats_nothing() {
        let text = "# Locks\n\nA lock is held.\n\n# One lock\n\n![](lock.png)\n";
        let mut lines: Vec<usize> = found(&[text], "lock").iter().map(|hit| hit.1).collect();
        lines.sort_unstable();
        assert_eq!(lines, [1, 5]);
    }

    #[test]
    fn a_text_about_the_words_comes_before_one_that_names_them_once() {
        let filler = "Nothing of note stands in this line of the text.\n\n".repeat(20);
        let names = format!("# Doors\n\nA lock is held.\n\n# More\n\n{filler}");
        let about = format!(
            "# Doors\n\nA lock is held.\n\n# Keys\n\nEach lock has one.\n\n\
             # Rust\n\nIt eats a lock.\n\n# More\n\n{filler}"
        );
        assert_eq!(texts_in(&[&names, &about], "lock")[0], 1);
    }

    #[test]
    fn the_next_place_of_a_work_gives_way_to_another_work() {
        let two = "# A\n\nA lock is held.\n\n# B\n\nThe lock was lost.\n";
        let one = "# C\n\nEvery lock has keys.\n\n# D\n\nNo word of it here.\n";
        assert_eq!(texts_in(&[two, one], "lock"), [0, 1, 0]);
    }

    #[test]
    fn of_two_copies_the_one_with_titles_is_shown() {
        let words: Vec<String> = (0..400).map(|at| format!("word{at}")).collect();
        let chapter = |at: usize| words[at * 40..(at + 1) * 40].join(" ");
        let bare: String = (0..10).map(|at| format!("{}\n\n", chapter(at))).collect();
        let titled: String = (0..10)
            .map(|at| format!("# Part {at}\n\n{}\n\n", chapter(at)))
            .collect();
        let hits = found(&[&bare, &titled], "word81 word82");
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].0, hits[0].1), (1, 9));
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
