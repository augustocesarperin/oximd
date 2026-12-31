//! Keeps the Markdown of each conversion in a file named after everything the text depends on.
//!
//! No list of the entries is kept, so programs that run at once cannot lose one another's.

use std::fs::{self, DirEntry};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use oximd_core::{Error, Options};
use sha2::{Digest, Sha256};

use crate::convert_path;

const HASH_BUFFER_BYTES: usize = 64 << 10;
const MAX_CACHE_BYTES: u64 = 500 << 20;
const MIN_KEY_DIGITS: usize = 16;
const OLD_INDEXES: [&str; 2] = ["cache_index.json", "index.json"];

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

pub const DEFAULT_CACHE_DIR: &str = ".oximd/cache";
const COPY_NAME: &str = "text.md";

pub fn default_cache_dir() -> PathBuf {
    cache_dir_from(std::env::var_os("OXIMD_CACHE_DIR"), dirs_home())
}

fn cache_dir_from(chosen: Option<std::ffi::OsString>, home: Option<PathBuf>) -> PathBuf {
    let chosen = chosen.filter(|folder| !folder.is_empty());
    chosen.map_or_else(
        || home.unwrap_or(PathBuf::from(".")).join(DEFAULT_CACHE_DIR),
        PathBuf::from,
    )
}

fn dirs_home() -> Option<PathBuf> {
    home_from(std::env::var_os("USERPROFILE"), std::env::var_os("HOME"))
}

fn home_from(
    user_profile: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    [user_profile, home]
        .into_iter()
        .flatten()
        .find(|value| !value.is_empty())
        .map(PathBuf::from)
}

pub fn converted_copy(input: &Path, cache_dir: &Path, options: Options) -> Result<PathBuf, Error> {
    let build = build_fingerprint().unwrap_or(env!("CARGO_PKG_VERSION"));
    let options_hash = format!("{build}:{}", options.cache_key()?);
    let key = cache_key(input, &options_hash).map_err(|error| Error::opening(input, error))?;
    let folder = cache_store_folder(cache_dir, &key, |folder| {
        let text = folder.join(COPY_NAME);
        if text.is_file() {
            return Ok(());
        }
        convert_path(
            &input.to_string_lossy(),
            &text.to_string_lossy(),
            None,
            options,
        )
        .map(drop)
    })?;
    Ok(folder.join(COPY_NAME))
}

pub fn build_fingerprint() -> Option<&'static str> {
    static FINGERPRINT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FINGERPRINT
        .get_or_init(|| fingerprint_of(&std::env::current_exe().ok()?))
        .as_deref()
}

fn fingerprint_of(program: &Path) -> Option<String> {
    let about = fs::metadata(program).ok()?;
    let changed = about.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let (version, size) = (env!("CARGO_PKG_VERSION"), about.len());
    Some(format!("{version}-{size}-{}", changed.as_nanos()))
}

/// The key of a file as it is now. Its name counts too: the ending may tell its format, and the
/// links of a page to itself name it.
pub fn cache_key(input: &Path, options_hash: &str) -> io::Result<String> {
    let content = hash_file_full(input)?;
    let name = input.file_name().unwrap_or_default().to_string_lossy();
    Ok(hex(&Sha256::digest(format!(
        "{content}:{options_hash}:{name}"
    ))))
}

pub fn cache_get_markdown(cache_dir: &Path, key: &str) -> Option<String> {
    let mut text = String::new();
    let entry = fs::File::open(entry_path(cache_dir, key)).ok()?;
    GzDecoder::new(entry).read_to_string(&mut text).ok()?;
    Some(text)
}

pub fn cache_store_markdown(cache_dir: &Path, key: &str, markdown: &str) -> io::Result<()> {
    fs::create_dir_all(cache_dir)?;
    write_atomically(&entry_path(cache_dir, key), &gzip(markdown)?)?;
    drop_oldest(cache_dir, MAX_CACHE_BYTES)
}

pub fn cached_index(cache_dir: &Path, folder: &Path) -> PathBuf {
    let folder = folder.canonicalize().unwrap_or(folder.to_path_buf());
    let key = hex(&Sha256::digest(folder.as_os_str().as_encoded_bytes()));
    cache_dir.join(format!("{key}.md.index"))
}

pub fn cache_store_index(cache_dir: &Path, path: &Path, index: &[u8]) -> io::Result<()> {
    fs::create_dir_all(cache_dir)?;
    write_atomically(path, index)?;
    drop_oldest(cache_dir, MAX_CACHE_BYTES)
}

pub(crate) fn cache_store_folder<E: From<io::Error>>(
    cache_dir: &Path,
    key: &str,
    fill: impl FnOnce(&Path) -> Result<(), E>,
) -> Result<PathBuf, E> {
    let folder = cache_dir.join(format!("{key}.md.files"));
    fs::create_dir_all(&folder)?;
    fill(&folder).inspect_err(|_| {
        let _ = remove(&folder);
    })?;
    drop_oldest(cache_dir, MAX_CACHE_BYTES)?;
    Ok(folder)
}

pub fn cache_clear_all(cache_dir: &Path) -> io::Result<()> {
    let entries = entries(cache_dir)?.into_iter().map(|entry| entry.path());
    entries
        .chain(OLD_INDEXES.map(|name| cache_dir.join(name)))
        .map(|path| remove(&path))
        .fold(Ok(()), Result::and)
}

fn hash_file_full(path: &Path) -> io::Result<String> {
    let mut hasher = Sha256::new();
    let mut file = fs::File::open(path)?;
    let mut buffer = vec![0; HASH_BUFFER_BYTES];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => return Ok(hex(&hasher.finalize())),
            Ok(read) => hasher.update(&buffer[..read]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn entry_path(cache_dir: &Path, key: &str) -> PathBuf {
    cache_dir.join(format!("{key}.md.gz"))
}

fn entries(cache_dir: &Path) -> io::Result<Vec<DirEntry>> {
    let folder = match fs::read_dir(cache_dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        folder => folder?,
    };
    let is_an_entry = |file: &DirEntry| {
        let name = file.file_name();
        let key = name.to_str().and_then(|name| name.split_once(".md"));
        key.is_some_and(|(key, _)| {
            key.len() >= MIN_KEY_DIGITS && key.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
    };
    Ok(folder.flatten().filter(is_an_entry).collect())
}

fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let nonce = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_path = path.with_extension(format!("tmp.{}.{nonce}", std::process::id()));
    fs::write(&temp_path, bytes)?;
    fs::rename(&temp_path, path).inspect_err(|_| {
        let _ = fs::remove_file(&temp_path);
    })
}

fn gzip(text: &str) -> io::Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(text.as_bytes())?;
    encoder.finish()
}

fn drop_oldest(cache_dir: &Path, max_bytes: u64) -> io::Result<()> {
    let mut files: Vec<_> = entries(cache_dir)?
        .into_iter()
        .filter_map(|entry| {
            let about = entry.metadata().ok()?;
            Some((
                about.modified().ok()?,
                bytes_in(&entry.path()),
                entry.path(),
            ))
        })
        .collect();
    files.sort();
    let mut size: u64 = files.iter().map(|(_, bytes, _)| bytes).sum();
    files.pop();
    for (_, bytes, path) in files {
        if size <= max_bytes {
            break;
        }
        if remove(&path).is_ok() {
            size -= bytes;
        }
    }
    Ok(())
}

fn bytes_in(path: &Path) -> u64 {
    match fs::read_dir(path) {
        Ok(folder) => folder.flatten().map(|file| bytes_in(&file.path())).sum(),
        Err(_) => fs::metadata(path).map_or(0, |about| about.len()),
    }
}

fn remove(path: &Path) -> io::Result<()> {
    let removed = if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    match removed {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::{Duration, SystemTime};

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("oximd_cache_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn the_key_changes_with_the_content_the_options_and_the_name() {
        let dir = scratch_dir("key");
        let moved = dir.join("moved");
        fs::create_dir(&moved).unwrap();
        let [page, page_moved, other] =
            ["page.html", "moved/page.html", "page.xhtml"].map(|name| {
                fs::write(dir.join(name), "first").unwrap();
                dir.join(name)
            });
        let key = cache_key(&page, "v1").unwrap();
        assert_eq!(cache_key(&page_moved, "v1").unwrap(), key);
        assert_ne!(cache_key(&page, "v2").unwrap(), key);
        assert_ne!(cache_key(&other, "v1").unwrap(), key);
        fs::write(&page, "second").unwrap();
        assert_ne!(cache_key(&page, "v1").unwrap(), key);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_hash_of_a_file_is_its_sha256() {
        let dir = scratch_dir("hash");
        let file = dir.join("input.txt");
        fs::write(&file, "hello").unwrap();
        assert_eq!(
            hash_file_full(&file).unwrap(),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_entry_is_a_miss_until_it_is_stored_again() {
        let dir = scratch_dir("damaged");
        let key = "0".repeat(64);
        assert_eq!(cache_get_markdown(&dir, &key), None);
        cache_store_markdown(&dir, &key, "# One").unwrap();
        assert_eq!(cache_get_markdown(&dir, &key).as_deref(), Some("# One"));

        fs::write(entry_path(&dir, &key), "cut off").unwrap();
        assert_eq!(cache_get_markdown(&dir, &key), None);
        cache_store_markdown(&dir, &key, "# Two").unwrap();
        assert_eq!(cache_get_markdown(&dir, &key).as_deref(), Some("# Two"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn clearing_removes_all_that_a_cache_ever_left_and_nothing_else() {
        let dir = scratch_dir("clear");
        cache_store_markdown(&dir, &"a".repeat(64), "# Doc").unwrap();
        let half_written = format!("{}.md.tmp.41.0", "b".repeat(64));
        let of_an_earlier_version = format!("{}.md", "c".repeat(16));
        for name in [
            &half_written,
            &of_an_earlier_version,
            "cache_index.json",
            "index.json",
            "decade.md",
            "notes.md",
        ] {
            fs::write(dir.join(name), "text").unwrap();
        }
        cache_clear_all(&dir).unwrap();
        assert_eq!(names_in(&dir), ["decade.md", "notes.md"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_cache_that_was_never_used_is_already_clear() {
        let dir = scratch_dir("unused");
        cache_clear_all(&dir.join("cache")).unwrap();
        assert!(names_in(&dir).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_oldest_entries_make_room_whoever_stored_them() {
        let dir = scratch_dir("limit");
        let now = SystemTime::now();
        for (key, age) in [("a", 1), ("b", 3), ("c", 2)] {
            let path = entry_path(&dir, &key.repeat(64));
            fs::write(&path, [0; 100]).unwrap();
            let file = fs::File::options().write(true).open(path).unwrap();
            file.set_modified(now - Duration::from_secs(age)).unwrap();
        }
        drop_oldest(&dir, 300).unwrap();
        assert_eq!(names_in(&dir).len(), 3);
        drop_oldest(&dir, 250).unwrap();
        assert_eq!(
            names_in(&dir),
            ["a", "c"].map(|key| format!("{}.md.gz", key.repeat(64)))
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_folder_is_an_entry_like_any_other() {
        let dir = scratch_dir("folder");
        let key = "a".repeat(64);
        let book = |folder: &Path| -> io::Result<()> {
            fs::create_dir_all(folder.join("text_assets"))?;
            fs::write(folder.join("text_assets/saw.png"), [0; 300])?;
            fs::write(folder.join("text.md"), "# Saw")
        };
        let kept = cache_store_folder(&dir, &key, book).unwrap();
        assert_eq!(fs::read_to_string(kept.join("text.md")).unwrap(), "# Saw");
        assert_eq!(bytes_in(&kept), 305);

        drop_oldest(&dir, 100).unwrap();
        assert!(kept.is_dir(), "the newest entry stays, however large");
        let newer = entry_path(&dir, &"b".repeat(64));
        fs::write(&newer, [0; 9]).unwrap();
        let file = fs::File::options().write(true).open(newer).unwrap();
        let later = SystemTime::now() + Duration::from_secs(60);
        file.set_modified(later).unwrap();
        drop_oldest(&dir, 100).unwrap();
        assert!(!kept.exists());

        cache_store_folder(&dir, &key, book).unwrap();
        cache_clear_all(&dir).unwrap();
        assert!(names_in(&dir).is_empty());
        let failure = cache_store_folder(&dir, &key, |_| Err(io::Error::other("damaged")));
        assert_eq!(failure.unwrap_err().to_string(), "damaged");
        assert!(names_in(&dir).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_index_is_kept_by_folder_and_cleared_with_the_rest() {
        let dir = scratch_dir("index");
        let cache = dir.join("cache");
        let [books, notes] = ["books", "notes"].map(|name| {
            fs::create_dir(dir.join(name)).unwrap();
            cached_index(&cache, &dir.join(name))
        });
        assert_ne!(books, notes);
        assert_eq!(books, cached_index(&cache, &dir.join("notes/../books")));
        cache_store_index(&cache, &books, b"words").unwrap();
        assert_eq!(fs::read(&books).unwrap(), b"words");
        cache_clear_all(&cache).unwrap();
        assert!(names_in(&cache).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn concurrent_stores_do_not_lose_entries() {
        let dir = scratch_dir("concurrent");
        let keys: Vec<String> = (0..16).map(|entry| format!("{entry:064x}")).collect();
        thread::scope(|scope| {
            for key in &keys {
                scope.spawn(|| cache_store_markdown(&dir, key, key).unwrap());
            }
        });
        for key in &keys {
            assert_eq!(cache_get_markdown(&dir, key).as_ref(), Some(key));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_program_that_was_built_again_has_another_fingerprint() {
        let name = format!("oximd-build-{}", std::process::id());
        let program = std::env::temp_dir().join(name);
        fs::write(&program, "one").unwrap();
        let first = fingerprint_of(&program).unwrap();
        assert_eq!(fingerprint_of(&program).unwrap(), first);

        fs::write(&program, "other").unwrap();
        let second = fingerprint_of(&program).unwrap();
        let file = fs::File::options().write(true).open(&program).unwrap();
        file.set_modified(UNIX_EPOCH).unwrap();
        let third = fingerprint_of(&program).unwrap();
        fs::remove_file(&program).unwrap();

        assert_ne!(first, second);
        assert_ne!(second, third);
        assert!(build_fingerprint().is_some());
    }

    #[test]
    fn an_empty_home_variable_does_not_count_as_a_home() {
        let set = |value: &str| Some(std::ffi::OsString::from(value));

        assert_eq!(
            home_from(set(""), set("/home/reader")),
            Some(PathBuf::from("/home/reader"))
        );
        assert_eq!(
            home_from(set("C:\\Users\\reader"), set("/home/reader")),
            Some(PathBuf::from("C:\\Users\\reader"))
        );
        assert_eq!(home_from(set(""), set("")), None);
        assert_eq!(home_from(None, None), None);
    }

    #[test]
    fn the_cache_is_in_the_home_folder_unless_another_is_chosen() {
        let folder = |chosen: Option<&str>| {
            let folder = cache_dir_from(chosen.map(Into::into), Some("/home/ana".into()));
            folder.to_string_lossy().replace('\\', "/")
        };
        assert_eq!(folder(None), "/home/ana/.oximd/cache");
        assert_eq!(folder(Some("")), "/home/ana/.oximd/cache");
        assert_eq!(folder(Some("/data/cache")), "/data/cache");
    }
}
