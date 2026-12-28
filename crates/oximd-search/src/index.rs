use std::cell::RefCell;
use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BinaryHeap, HashMap};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::Path;

use rayon::prelude::*;

use crate::document::Document;
use crate::sketch::{Sketch, Sketcher, hash_of};
use crate::words::{each_word, stem};

const FORMAT: &[u8; 8] = b"tpindex1";
const MAX_PART_BYTES: usize = 12_000;
const MAX_BYTES_OF_CHAPTERS: usize = 300;

#[derive(Debug, Default, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Version {
    pub(super) name: String,
    pub(super) modified: u64,
    pub(super) bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Part {
    pub(super) section: usize,
    pub(super) range: Range<usize>,
    pub(super) title_words: Range<usize>,
    pub(super) words: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Text {
    pub(super) version: Version,
    pub(super) length: usize,
    pub(super) sketch: Sketch,
    pub(super) chapters: String,
    pub(super) parts: Vec<Part>,
}

#[derive(Debug, Default)]
struct Words {
    letters: String,
    ends: Vec<usize>,
    ends_of_lists: Vec<usize>,
}

#[derive(Debug)]
enum Lists {
    InMemory(Vec<u8>),
    InFile { file: RefCell<File>, start: u64 },
}

impl Default for Lists {
    fn default() -> Self {
        Self::InMemory(Vec::new())
    }
}

/// Which words stand where in many texts. The list of a word names each text that holds it, with
/// the places it has there, counted in words.
#[derive(Debug, Default)]
pub(super) struct Index {
    texts: Vec<Text>,
    words: Words,
    lists: Lists,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) place: usize,
    pub(super) word: usize,
}

struct List {
    hash: u64,
    next: usize,
    places: Vec<u8>,
}

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn number(&mut self) -> Option<u64> {
        let mut number = 0;
        for shift in (0..u64::BITS).step_by(7) {
            let (&byte, rest) = self.0.split_first()?;
            self.0 = rest;
            number |= u64::from(byte & 0x7F) << shift;
            if byte < 0x80 {
                return Some(number);
            }
        }
        None
    }

    fn length(&mut self) -> Option<usize> {
        usize::try_from(self.number()?).ok()
    }

    fn range(&mut self) -> Option<Range<usize>> {
        let start = self.length()?;
        Some(start..start.checked_add(self.length()?)?)
    }

    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }

    fn letters(&mut self) -> Option<&'a str> {
        let length = self.length()?;
        str::from_utf8(self.take(length)?).ok()
    }
}

fn put(bytes: &mut Vec<u8>, mut number: u64) {
    while number >= 0x80 {
        bytes.push(number as u8 | 0x80);
        number >>= 7;
    }
    bytes.push(number as u8);
}

fn put_range(bytes: &mut Vec<u8>, range: &Range<usize>) {
    put(bytes, range.start as u64);
    put(bytes, range.len() as u64);
}

fn put_letters(bytes: &mut Vec<u8>, letters: &str) {
    put(bytes, letters.len() as u64);
    bytes.extend_from_slice(letters.as_bytes());
}

impl Words {
    fn len(&self) -> usize {
        self.ends.len()
    }

    fn get(&self, at: usize) -> Option<&str> {
        let start = at.checked_sub(1).map_or(0, |before| self.ends[before]);
        Some(&self.letters[start..*self.ends.get(at)?])
    }

    fn list(&self, at: usize) -> Range<usize> {
        let before = at.checked_sub(1);
        before.map_or(0, |before| self.ends_of_lists[before])..self.ends_of_lists[at]
    }

    fn position(&self, word: &str) -> Option<usize> {
        let (mut from, mut to) = (0, self.len());
        while from < to {
            let middle = from.midpoint(to);
            match self.get(middle)?.cmp(word) {
                Ordering::Equal => return Some(middle),
                Ordering::Less => from = middle + 1,
                Ordering::Greater => to = middle,
            }
        }
        None
    }

    fn push(&mut self, word: &str, end_of_list: usize) {
        self.letters.push_str(word);
        self.ends.push(self.letters.len());
        self.ends_of_lists.push(end_of_list);
    }
}

impl Lists {
    fn read(&self, range: Range<usize>) -> io::Result<Vec<u8>> {
        match self {
            Self::InMemory(bytes) => Ok(bytes[range].to_vec()),
            Self::InFile { file, start } => {
                let mut file = file.borrow_mut();
                let mut bytes = vec![0; range.len()];
                file.seek(SeekFrom::Start(start + range.start as u64))?;
                file.read_exact(&mut bytes)?;
                Ok(bytes)
            }
        }
    }
}

fn entries(list: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    let mut list = Bytes(list);
    let mut next = 0_usize;
    std::iter::from_fn(move || {
        let text = list.length()?.checked_add(next)?;
        next = text.checked_add(1)?;
        let length = list.length()?;
        Some((text, list.take(length)?))
    })
}

fn put_entries(bytes: &mut Vec<u8>, entries: &[(usize, &[u8])]) {
    let mut next = 0;
    for (text, places) in entries {
        put(bytes, (text - next) as u64);
        put(bytes, places.len() as u64);
        bytes.extend_from_slice(places);
        next = text + 1;
    }
}

fn places(entry: &[u8]) -> impl Iterator<Item = usize> {
    let mut entry = Bytes(entry);
    let mut next = 0_usize;
    std::iter::from_fn(move || {
        let place = entry.length()?.checked_add(next)?;
        next = place.checked_add(1)?;
        Some(place)
    })
}

fn stretches_of(document: &Document, body: Range<usize>) -> Vec<Range<usize>> {
    if body.len() <= MAX_PART_BYTES {
        return vec![body];
    }
    let mut stretches: Vec<Range<usize>> = Vec::new();
    for block in document.blocks(body) {
        match stretches.last_mut() {
            Some(stretch) if block.range.end - stretch.start <= MAX_PART_BYTES => {
                stretch.end = block.range.end;
            }
            _ => stretches.push(block.range),
        }
    }
    stretches
}

fn listed(titles: &[&str]) -> String {
    let mut list = String::new();
    for title in titles {
        if list.len() + title.len() > MAX_BYTES_OF_CHAPTERS {
            break;
        }
        list.push_str(if list.is_empty() { "" } else { "; " });
        list.push_str(title);
    }
    list
}

fn parts_of(document: &Document, starts_of_words: &[usize]) -> Vec<Part> {
    let words_in = |range: &Range<usize>| {
        let before = |offset: usize| starts_of_words.partition_point(|&start| start < offset);
        before(range.start)..before(range.end)
    };
    let mut parts = Vec::new();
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
        let title_words = words_in(&(start..title.end));
        parts.extend(stretches_of(document, body).into_iter().map(|range| Part {
            section,
            title_words: title_words.clone(),
            words: words_in(&range),
            range,
        }));
    }
    parts
}

impl Text {
    pub(super) fn titles(&self) -> usize {
        self.parts.last().map_or(0, |part| part.section)
    }

    pub(super) fn is_of(&self, document: &Document) -> bool {
        document.whole().len() == self.length
            && self.parts.iter().all(|part| {
                let section = document.sections().get(part.section);
                section.is_some_and(|section| {
                    section.own.start <= part.range.start && part.range.end <= section.own.end
                }) && document.can_be_cut_at(&part.range)
            })
    }

    fn write(&self, bytes: &mut Vec<u8>) {
        put_letters(bytes, &self.version.name);
        put(bytes, self.version.modified);
        put(bytes, self.version.bytes);
        put(bytes, self.length as u64);
        put(bytes, self.sketch.0.len() as u64);
        for &value in &self.sketch.0 {
            put(bytes, u64::from(value));
        }
        put_letters(bytes, &self.chapters);
        put(bytes, self.parts.len() as u64);
        for part in &self.parts {
            put(bytes, part.section as u64);
            for range in [&part.range, &part.title_words, &part.words] {
                put_range(bytes, range);
            }
        }
    }

    fn read(bytes: &mut Bytes) -> Option<Self> {
        let version = Version {
            name: bytes.letters()?.to_owned(),
            modified: bytes.number()?,
            bytes: bytes.number()?,
        };
        let length = bytes.length()?;
        let sketch = (0..bytes.length()?).map(|_| u32::try_from(bytes.number()?).ok());
        let sketch = Sketch(sketch.collect::<Option<_>>()?);
        let chapters = bytes.letters()?.to_owned();
        let parts = (0..bytes.length()?).map(|_| {
            Some(Part {
                section: bytes.length()?,
                range: bytes.range()?,
                title_words: bytes.range()?,
                words: bytes.range()?,
            })
        });
        Some(Self {
            version,
            length,
            sketch,
            chapters,
            parts: parts.collect::<Option<_>>()?,
        })
    }
}

impl Index {
    pub(super) fn of(version: Version, document: &Document) -> Self {
        let text = document.text(document.whole());
        let mut starts = Vec::new();
        let mut stem_of: HashMap<&str, usize> = HashMap::new();
        let mut stems: HashMap<String, usize> = HashMap::new();
        let mut lists: Vec<List> = Vec::new();
        let mut sketcher = Sketcher::default();
        each_word(text, |start, word| {
            let stem = *stem_of.entry(word).or_insert_with(|| {
                *stems.entry(stem(word)).or_insert_with_key(|stem| {
                    lists.push(List {
                        hash: hash_of(stem),
                        next: 0,
                        places: Vec::new(),
                    });
                    lists.len() - 1
                })
            });
            let list = &mut lists[stem];
            put(&mut list.places, (starts.len() - list.next) as u64);
            list.next = starts.len() + 1;
            sketcher.add(list.hash);
            starts.push(start);
        });
        let mut stems: Vec<(String, usize)> = stems.into_iter().collect();
        stems.sort_unstable();
        let mut words = Words::default();
        let mut bytes = Vec::new();
        for (stem, at) in stems {
            put_entries(&mut bytes, &[(0, &lists[at].places)]);
            words.push(&stem, bytes.len());
        }
        let about = Text {
            version,
            length: text.len(),
            sketch: sketcher.finish(),
            chapters: listed(&document.chapters()),
            parts: parts_of(document, &starts),
        };
        Self {
            texts: vec![about],
            words,
            lists: Lists::InMemory(bytes),
        }
    }

    pub(super) fn merged(
        sources: &[Self],
        is_wanted: impl Fn(&Version) -> bool,
    ) -> io::Result<Self> {
        let mut texts: Vec<(&Text, usize, usize)> = Vec::new();
        for (source, index) in sources.iter().enumerate() {
            let wanted = index.texts.iter().enumerate();
            texts.extend(
                wanted
                    .filter(|(_, text)| is_wanted(&text.version))
                    .map(|(at, text)| (text, source, at)),
            );
        }
        texts.sort_unstable_by(|(one, ..), (other, ..)| one.version.cmp(&other.version));
        let mut numbers: Vec<Vec<Option<usize>>> = sources
            .iter()
            .map(|index| vec![None; index.texts.len()])
            .collect();
        for (number, &(_, source, at)) in texts.iter().enumerate() {
            numbers[source][at] = Some(number);
        }
        let lists = sources
            .iter()
            .map(|index| index.lists.read(0..index.length_of_lists()))
            .collect::<io::Result<Vec<_>>>()?;

        let word_of = |source: usize, at: usize| {
            let word = sources[source].words.get(at)?;
            Some(Reverse((word, source, at)))
        };
        let mut heads: BinaryHeap<_> = (0..sources.len())
            .filter_map(|source| word_of(source, 0))
            .collect();
        let mut words = Words::default();
        let mut bytes = Vec::new();
        let mut of_this_word = Vec::new();
        while let Some(Reverse((word, source, at))) = heads.pop() {
            heads.extend(word_of(source, at + 1));
            let list = &lists[source][sources[source].words.list(at)];
            of_this_word.extend(entries(list).filter_map(|(text, places)| {
                let number = numbers[source].get(text).copied().flatten()?;
                Some((number, places))
            }));
            let is_the_last = heads
                .peek()
                .is_none_or(|Reverse((other, ..))| *other != word);
            if is_the_last && !of_this_word.is_empty() {
                of_this_word.sort_unstable_by_key(|(text, _)| *text);
                put_entries(&mut bytes, &of_this_word);
                words.push(word, bytes.len());
                of_this_word.clear();
            }
        }
        Ok(Self {
            texts: texts.into_iter().map(|(text, ..)| text.clone()).collect(),
            words,
            lists: Lists::InMemory(bytes),
        })
    }

    fn length_of_lists(&self) -> usize {
        self.words.ends_of_lists.last().copied().unwrap_or(0)
    }

    pub(super) fn texts(&self) -> &[Text] {
        &self.texts
    }

    pub(super) fn versions(&self) -> impl Iterator<Item = &Version> {
        self.texts.iter().map(|text| &text.version)
    }

    pub(super) fn bytes_about(&self, stem: &str) -> usize {
        let known = self.words.position(stem);
        known.map_or(0, |at| self.words.list(at).len())
    }

    pub(super) fn in_each_text_with<'a, T: Send>(
        &'a self,
        stems: &[String],
        look: impl Fn(usize, &'a Text, Vec<Found>) -> Vec<T> + Sync,
    ) -> io::Result<Vec<T>> {
        let lists = stems
            .iter()
            .map(|stem| match self.words.position(stem) {
                Some(at) => self.lists.read(self.words.list(at)),
                None => Ok(Vec::new()),
            })
            .collect::<io::Result<Vec<_>>>()?;
        let mut words_of: BTreeMap<usize, Vec<(usize, &[u8])>> = BTreeMap::new();
        for (word, list) in lists.iter().enumerate() {
            for (text, places) in entries(list) {
                words_of.entry(text).or_default().push((word, places));
            }
        }
        let texts = &self.texts;
        let looked = words_of.par_iter().flat_map_iter(|(&number, words)| {
            let mut found: Vec<Found> = words
                .iter()
                .flat_map(|&(word, entry)| places(entry).map(move |place| Found { place, word }))
                .collect();
            found.sort_by_key(|it| it.place);
            let text = texts.get(number);
            text.map(|text| look(number, text, found))
                .unwrap_or_default()
        });
        Ok(looked.collect())
    }

    pub(super) fn to_bytes(&self) -> io::Result<Vec<u8>> {
        let mut tables = Vec::new();
        put(&mut tables, self.texts.len() as u64);
        for text in &self.texts {
            text.write(&mut tables);
        }
        for at in 0..self.words.len() {
            put_letters(&mut tables, self.words.get(at).unwrap_or_default());
            put(&mut tables, self.words.list(at).len() as u64);
        }
        let mut bytes = FORMAT.to_vec();
        bytes.extend_from_slice(&(tables.len() as u64).to_le_bytes());
        bytes.append(&mut tables);
        bytes.append(&mut self.lists.read(0..self.length_of_lists())?);
        Ok(bytes)
    }

    pub(super) fn open(path: &Path) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        let mut opening = [0; FORMAT.len() + size_of::<u64>()];
        file.read_exact(&mut opening).ok()?;
        let length = opening.strip_prefix(FORMAT)?.try_into().ok()?;
        let length = u64::from_le_bytes(length);
        let start = length.checked_add(opening.len() as u64)?;
        let bytes_of_lists = file.metadata().ok()?.len().checked_sub(start)?;
        let mut tables = vec![0; usize::try_from(length).ok()?];
        file.read_exact(&mut tables).ok()?;

        let mut tables = Bytes(&tables);
        let texts = (0..tables.length()?)
            .map(|_| Text::read(&mut tables))
            .collect::<Option<_>>()?;
        let mut words = Words::default();
        let mut end = 0_usize;
        while !tables.0.is_empty() {
            let word = tables.letters()?;
            end = end.checked_add(tables.length()?)?;
            words.push(word, end);
        }
        (end as u64 == bytes_of_lists).then_some(Self {
            texts,
            words,
            lists: Lists::InFile {
                file: RefCell::new(file),
                start,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const SAWS: &str = "# Saws\n\n## Teeth\n\nFile the teeth of a saw.\n\n\u{5185}\u{5b58}\n";
    const WOOD: &str = "Oak is a wood.\n\n# Ash\n\nThe saw cuts ash.\n";

    fn index_of(texts: &[(&str, &str)]) -> Index {
        let indexes: Vec<Index> = texts
            .iter()
            .map(|(name, text)| Index::of(named(name), &Document::new((*text).to_owned())))
            .collect();
        Index::merged(&indexes, |_| true).unwrap()
    }

    fn named(name: &str) -> Version {
        Version {
            name: name.to_owned(),
            modified: 1_766_000_000_123_456_789,
            bytes: 300,
        }
    }

    fn places_in(index: &Index, words: &[&str]) -> Vec<(String, Vec<(usize, usize)>)> {
        let stems: Vec<String> = words.iter().map(|word| stem(word)).collect();
        index
            .in_each_text_with(&stems, |_, text, found| {
                let found = found.iter().map(|it| (it.place, it.word)).collect();
                vec![(text.version.name.clone(), found)]
            })
            .unwrap()
    }

    fn kept(index: &Index, name: &str) -> std::path::PathBuf {
        let file = std::env::temp_dir().join(format!("oximd_{name}_{}", std::process::id()));
        fs::write(&file, index.to_bytes().unwrap()).unwrap();
        file
    }

    #[test]
    fn a_word_is_found_in_every_text_at_each_of_its_places() {
        let index = index_of(&[("wood", WOOD), ("saws", SAWS)]);
        let names: Vec<&str> = index.versions().map(|it| it.name.as_str()).collect();
        assert_eq!(names, ["saws", "wood"]);
        assert_eq!(
            places_in(&index, &["saw", "ash"]),
            [
                ("saws".into(), vec![(0, 0), (7, 0)]),
                ("wood".into(), vec![(4, 1), (6, 0), (8, 1)]),
            ]
        );
        assert_eq!(places_in(&index, &["\u{5185}\u{5b58}"]).len(), 1);
        assert!(places_in(&index, &["plane"]).is_empty());
        assert!(places_in(&Index::default(), &["saw"]).is_empty());
    }

    #[test]
    fn a_part_knows_its_words_and_those_of_the_titles_above_it() {
        let index = index_of(&[("saws", SAWS)]);
        let parts = &index.texts()[0].parts;
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].section, 2);
        assert_eq!(parts[0].title_words, 0..2);
        assert_eq!(parts[0].words, 2..9);
        assert!(SAWS[parts[0].range.clone()].trim().starts_with("File"));
        assert!(index.texts()[0].is_of(&Document::new(SAWS.into())));
        assert!(!index.texts()[0].is_of(&Document::new(WOOD.into())));
    }

    #[test]
    fn a_text_that_is_not_wanted_leaves_nothing_behind() {
        let both = index_of(&[("saws", SAWS), ("wood", WOOD)]);
        let one = Index::merged(&[both], |version| version.name == "wood").unwrap();
        let alone = index_of(&[("wood", WOOD)]);
        assert_eq!(one.to_bytes().unwrap(), alone.to_bytes().unwrap());
    }

    #[test]
    fn an_index_read_from_its_file_is_the_one_that_was_kept() {
        let made = index_of(&[("saws", SAWS), ("wood", WOOD)]);
        let file = kept(&made, "index_kept");
        let opened = Index::open(&file).unwrap();
        assert_eq!(opened.texts(), made.texts());
        assert_eq!(opened.to_bytes().unwrap(), made.to_bytes().unwrap());
        let words = ["the", "saw", "teeth", "ash"];
        assert_eq!(places_in(&opened, &words), places_in(&made, &words));
        drop(opened);
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn a_damaged_file_is_no_index_and_never_a_crash() {
        let made = index_of(&[("saws", SAWS), ("wood", WOOD)]);
        let whole = made.to_bytes().unwrap();
        let file = kept(&made, "index_damaged");
        for end in 0..whole.len() {
            fs::write(&file, &whole[..end]).unwrap();
            assert!(Index::open(&file).is_none(), "cut at {end}");
        }
        for at in 0..whole.len() {
            for byte in [0, 0x7F, 0xFF] {
                let mut damaged = whole.clone();
                damaged[at] = byte;
                fs::write(&file, damaged).unwrap();
                if let Some(index) = Index::open(&file) {
                    let _ = index.in_each_text_with(&["saw".to_owned()], |_, _, it| it);
                    let _ = Index::merged(&[index], |_| true);
                }
            }
        }
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn a_change_of_what_an_index_holds_asks_for_a_new_format() {
        let bytes = index_of(&[("saws", SAWS), ("wood", WOOD)])
            .to_bytes()
            .unwrap();
        let sum = bytes
            .iter()
            .fold(0_u64, |sum, &byte| sum.wrapping_mul(31) + u64::from(byte));
        assert_eq!(
            (FORMAT, bytes.len(), sum),
            (b"tpindex1", 1477, 14_198_764_119_963_137_895)
        );
    }
}
