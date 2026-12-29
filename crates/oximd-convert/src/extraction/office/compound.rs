use std::borrow::Cow;
use std::collections::HashSet;

use super::bytes::{half, halves, word, words};

pub(super) const SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const HEADER: usize = 512;
const LAST_SECTOR: u32 = 0xFFFF_FFF9;
const ENTRY: usize = 128;
const LONGEST_NAME: usize = 64;

/// The container that Office used before 2007, a small file system in one file.
pub(super) struct Container<'f> {
    large: Chains<'f>,
    small: Chains<'static>,
    least_large: u32,
    entries: Vec<Entry>,
    root: usize,
}

struct Entry {
    name: String,
    before: u32,
    after: u32,
    inner: u32,
    first: u32,
    length: u32,
}

impl Entry {
    fn read(bytes: &[u8; ENTRY]) -> Option<Self> {
        let name: Vec<u16> = halves(&bytes[..LONGEST_NAME])
            .take_while(|&unit| unit != 0)
            .collect();
        Some(Self {
            name: String::from_utf16_lossy(&name),
            before: word(bytes, 68)?,
            after: word(bytes, 72)?,
            inner: word(bytes, 76)?,
            first: word(bytes, 116)?,
            length: word(bytes, 120)?,
        })
    }
}

impl<'f> Container<'f> {
    pub(super) fn open(file: &'f [u8]) -> Option<Self> {
        if !file.starts_with(&SIGNATURE) {
            return None;
        }
        let side = |at: usize| 1_usize.checked_shl(u32::from(half(file, at)?));
        let size = side(30).filter(|size| (HEADER..=4096).contains(size))?;
        let small_size = side(32).filter(|small| (16..=size).contains(small))?;
        let sectors = file.get(size..)?;
        let large = Chains {
            next: places_of_the_next(file, sectors, size),
            sectors: Cow::Borrowed(sectors),
            size,
        };
        let entries: Vec<Entry> = large
            .read(word(file, 48)?)
            .as_chunks()
            .0
            .iter()
            .filter_map(Entry::read)
            .collect();
        let small = Chains {
            next: words(&large.read(word(file, 60)?)).collect(),
            sectors: Cow::Owned(large.read(entries.first()?.first)),
            size: small_size,
        };
        Some(Self {
            large,
            small,
            least_large: word(file, 56)?,
            entries,
            root: 0,
        })
    }

    pub(super) fn rooted_in(self, name: &str) -> Self {
        let root = self.find(self.root, name).unwrap_or(self.root);
        Self { root, ..self }
    }

    pub(super) fn stream(&self, path: &[&str]) -> Option<Vec<u8>> {
        let mut at = self.root;
        for name in path {
            at = self.find(at, name)?;
        }
        let entry = &self.entries[at];
        let chains = if entry.length < self.least_large {
            &self.small
        } else {
            &self.large
        };
        let mut bytes = chains.read(entry.first);
        bytes.truncate(entry.length as usize);
        Some(bytes)
    }

    pub(super) fn holds(&self, name: &str) -> bool {
        self.find(self.root, name).is_some()
    }

    fn find(&self, storage: usize, name: &str) -> Option<usize> {
        let is_it = |&at: &usize| self.entries[at].name.eq_ignore_ascii_case(name);
        self.inside(storage).into_iter().find(is_it)
    }

    /// The file keeps what stands in a storage as a binary tree.
    fn inside(&self, storage: usize) -> Vec<usize> {
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        let mut pending: Vec<u32> = self
            .entries
            .get(storage)
            .map(|entry| entry.inner)
            .into_iter()
            .collect();
        while let Some(at) = pending.pop() {
            if let Some(entry) = self.entries.get(at as usize)
                && seen.insert(at)
            {
                found.push(at as usize);
                pending.extend([entry.before, entry.after]);
            }
        }
        found
    }
}

/// For each sector the one that follows it. The header names the first 109 sectors of this table,
/// a chain of sectors names the others.
fn places_of_the_next(file: &[u8], sectors: &[u8], size: usize) -> Vec<u32> {
    let sector = |at: u32| {
        let start = (at as usize).checked_mul(size)?;
        sectors.get(start..start.checked_add(size)?)
    };
    let most = (sectors.len() / size).div_ceil(size / 4) + 1;
    let mut tables: Vec<u32> = words(&file[76..HEADER]).collect();
    let mut more = word(file, 68).unwrap_or(u32::MAX);
    while tables.len() < most
        && let Some((list, next)) = sector(more).and_then(|list| list.split_last_chunk())
    {
        tables.extend(words(list));
        more = u32::from_le_bytes(*next);
    }
    tables
        .into_iter()
        .take(most)
        .take_while(|&at| at <= LAST_SECTOR)
        .map_while(sector)
        .flat_map(words)
        .collect()
}

struct Chains<'a> {
    sectors: Cow<'a, [u8]>,
    size: usize,
    next: Vec<u32>,
}

impl Chains<'_> {
    fn read(&self, first: u32) -> Vec<u8> {
        let mut out = Vec::new();
        let mut at = first as usize;
        for _ in 0..self.next.len() {
            let sector = self.sectors.get(at.saturating_mul(self.size)..);
            let (Some(sector), Some(&next)) = (sector, self.next.get(at)) else {
                break;
            };
            out.extend_from_slice(&sector[..sector.len().min(self.size)]);
            at = next as usize;
        }
        out
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const END: u32 = 0xFFFF_FFFE;
    const TABLE: u32 = 0xFFFF_FFFD;
    const NOTHING: u32 = u32::MAX;
    const LEAST_LARGE: usize = 4096;

    pub(in crate::extraction::office) fn container(streams: &[(&str, &[u8])]) -> Vec<u8> {
        let mut names: Vec<(usize, String, Option<&[u8]>)> = vec![(0, "Root Entry".into(), None)];
        for (path, content) in streams {
            let mut storage = 0;
            let mut parts: Vec<&str> = path.split('/').collect();
            let name = parts.pop().unwrap();
            for part in parts {
                let known = names.iter().position(|(of, name, content)| {
                    *of == storage && name == part && content.is_none()
                });
                storage = known.unwrap_or_else(|| {
                    names.push((storage, part.to_owned(), None));
                    names.len() - 1
                });
            }
            names.push((storage, name.to_owned(), Some(content)));
        }

        let mut small = Vec::new();
        let mut small_next: Vec<u32> = Vec::new();
        let mut large: Vec<&[u8]> = Vec::new();
        let mut first: Vec<Option<usize>> = Vec::new();
        for (.., content) in &names {
            let content = content.unwrap_or_default();
            if content.len() >= LEAST_LARGE {
                large.push(content);
                first.push(None);
                continue;
            }
            first.push(Some(small.len() / 64));
            let count = content.len().div_ceil(64).max(1);
            small.extend(content);
            small.resize((small_next.len() + count) * 64, 0);
            let start = small_next.len() as u32;
            small_next.extend((1..count as u32).map(|at| start + at).chain([END]));
        }

        let sectors = |length: usize| length.div_ceil(HEADER).max(1);
        let parts: Vec<usize> = [
            sectors(names.len() * ENTRY),
            sectors(small_next.len() * 4),
            sectors(small.len()),
        ]
        .into_iter()
        .chain(large.iter().map(|content| sectors(content.len())))
        .collect();
        let content: usize = parts.iter().sum();
        let tables = (1..)
            .find(|tables| (tables + content) <= tables * 128)
            .unwrap();
        let mut next = vec![TABLE; tables];
        let mut starts = Vec::new();
        for count in parts {
            let start = next.len() as u32;
            starts.push(start);
            next.extend((1..count as u32).map(|at| start + at).chain([END]));
        }

        let mut file = vec![0; HEADER];
        file[..8].copy_from_slice(&SIGNATURE);
        file[30..32].copy_from_slice(&9_u16.to_le_bytes());
        file[32..34].copy_from_slice(&6_u16.to_le_bytes());
        let settings = [
            (48, starts[0]),
            (56, LEAST_LARGE as u32),
            (60, starts[1]),
            (68, END),
        ];
        let places =
            (0..109).map(|at| (76 + 4 * at, if at < tables { at as u32 } else { NOTHING }));
        for (at, value) in settings.into_iter().chain(places) {
            file[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        let mut put = |bytes: Vec<u8>, filling: u8| {
            file.extend(&bytes);
            file.resize(HEADER * sectors(file.len()), filling);
        };
        put(next.into_iter().flat_map(u32::to_le_bytes).collect(), 0xFF);
        let mut large_starts = starts[3..].iter();
        let mut directory = Vec::new();
        for (at, (storage, name, content)) in names.iter().enumerate() {
            let sibling = names
                .iter()
                .skip(at + 1)
                .position(|(other, ..)| at > 0 && other == storage);
            let inner = names
                .iter()
                .skip(1)
                .position(|(of, ..)| *of == at && content.is_none());
            let place = |found: Option<usize>, from: usize| {
                found.map_or(NOTHING, |found| (from + found) as u32)
            };
            let (start, length) = match (at, first[at]) {
                (0, _) => (starts[2], small.len()),
                (_, Some(first)) => (first as u32, content.map_or(0, <[u8]>::len)),
                (_, None) => (*large_starts.next().unwrap(), content.unwrap().len()),
            };
            let mut entry: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            entry.resize(68, 0);
            for value in [NOTHING, place(sibling, at + 1), place(inner, 1)] {
                entry.extend(value.to_le_bytes());
            }
            entry.resize(116, 0);
            entry.extend(start.to_le_bytes());
            entry.extend((length as u32).to_le_bytes());
            entry.resize(ENTRY, 0);
            directory.extend(entry);
        }
        put(directory, 0);
        put(
            small_next.into_iter().flat_map(u32::to_le_bytes).collect(),
            0xFF,
        );
        put(small, 0);
        for content in large {
            put(content.to_vec(), 0);
        }
        file
    }

    fn stream(file: &[u8], path: &[&str]) -> Option<Vec<u8>> {
        Container::open(file)?.stream(path)
    }

    #[test]
    fn a_stream_is_put_together_from_its_sectors() {
        let short: Vec<u8> = (0..=255).cycle().take(1300).collect();
        let long: Vec<u8> = (0..=250).cycle().take(90_000).collect();
        let file = container(&[
            ("ObjectPool/_1/Native", b"inner"),
            ("Native", &short),
            ("Data", &long),
            ("ObjectPool/_2/Native", b"other"),
        ]);
        assert_eq!(stream(&file, &["Native"]), Some(short));
        assert_eq!(stream(&file, &["data"]), Some(long));
        let inner = |storage: &str| stream(&file, &["ObjectPool", storage, "Native"]);
        assert_eq!(inner("_1").as_deref(), Some(&b"inner"[..]));
        assert_eq!(inner("_2").as_deref(), Some(&b"other"[..]));
        assert_eq!(inner("_3"), None);
        let opened = Container::open(&file).unwrap();
        assert!(opened.holds("ObjectPool") && !opened.holds("_1"));
    }

    #[test]
    fn a_damaged_file_is_no_reason_to_stop() {
        let file = container(&[("Native", &[7; 200]), ("Data", &[8; 5000])]);
        for length in (0..file.len()).step_by(7) {
            let _ = stream(&file[..length], &["Native"]);
            let _ = stream(&file[..length], &["Data"]);
        }
        for at in 0..file.len() {
            let mut damaged = file.clone();
            damaged[at] ^= 0xFF;
            let _ = stream(&damaged, &["Native"]);
            let _ = stream(&damaged, &["Data"]);
        }
    }

    #[test]
    fn a_chain_that_never_ends_is_read_once() {
        let file = container(&[("Data", &[8; 5000])]);
        let mut endless = file.clone();
        let data = (file.len() - HEADER * 10) / HEADER - 1;
        let place = HEADER + 4 * data;
        endless[place..place + 4].copy_from_slice(&(data as u32).to_le_bytes());
        assert_eq!(
            stream(&endless, &["Data"]).map(|bytes| bytes.len()),
            Some(5000)
        );
    }
}
