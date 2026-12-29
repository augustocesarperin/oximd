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
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn convert_epub_to_markdown(
        input_path: &str,
        output_md: &str,
        export_images: bool,
    ) -> Result<String, Error> {
        Ok(extract_epub(input_path, output_md, export_images, false)?.markdown(false, false))
    }

    #[test]
    fn chapter_styles_follow_local_links_in_document_order() {
        use super::super::css::FontSize;
        let mut styles = ChapterStyles::default();
        let mut loaded = Vec::new();
        let mut size = |tags: &str| {
            let page = dom::parse(&format!("<html><head>{tags}</head></html>"), true);
            styles
                .for_page(&page, "book/text", |path| {
                    loaded.push(path.to_owned());
                    Some(match path {
                        "book/main.css" => b"@import url(lib/base.css);".to_vec(),
                        "book/lib/base.css" => {
                            b"@import '../main.css'; .summary {font-size: 12pt}".to_vec()
                        }
                        "book/cover.css" => b".summary {font-size: 0}".to_vec(),
                        _ => panic!("unexpected stylesheet: {path}"),
                    })
                })
                .class_size("p", "summary")
        };
        let book = "<link rel='StyleSheet' href='../main.css'/>";
        let cover = "<link rel='stylesheet' href='../cover.css'/>";
        let inline = "<style>.summary {font-size:0}</style>";
        assert_eq!(size(cover), Some(FontSize::Zero));
        assert_eq!(size(book), Some(FontSize::Sized));
        assert_eq!(size(&format!("{inline}{book}")), Some(FontSize::Sized));
        assert_eq!(size(&format!("{book}{inline}")), Some(FontSize::Zero));
        assert_eq!(size(""), None);
        assert_eq!(loaded.len(), 3);
    }

    fn write_epub(path: &Path, chapters: &[(&str, &str)]) {
        write_encoded_epub(path, chapters, |text| text.as_bytes().to_vec());
    }

    fn write_encoded_epub(
        path: &Path,
        chapters: &[(&str, &str)],
        encode: impl Fn(&str) -> Vec<u8>,
    ) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        let stored =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zip.start_file("mimetype", stored).unwrap();
        zip.write_all(b"application/epub+zip").unwrap();
        zip.start_file("META-INF/container.xml", stored).unwrap();
        zip.write_all(br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#).unwrap();
        let manifest: String = (0..chapters.len())
            .map(|i| {
                format!(r#"<item id="c{i}" href="c{i}.xhtml" media-type="application/xhtml+xml"/>"#)
            })
            .chain(std::iter::once(
                r#"<item id="css" href="book.css" media-type="text/css"/>"#.to_string(),
            ))
            .collect();
        let spine: String = (0..chapters.len())
            .map(|i| format!(r#"<itemref idref="c{i}"/>"#))
            .collect();
        zip.start_file("OEBPS/content.opf", stored).unwrap();
        write!(zip, r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">sample</dc:identifier><dc:title>Sample Book</dc:title><dc:language>en</dc:language></metadata><manifest>{manifest}</manifest><spine>{spine}</spine></package>"#).unwrap();
        zip.start_file("OEBPS/book.css", stored).unwrap();
        zip.write_all(b"p.listing { font-family: \"Courier New\", monospace }")
            .unwrap();
        for (i, (title, body)) in chapters.iter().enumerate() {
            zip.start_file(format!("OEBPS/c{i}.xhtml"), stored).unwrap();
            let page = format!(
                r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>{title}</title><link rel="stylesheet" href="book.css"/></head><body><h1>{title}</h1>{body}</body></html>"#
            );
            zip.write_all(&encode(&page)).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn forward_links_follow_real_spine_headings_and_disambiguate_titles() {
        let dir = std::env::temp_dir().join(format!("tp_links_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let book = dir.join("links.epub");
        write_epub(
            &book,
            &[
                (
                    "Intro",
                    r##"<ul><li><a href="c1.md">Next</a></li><li><a href="c1.xhtml#detail">more</a></li><li><a href="missing.xhtml">gone</a></li></ul>"##,
                ),
                ("Intro", r#"<h2 id="detail">Read This</h2>"#),
            ],
        );
        let md = convert_epub_to_markdown(
            book.to_str().unwrap(),
            dir.join("links.md").to_str().unwrap(),
            false,
        )
        .unwrap();
        assert!(
            md.contains("- [Next](#intro-1)\n- [more](#read-this)\n- gone"),
            "{md}"
        );
        assert!(!md.contains('\0'));
        fs::remove_file(book).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn chapters_convert_in_spine_order_with_their_structure() {
        let dir = std::env::temp_dir().join(format!("tp_epub_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let book = dir.join("sample.epub");
        write_epub(
            &book,
            &[
                (
                    "Chapter One",
                    r##"<p><a id="page_1"/>Opening words<a epub:type="noteref" href="c1.xhtml#n1">1</a>.</p><ul><li>first point</li><li>second point</li></ul>"##,
                ),
                (
                    "Chapter Two",
                    r#"<p>Use <code>cargo build</code> here.</p><p class="listing">let x = 1;<br/>let y = 2;</p><table><tr><th>Name</th><th>Qty</th></tr><tr><td>Apple</td><td>3</td></tr></table><aside epub:type="footnote" id="n1"><p>The note.</p></aside>"#,
                ),
            ],
        );
        let md = convert_epub_to_markdown(
            book.to_str().unwrap(),
            dir.join("sample.md").to_str().unwrap(),
            false,
        )
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(
            md,
            "# Sample Book\n\n# Chapter One\n\nOpening words[^1].\n- first point\n- second point\n\n# Chapter Two\n\nUse `cargo build` here.\n\n```\nlet x = 1;\nlet y = 2;\n```\n\n| Name | Qty |\n| --- | --- |\n| Apple | 3 |\n\n[^1]: The note."
        );
    }

    #[test]
    fn a_style_named_code_holds_code_where_its_lines_in_the_whole_book_look_it() {
        let dir = std::env::temp_dir().join(format!("tp_epub_code_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let book = dir.join("styles.epub");
        let link =
            r#"<p class="codelink"><a href="http://example.org/a_b/c_d.rs">a_b/c_d.rs</a></p>"#;
        let remark = r#"<p class="codenote">The loop ends when the list is empty.</p>"#;
        write_epub(
            &book,
            &[
                (
                    "One",
                    &format!(
                        r#"{}{}<p class="code">for x in &amp;xs {{</p><p class="code1"><b>if</b> x &gt; 0 {{</p><p class="code2">sum += x;</p><p class="code1">}}</p><p class="code">}}</p><p class="codetitle">Adding the numbers</p>"#,
                        link.repeat(6),
                        remark.repeat(6)
                    ),
                ),
                ("Two", r#"<p>Then:</p><p class="code3a">print(sum)</p>"#),
            ],
        );
        let md = convert_epub_to_markdown(
            book.to_str().unwrap(),
            dir.join("styles.md").to_str().unwrap(),
            false,
        )
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
        assert!(
            md.contains(
                "```\nfor x in &xs {\nif x > 0 {\nsum += x;\n}\n}\n```\n\nAdding the numbers"
            ),
            "{md}"
        );
        assert!(md.ends_with("Then:\n\n```\nprint(sum)\n```"), "{md}");
        assert_eq!(md.matches("```").count(), 4, "{md}");
    }

    #[test]
    fn chapters_stored_in_utf16_are_not_lost() {
        let dir = std::env::temp_dir().join(format!("tp_epub_utf16_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let book = dir.join("wide.epub");
        write_encoded_epub(&book, &[("Capítulo Um", "<p>Começo.</p>")], |text| {
            let marked = format!("\u{feff}{text}");
            marked.encode_utf16().flat_map(u16::to_le_bytes).collect()
        });
        let md = convert_epub_to_markdown(
            book.to_str().unwrap(),
            dir.join("wide.md").to_str().unwrap(),
            false,
        );
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(md.unwrap(), "# Sample Book\n\n# Capítulo Um\n\nComeço.");
    }

    #[test]
    fn a_title_page_that_repeats_the_book_title_is_not_preceded_by_it() {
        let dir = std::env::temp_dir().join(format!("tp_epub_title_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let book = dir.join("titled.epub");
        write_epub(
            &book,
            &[
                ("Sample Book", "<p>A short subtitle.</p>"),
                ("Chapter One", "<p>Opening words.</p>"),
            ],
        );

        let md = convert_epub_to_markdown(
            book.to_str().unwrap(),
            dir.join("titled.md").to_str().unwrap(),
            false,
        )
        .unwrap();
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(
            md,
            "# Sample Book\n\nA short subtitle.\n\n# Chapter One\n\nOpening words."
        );
    }

    #[test]
    fn a_chapter_heading_sits_at_its_depth_in_the_contents() {
        let mut blocks = vec![
            Block::Heading {
                level: 2,
                text: "Chapter 1".to_string(),
            },
            Block::Paragraph("Text.".to_string()),
            Block::Heading {
                level: 3,
                text: "First section".to_string(),
            },
        ];
        align_headings_to_depth(&mut blocks, 1);
        let levels: Vec<usize> = blocks
            .iter()
            .filter_map(|block| match block {
                Block::Heading { level, .. } => Some(*level),
                _ => None,
            })
            .collect();
        assert_eq!(levels, vec![1, 2]);
    }

    #[test]
    fn a_broken_container_is_an_error() {
        let dir = std::env::temp_dir().join(format!("tp_epub_bad_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let book = dir.join("broken.epub");
        fs::write(&book, b"PK\x03\x04 truncated").unwrap();
        let result = convert_epub_to_markdown(
            book.to_str().unwrap(),
            dir.join("broken.md").to_str().unwrap(),
            false,
        );
        let _ = fs::remove_dir_all(&dir);
        assert!(result.is_err());
    }

    #[test]
    fn an_archive_that_unpacks_past_the_limit_is_refused() {
        let dir = std::env::temp_dir().join(format!("tp_epub_bomb_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let book = dir.join("bomb.epub");
        write_epub(&book, &[("One", "<p>Text.</p>")]);
        let mut zip = zip::ZipWriter::new_append(
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&book)
                .unwrap(),
        )
        .unwrap();
        let deflated =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("OEBPS/padding.bin", deflated).unwrap();
        zip.write_all(&vec![0u8; 3 << 20]).unwrap();
        zip.finish().unwrap();
        let book = book.to_string_lossy().to_string();

        assert!(refuse_oversized_archive(&book, 1 << 20, 8 << 20).is_err());
        assert!(refuse_oversized_archive(&book, 4 << 20, 2 << 20).is_err());
        assert!(refuse_oversized_archive(&book, 4 << 20, 8 << 20).is_ok());
        fs::remove_dir_all(&dir).ok();
    }
}
