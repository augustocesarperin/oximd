use super::*;

#[test]
fn exported_code_keeps_its_indent_after_a_page_turn() {
    let listing = |top: f64, lines: &[(&str, f64)]| {
        let bbox = Some((60.0, top, 250.0, top + lines.len() as f64 * 12.0));
        let mut block = monospace_block(0, lines.iter().map(|(text, _)| *text).collect(), bbox);
        block.semantic_role = Some("code".into());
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
    use super::super::structured_output::{PlannedBlock, build_structured_block_output_records};
    let mut block = monospace_block(0, vec!["def answer():", "return 42"], None);
    for (at, line) in block.lines.iter_mut().enumerate() {
        let left = 60.0 + at as f64 * 24.0;
        let top = 70.0 + at as f64 * 12.0;
        line.spans[0].bbox = Some((left, top, left + line.text.len() as f64 * 6.0, top + 10.0));
    }
    block.semantic_role = Some("code".into());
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
    let md = render_document_markdown_records(&[vec![block]], &[11.0], 4, 1.15, true, false, &[]);
    assert!(md.contains(&output.text), "{md}");
}

#[test]
fn markup_can_show_quality_warnings_without_writing_sidecars() {
    let dir = create_temp_dir("tp_markup_quality").unwrap();
    let input = dir.join("empty.html");
    let output = dir.join("empty.md");
    fs::write(&input, "<p>Not loaded.</p>").unwrap();
    let md = crate::convert_path(
        input.to_str().unwrap(),
        output.to_str().unwrap(),
        None,
        Options {
            quality_notice: true,
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(md, fs::read_to_string(&output).unwrap());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    let _ = fs::remove_dir_all(&dir);
    assert!(md.starts_with("> [!WARNING]\n"), "{md}");
    assert!(md.ends_with("Not loaded."), "{md}");
}

#[test]
fn markup_cleans_prose_without_rewriting_examples_or_link_targets() {
    let dir = create_temp_dir("tp_prose").unwrap();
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
    let _ = fs::remove_dir_all(&dir);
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
        assert!(result.contains("#include <stdint.h>"), "{result}");
        assert!(result.contains("❍ example\n;tracemov eax, 8"), "{result}");
    }
}

#[test]
fn markup_exports_keep_the_structure_of_the_source_not_the_syntax_of_its_examples() {
    let dir = create_temp_dir("tp_markup").unwrap();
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
        <h2>Next section</h2><p>More text.</p>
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
    let _ = fs::remove_dir_all(&dir);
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
fn page_breaks_keep_each_half_of_a_sentence_on_its_own_page() {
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
            insert_page_breaks: true,
            ..Options::default()
        },
    );
    let (first, second) = md.split_once("---").unwrap();
    assert!(first.trim_end().ends_with("depends on the"), "{md}");
    assert!(second.trim_start().starts_with("material used"), "{md}");
    let joined = markdown_of_pdf(&pdf, Options::default());
    assert!(joined.contains("depends on the material used"), "{joined}");
}

#[test]
fn coverage_measures_the_markdown_that_is_actually_saved() {
    use crate::test_pdf::{Font, pdf_of_pages, text};
    let dir = create_temp_dir("tp_coverage").unwrap();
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
    let _ = fs::remove_dir_all(&dir);
    let expected =
        text_coverage::measure_text_coverage(&[words.map(str::to_string).to_vec()], &[], &md);
    assert_eq!(audit.text_coverage, expected);
}

#[test]
fn the_embed_gate_uses_the_final_audited_confidence() {
    let records = extract_native_document_bundle_from_pdf_path(
        &fixture_path("table-numeric-misaligned.pdf"),
        None,
        false,
    )
    .unwrap();
    let outputs = compile_extracted_document_outputs_for_request(
        records,
        &Options {
            export_chunks: true,
            ..Options::default()
        },
        true,
    )
    .unwrap();
    let audit = outputs.audit.unwrap();
    let chunks: serde_json::Value = serde_json::from_str(&outputs.chunks_text.unwrap()).unwrap();
    assert_eq!(
        audit.readiness_score,
        oximd_core::compute_readiness_score(&audit)
    );
    assert_eq!(
        chunks["embed_gate"]["readiness_score"],
        audit.readiness_score
    );
    assert_eq!(chunks["embed_gate"]["ready_to_embed"], false);
}

#[test]
fn a_single_requested_export_does_not_build_the_other() {
    for json in [true, false] {
        let records =
            extract_native_document_bundle_from_pdf_path(&fixture_path("dummy.pdf"), None, false)
                .unwrap();
        let outputs = compile_extracted_document_outputs_for_request(
            records,
            &Options {
                export_json: json,
                export_chunks: !json,
                ..Options::default()
            },
            true,
        )
        .unwrap();
        assert_eq!(outputs.json_text.is_some(), json);
        assert_eq!(outputs.chunks_text.is_some(), !json);
    }
}

#[test]
fn strict_quality_blocks_untrustworthy_markdown() {
    let audit = DocumentAudit {
        confidence: 0.52,
        readiness_score: 0.0,
        furniture_blocks: 0,
        pages_requiring_attention: vec![1, 2, 3],
        suspicious_encoding: false,
        suspicious_reading_order: false,
        suspicious_tables: false,
        suspicious_math: false,
        ocr_recommended: true,
        warnings: Vec::new(),
        recommendations: Vec::new(),
        pages: vec![PageAudit {
            page: 1,
            confidence: 0.52,
            text_chars: 0,
            text_density: 0.0,
            alpha_ratio: 0.0,
            whitespace_ratio: 1.0,
            suspicious_encoding: false,
            suspicious_reading_order: false,
            suspicious_tables: false,
            suspicious_math: false,
            suspicious_columns: false,
            needs_ocr: true,
            spacing: TextSpacingAudit::default(),
            classifier: oximd_core::PageClassifierSignals::default(),
            warnings: Vec::new(),
            recommendations: Vec::new(),
        }],
        page_router: None,
        table_honesty: None,
        outline_applied: false,
        struct_tree_used: false,
        text_coverage: None,
    };
    let options = Options {
        strict_quality: true,
        ..Options::default()
    };

    let error = strict_quality_error(Some(&audit), &options).expect("strict gate error");

    assert!(error.contains("strict quality gate failed"));
    assert!(error.contains("ocr_recommended"));
    assert!(error.contains("pages requiring attention: 1, 2, 3"));
    assert!(error.contains("--ocr-backend auto"));
    assert!(error.contains("--ocr-lang por+eng"));
    assert!(error.contains("--ocr-doctor"));
}

#[test]
fn strict_quality_allows_review_only_table_documents() {
    let audit = DocumentAudit {
        confidence: 0.84,
        readiness_score: 0.0,
        furniture_blocks: 0,
        pages_requiring_attention: vec![4],
        suspicious_encoding: false,
        suspicious_reading_order: false,
        suspicious_tables: true,
        suspicious_math: true,
        ocr_recommended: false,
        warnings: Vec::new(),
        recommendations: Vec::new(),
        pages: vec![PageAudit {
            page: 4,
            confidence: 0.78,
            text_chars: 1800,
            text_density: 160.0,
            alpha_ratio: 0.65,
            whitespace_ratio: 0.18,
            suspicious_encoding: false,
            suspicious_reading_order: false,
            suspicious_tables: true,
            suspicious_math: true,
            suspicious_columns: false,
            needs_ocr: false,
            spacing: TextSpacingAudit::default(),
            classifier: oximd_core::PageClassifierSignals::default(),
            warnings: Vec::new(),
            recommendations: Vec::new(),
        }],
        page_router: None,
        table_honesty: None,
        outline_applied: false,
        struct_tree_used: false,
        text_coverage: None,
    };
    let options = Options {
        strict_quality: true,
        ..Options::default()
    };

    assert!(strict_quality_error(Some(&audit), &options).is_none());
}

#[test]
fn strict_quality_allows_blank_front_matter_when_body_text_is_reliable() {
    let audit = DocumentAudit {
        confidence: 0.75,
        readiness_score: 0.0,
        furniture_blocks: 0,
        pages_requiring_attention: vec![1, 2],
        suspicious_encoding: false,
        suspicious_reading_order: false,
        suspicious_tables: false,
        suspicious_math: false,
        ocr_recommended: false,
        warnings: Vec::new(),
        recommendations: Vec::new(),
        pages: vec![
            PageAudit {
                page: 1,
                confidence: 0.52,
                text_chars: 0,
                text_density: 0.0,
                alpha_ratio: 0.0,
                whitespace_ratio: 1.0,
                suspicious_encoding: false,
                suspicious_reading_order: false,
                suspicious_tables: false,
                suspicious_math: false,
                suspicious_columns: false,
                needs_ocr: true,
                spacing: TextSpacingAudit::default(),
                classifier: oximd_core::PageClassifierSignals::default(),
                warnings: Vec::new(),
                recommendations: Vec::new(),
            },
            PageAudit {
                page: 2,
                confidence: 0.52,
                text_chars: 0,
                text_density: 0.0,
                alpha_ratio: 0.0,
                whitespace_ratio: 1.0,
                suspicious_encoding: false,
                suspicious_reading_order: false,
                suspicious_tables: false,
                suspicious_math: false,
                suspicious_columns: false,
                needs_ocr: true,
                spacing: TextSpacingAudit::default(),
                classifier: oximd_core::PageClassifierSignals::default(),
                warnings: Vec::new(),
                recommendations: Vec::new(),
            },
            PageAudit {
                page: 3,
                confidence: 0.96,
                text_chars: 1236,
                text_density: 120.0,
                alpha_ratio: 0.94,
                whitespace_ratio: 0.16,
                suspicious_encoding: false,
                suspicious_reading_order: false,
                suspicious_tables: false,
                suspicious_math: false,
                suspicious_columns: false,
                needs_ocr: false,
                spacing: TextSpacingAudit::default(),
                classifier: oximd_core::PageClassifierSignals::default(),
                warnings: Vec::new(),
                recommendations: Vec::new(),
            },
        ],
        page_router: None,
        table_honesty: None,
        outline_applied: false,
        struct_tree_used: false,
        text_coverage: None,
    };
    let options = Options {
        strict_quality: true,
        ..Options::default()
    };

    assert!(strict_quality_error(Some(&audit), &options).is_none());
    assert!(extraction_quality_notice_signals(&audit).is_empty());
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
    let block_out =
        super::super::build_structured_block_output_records(0, &block, &plan_item, &[]).unwrap();
    assert_eq!(block_out.kind, BlockKind::Heading);
    assert_eq!(block_out.semantic_role, Some("heading".to_string()));
}

#[test]
fn structured_output_keeps_block_line_and_span_boundaries_consistent() {
    let span = |text: &str| StructuredSpanRecord {
        text: text.to_string(),
        size: 11.0,
        ..Default::default()
    };
    let bad = "Make new compilers compatible wit hold ones.";
    let block = StructuredBlockRecord {
        text: bad.to_string(),
        raw_lines: vec![bad.to_string()],
        line_sizes: vec![11.0],
        lines: vec![StructuredLineRecord {
            text: bad.to_string(),
            spans: vec![
                span("Make"),
                span("new"),
                span("compilers"),
                span("compatible"),
                span("with"),
                span("old"),
                span("ones."),
            ],
            math_kind: None,
            math_tex: None,
        }],
        semantic_role: Some("paragraph".to_string()),
        ..Default::default()
    };
    let plan = PlannedBlock {
        kind: BlockKind::Paragraph,
        heading_level: None,
        heading_text: None,
        heading_line_count: 0,
        section_path: Vec::new(),
        section_title: None,
        section_level: None,
        heading_source: None,
    };

    let output = build_structured_block_output_records(0, &block, &plan, &[]).unwrap();

    assert_eq!(output.text, "Make new compilers compatible with old ones.");
    assert_eq!(output.lines[0].text, output.text);

    let markdown =
        render_document_markdown_records(&[vec![block]], &[11.0], 6, 1.15, true, false, &[]);
    assert_eq!(
        markdown.trim(),
        "Make new compilers compatible with old ones."
    );
}

#[test]
fn read_path_runs_through_pure_service_pipeline() {
    let request = ReadRequest {
        input_pdf: fixture_path("dummy.pdf"),
        pdf_password: None,
        options: Options::default(),
    };
    let text = read_path(&request).expect("read path");
    assert!(text.contains("Dummy PDF file"));
    assert!(!text.contains('\0'));
}

#[test]
fn convert_path_supports_encrypted_pdf_via_service_pipeline() {
    let temp_dir = create_temp_dir("oximd_service_test").expect("temp dir");
    let output_md = temp_dir.join("out.md");
    let request = ConvertRequest {
        input_pdf: fixture_path("dummy-encrypted.pdf"),
        pdf_password: Some("123456".to_string()),
        paths: ConvertPaths {
            output_md: output_md.to_string_lossy().into_owned(),
            output_json: None,
            output_chunks: None,
            output_audit: None,
        },
        options: Options::default(),
    };
    let text = convert_path(&request).expect("convert path");
    assert!(output_md.exists());
    let written = fs::read_to_string(&output_md).expect("written markdown");
    assert!(written.contains("Dummy PDF file"));
    assert_eq!(text, written);
    let _ = fs::remove_dir_all(temp_dir);
}

#[test]
fn markdown_only_compile_skips_structured_payload_generation() {
    let extracted =
        extract_native_document_bundle_from_pdf_path(&fixture_path("dummy.pdf"), None, false)
            .expect("extract dummy");
    let outputs =
        compile_extracted_document_outputs_for_request(extracted, &Options::default(), false)
            .expect("compile markdown only");
    assert!(outputs.markdown.contains("Dummy PDF file"));
    assert!(outputs.json_text.is_none());
    assert!(outputs.chunks_text.is_none());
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
