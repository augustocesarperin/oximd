use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read, Seek};
use std::path::Path;

use epub::doc::{EpubDoc, NavPoint};
use oximd_core::Error;

use super::MarkupDocument;
use super::assets::{self, Assets};
use super::charset::decode_markup;
use super::css::Stylesheet;
use super::dom;
use super::html::{self, Notes, Page};
use oximd_markdown::Block;

const MAX_TOC_DEPTH: usize = 16;
const MAX_UNPACKED_ENTRY: u64 = 256 << 20;
const MAX_UNPACKED_TOTAL: u64 = 1 << 30;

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
    refuse_oversized_archive(input_path, MAX_UNPACKED_ENTRY, MAX_UNPACKED_TOTAL).is_ok()
        && EpubDoc::new(path).is_ok()
}

fn refuse_oversized_archive(input_path: &str, max_entry: u64, max_total: u64) -> Result<(), Error> {
    let file = File::open(input_path).map_err(|err| format!("Failed to open EPUB: {err}"))?;
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return Ok(());
    };
    let mut total = 0u64;
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index(index) else {
            continue;
        };
        let unpacked = io::copy(&mut entry.take(max_entry + 1), &mut io::sink())
            .map_err(|err| format!("Failed to unpack EPUB entry {index}: {err}"))?;
        total += unpacked;
        let limit = if unpacked > max_entry {
            Some(("one of its files", max_entry))
        } else {
            (total > max_total).then_some(("the book", max_total))
        };
        if let Some((what, bytes)) = limit {
            return Err(format!(
                "EPUB refused: {what} unpacks to more than {} MB",
                bytes >> 20
            )
            .into());
        }
    }
    Ok(())
}

pub(crate) fn extract_epub(
    input_path: &str,
    output_md: &str,
    export_images: bool,
    read_glyphs: bool,
) -> Result<MarkupDocument, Error> {
    let mut doc = open_epub(input_path)?;
    let spine: Vec<String> = doc.spine.iter().map(|item| item.idref.clone()).collect();
    if spine.is_empty() {
        return Err("EPUB has an empty spine (no readable chapters).".into());
    }

    let css_ids: HashMap<_, _> = doc
        .resources
        .iter()
        .filter(|(_, item)| item.mime.contains("css"))
        .map(|(id, item)| {
            (
                assets::normalize_path(&item.path.to_string_lossy().replace('\\', "/")),
                id.clone(),
            )
        })
        .collect();
    let mut styles = ChapterStyles::default();
    let mut titles = HashMap::new();
    toc_titles(&doc.toc, 1, &mut titles);
    let mut assets = Assets::new(output_md, export_images, read_glyphs);
    let mut notes = Notes::default();
    let mut links = html::Links::default();
    let mut paths = Vec::with_capacity(spine.len());
    let (book_title, front) = front_matter(&doc);
    let mut book = MarkupDocument::default();
    let mut first_heading: Option<String> = None;
    let mut code_styles = html::CodeStyles::default();
    for id in &spine {
        if let Some((content, _)) = doc.get_resource(id) {
            code_styles.read(&decode_markup(&content));
        }
    }

    for id in spine {
        let Some(item) = doc.resources.get(&id) else {
            book.missing_chapters.push(id);
            continue;
        };
        if !item.mime.contains("html") && !item.mime.contains("xml") {
            continue;
        }
        let path = assets::normalize_path(&item.path.to_string_lossy().replace('\\', "/"));
        let Some(page) = parse_chapter(&mut doc, &id) else {
            book.missing_chapters.push(path);
            continue;
        };
        let page = &page;
        let path = path.as_str();
        let dir = assets::parent_dir(path);
        let style = styles.for_page(page, dir, |file| {
            doc.get_resource(css_ids.get(file)?).map(|(bytes, _)| bytes)
        });
        let mut images = |reference: &str, usage| {
            assets.resolve(dir, reference, usage, |file| {
                doc.get_resource_by_path(file)
                    .or_else(|| image_by_name(&mut doc, file))
            })
        };
        let contents = titles.get(path).map_or(&[][..], Vec::as_slice);
        let mut blocks = html::convert(
            page,
            html::body(page),
            Page {
                contents,
                style,
                code_styles: &code_styles,
                path,
                web_page: false,
                notes: &mut notes,
                links: &mut links,
                images: &mut images,
            },
        );
        if blocks.is_empty() {
            continue;
        }
        if let Some(entry) = contents.first()
            && (contents.len() == 1 || !html::is_print_export(page))
        {
            head_with_contents_title(&mut blocks, entry);
        }
        if first_heading.is_none() {
            first_heading = blocks.iter().find_map(|block| match block {
                Block::Heading { text, .. } => Some(text.clone()),
                _ => None,
            });
        }
        paths.push(path.to_owned());
        book.chapters.push(blocks);
    }

    assets.finish()?;
    if book.chapters.is_empty() {
        return Err("EPUB spine contained no convertible XHTML chapters.".into());
    }
    let titled_by_the_book = book_title
        .as_deref()
        .zip(first_heading.as_deref())
        .is_some_and(|(title, heading)| same_title(title, heading));
    if !titled_by_the_book && !front.is_empty() {
        paths.insert(0, String::new());
        book.chapters.insert(0, front);
    }
    links.resolve(&notes, &paths, &mut book.chapters);
    Ok(book)
}

fn open_epub(input_path: &str) -> Result<EpubDoc<io::BufReader<File>>, Error> {
    refuse_oversized_archive(input_path, MAX_UNPACKED_ENTRY, MAX_UNPACKED_TOTAL)?;
    Ok(EpubDoc::new(input_path).map_err(|err| {
        let detail = err.to_string();
        if detail.contains("EOCD") || detail.contains("invalid Zip") {
            format!(
                "EPUB is corrupt or an incomplete download (the ZIP container is truncated): {detail}"
            )
        } else {
            format!("Failed to open EPUB container: {detail}")
        }
    })?)
}

fn head_with_contents_title(blocks: &mut Vec<Block>, entry: &html::ContentsTitle) {
    align_headings_to_depth(blocks, entry.level);
    let headed = blocks
        .iter()
        .take(4)
        .any(|block| matches!(block, Block::Heading { .. }));
    if !headed {
        blocks.insert(
            0,
            Block::Heading {
                level: entry.level,
                text: entry.text.clone(),
            },
        );
    }
}

fn same_title(a: &str, b: &str) -> bool {
    let key = |text: &str| {
        text.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    key(a) == key(b)
}

fn parse_chapter<R: Read + Seek>(doc: &mut EpubDoc<R>, id: &str) -> Option<dom::Dom> {
    doc.get_resource(id)
        .map(|(content, _)| dom::parse(&decode_markup(&content), true))
}

fn front_matter<R: Read + Seek>(doc: &EpubDoc<R>) -> (Option<String>, Vec<Block>) {
    let field = |name: &str| {
        doc.mdata(name)
            .map(|item| item.value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let Some(title) = field("title") else {
        return (None, Vec::new());
    };
    let mut front = vec![Block::Heading {
        level: 1,
        text: title.clone(),
    }];
    if let Some(author) = field("creator") {
        front.push(Block::Paragraph(format!("*{author}*")));
    }
    (Some(title), front)
}

#[derive(PartialEq)]
enum StyleSource {
    Linked(String),
    Inline(String),
}

#[derive(Default)]
struct ChapterStyles {
    files: HashMap<String, (String, Vec<String>)>,
    previous: Vec<StyleSource>,
    parsed: Stylesheet,
}

impl ChapterStyles {
    fn for_page(
        &mut self,
        page: &dom::Dom,
        dir: &str,
        mut load: impl FnMut(&str) -> Option<Vec<u8>>,
    ) -> &Stylesheet {
        let mut pending: Vec<_> = page
            .descendants(page.document())
            .filter_map(|node| {
                let el = page.element(node)?;
                if el.attr("disabled").is_some() {
                    return None;
                }
                match el.name() {
                    "style" => Some(StyleSource::Inline(page.text_content(node))),
                    "link" => {
                        let rel = el.attr("rel")?;
                        let has = |name| {
                            rel.split_ascii_whitespace()
                                .any(|t| t.eq_ignore_ascii_case(name))
                        };
                        if !has("stylesheet") || has("alternate") {
                            return None;
                        }
                        assets::resource_path(dir, el.attr("href")?).map(StyleSource::Linked)
                    }
                    _ => None,
                }
            })
            .collect();
        let mut sources = Vec::new();
        let mut seen = HashSet::new();
        while let Some(source) = pending.pop() {
            match &source {
                StyleSource::Inline(css) => {
                    pending.extend(imports(css, dir).into_iter().map(StyleSource::Linked))
                }
                StyleSource::Linked(path) => {
                    if !seen.insert(path.clone()) {
                        continue;
                    }
                    let (_, children) = self.files.entry(path.clone()).or_insert_with(|| {
                        let css = load(path)
                            .map(|data| decode_markup(&data).into_owned())
                            .unwrap_or_default();
                        let children = imports(&css, assets::parent_dir(path));
                        (css, children)
                    });
                    pending.extend(children.iter().cloned().map(StyleSource::Linked));
                }
            }
            sources.push(source);
        }
        if sources != self.previous {
            self.parsed = Stylesheet::parse(sources.iter().rev().map(|source| match source {
                StyleSource::Linked(path) => self.files[path].0.as_str(),
                StyleSource::Inline(css) => css.as_str(),
            }));
            self.previous = sources;
        }
        &self.parsed
    }
}

fn imports(css: &str, dir: &str) -> Vec<String> {
    let header = css.split('{').next().unwrap_or("");
    if !header.contains('@') {
        return Vec::new();
    }
    super::css::strip_comments(header)
        .split(';')
        .filter_map(|rule| {
            let rule = rule.trim();
            if !rule.get(..7)?.eq_ignore_ascii_case("@import") {
                return None;
            }
            let value = rule[7..].trim();
            let quoted = if value
                .get(..4)
                .is_some_and(|s| s.eq_ignore_ascii_case("url("))
            {
                value[4..].strip_suffix(')')?.trim()
            } else if value.starts_with(['\'', '"']) && value.ends_with(value.as_bytes()[0] as char)
            {
                value
            } else {
                return None;
            };
            assets::resource_path(dir, quoted.trim_matches(['\'', '"']))
        })
        .collect()
}

fn align_headings_to_depth(blocks: &mut [Block], depth: usize) {
    let Some(top) = blocks
        .iter()
        .filter_map(|block| match block {
            Block::Heading { level, .. } => Some(*level),
            _ => None,
        })
        .min()
    else {
        return;
    };
    for block in blocks.iter_mut() {
        if let Block::Heading { level, .. } = block {
            *level = (*level + depth).saturating_sub(top).clamp(1, 6);
        }
    }
}

fn toc_titles(
    points: &[NavPoint],
    depth: usize,
    titles: &mut HashMap<String, Vec<html::ContentsTitle>>,
) {
    if depth > MAX_TOC_DEPTH {
        return;
    }
    for point in points {
        let content = point.content.to_string_lossy().replace('\\', "/");
        let (file, fragment) = content.split_once('#').unwrap_or((&content, ""));
        let path = assets::normalize_path(file);
        let label = point.label.trim();
        if !path.is_empty() && !label.is_empty() {
            titles.entry(path).or_default().push(html::ContentsTitle {
                fragment: fragment.to_owned(),
                level: depth.min(6),
                text: label.to_owned(),
            });
        }
        toc_titles(&point.children, depth + 1, titles);
    }
}

fn image_by_name<R: Read + Seek>(doc: &mut EpubDoc<R>, path: &str) -> Option<Vec<u8>> {
    let wanted = path.rsplit('/').next()?.to_ascii_lowercase();
    let found = doc.resources.values().find_map(|item| {
        let candidate = item.path.to_string_lossy().replace('\\', "/");
        let name = candidate.rsplit('/').next()?.to_ascii_lowercase();
        (item.mime.starts_with("image/") && name == wanted).then_some(candidate)
    })?;
    doc.get_resource_by_path(&found)
}

#[cfg(test)]
mod tests;
