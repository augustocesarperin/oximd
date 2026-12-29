use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const SPACER_PIXELS: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageUse {
    Asset,
    Code,
}

pub(crate) struct Assets {
    pub(crate) dir: PathBuf,
    pub(crate) dir_name: String,
    enabled: bool,
    write_error: Option<std::io::Error>,
    read_glyphs: bool,
    glyphs: HashMap<String, Option<String>>,
    pub(crate) written: HashMap<String, String>,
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
        Self {
            dir,
            dir_name,
            enabled,
            write_error: None,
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

    pub(crate) fn finish(self) -> std::io::Result<()> {
        self.write_error.map_or(Ok(()), Err)
    }

    fn save(&mut self, key: &str, load: impl FnOnce() -> Option<Vec<u8>>) -> Option<String> {
        if let Some(link) = self.written.get(key) {
            return Some(link.clone());
        }
        let bytes = load().filter(|bytes| !bytes.is_empty() && !is_a_spacer(bytes))?;
        let base = key.rsplit('/').next().unwrap_or(key);
        let name = format!(
            "{:03}_{}",
            self.written.len() + 1,
            sanitize_asset_name(base)
        );
        if let Err(error) =
            fs::create_dir_all(&self.dir).and_then(|_| fs::write(self.dir.join(&name), bytes))
        {
            self.write_error.get_or_insert(error);
            return None;
        }
        let link = format!("{}/{name}", self.dir_name);
        self.written.insert(key.to_string(), link.clone());
        Some(link)
    }
}

fn is_a_spacer(bytes: &[u8]) -> bool {
    pixel_size(bytes).is_some_and(|(width, height)| width.min(height) <= SPACER_PIXELS)
}

fn pixel_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if let [b'G', b'I', b'F', _, _, _, w0, w1, h0, h1, ..] = *bytes {
        let side = |low, high| u32::from(u16::from_le_bytes([low, high]));
        return Some((side(w0, w1), side(h0, h1)));
    }
    let picture = image::ImageReader::new(std::io::Cursor::new(bytes));
    picture.with_guessed_format().ok()?.into_dimensions().ok()
}

pub(crate) fn sanitize_asset_name(name: &str) -> String {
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

pub(crate) fn join_path(dir: &str, relative: &str) -> String {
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

pub(crate) fn percent_decode(input: &str) -> String {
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
