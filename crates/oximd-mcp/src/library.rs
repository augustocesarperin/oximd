use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use oximd_convert::{Error, converted_copy, default_cache_dir};
use oximd_core::{Mode, Options};

const TEXTS: [&str; 2] = ["md", "markdown"];
const CONVERTIBLE: [&str; 5] = ["pdf", "epub", "html", "htm", "xhtml"];
const MAX_FILES_LOOKED_AT: usize = 200_000;

pub(super) struct Library {
    folder: Option<PathBuf>,
    cache: PathBuf,
    copies: Mutex<HashMap<Version, PathBuf>>,
}

#[derive(PartialEq, Eq, Hash)]
struct Version {
    path: PathBuf,
    modified: SystemTime,
    bytes: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Shelf {
    pub(super) texts: Vec<PathBuf>,
    pub(super) not_converted: usize,
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension().is_some_and(|extension| {
        extensions
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    })
}

pub(super) fn is_markdown(path: &Path) -> bool {
    has_extension(path, &TEXTS)
}

pub(super) fn read_text(path: &Path) -> Result<String, Error> {
    let bytes = fs::read(path).map_err(|error| Error::opening(path, error))?;
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    Ok(String::from_utf8_lossy(bytes).into_owned())
}

pub(super) fn shelf(folder: &Path) -> Result<Shelf, Error> {
    let mut folders = vec![folder.to_path_buf()];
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
                Ok(kind) if kind.is_file() && is_markdown(&path) => texts.push(path),
                Ok(kind) if kind.is_file() && has_extension(&path, &CONVERTIBLE) => {
                    sources.push(path);
                }
                _ => {}
            }
        }
    }
    texts.sort();
    let converted: HashSet<PathBuf> = texts.iter().map(|text| text.with_extension("")).collect();
    let has_a_text = |source: &PathBuf| {
        converted.contains(source) || converted.contains(&source.with_extension(""))
    };
    let not_converted = sources.iter().filter(|it| !has_a_text(it)).count();
    Ok(Shelf {
        texts,
        not_converted,
    })
}

impl Library {
    pub(super) fn new(folder: Option<PathBuf>) -> Self {
        Self::with_cache(folder, default_cache_dir())
    }

    pub(super) fn with_cache(folder: Option<PathBuf>, cache: PathBuf) -> Self {
        Self {
            folder,
            cache,
            copies: Mutex::default(),
        }
    }

    pub(super) fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    pub(super) fn markdown_of(&self, path: &Path) -> Result<PathBuf, Error> {
        if is_markdown(path) {
            return Ok(path.to_path_buf());
        }
        let about = fs::metadata(path).map_err(|error| Error::opening(path, error))?;
        let version = Version {
            path: path.to_path_buf(),
            modified: about.modified()?,
            bytes: about.len(),
        };
        let mut copies = self.copies.lock().unwrap_or_else(PoisonError::into_inner);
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
