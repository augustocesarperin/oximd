use std::collections::{HashMap, HashSet};
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::UNIX_EPOCH;

use oximd_convert::{Error, cache_store_index, cached_index, converted_copy, default_cache_dir};
use oximd_core::{Mode, Options};
use rayon::prelude::*;

use crate::document::Document;
use crate::found::{Guide, told, told_of_quote, told_of_skill};
use crate::index::{Index, Version};
use crate::quotes::check;
use crate::reading::{Answer, Pictures, contents_of, read};
use crate::search::{Findings, search};
use crate::skill::Skill;

const TEXTS: [&str; 2] = ["md", "markdown"];
const CONVERTIBLE: [&str; 5] = ["pdf", "epub", "html", "htm", "xhtml"];
const MAX_FILES_LOOKED_AT: usize = 200_000;
const TEXTS_MERGED_AT_ONCE: usize = 16;
const BYTES_READ_BETWEEN_SAVES: u64 = 64 << 20;

pub struct Library {
    folder: Option<PathBuf>,
    cache: PathBuf,
    copies: Mutex<HashMap<Version, PathBuf>>,
    last_searched: Mutex<Option<(PathBuf, Index)>>,
}

#[derive(Debug)]
struct Shelf {
    texts: Vec<(Version, PathBuf)>,
    not_converted: usize,
}

type Read<'a> = &'a dyn Fn(&Version) -> Option<Rc<Document>>;

pub struct Verdict {
    pub text: String,
    pub is_word_for_word: bool,
}

fn version(name: &Path, about: &Metadata) -> io::Result<Version> {
    let since = about.modified()?.duration_since(UNIX_EPOCH);
    Ok(Version {
        name: name.to_string_lossy().into_owned(),
        modified: since.unwrap_or_default().as_nanos() as u64,
        bytes: about.len(),
    })
}

fn locked<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension().is_some_and(|extension| {
        extensions
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    })
}

pub fn is_markdown(path: &Path) -> bool {
    has_extension(path, &TEXTS)
}

pub fn read_text(path: &Path) -> Result<String, Error> {
    let bytes = fs::read(path).map_err(|error| Error::opening(path, error))?;
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    Ok(String::from_utf8_lossy(bytes).into_owned())
}

fn shelf(library: &Path) -> Result<Shelf, Error> {
    let mut folders = vec![library.to_path_buf()];
    let mut texts = Vec::new();
    let mut sources = Vec::new();
    let mut looked_at = 0;
    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            looked_at += 1;
            if looked_at > MAX_FILES_LOOKED_AT {
                return Err(Error::Conversion(format!(
                    "the folder holds more than {MAX_FILES_LOOKED_AT} files; name a smaller one"
                )));
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let path = entry.path();
            match entry.file_type() {
                _ if name.starts_with('.') => {}
                Ok(kind) if kind.is_dir() && !name.ends_with("_assets") => folders.push(path),
                Ok(kind) if kind.is_file() && is_markdown(&path) => {
                    let name = path.strip_prefix(library).unwrap_or(&path);
                    let version = entry.metadata().and_then(|about| version(name, &about));
                    texts.extend(version.map(|version| (version, path)));
                }
                Ok(kind) if kind.is_file() && has_extension(&path, &CONVERTIBLE) => {
                    sources.push(path);
                }
                _ => {}
            }
        }
    }
    texts.sort();
    let converted: HashSet<PathBuf> = texts
        .iter()
        .map(|(_, text)| text.with_extension(""))
        .collect();
    let has_a_text = |source: &PathBuf| {
        converted.contains(source) || converted.contains(&source.with_extension(""))
    };
    let not_converted = sources.iter().filter(|it| !has_a_text(it)).count();
    Ok(Shelf {
        texts,
        not_converted,
    })
}

fn batch_of(texts: &[&(Version, PathBuf)]) -> usize {
    let mut bytes = 0;
    let fit = texts.iter().take_while(|(version, _)| {
        let has_room = bytes < BYTES_READ_BETWEEN_SAVES;
        bytes += version.bytes;
        has_room
    });
    fit.count()
}

fn indexed(texts: &[&(Version, PathBuf)]) -> io::Result<Index> {
    let read = texts.iter().filter_map(|(version, path)| {
        let document = Document::new(read_text(path).ok()?);
        Some(Index::of(version.clone(), &document))
    });
    Index::merged(&read.collect::<Vec<_>>(), |_| true)
}

fn up_to_date(mut index: Index, shelf: &Shelf, keep: impl Fn(Index) -> Index) -> io::Result<Index> {
    let on_the_shelf: HashSet<&Version> = shelf.texts.iter().map(|(version, _)| version).collect();
    let is_wanted = |version: &Version| on_the_shelf.contains(version);
    let known: HashSet<Version> = index.versions().cloned().collect();
    let missing: Vec<&(Version, PathBuf)> = shelf
        .texts
        .iter()
        .filter(|(version, _)| !known.contains(version))
        .collect();
    let mut missing = missing.as_slice();
    while !missing.is_empty() || !index.versions().all(is_wanted) {
        let (batch, rest) = missing.split_at(batch_of(missing));
        missing = rest;
        let mut parts = batch
            .par_chunks(TEXTS_MERGED_AT_ONCE)
            .map(indexed)
            .collect::<io::Result<Vec<_>>>()?;
        parts.push(index);
        index = keep(Index::merged(&parts, is_wanted)?);
    }
    Ok(index)
}

impl Library {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self::with_cache(folder, default_cache_dir())
    }

    pub fn with_cache(folder: Option<PathBuf>, cache: PathBuf) -> Self {
        Self {
            folder,
            cache,
            copies: Mutex::default(),
            last_searched: Mutex::default(),
        }
    }

    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// Reads what is new in the library, so that the first question need not wait for it.
    pub fn prepare(&self) {
        let folder = self.folder().filter(|folder| folder.is_dir());
        let _ = folder.map(|folder| self.ask(folder, |_, _| Ok(())));
    }

    pub fn find(
        &self,
        path: &Path,
        query: &str,
        limit: usize,
        guide: Guide,
    ) -> Result<String, Error> {
        let (findings, not_converted) = self.search(path, query, limit)?;
        let mut answer = told(&findings, path, not_converted, guide);
        if findings.hits.is_empty() && !path.is_dir() {
            let document = Document::new(read_text(&self.markdown_of(path)?)?);
            answer.push_str("\n\n");
            answer.push_str(&contents_of(&document));
        }
        Ok(answer)
    }

    pub fn read(&self, path: &Path, address: &str, pictures: Pictures) -> Result<Answer, Error> {
        let text = self.markdown_of(path)?;
        let document = Document::new(read_text(&text)?);
        let folder = text.parent().unwrap_or(Path::new("."));
        let name = path.to_string_lossy();
        Ok(read(&document, folder, &name, address, pictures))
    }

    pub fn check(&self, path: &Path, quote: &str, guide: Guide) -> Result<Verdict, Error> {
        let (checked, not_converted) = self.ask(path, |index, read| check(index, read, quote))?;
        Ok(Verdict {
            text: told_of_quote(&checked, quote, path, not_converted, guide),
            is_word_for_word: !checked.is_empty()
                && checked
                    .iter()
                    .all(|it| it.as_ref().is_some_and(|it| it.is_word_for_word)),
        })
    }

    pub fn write_skill(
        &self,
        library: &Path,
        folder: &Path,
        program: &str,
        guide: Guide,
    ) -> Result<String, Error> {
        if !library.is_dir() {
            return Err(Error::Conversion("a skill is made of a folder".to_owned()));
        }
        let of = |index: &Index| Skill::of(index.texts(), library, folder, program);
        let (skill, not_converted) = self.ask(library, |index, _| Ok(of(index)))?;
        if skill.texts > 0 {
            skill.write(folder)?;
        }
        Ok(told_of_skill(&skill, library, folder, not_converted, guide))
    }

    fn search(&self, path: &Path, query: &str, limit: usize) -> Result<(Findings, usize), Error> {
        self.ask(path, |index, read| search(index, read, query, limit))
    }

    fn ask<T>(
        &self,
        path: &Path,
        question: impl FnOnce(&Index, Read) -> io::Result<T>,
    ) -> Result<(T, usize), Error> {
        if path.is_dir() {
            return self.ask_a_folder(path, question);
        }
        let text = self.markdown_of(path)?;
        let document = Rc::new(Document::new(read_text(&text)?));
        let index = Index::of(Version::default(), &document);
        let answer = question(&index, &|_| Some(Rc::clone(&document)))?;
        Ok((answer, 0))
    }

    fn ask_a_folder<T>(
        &self,
        folder: &Path,
        question: impl FnOnce(&Index, Read) -> io::Result<T>,
    ) -> Result<(T, usize), Error> {
        let shelf = shelf(folder)?;
        let mut last = locked(&self.last_searched);
        let known = last.take().filter(|(searched, _)| searched == folder);
        let file = cached_index(&self.cache, folder);
        let index = known
            .map(|(_, index)| index)
            .or_else(|| Index::open(&file))
            .unwrap_or_default();
        let keep = |index: Index| {
            let stored = index
                .to_bytes()
                .and_then(|bytes| cache_store_index(&self.cache, &file, &bytes));
            stored
                .ok()
                .and_then(|()| Index::open(&file))
                .unwrap_or(index)
        };
        let index = up_to_date(index, &shelf, keep)?;
        let paths: HashMap<&Version, &Path> = shelf
            .texts
            .iter()
            .map(|(version, path)| (version, path.as_path()))
            .collect();
        let read = |version: &Version| {
            let text = read_text(paths.get(version)?).ok()?;
            Some(Rc::new(Document::new(text)))
        };
        let answer = question(&index, &read)?;
        *last = Some((folder.to_path_buf(), index));
        Ok((answer, shelf.not_converted))
    }

    fn markdown_of(&self, path: &Path) -> Result<PathBuf, Error> {
        if is_markdown(path) {
            return Ok(path.to_path_buf());
        }
        let about = fs::metadata(path).map_err(|error| Error::opening(path, error))?;
        let version = version(path, &about)?;
        let mut copies = locked(&self.copies);
        if let Some(copy) = copies.get(&version).filter(|copy| copy.is_file()) {
            return Ok(copy.clone());
        }
        let options = Options {
            export_images: true,
            mark_pages: true,
            ..Options::of(Mode::Clean)
        };
        let copy = converted_copy(path, &self.cache, options)?;
        copies.insert(version, copy.clone());
        Ok(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = format!("oximd_library_{name}_{}", std::process::id());
            let folder = std::env::temp_dir().join(folder);
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(folder.join("books/deep")).unwrap();
            Self(folder)
        }

        fn write(&self, name: &str, text: &str, modified: SystemTime) {
            let path = self.0.join("books").join(name);
            fs::write(&path, text).unwrap();
            let file = fs::File::options().write(true).open(path).unwrap();
            file.set_modified(modified).unwrap();
        }

        fn library(&self) -> Library {
            Library::with_cache(None, self.0.join("cache"))
        }

        fn found(&self, library: &Library, word: &str) -> Vec<String> {
            let (findings, _) = library.search(&self.0.join("books"), word, 9).unwrap();
            let hits = findings.hits.into_iter();
            hits.map(|hit| hit.name.replace('\\', "/")).collect()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_text_that_changed_came_or_went_is_seen_at_the_next_search() {
        let scratch = Scratch::new("changes");
        let then = UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let later = then + std::time::Duration::from_secs(60);
        scratch.write("saw.md", "A saw cuts.\n", then);
        scratch.write("deep/oak.md", "Oak burns.\n", then);
        let library = scratch.library();
        for library in [&library, &scratch.library()] {
            assert_eq!(scratch.found(library, "saw"), ["saw.md"]);
            assert_eq!(scratch.found(library, "oak"), ["deep/oak.md"]);
        }
        scratch.write("saw.md", "A plane planes.\n", later);
        scratch.write("deep/ash.md", "An axe, a saw.\n", then);
        fs::remove_file(scratch.0.join("books/deep/oak.md")).unwrap();
        for library in [&library, &scratch.library()] {
            assert_eq!(scratch.found(library, "saw"), ["deep/ash.md"]);
            assert_eq!(scratch.found(library, "plane"), ["saw.md"]);
            assert!(scratch.found(library, "oak").is_empty());
        }
    }

    #[test]
    fn a_text_is_read_once_for_all_searches() {
        let scratch = Scratch::new("once");
        let then = UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        scratch.write("saw.md", "A saw cuts.\n", then);
        assert_eq!(scratch.found(&scratch.library(), "saw"), ["saw.md"]);
        scratch.write("saw.md", "A axe hews.\n", then);
        assert!(scratch.found(&scratch.library(), "axe").is_empty());
    }

    #[test]
    fn a_library_is_prepared_before_the_first_question() {
        let scratch = Scratch::new("prepared");
        let then = UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        scratch.write("saw.md", "A saw cuts.\n", then);
        let books = Some(scratch.0.join("books"));
        Library::with_cache(books, scratch.0.join("cache")).prepare();
        scratch.write("saw.md", "A axe hews.\n", then);
        assert_eq!(scratch.found(&scratch.library(), "saw"), ["saw.md"]);
        Library::with_cache(None, scratch.0.join("cache")).prepare();
    }

    #[test]
    fn a_quote_is_checked_in_a_text_or_in_all_of_them() {
        let scratch = Scratch::new("quote");
        scratch.write(
            "saw.md",
            "# Saws\n\nA *saw* cuts \u{2013} wood.\n",
            UNIX_EPOCH,
        );
        scratch.write("deep/oak.md", "Oak burns well.\n", UNIX_EPOCH);
        let guide = Guide {
            to_read: "",
            to_convert: "",
        };
        let library = scratch.library();
        let books = scratch.0.join("books");
        let check = |path: &Path, quote: &str| library.check(path, quote, guide).unwrap();

        let saw = books.join("saw.md");
        let verdict = check(&books, "A saw cuts wood.");
        let place = format!("Word for word in {}, line 3: Saws", saw.display());
        assert!(verdict.is_word_for_word);
        assert_eq!(
            verdict.text,
            format!("{place}\nAs it stands: A *saw* cuts \u{2013} wood")
        );
        assert_eq!(check(&saw, "A saw cuts wood.").text, verdict.text);
        assert_eq!(check(&saw, "A saw cuts \u{2013} wood").text, place);

        let verdict = check(&books, "A saw cuts oak wood.");
        assert!(!verdict.is_word_for_word);
        let place = format!(
            "Not word for word. The nearest is in {}, line 3: Saws",
            saw.display()
        );
        assert_eq!(
            verdict.text,
            format!("{place}\nA *saw* cuts \u{2013} wood.")
        );

        let verdict = check(&saw, "Oak burns well.");
        assert!(!verdict.is_word_for_word);
        let nothing = format!("Not in {}, nor anything near it.", saw.display());
        assert_eq!(verdict.text, nothing);
        assert!(!check(&books, "...").is_word_for_word);
    }

    #[test]
    fn a_search_needs_no_place_to_keep_its_index() {
        let scratch = Scratch::new("nowhere");
        scratch.write("saw.md", "A saw cuts.\n", UNIX_EPOCH);
        fs::write(scratch.0.join("cache"), "a file in the way").unwrap();
        let library = scratch.library();
        assert_eq!(scratch.found(&library, "saw"), ["saw.md"]);
        assert_eq!(scratch.found(&library, "saw"), ["saw.md"]);
    }
}
