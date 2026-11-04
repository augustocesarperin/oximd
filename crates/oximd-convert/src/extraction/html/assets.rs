use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageUse {
    Asset,
    Code,
}

pub(crate) struct Assets {
    pub(super) dir: PathBuf,
    pub(super) dir_name: String,
    enabled: bool,
    read_glyphs: bool,
    glyphs: HashMap<String, Option<String>>,
    pub(super) written: HashMap<String, String>,
}

impl Assets {
    pub(crate) fn new(output_md: &str, enabled: bool, read_glyphs: bool) -> Self {
        let output = Path::new(output_md);
        let stem = output
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("output");
        let dir_name = format!("{stem}_assets");
        let dir = output.with_file_name(&dir_name);
        if enabled {
            remove_written_assets(&dir);
        }
        Self {
            dir,
            dir_name,
            enabled,
            read_glyphs,
            glyphs: HashMap::new(),
            written: HashMap::new(),
        }
    }

    pub(crate) fn resolve(
        &mut self,
        dir: &str,
        reference: &str,
        usage: ImageUse,
        load: impl FnOnce(&str) -> Option<Vec<u8>>,
    ) -> Option<String> {
        match usage {
            ImageUse::Asset if self.enabled => {
                let key = resource_path(dir, reference)?;
                self.save(&key, || load(&key))
            }
            ImageUse::Code if self.read_glyphs => {
                let key = resource_path(dir, reference)?;
                self.glyphs
                    .entry(key)
                    .or_insert_with_key(|file| {
                        let bytes = load(file)?;
                        crate::extraction::ocr::read_code_glyph(&bytes)
                    })
                    .clone()
            }
            _ => None,
        }
    }

    fn save(&mut self, key: &str, load: impl FnOnce() -> Option<Vec<u8>>) -> Option<String> {
        if let Some(link) = self.written.get(key) {
            return Some(link.clone());
        }
        let bytes = load().filter(|bytes| !bytes.is_empty())?;
        fs::create_dir_all(&self.dir).ok()?;
        let base = key.rsplit('/').next().unwrap_or(key);
        let name = format!(
            "{:03}_{}",
            self.written.len() + 1,
            sanitize_asset_name(base)
        );
        fs::write(self.dir.join(&name), bytes).ok()?;
        let link = format!("{}/{name}", self.dir_name);
        self.written.insert(key.to_string(), link.clone());
        Some(link)
    }
}

pub(super) fn remove_written_assets(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let numbered = name.len() > 4
            && name.as_bytes()[..3].iter().all(u8::is_ascii_digit)
            && name.as_bytes()[3] == b'_';
        if numbered && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

pub(super) fn sanitize_asset_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if name.is_empty() {
        "image".to_string()
    } else {
        name
    }
}

pub(crate) fn parent_dir(path: &str) -> &str {
    path.rfind('/').map_or("", |at| &path[..at])
}

pub(crate) fn normalize_path(path: &str) -> String {
    let path = path.split('#').next().unwrap_or(path);
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

pub(super) fn join_path(dir: &str, relative: &str) -> String {
    match relative.strip_prefix('/') {
        Some(absolute) => normalize_path(absolute),
        None if dir.is_empty() => normalize_path(relative),
        None => normalize_path(&format!("{dir}/{relative}")),
    }
}

pub(crate) fn resource_path(dir: &str, reference: &str) -> Option<String> {
    let reference = reference.trim();
    let lower = reference.to_ascii_lowercase();
    let remote = lower.contains("://")
        || lower.starts_with("data:")
        || lower.starts_with("mailto:")
        || reference.starts_with("//");
    if reference.is_empty() || remote {
        return None;
    }
    let path = reference.split(['#', '?']).next().unwrap_or(reference);
    let joined = join_path(dir, &percent_decode(path));
    (!joined.is_empty()).then_some(joined)
}

pub(super) fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escaped = (bytes[index] == b'%')
            .then(|| bytes.get(index + 1..index + 3))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escaped {
            Some(byte) => {
                out.push(byte);
                index += 3;
            }
            None => {
                out.push(bytes[index]);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
