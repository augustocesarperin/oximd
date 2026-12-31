use super::*;

use oximd_core::{BlockKind, BlockRole};

use crate::pipeline::audit::text_coverage;
use crate::pipeline::compile::page_plan::PlannedBlock;
use crate::pipeline::compile::structured_output::build_structured_block_output_records;
use crate::pipeline::prepare::tables::table_candidate_block_evidence;

#[test]
fn publication_keeps_the_last_good_conversion() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("book.html");
    let output = dir.path().join("book.md");
    let image = dir.path().join("map.png");
    let files = [
        "book.md",
        "book.structured.json",
        "book.chunks.json",
        "book.audit.json",
        "book_assets/001_map.png",
    ];
    let snapshot = || files.map(|name| fs::read(dir.path().join(name)).unwrap());
    let convert = |body: &str, data: &[u8]| {
        fs::write(&image, data).unwrap();
        fs::write(
            &input,
            format!(r#"<h1>Guide</h1><img src="map.png" alt="Map"><p>{body}</p>"#),
        )
        .unwrap();
        crate::convert_path(
            input.to_str().unwrap(),
            output.to_str().unwrap(),
            None,
            Options {
                export_images: true,
                export_chunks: true,
                export_json: true,
                export_audit: true,
                strict_quality: true,
                ..Options::default()
            },
        )
    };
    let body = "Readable text stays readable. ".repeat(20);
    convert(&body, b"original").unwrap();
    let old = snapshot();
    let note = dir.path().join("book_assets/notes.txt");
    fs::write(&note, "mine").unwrap();
    let error = convert("End.", b"rejected").unwrap_err();
    assert!(error.to_string().contains("strict quality"), "{error}");
    for (i, contents) in snapshot().iter().enumerate() {
        assert_eq!(contents, &old[i], "changed {}", files[i]);
    }
    convert(&body.replace("Readable", "Updated"), b"new").unwrap();
    assert_eq!(snapshot()[4], b"new");
    assert_eq!(fs::read_to_string(note).unwrap(), "mine");
    assert!(fs::read_to_string(output).unwrap().contains("Updated"));
}

#[test]
fn publication_does_not_truncate_markdown_if_a_sidecar_cannot_be_written() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("book.html");
    let output = dir.path().join("book.md");
    fs::write(&input, "<p>New version</p>").unwrap();
    fs::write(&output, "Previous version").unwrap();
    let audit = dir.path().join("book.audit.json");
    fs::write(&audit, "Previous audit").unwrap();
    fs::create_dir(dir.path().join("book.structured.json")).unwrap();
    let result = crate::convert_path(
        input.to_str().unwrap(),
        output.to_str().unwrap(),
        None,
        Options {
            export_chunks: true,
            export_audit: true,
            export_json: true,
            ..Options::default()
        },
    );
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(output).unwrap(), "Previous version");
    assert!(!dir.path().join("book.chunks.json").exists());
    assert_eq!(fs::read_to_string(audit).unwrap(), "Previous audit");
}

#[test]
fn conversion_never_writes_through_a_link_to_the_source() {
    let dir = create_temp_dir().unwrap();
    let dir = dir.path();
    let input = dir.join("book.html");
    let output = dir.join("alias.md");
    let source = "<p>Original text.</p>";
    fs::write(&input, source).unwrap();
    fs::hard_link(&input, &output).unwrap();
    for dest in [&input, &output] {
        let error = crate::convert_path(
            input.to_str().unwrap(),
            dest.to_str().unwrap(),
            None,
            Options::default(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("overwrite"));
        assert_eq!(fs::read_to_string(&input).unwrap(), source);
    }
}

#[test]
fn byline_marks_link_to_separate_affiliations_instead_of_a_section() {
    let mut title = spans_block(0, &[("New Measurements", 18., false, 0.)], 60.);
    title.lines[0].spans[0].bold = true;
    title.line_sizes[0] = 18.;
    let mut authors = spans_block(
        1,
        &[
            ("Maria Lima", 12., false, 0.),
            ("1,2", 8., false, -4.),
            (",João Reis", 12., false, 0.),
            ("1", 8., false, -4.),
            ("2", 8., false, -4.),
        ],
        90.,
    );
    for span in &mut authors.lines[0].spans {
        span.bold = span.size == 12.;
    }
    authors.line_sizes[0] = 12.;
    let mut addresses = spans_block(
        2,
        &[("1 ", 7., false, -3.), ("First College", 10., false, 0.)],
        110.,
    );
    let second = spans_block(
        3,
        &[("2 ", 7., false, -3.), ("Second College", 10., false, 0.)],
        122.,
    );
    let email = spans_block(4, &[("team@college.test", 10., false, 0.)], 134.);
    for part in [second, email] {
        addresses.lines.extend(part.lines);
        addresses.line_sizes.extend(part.line_sizes);
        addresses.raw_lines.extend(part.raw_lines);
    }
    addresses.text = addresses.raw_lines.join("\n");
    addresses.bbox = Some((120., 99., 240., 134.));
    let (markdown, export, _) = compile_extracted_document_outputs(
        vec![vec![title, authors, addresses]],
        &Options {
            export_json: true,
            ..Options::default()
        },
    )
    .unwrap();
    assert!(
        markdown.contains("Maria Lima¹,², João Reis¹²"),
        "{markdown}"
    );
    assert!(!markdown.contains("# Maria"), "{markdown}");
    assert!(
        markdown.contains("¹ First College\n\n² Second College\n\nteam@college.test"),
        "{markdown}"
    );
    let d: serde_json::Value = serde_json::from_str(&export).unwrap();
    let blocks = &d["pages"][0]["blocks"];
    assert_eq!(blocks[1]["kind"], "paragraph");
    assert_eq!(blocks[1]["text"], "Maria Lima¹,², João Reis¹²");
    assert_eq!(blocks[2]["text"], "¹ First College");
    assert_eq!(blocks[3]["text"], "² Second College");
    assert_eq!(blocks[4]["text"], "team@college.test");
    assert_eq!(blocks[3]["section_title"], "New Measurements");
}

#[test]
fn the_json_and_its_passages_hold_the_formulas_as_tex() {
    use super::code_and_math::block_with_formulas;
    let mut body = block_with_formulas(&[
        (100.0, "Each row of the table that was shown has the cost"),
        (100.0, "$X2$, which is found before the table is read."),
    ]);
    body.lines[1].spans[0].tex = Some("X_{2}".into());
    let mut display = block_with_formulas(&[(200.0, "$Y=a+b+c$")]);
    display.index = 1;
    display.bbox = Some((200.0, 140.0, 235.0, 150.0));
    let options = Options {
        export_json: true,
        export_chunks: true,
        ..Options::default()
    };
    let (_, json, chunks) =
        compile_extracted_document_outputs(vec![vec![body, display]], &options).unwrap();
    let document: serde_json::Value = serde_json::from_str(&json).unwrap();
    let blocks = &document["pages"][0]["blocks"];
    let words = "Each row of the table that was shown has the cost $X_{2}$, which is found \
                 before the table is read.";
    assert_eq!(blocks[0]["text"], words);
    assert_eq!(
        blocks[0]["lines"][1]["text"],
        "X2, which is found before the table is read."
    );
    assert_eq!(blocks[1]["text"], "$$Y=a+b+c$$");
    let chunks: serde_json::Value = serde_json::from_str(&chunks).unwrap();
    assert_eq!(
        chunks["chunks"][0]["text"],
        format!("{words}\n\n$$Y=a+b+c$$")
    );
}

#[test]
fn exported_code_keeps_its_indent_after_a_page_turn() {
    let listing = |top: f64, lines: &[(&str, f64)]| {
        let bbox = Some((60.0, top, 250.0, top + lines.len() as f64 * 12.0));
        let mut block = monospace_block(0, lines.iter().map(|(text, _)| *text).collect(), bbox);
        block.role = Some(BlockRole::Code);
        for (at, line) in block.lines.iter_mut().enumerate() {
            let left = lines[at].1;
            let y = top + at as f64 * 12.0;
            line.spans[0].bbox = Some((left, y, left + line.text.len() as f64 * 6.0, y + 10.0));
        }
        vec![block]
    };
    let pages = vec![
        listing(680., &[("class Example:", 60.), ("value = 41", 84.)]),
        listing(
            70.,
            &[("def answer(self):", 84.), ("return self.value + 1", 108.)],
        ),
    ];
    let (md, json, _) = compile_extracted_document_outputs(
        pages,
        &Options {
            export_json: true,
            ..Options::default()
        },
    )
    .unwrap();
    let expected = "    def answer(self):\n        return self.value + 1";
    assert!(md.contains(expected), "{md}");
    let export: serde_json::Value = serde_json::from_str(&json).unwrap();
    let next = &export["pages"][1]["blocks"][0];
    assert_eq!(next["text"], expected);
    assert_eq!(next["lines"][0]["text"], "    def answer(self):");
}

#[test]
fn exported_code_keeps_the_same_indentation_as_markdown() {
    use crate::pipeline::compile::page_plan::PlannedBlock;
    use crate::pipeline::compile::structured_output::build_structured_block_output_records;
    let mut block = monospace_block(0, vec!["def answer():", "return 42"], None);
    for (at, line) in block.lines.iter_mut().enumerate() {
        let left = 60.0 + at as f64 * 24.0;
        let top = 70.0 + at as f64 * 12.0;
        line.spans[0].bbox = Some((left, top, left + line.text.len() as f64 * 6.0, top + 10.0));
    }
    block.role = Some(BlockRole::Code);
    let plan = PlannedBlock {
        kind: BlockKind::Code,
        heading_level: None,
        heading_text: None,
        heading_line_count: 0,
        section_path: vec![],
        section_title: None,
        section_level: None,
        heading_source: None,
    };
    let output = build_structured_block_output_records(
        0,
        &block,
        &plan,
        &oximd_markdown::listing_indents(&block.lines),
    )
    .unwrap();
    assert_eq!(output.text, "def answer():\n    return 42");
    assert_eq!(output.lines[1].text, "    return 42");
    let md = render_document_markdown_records(&[vec![block]], &[11.0], &[]);
    assert!(md.contains(&output.text), "{md}");
}

#[test]
fn forced_ocr_keeps_requested_page_images() {
    let dir = create_temp_dir().unwrap();
    let dir = dir.path();
    let input = dir.join("page.pdf");
    let output = dir.join("page.md");
    let draw = "q 48 0 0 48 16 16 cm /Im Do Q\n";
    let pdf = crate::test_pdf::pdf_of_objects(&[
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 80 80] /Resources << /XObject << /Im 4 0 R >> >> /Contents 5 0 R >>".into(),
        format!("<< /Type /XObject /Subtype /Image /Width 24 /Height 24 /ColorSpace /DeviceGray /BitsPerComponent 8 /Length 576 >>\nstream\n{}\nendstream", "ab".repeat(288)),
        format!("<< /Length {} >>\nstream\n{draw}endstream", draw.len()),
    ]);
    fs::write(&input, pdf).unwrap();
    let md = crate::convert_path(
        input.to_str().unwrap(),
        output.to_str().unwrap(),
        None,
        Options {
            ocr_mode: OcrMode::Force,
            export_images: true,
            ..Options::default()
        },
    )
    .unwrap();
    let image = "page_assets/img_001_01.png";
    assert!(dir.join(image).is_file());
    assert!(md.contains(image), "{md}");
}

#[test]
fn a_tidy_web_page_is_its_main_part_and_a_standard_one_is_whole() {
    let dir = create_temp_dir().unwrap();
    let dir = dir.path();
    let input = dir.join("full.html");
    let output = dir.join("full.md");
    let render = |html: &str, options| {
        fs::write(&input, html).unwrap();
        crate::convert_path(
            input.to_str().unwrap(),
            output.to_str().unwrap(),
            None,
            options,
        )
        .unwrap()
    };
    let main = "<p>Before</p><main>Middle</main><p>After</p>";
    assert_eq!(render(main, Options::of(Mode::Clean)), "Middle");
    assert_eq!(
        render(main, Options::default()),
        "Before\n\nMiddle\n\nAfter"
    );
    let paper = "<section>Intro</section><article>Study</article><section>Data</section>";
    assert_eq!(
        render(paper, Options::of(Mode::Clean)),
        "Intro\n\nStudy\n\nData"
    );
}

#[test]
fn compact_spacing_uses_markup_blocks_without_flattening_paragraphs() {
    let dir = create_temp_dir().unwrap();
    let dir = dir.path();
    let input = dir.join("guide.html");
    let output = dir.join("guide.md");
    fs::write(
        &input,
        "<h2>Setup</h2><p>First.</p><p>Second.</p><pre>a\n\n  b</pre><p>Done.</p><h2>Next</h2><p>End.</p>",
    )
    .unwrap();
    let render = |mode| {
        crate::convert_path(
            input.to_str().unwrap(),
            output.to_str().unwrap(),
            None,
            Options::of(mode),
        )
        .unwrap()
    };
    let compact = "## Setup\nFirst.\n\nSecond.\n```\na\n\n  b\n```\nDone.\n\n## Next\nEnd.";
    assert_eq!(render(Mode::Clean), compact);
    assert_eq!(
        render(Mode::Standard),
        "## Setup\n\nFirst.\n\nSecond.\n\n```\na\n\n  b\n```\n\nDone.\n\n## Next\n\nEnd."
    );
}

#[test]
fn markup_cleans_prose_without_rewriting_examples_or_link_targets() {
    let dir = create_temp_dir().unwrap();
    let dir = dir.path();
    let input = dir.join("page.html");
    let output = dir.join("page.md");
    fs::write(
        &input,
        r#"<p>Use __init__ and <code>arg\_name</code> with ze&#8203;ro&#65279;.</p>
        <p>Colors: ❍ Red ❍ Green</p>
        <p><a href="https://example.org/_abc">Read</a></p>
        <p>Click here to view code image</p>
        <p><code>Click here to view code image</code></p>
        <pre><code class="language-c"># include &lt;stdint.h&gt;</code></pre>
        <pre>Click here to view code image
❍ example
;tracemov eax, 8</pre>"#,
    )
    .unwrap();
    let md = crate::convert_path(
        input.to_str().unwrap(),
        output.to_str().unwrap(),
        None,
        Options {
            export_json: true,
            ..Options::default()
        },
    )
    .unwrap();
    let doc: serde_json::Value =
        serde_json::from_slice(&fs::read(output.with_extension("structured.json")).unwrap())
            .unwrap();
    for result in [md.as_str(), doc["pages"][0]["text"].as_str().unwrap()] {
        assert!(
            result.contains("Use `__init__` and `arg\\_name` with zero."),
            "{result}"
        );
        assert!(result.contains("- Red\n- Green"), "{result}");
        assert!(
            result.contains("[Read](https://example.org/_abc)"),
            "{result}"
        );
        assert_eq!(
            result.matches("Click here to view code image").count(),
            2,
            "{result}"
        );
        assert!(result.contains("# include <stdint.h>"), "{result}");
        assert!(result.contains("❍ example\n;tracemov eax, 8"), "{result}");
    }
}

#[test]
fn markup_exports_keep_the_structure_of_the_source_not_the_syntax_of_its_examples() {
    let dir = create_temp_dir().unwrap();
    let dir = dir.path();
    let input = dir.join("article.html");
    let output = dir.join("article.md");
    fs::write(
        &input,
        r##"<h1>Examples</h1><p>Compute <code>x ** 2</code>:</p>
        <ul><li>First</li><li>Second</li></ul>
        <table><tr><th>Key</th><th>Value</th></tr>
        <tr><td>A|B</td><td>3</td></tr><tr><td>-</td><td>-</td></tr></table>
        <pre>```js
alert(1);
```
# Not a title</pre>
        <h2>Next section</h2>
        <p>More text.<a role="doc-noteref" href="#a">1</a><a role="doc-noteref" href="#b">2</a></p>
        <aside role="doc-footnote" id="a">One.</aside><aside role="doc-footnote" id="b">Two.</aside>"##,
    )
    .unwrap();
    let md = crate::convert_path(
        input.to_str().unwrap(),
        output.to_str().unwrap(),
        None,
        Options {
            export_json: true,
            export_chunks: true,
            ..Options::default()
        },
    )
    .unwrap();
    let read = |suffix: &str| -> serde_json::Value {
        serde_json::from_slice(&fs::read(output.with_extension(suffix)).unwrap()).unwrap()
    };
    let document = read("structured.json");
    let chunks = read("chunks.json");
    assert!(md.contains("| A\\|B | 3 |"), "{md}");
    let blocks = document["pages"][0]["blocks"].as_array().unwrap();
    let kinds: Vec<_> = blocks
        .iter()
        .map(|block| block["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "heading",
            "paragraph",
            "list",
            "table",
            "code",
            "heading",
            "paragraph",
            "footnote",
            "footnote"
        ]
    );
    assert_eq!(blocks[1]["text"], "Compute `x ** 2`:");
    assert_eq!(
        blocks[3]["table"]["grid"],
        serde_json::json!([["Key", "Value"], ["A|B", "3"], ["-", "-"]])
    );
    assert_eq!(blocks[4]["text"], "```js\nalert(1);\n```\n# Not a title");
    assert_eq!(
        blocks[6]["section_path"],
        serde_json::json!(["Examples", "Next section"])
    );
    assert!(chunks["chunks"].as_array().unwrap().iter().any(|chunk| {
        chunk["text"].as_str().unwrap().contains("More text.")
            && chunk["heading_path"] == blocks[6]["section_path"]
    }));
}

#[test]
fn a_marked_page_takes_nothing_from_a_sentence_that_runs_onto_it() {
    use crate::test_pdf::{Font, pdf_of_pages, text};
    let pdf = pdf_of_pages(&[
        vec![
            text(Font::HelveticaBold, 22.0, 65.0, 70.0, "Book"),
            text(
                Font::Helvetica,
                12.0,
                65.0,
                140.0,
                "The total energy of our sample depends on the",
            ),
        ],
        vec![
            text(
                Font::Helvetica,
                12.0,
                65.0,
                140.0,
                "material used and the temperature of the chamber.",
            ),
            text(
                Font::Helvetica,
                12.0,
                65.0,
                200.0,
                "Let us see the implications of that.",
            ),
        ],
    ]);
    let md = markdown_of_pdf(
        &pdf,
        Options {
            mark_pages: true,
            ..Options::default()
        },
    );
    let (first, second) = md.split_once("<!-- page 2 -->").unwrap();
    assert!(first.starts_with("<!-- page 1 -->"), "{md}");
    assert!(first.contains("depends on the material used"), "{md}");
    assert!(second.trim_start().starts_with("Let us see"), "{md}");
}

#[test]
fn coverage_measures_the_markdown_that_is_actually_saved() {
    use crate::test_pdf::{Font, pdf_of_pages, text};
    let dir = create_temp_dir().unwrap();
    let dir = dir.path();
    let input = dir.join("example.pdf");
    let output = dir.join("example.md");
    let words = [
        "Guide",
        "Click here to view code image",
        "The next example returns the full result.",
    ];
    let pdf = pdf_of_pages(&[vec![
        text(Font::HelveticaBold, 22.0, 70.0, 70.0, words[0]),
        text(Font::Helvetica, 12.0, 70.0, 130.0, words[1]),
        text(Font::Helvetica, 12.0, 70.0, 200.0, words[2]),
    ]]);
    fs::write(&input, pdf).unwrap();
    let md = crate::convert_path(
        input.to_str().unwrap(),
        output.to_str().unwrap(),
        None,
        Options {
            export_audit: true,
            ..Options::default()
        },
    )
    .unwrap();
    let audit: DocumentAudit =
        serde_json::from_slice(&fs::read(output.with_extension("audit.json")).unwrap()).unwrap();
    let source = [words.map(text_coverage::SourceText::from).into()];
    let expected = text_coverage::measure_text_coverage(&source, &[], Vec::new(), &md);
    assert_eq!(audit.text_coverage, expected);
}

#[test]
fn a_single_requested_export_does_not_build_the_other() {
    for json in [true, false] {
        let records = pages_of(&fixture_path("dummy.pdf"), None).unwrap();
        let outputs = compile_records(
            records,
            &Options {
                export_json: json,
                export_chunks: !json,
                ..Options::default()
            },
        )
        .unwrap();
        assert_eq!(outputs.sidecars.json.is_some(), json);
        assert_eq!(outputs.sidecars.chunks.is_some(), !json);
    }
}

#[test]
fn a_planned_heading_exports_its_heading_role() {
    let plan_item = PlannedBlock {
        kind: BlockKind::Heading,
        heading_level: Some(1),
        heading_text: Some("Test Heading".to_string()),
        heading_line_count: 1,
        section_path: vec!["Test Heading".to_string()],
        section_title: Some("Test Heading".to_string()),
        section_level: Some(1),
        heading_source: None,
    };
    let block = StructuredBlockRecord {
        text: "Test Heading".to_string(),
        ..Default::default()
    };
    let block_out = build_structured_block_output_records(0, &block, &plan_item, &[]).unwrap();
    assert_eq!(block_out.kind, BlockKind::Heading);
    assert_eq!(block_out.semantic_role.as_deref(), Some("heading"));
}

#[test]
fn table_block_text_follows_logical_rows_while_lines_keep_the_physical_order() {
    let plan = PlannedBlock {
        kind: BlockKind::Table,
        heading_level: None,
        heading_text: None,
        heading_line_count: 0,
        section_path: Vec::new(),
        section_title: None,
        section_level: None,
        heading_source: None,
    };
    let block = StructuredBlockRecord {
        table_grid: Some(vec![
            vec!["Name".into(), "Value".into()],
            vec!["Delta".into(), "12".into()],
        ]),
        lines: ["Name", "Delta", "Value", "12"]
            .into_iter()
            .map(|text| StructuredLineRecord {
                text: text.into(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    let out = build_structured_block_output_records(0, &block, &plan, &[]).unwrap();
    assert_eq!(out.text, "Name | Value\nDelta | 12");
    assert_eq!(out.lines.len(), 4);
    assert_eq!(out.lines[1].text, "Delta");
}

#[test]
fn a_pdf_is_read_without_writing_a_file() {
    let text = read_path(&fixture_path("dummy.pdf"), None, &Options::default()).expect("read path");
    assert!(text.contains("Dummy PDF file"));
    assert!(!text.contains('\0'));
}

#[test]
fn an_encrypted_pdf_opens_with_its_password() {
    let dir = create_temp_dir().unwrap();
    let output = dir.path().join("out.md");
    let text = crate::convert_path(
        &fixture_path("dummy-encrypted.pdf"),
        output.to_str().unwrap(),
        Some("123456"),
        Options::default(),
    )
    .expect("convert path");
    assert!(text.contains("Dummy PDF file"));
    assert_eq!(fs::read_to_string(&output).unwrap(), text);
}

#[test]
fn markdown_only_compile_skips_structured_payload_generation() {
    let extracted = pages_of(&fixture_path("dummy.pdf"), None).expect("extract dummy");
    let outputs = compile_records(extracted, &Options::default()).expect("compile markdown only");
    assert!(outputs.markdown.contains("Dummy PDF file"));
    assert!(outputs.sidecars.json.is_none());
    assert!(outputs.sidecars.chunks.is_none());
}

#[test]
fn structured_table_gate_rejects_fragmented_prose_candidate() {
    let raw_lines = vec![
        "Dear  Reader,  Reader,  Reader,  Reader,",
        "Thanks  for  taking  a  chance and",
        "buying  this  early  release book on the Rust",
        "programming  language  and  the  internals",
        "of  computer  systems.  I hope  that you'll",
        "be  rewarded  with  a fun,  informative read!",
    ];
    let text = raw_lines.join("\n");
    let block = record_block(
        0,
        &text,
        raw_lines,
        Some((0.0, 0.0, 520.0, 120.0)),
        None,
        0.0,
    );
    let grid = vec![
        vec!["Dear", "Reader,", "Reader,", "Reader,", "Reader,"],
        vec!["Thanks", "for", "taking", "a", "chance and"],
        vec!["buying", "this", "early", "release book on the Rust"],
        vec!["programming", "language", "and", "the", "internals"],
        vec!["of", "computer", "systems.", "I hope", "that you'll"],
        vec!["be", "rewarded", "with", "a fun,", "informative read!"],
    ]
    .into_iter()
    .map(|row| row.into_iter().map(str::to_string).collect())
    .collect::<Vec<Vec<String>>>();
    let evidence = table_candidate_block_evidence(&block, grid.as_slice());

    assert!(evidence.prose_score > evidence.table_score);
    assert!(evidence.rejects_table_candidate());
}

#[test]
fn structured_table_gate_keeps_marker_matrix_tables() {
    let raw_lines = vec![
        "Target  std  rustc  cargo  notes",
        "x86_64-unknown-linux-gnu  ✓  ✓  ✓  64-bit Linux",
        "i686-pc-windows-msvc  ✓  ✓  ✓  32-bit MSVC Windows",
        "aarch64-unknown-linux-gnu  ✓  ✓  ✓  ARM64 Linux",
    ];
    let text = raw_lines.join("\n");
    let block = record_block(
        0,
        &text,
        raw_lines,
        Some((0.0, 0.0, 560.0, 96.0)),
        None,
        0.0,
    );
    let grid = vec![
        vec!["Target", "std", "rustc", "cargo", "notes"],
        vec!["x86_64-unknown-linux-gnu", "✓", "✓", "✓", "64-bit Linux"],
        vec!["i686-pc-windows-msvc", "✓", "✓", "✓", "32-bit MSVC Windows"],
        vec!["aarch64-unknown-linux-gnu", "✓", "✓", "✓", "ARM64 Linux"],
    ]
    .into_iter()
    .map(|row| row.into_iter().map(str::to_string).collect())
    .collect::<Vec<Vec<String>>>();
    let evidence = table_candidate_block_evidence(&block, grid.as_slice());

    assert_eq!(grid[0], vec!["Target", "std", "rustc", "cargo", "notes"]);
    assert_eq!(grid[1][0], "x86_64-unknown-linux-gnu");
    assert_eq!(grid[1][1], "✓");
    assert!(evidence.table_score > evidence.prose_score);
    assert!(!evidence.rejects_table_candidate());
}
