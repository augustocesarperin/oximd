use super::*;

#[test]
fn finalize_markdown_unfences_backmatter_index_text() {
    let markdown = "# Index A\n\n```rust\nINDEX Fast Text, 188, 191 fit function, 304, 319, 330, 333\nModel building, 302-307 Model training, 343 tokenization, 193\nPostgres database, 159 Docker, 160 table creation, 161\n```\n";
    let rendered = finalize(markdown);
    assert!(!rendered.contains("```rust\nINDEX Fast Text"));
    assert!(rendered.contains("INDEX Fast Text, 188, 191"));
}

#[test]
fn the_lines_of_an_index_block_stay_one_entry_each() {
    let lines = |texts: &[&str]| {
        texts
            .iter()
            .map(|text| text.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        normalize_rendered_lines_text(
            &lines(&[
                "Brooks, Fred, 701",
                "share of pages read, by kind of",
                "project, 653",
                "browsers, 709",
                "brute-force attacks, 629"
            ]),
            BlockKind::Paragraph
        ),
        "Brooks, Fred, 701\n\nshare of pages read, by kind of project, 653\n\nbrowsers, 709\n\nbrute-force attacks, 629"
    );
    assert_eq!(
        normalize_rendered_lines_text(
            &lines(&[
                "The count rose from 120 to 709",
                "during the following year."
            ]),
            BlockKind::Paragraph
        ),
        "The count rose from 120 to 709 during the following year."
    );
}

#[test]
fn an_index_entry_that_starts_like_a_heading_or_a_list_is_escaped() {
    let lines: Vec<String> = [
        "!r conversion field, 11",
        "# operator, 14",
        "+ operator, 9, 12, 36",
    ]
    .iter()
    .map(|text| text.to_string())
    .collect();
    assert_eq!(
        normalize_rendered_lines_text(&lines, BlockKind::Paragraph),
        "!r conversion field, 11\n\n\\# operator, 14\n\n\\+ operator, 9, 12, 36"
    );
}

#[test]
fn an_index_entry_that_starts_with_a_hash_does_not_close_the_index() {
    let entries = [
        "!r conversion field, 11",
        "@ operator, 383",
        "# operator, 14",
        "@abstractclassmethod, 329",
        "% operator, 11",
        "@abstractmethod, 326",
        "@property decorator, 604",
        "*= operator, 38, 388",
        "[:] operator, 225",
        "*args, 29",
        "[] (square brackets), 6, 22, 35, 371",
        "*extra, 60",
        "^ operator, 258, 288",
        "+= operator, 38, 388",
        "_ (underscore), 28, 264",
        "+ELLIPSIS directive, 7",
    ];
    let lines = code_lines(&entries, false);
    let body = render_structured_payload_markdown(BlockKind::Paragraph, None, 751, &lines, None)
        .join("\n");
    let document = format!("# Index\n\n{body}\n");
    let finalized = finalize(&document);
    assert!(!finalized.contains("```"), "{finalized}");
    assert!(finalized.contains("\\# operator, 14"), "{finalized}");
}

#[test]
fn a_page_number_wrapped_onto_its_own_line_stays_with_its_index_entry() {
    let lines = |texts: &[&str]| {
        texts
            .iter()
            .map(|text| text.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        normalize_rendered_lines_text(
            &lines(&[
                "actual productivity (of development teams),",
                "335",
                "adaptability, 62"
            ]),
            BlockKind::Paragraph
        ),
        "actual productivity (of development teams), 335\n\nadaptability, 62"
    );
    assert_eq!(
        normalize_rendered_lines_text(
            &lines(&["actual productivity (of development teams),", "335"]),
            BlockKind::Paragraph
        ),
        "actual productivity (of development teams), 335"
    );
}

#[test]
fn an_index_entry_does_not_take_the_next_entry() {
    let vocabulary = Vocabulary::default();
    for (previous, current) in [
        ("browsers, 709", "brute-force attacks, 629"),
        ("buffer overflow, 713\u{2013}714", "bus, switching via, 348"),
        ("abstraction, 5, 38", "accessor methods, 112"),
    ] {
        assert_eq!(
            join_paragraph_continuation(previous, current, &vocabulary),
            None,
            "{previous} | {current}"
        );
    }
    assert_eq!(
        join_paragraph_continuation(
            "The count rose from 120 to 709",
            "during the following year.",
            &vocabulary
        )
        .as_deref(),
        Some("The count rose from 120 to 709 during the following year.")
    );
}

#[test]
fn command_output_ending_in_index_keeps_later_code_fenced() {
    let markdown = concat!(
        "```bash\n$ cargo run\n    Updating crates.io index\n```\n\n",
        "Next, define a structure for the form values:\n\n",
        "```rust\nstruct GcdParameters {\n    n: u64,\n}\n```\n"
    );
    let rendered = finalize(markdown);
    assert!(
        rendered.contains("```rust\nstruct GcdParameters {\n    n: u64,\n}\n```"),
        "{rendered}"
    );
}

#[test]
fn a_section_that_starts_with_the_word_index_keeps_its_code() {
    let markdown = "## Index Signatures\n\n```\nlet a: {[key: number]: boolean}\n```\n\n#### Type aliases\n\n```\ntype Age = number\n```";
    assert_eq!(drop_code_fences_in_backmatter_index(markdown), markdown);
}

#[test]
fn the_book_index_loses_its_fences_until_the_next_heading_at_its_level() {
    let markdown = "### Index\n\n```\nalpha, 12\n```\n\n#### Symbols\n\n```\nbeta, 40\n```\n\n### Colophon\n\n```\nkept\n```";
    let cleaned = drop_code_fences_in_backmatter_index(markdown);
    assert_eq!(cleaned.matches("```").count(), 2);
    assert!(cleaned.contains("```\nkept\n```"));
}

#[test]
fn index_named_sections_keep_their_code_unless_they_list_page_numbers() {
    let markdown = "## Choosing an index\n\n```sql\nCREATE INDEX idx ON users (email);\n```";
    assert_eq!(drop_code_fences_in_backmatter_index(markdown), markdown);
}

#[test]
fn a_parameter_named_index_does_not_open_the_index_of_the_book() {
    let markdown = "`INDEX`\n\nRebuilds the named index.\n\n#### Examples\n\n```sql\nREINDEX TABLE orders;\n```\n\n### RESET\n\n```sql\nRESET timezone;\n```";
    assert_eq!(drop_code_fences_in_backmatter_index(markdown), markdown);
}

#[test]
fn a_heading_inside_a_dropped_index_fence_does_not_reopen_code() {
    let markdown = "## Index\n```\n# symbols, 3\n## A\nalpha, 12\n```\nprose";
    let cleaned = drop_code_fences_in_backmatter_index(markdown);
    assert!(!cleaned.contains("```"));
}

#[test]
fn roman_page_numbers_must_be_well_formed() {
    assert_eq!(page_reference("Preface xii"), Some(0));
    assert_eq!(page_reference("The war was civil"), None);
    assert!(!ends_with_page_number("He fell ill"));
}
