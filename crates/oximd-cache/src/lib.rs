use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use oximd_core::CacheStats;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntryData {
    file_hash: String,
    file_path: String,
    file_size: u64,
    conversion_time: String,
    options_hash: String,
    markdown_path: String,
    metadata: serde_json::Value,
}

static CACHE_INDEX_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock_cache_index() -> std::sync::MutexGuard<'static, ()> {
    CACHE_INDEX_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn evict_key(cache_dir: &Path, cache_key: &str) -> Result<(), String> {
    let index_path = cache_index_path(cache_dir);
    let _guard = lock_cache_index();
    let mut index = load_cache_index(&index_path);
    remove_cache_entry(cache_key, cache_dir, &mut index);
    save_cache_index(&index_path, &index)
}

pub fn cache_get_markdown(
    cache_dir: &Path,
    pdf_path: &Path,
    options_hash: Option<&str>,
) -> Result<Option<String>, String> {
    let index_path = cache_index_path(cache_dir);
    let cache_key = make_cache_key(pdf_path, options_hash);
    let index = load_cache_index(&index_path);

    let Some(entry) = index.get(&cache_key).cloned() else {
        return Ok(None);
    };

    let current_hash = hash_file_full(pdf_path)?;
    if current_hash != entry.file_hash {
        evict_key(cache_dir, &cache_key)?;
        return Ok(None);
    }

    let md_path = cache_markdown_path(cache_dir, &cache_key);
    if !md_path.exists() {
        return Ok(None);
    }

    match read_gzip_text(&md_path) {
        Ok(text) => Ok(Some(text)),
        Err(_) => {
            let _ = fs::remove_file(&md_path);
            evict_key(cache_dir, &cache_key)?;
            Ok(None)
        }
    }
}

pub fn cache_store_markdown(
    cache_dir: &Path,
    pdf_path: &Path,
    markdown: &str,
    options_hash: Option<&str>,
    metadata: Option<serde_json::Value>,
    max_cache_size_mb: u64,
) -> Result<bool, String> {
    fs::create_dir_all(cache_dir).map_err(|err| err.to_string())?;
    let index_path = cache_index_path(cache_dir);
    let cache_key = make_cache_key(pdf_path, options_hash);
    let md_path = cache_markdown_path(cache_dir, &cache_key);

    write_gzip_text(&md_path, markdown)?;
    let entry = CacheEntryData {
        file_hash: hash_file_full(pdf_path)?,
        file_path: pdf_path
            .canonicalize()
            .unwrap_or_else(|_| pdf_path.to_path_buf())
            .to_string_lossy()
            .into_owned(),
        file_size: fs::metadata(pdf_path).map_err(|err| err.to_string())?.len(),
        conversion_time: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .to_string(),
        options_hash: options_hash.unwrap_or_default().to_string(),
        markdown_path: md_path.to_string_lossy().into_owned(),
        metadata: metadata.unwrap_or_else(|| serde_json::Value::Object(Default::default())),
    };

    let _guard = lock_cache_index();
    let mut index = load_cache_index(&index_path);
    index.insert(cache_key, entry);
    enforce_cache_size_limit(cache_dir, &mut index, max_cache_size_mb)?;
    save_cache_index(&index_path, &index)?;
    Ok(true)
}

pub fn cache_invalidate_path(cache_dir: &Path, pdf_path: &Path) -> Result<bool, String> {
    let pdf_path = pdf_path
        .canonicalize()
        .unwrap_or_else(|_| pdf_path.to_path_buf());
    let index_path = cache_index_path(cache_dir);
    let _guard = lock_cache_index();
    let mut index = load_cache_index(&index_path);

    let keys_to_remove: Vec<String> = index
        .iter()
        .filter(|(_, entry)| Path::new(&entry.file_path) == pdf_path)
        .map(|(key, _)| key.clone())
        .collect();

    for key in keys_to_remove {
        remove_cache_entry(&key, cache_dir, &mut index);
    }

    save_cache_index(&index_path, &index)?;
    Ok(true)
}

pub fn cache_clear_all(cache_dir: &Path) -> Result<bool, String> {
    let index_path = cache_index_path(cache_dir);
    let _guard = lock_cache_index();
    let mut index = load_cache_index(&index_path);
    let keys: Vec<String> = index.keys().cloned().collect();
    for key in keys {
        remove_cache_entry(&key, cache_dir, &mut index);
    }
    index.clear();
    save_cache_index(&index_path, &index)?;
    Ok(true)
}

pub fn cache_get_stats(cache_dir: &Path) -> Result<CacheStats, String> {
    let index_path = cache_index_path(cache_dir);
    let index = load_cache_index(&index_path);
    let total_size_bytes: u64 = index
        .values()
        .filter_map(|entry| {
            fs::metadata(&entry.markdown_path)
                .ok()
                .map(|meta| meta.len())
        })
        .sum();
    Ok(CacheStats {
        entries: index.len(),
        total_size_bytes,
        total_size_mb: (total_size_bytes as f64) / (1024.0 * 1024.0),
        cache_dir: cache_dir.to_string_lossy().into_owned(),
    })
}

pub fn make_cache_key(pdf_path: &Path, options_hash: Option<&str>) -> String {
    let path = pdf_path
        .canonicalize()
        .unwrap_or_else(|_| pdf_path.to_path_buf())
        .to_string_lossy()
        .into_owned();
    let mut hasher = Sha256::new();
    hasher.update(path.as_bytes());
    if let Some(value) = options_hash {
        hasher.update(b":");
        hasher.update(value.as_bytes());
    }
    format!("{:x}", hasher.finalize())
}

pub fn hash_file_full(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|err| err.to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 8192];
    loop {
        let bytes_read = file.read(&mut buffer).map_err(|err| err.to_string())?;
        if bytes_read == 0 {
            break;
        }
        hasher.update(&buffer[..bytes_read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn file_hash_prefix_from_path(path: &str) -> Result<String, String> {
    let hash = hash_file_full(&PathBuf::from(path))?;
    Ok(hash.chars().take(16).collect())
}

fn cache_index_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join("index.json")
}

fn cache_markdown_path(cache_dir: &Path, cache_key: &str) -> PathBuf {
    cache_dir.join(format!("{cache_key}.md.gz"))
}

fn load_cache_index(index_path: &Path) -> HashMap<String, CacheEntryData> {
    let Ok(raw) = fs::read_to_string(index_path) else {
        return HashMap::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

static TMP_INDEX_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn save_cache_index(
    index_path: &Path,
    index: &HashMap<String, CacheEntryData>,
) -> Result<(), String> {
    let payload = serde_json::to_string_pretty(index).map_err(|err| err.to_string())?;

    let nonce = TMP_INDEX_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp_path = index_path.with_extension(format!("tmp.{}.{nonce}", std::process::id()));
    fs::write(&tmp_path, payload).map_err(|err| err.to_string())?;
    fs::rename(&tmp_path, index_path).map_err(|err| {
        let _ = fs::remove_file(&tmp_path);
        err.to_string()
    })
}

fn read_gzip_text(path: &Path) -> Result<String, String> {
    let file = fs::File::open(path).map_err(|err| err.to_string())?;
    let mut decoder = GzDecoder::new(file);
    let mut text = String::new();
    decoder
        .read_to_string(&mut text)
        .map_err(|err| err.to_string())?;
    Ok(text)
}

fn write_gzip_text(path: &Path, text: &str) -> Result<(), String> {
    let file = fs::File::create(path).map_err(|err| err.to_string())?;
    let mut encoder = GzEncoder::new(file, Compression::default());
    encoder
        .write_all(text.as_bytes())
        .map_err(|err| err.to_string())?;
    encoder.finish().map_err(|err| err.to_string())?;
    Ok(())
}

fn remove_cache_entry(
    cache_key: &str,
    cache_dir: &Path,
    index: &mut HashMap<String, CacheEntryData>,
) {
    let md_path = cache_markdown_path(cache_dir, cache_key);
    let _ = fs::remove_file(md_path);
    index.remove(cache_key);
}

fn enforce_cache_size_limit(
    cache_dir: &Path,
    index: &mut HashMap<String, CacheEntryData>,
    max_cache_size_mb: u64,
) -> Result<(), String> {
    let max_size_bytes = max_cache_size_mb.saturating_mul(1024 * 1024);
    if max_size_bytes == 0 {
        return Ok(());
    }

    let mut entries: Vec<(String, u64, u64)> = index
        .iter()
        .map(|(key, entry)| {
            let size = fs::metadata(&entry.markdown_path)
                .map(|meta| meta.len())
                .unwrap_or(0);
            let age = entry.conversion_time.parse::<u64>().unwrap_or(0);
            (key.clone(), size, age)
        })
        .collect();
    let mut current_size: u64 = entries.iter().map(|(_, size, _)| *size).sum();
    if current_size <= max_size_bytes {
        return Ok(());
    }

    entries.sort_by_key(|(_, _, age)| *age);
    for (key, size, _) in entries {
        if current_size <= max_size_bytes {
            break;
        }
        remove_cache_entry(&key, cache_dir, index);
        current_size = current_size.saturating_sub(size);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_key_changes_with_options() {
        let path = PathBuf::from("example.pdf");
        let first = make_cache_key(&path, Some("a"));
        let second = make_cache_key(&path, Some("b"));
        assert_ne!(first, second);
    }

    #[test]
    fn file_hash_prefix_is_16_chars() {
        let tmp = std::env::temp_dir().join("oximd_cache_hash_test.txt");
        fs::write(&tmp, "hello").unwrap();
        let hash = file_hash_prefix_from_path(tmp.to_string_lossy().as_ref()).unwrap();
        assert_eq!(hash.len(), 16);
        let _ = fs::remove_file(tmp);
    }

    #[test]
    fn concurrent_stores_do_not_lose_entries() {
        use std::sync::Arc;
        use std::thread;

        let base =
            std::env::temp_dir().join(format!("oximd_cache_concurrent_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let cache_dir = base.join("cache");
        fs::create_dir_all(&cache_dir).unwrap();

        let n = 16usize;
        let files: Vec<PathBuf> = (0..n)
            .map(|i| {
                let p = base.join(format!("doc_{i}.pdf"));
                fs::write(&p, format!("pdf-content-{i}")).unwrap();
                p
            })
            .collect();
        let files = Arc::new(files);
        let cache_dir = Arc::new(cache_dir);

        let handles: Vec<_> = (0..n)
            .map(|i| {
                let files = Arc::clone(&files);
                let cache_dir = Arc::clone(&cache_dir);
                thread::spawn(move || {
                    cache_store_markdown(
                        cache_dir.as_path(),
                        files[i].as_path(),
                        &format!("# Markdown {i}"),
                        Some("opts-v1"),
                        None,
                        1024,
                    )
                    .unwrap();
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }

        let stats = cache_get_stats(cache_dir.as_path()).unwrap();
        assert_eq!(stats.entries, n, "concurrent stores lost cache entries");

        for i in 0..n {
            let got = cache_get_markdown(cache_dir.as_path(), files[i].as_path(), Some("opts-v1"))
                .unwrap();
            assert_eq!(got.as_deref(), Some(format!("# Markdown {i}").as_str()));
        }

        let _ = fs::remove_dir_all(&base);
    }
}
