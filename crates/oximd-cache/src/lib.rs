use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntry {
    file_hash: String,
    file_path: String,
    file_size: u64,
    conversion_time: String,
    options_hash: String,
    markdown_path: String,
}

type CacheIndex = HashMap<String, CacheEntry>;

const HASH_BUFFER_BYTES: usize = 64 << 10;

static INDEX_LOCK: Mutex<()> = Mutex::new(());
static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

fn lock_index() -> MutexGuard<'static, ()> {
    INDEX_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn cache_get_markdown(
    cache_dir: &Path,
    pdf_path: &Path,
    options_hash: Option<&str>,
) -> io::Result<Option<String>> {
    let cache_key = make_cache_key(pdf_path, options_hash);
    let Some(entry) = load_index(cache_dir).remove(&cache_key) else {
        return Ok(None);
    };
    if hash_file_full(pdf_path)? != entry.file_hash {
        evict(cache_dir, &cache_key)?;
        return Ok(None);
    }
    let markdown_path = markdown_path(cache_dir, &cache_key);
    if !markdown_path.exists() {
        return Ok(None);
    }
    match read_gzip_text(&markdown_path) {
        Ok(text) => Ok(Some(text)),
        Err(_) => {
            evict(cache_dir, &cache_key)?;
            Ok(None)
        }
    }
}

pub fn cache_store_markdown(
    cache_dir: &Path,
    pdf_path: &Path,
    markdown: &str,
    options_hash: Option<&str>,
    max_cache_size_mb: u64,
) -> io::Result<()> {
    fs::create_dir_all(cache_dir)?;
    let cache_key = make_cache_key(pdf_path, options_hash);
    let markdown_path = markdown_path(cache_dir, &cache_key);
    write_atomically(&markdown_path, &gzip(markdown)?)?;
    let entry = CacheEntry {
        file_hash: hash_file_full(pdf_path)?,
        file_path: canonical_display(pdf_path),
        file_size: fs::metadata(pdf_path)?.len(),
        conversion_time: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .to_string(),
        options_hash: options_hash.unwrap_or_default().to_string(),
        markdown_path: markdown_path.to_string_lossy().into_owned(),
    };

    let _guard = lock_index();
    let mut index = load_index(cache_dir);
    index.insert(cache_key, entry);
    enforce_size_limit(cache_dir, &mut index, max_cache_size_mb);
    save_index(cache_dir, &index)
}

pub fn cache_clear_all(cache_dir: &Path) -> io::Result<()> {
    let _guard = lock_index();
    let mut index = load_index(cache_dir);
    for key in index.keys() {
        let _ = fs::remove_file(markdown_path(cache_dir, key));
    }
    index.clear();
    save_index(cache_dir, &index)
}

pub fn make_cache_key(pdf_path: &Path, options_hash: Option<&str>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(canonical_display(pdf_path).as_bytes());
    if let Some(value) = options_hash {
        hasher.update(b":");
        hasher.update(value.as_bytes());
    }
    hex(&hasher.finalize())
}

pub fn hash_file_full(path: &Path) -> io::Result<String> {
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

pub fn file_hash_prefix_from_path(path: &str) -> io::Result<String> {
    let mut hash = hash_file_full(Path::new(path))?;
    hash.truncate(16);
    Ok(hash)
}

fn canonical_display(path: &Path) -> String {
    path.canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn index_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join("index.json")
}

fn markdown_path(cache_dir: &Path, cache_key: &str) -> PathBuf {
    cache_dir.join(format!("{cache_key}.md.gz"))
}

fn load_index(cache_dir: &Path) -> CacheIndex {
    fs::read_to_string(index_path(cache_dir))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_index(cache_dir: &Path, index: &CacheIndex) -> io::Result<()> {
    write_atomically(&index_path(cache_dir), &serde_json::to_vec_pretty(index)?)
}

fn evict(cache_dir: &Path, cache_key: &str) -> io::Result<()> {
    let _guard = lock_index();
    let mut index = load_index(cache_dir);
    remove_entry(cache_dir, &mut index, cache_key);
    save_index(cache_dir, &index)
}

fn remove_entry(cache_dir: &Path, index: &mut CacheIndex, cache_key: &str) {
    let _ = fs::remove_file(markdown_path(cache_dir, cache_key));
    index.remove(cache_key);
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

fn read_gzip_text(path: &Path) -> io::Result<String> {
    let mut text = String::new();
    GzDecoder::new(fs::File::open(path)?).read_to_string(&mut text)?;
    Ok(text)
}

fn enforce_size_limit(cache_dir: &Path, index: &mut CacheIndex, max_cache_size_mb: u64) {
    let max_size_bytes = max_cache_size_mb.saturating_mul(1024 * 1024);
    if max_size_bytes == 0 {
        return;
    }
    let mut entries: Vec<(String, u64, u64)> = index
        .iter()
        .map(|(key, entry)| {
            let size = fs::metadata(&entry.markdown_path).map_or(0, |meta| meta.len());
            let age = entry.conversion_time.parse::<u64>().unwrap_or(0);
            (key.clone(), size, age)
        })
        .collect();
    let mut current_size: u64 = entries.iter().map(|(_, size, _)| size).sum();
    entries.sort_by_key(|(_, _, age)| *age);
    for (key, size, _) in entries {
        if current_size <= max_size_bytes {
            break;
        }
        remove_entry(cache_dir, index, &key);
        current_size = current_size.saturating_sub(size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("oximd_cache_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn cache_key_changes_with_options() {
        let path = PathBuf::from("example.pdf");
        assert_ne!(
            make_cache_key(&path, Some("a")),
            make_cache_key(&path, Some("b"))
        );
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
        assert_eq!(
            file_hash_prefix_from_path(&file.to_string_lossy()).unwrap(),
            "2cf24dba5fb0a30e"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_changed_input_misses_the_cache_and_drops_its_entry() {
        let dir = scratch_dir("stale");
        let cache_dir = dir.join("cache");
        let input = dir.join("doc.pdf");
        fs::write(&input, "first").unwrap();
        cache_store_markdown(&cache_dir, &input, "# One", Some("v1"), 1024).unwrap();
        assert_eq!(
            cache_get_markdown(&cache_dir, &input, Some("v1"))
                .unwrap()
                .as_deref(),
            Some("# One")
        );

        fs::write(&input, "second").unwrap();
        assert_eq!(
            cache_get_markdown(&cache_dir, &input, Some("v1")).unwrap(),
            None
        );
        assert!(load_index(&cache_dir).is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn clearing_removes_every_entry_and_file() {
        let dir = scratch_dir("clear");
        let cache_dir = dir.join("cache");
        let input = dir.join("doc.pdf");
        fs::write(&input, "content").unwrap();
        cache_store_markdown(&cache_dir, &input, "# Doc", None, 1024).unwrap();
        cache_clear_all(&cache_dir).unwrap();
        assert!(load_index(&cache_dir).is_empty());
        assert_eq!(cache_get_markdown(&cache_dir, &input, None).unwrap(), None);
        let gz_files = fs::read_dir(&cache_dir)
            .unwrap()
            .filter(|entry| {
                entry
                    .as_ref()
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|ext| ext == "gz")
            })
            .count();
        assert_eq!(gz_files, 0);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn concurrent_stores_do_not_lose_entries() {
        let dir = scratch_dir("concurrent");
        let cache_dir = dir.join("cache");
        let files: Vec<PathBuf> = (0..16)
            .map(|i| {
                let path = dir.join(format!("doc_{i}.pdf"));
                fs::write(&path, format!("pdf-content-{i}")).unwrap();
                path
            })
            .collect();

        thread::scope(|scope| {
            for (i, file) in files.iter().enumerate() {
                let cache_dir = &cache_dir;
                scope.spawn(move || {
                    cache_store_markdown(
                        cache_dir,
                        file,
                        &format!("# Markdown {i}"),
                        Some("v1"),
                        1024,
                    )
                    .unwrap();
                });
            }
        });

        assert_eq!(load_index(&cache_dir).len(), files.len());
        for (i, file) in files.iter().enumerate() {
            let got = cache_get_markdown(&cache_dir, file, Some("v1")).unwrap();
            assert_eq!(got, Some(format!("# Markdown {i}")));
        }
        let _ = fs::remove_dir_all(dir);
    }
}
