use std::fs::File;
use std::io::Read;
use std::path::Path;

use epub::doc::EpubDoc;
use once_cell::sync::Lazy;
use regex::Regex;

static HTML_NOISE_BLOCK_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?is)<style\b[^>]*>.*?</style>|<script\b[^>]*>.*?</script>")
        .expect("valid html noise regex")
});

pub fn file_looks_like_epub(input_path: &str) -> bool {
    let path = Path::new(input_path);
    if path
        .extension()
        .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("epub"))
    {
        return true;
    }

    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut header = [0u8; 64];
    let Ok(read) = file.read(&mut header) else {
        return false;
    };
    let header = &header[..read];
    if !header.starts_with(b"PK\x03\x04") {
        return false;
    }
    if header
        .windows(20)
        .any(|window| window == b"application/epub+zip")
    {
        return true;
    }
    EpubDoc::new(path).is_ok()
}

pub fn convert_epub_to_markdown(input_path: &str) -> Result<String, String> {
    let mut doc =
        EpubDoc::new(input_path).map_err(|err| format!("Failed to open EPUB container: {err}"))?;

    let mut markdown = String::new();
    let title = doc
        .mdata("title")
        .map(|item| item.value.trim().to_string())
        .filter(|value| !value.is_empty());
    if let Some(title) = title {
        markdown.push_str("# ");
        markdown.push_str(title.as_str());
        markdown.push_str("\n\n");
        let author = doc
            .mdata("creator")
            .map(|item| item.value.trim().to_string())
            .filter(|value| !value.is_empty());
        if let Some(author) = author {
            markdown.push_str("*");
            markdown.push_str(author.as_str());
            markdown.push_str("*\n\n");
        }
    }

    let spine_ids: Vec<String> = doc.spine.iter().map(|item| item.idref.clone()).collect();
    if spine_ids.is_empty() {
        return Err("EPUB has an empty spine (no readable chapters).".to_string());
    }

    let mut converted_chapters = 0usize;
    for id in spine_ids {
        let Some((content, mime)) = doc.get_resource_str(id.as_str()) else {
            continue;
        };
        if !mime.contains("html") && !mime.contains("xml") {
            continue;
        }
        let cleaned = HTML_NOISE_BLOCK_RE.replace_all(content.as_str(), " ");
        let chapter_markdown = html2md::parse_html(cleaned.as_ref());
        let trimmed = chapter_markdown.trim();
        if trimmed.is_empty() {
            continue;
        }
        markdown.push_str(trimmed);
        markdown.push_str("\n\n");
        converted_chapters += 1;
    }

    if converted_chapters == 0 {
        return Err("EPUB spine contained no convertible XHTML chapters.".to_string());
    }

    Ok(collapse_blank_runs(markdown.as_str()))
}

fn collapse_blank_runs(markdown: &str) -> String {
    let normalized = markdown.replace('\u{a0}', " ");
    let mut out = String::with_capacity(normalized.len());
    let mut blank_streak = 0usize;
    for line in normalized.lines() {
        if line.trim().is_empty() {
            blank_streak += 1;
            if blank_streak > 1 {
                continue;
            }
            out.push('\n');
        } else {
            blank_streak = 0;
            out.push_str(line.trim_end());
            out.push('\n');
        }
    }
    let trimmed = out.trim_end();
    let mut result = String::with_capacity(trimmed.len() + 1);
    result.push_str(trimmed);
    result.push('\n');
    result
}
