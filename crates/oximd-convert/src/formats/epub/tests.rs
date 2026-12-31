use std::fs;
use std::io::Write;

use zip::write::SimpleFileOptions;

use super::*;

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

fn write_encoded_epub(path: &Path, chapters: &[(&str, &str)], encode: impl Fn(&str) -> Vec<u8>) {
    let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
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
    let link = r#"<p class="codelink"><a href="http://example.org/a_b/c_d.rs">a_b/c_d.rs</a></p>"#;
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
        md.contains("```\nfor x in &xs {\nif x > 0 {\nsum += x;\n}\n}\n```\n\nAdding the numbers"),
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
