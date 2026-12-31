use super::*;

#[test]
fn the_finished_text_keeps_every_title_and_every_table_row() {
    for text in [
        "## 5 Acknowledgments\n\nWe thank the reviewers.",
        "**CLI**\n\nThe tool also runs without a window.",
        "`cxx`\n\nThis crate joins two languages.",
        "### Challenges\n\nWrite one.\n\n### CHALLENGES\n\nWrite another.",
        "## LEACH\n\n## LEACH and its limits\n\nEvery node takes a turn.",
        "| Task | First | Second | Note |\n| --- | --- | --- | --- |\n| LOP | - - - - | - - - - - - | The best of all eight runs is shown here. |",
    ] {
        assert_eq!(finalize(text), text);
    }
}

#[test]
fn finalize_markdown_output_promotes_bold_chapter_leads() {
    let markdown = "**Chapter 10.2: Command-line Arguments** Command-line arguments are useful.\n";
    assert_eq!(
        finalize(markdown),
        "## Chapter 10.2: Command-line Arguments\n\nCommand-line arguments are useful."
    );
}

#[test]
fn render_structured_payload_formats_heading() {
    let lines = vec![StructuredLineRecord {
        text: "Introduction".to_string(),
        spans: vec![StructuredSpanRecord {
            text: "Introduction".to_string(),
            size: 14.0,
            bold: true,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: None,
            tex: None,
        }],
        ..Default::default()
    }];
    let rendered = render_structured_payload_markdown(BlockKind::Heading, Some(2), 1, &lines, None);
    assert_eq!(rendered[0], "## Introduction");
}

#[test]
fn a_paragraph_that_starts_with_a_hash_is_not_a_heading() {
    let lines = vec!["# (hash), 270, 607".to_string()];
    assert_eq!(
        normalize_rendered_lines_text(&lines, BlockKind::Paragraph),
        "\\# (hash), 270, 607"
    );
    let scene_break = vec!["#".to_string()];
    assert_eq!(
        normalize_rendered_lines_text(&scene_break, BlockKind::Paragraph),
        "\\#"
    );
    for (line, escaped) in [("#", "\\#"), ("# (hash), 270, 607", "\\# (hash), 270, 607")] {
        assert_eq!(
            render_structured_payload_markdown(
                BlockKind::Paragraph,
                None,
                0,
                &code_lines(&[line], false),
                None
            ),
            [escaped, ""]
        );
    }
    let directive = vec!["#define directive, 607".to_string()];
    assert_eq!(
        normalize_rendered_lines_text(&directive, BlockKind::Paragraph),
        "#define directive, 607"
    );
}

#[test]
fn finalize_markdown_output_does_not_merge_plain_non_connector_heading() {
    let markdown = ["# Architecture Patterns", "", "Harry Percival"].join("\n");

    let finalized = finalize(&markdown);

    assert!(
        finalized.starts_with("# Architecture Patterns"),
        "{finalized}"
    );
    assert!(finalized.contains("Harry Percival"), "{finalized}");
    assert!(
        !finalized.starts_with("# Architecture Patterns Harry"),
        "{finalized}"
    );
}

#[test]
fn finalize_keeps_c_preprocessor_out_of_atx_headings() {
    let input = "#define TLPI_HDR_H      /* Prevent */\n#include \"get_num.h\"\n# Architecture\n";
    let rendered = finalize(input);
    assert!(
        !rendered
            .lines()
            .any(|line| line.starts_with("# define ") || line.starts_with("# include ")),
        "preprocessor must not become ATX: {rendered}"
    );
    assert!(
        rendered.contains("#define TLPI_HDR_H") || rendered.contains("```"),
        "{rendered}"
    );
    assert!(
        rendered
            .lines()
            .any(|line| line == "# Architecture" || line.starts_with("# Architecture")),
        "{rendered}"
    );
}

#[test]
fn a_hash_right_before_a_word_opens_no_heading() {
    assert!(parse_markdown_heading_line("#define FOO").is_none());
    assert!(parse_markdown_heading_line("# include <stdio.h>").is_none());
    assert!(parse_markdown_heading_line("# Architecture").is_some());
    assert_eq!(
        parse_markdown_heading_line("## 1.2.1 File I/O"),
        Some((2, "1.2.1 File I/O"))
    );
}

#[test]
fn heading_markup_is_escaped_once_through_finalize() {
    let lines = code_lines(&["Chapter 2 | Quotes [draft] <= 5"], false);
    let heading =
        render_structured_payload_markdown(BlockKind::Heading, Some(1), 1, &lines, None).join("\n");
    let document = format!("{heading}\n\nThe chapter opens with a short note.\n");
    let finalized = finalize(&document);
    assert!(
        finalized.contains(r"# Chapter 2 \| Quotes [draft] \<= 5"),
        "{finalized}"
    );
}

#[test]
fn unfenced_labels_cannot_turn_into_headings() {
    let rendered = code_block_markdown(&["# Run the tests."], true);
    assert!(
        !rendered.lines().any(|line| line.starts_with("# ")),
        "{rendered}"
    );
}

#[test]
fn lowercase_headings_named_like_directives_stay_headings() {
    assert!(parse_markdown_heading_line("## error handling").is_some());
    assert!(parse_markdown_heading_line("# include <stdio.h>").is_none());
    assert!(parse_markdown_heading_line("# define MAX 10").is_none());
}

#[test]
fn a_sentence_after_a_numbered_heading_keeps_its_first_word() {
    let markdown = "## 1 Introduction

When I started this project, nothing worked at all.";
    let finalized = finalize(markdown);
    assert!(
        finalized.contains(
            "## 1 Introduction
"
        ),
        "{finalized}"
    );
    assert!(finalized.contains("When I started"), "{finalized}");
}

#[test]
fn a_chapter_label_in_any_language_is_a_heading_but_not_when_only_numbers_follow_it() {
    for title in [
        "Capítulo 3 Ponteiros",
        "CAPÍTULO 5. FUNÇÕES",
        "Chapter 4 \u{2014} Concurrency",
    ] {
        assert!(is_promotable_bold_heading(title), "{title}");
    }
    assert!(!is_promotable_bold_heading("CAPÍTULO 4. 4.1."));
}

#[test]
fn a_numbered_bold_lead_becomes_a_heading_before_a_carried_over_sentence() {
    let promoted =
        heading_repair::promote_bold_heading_leads("**6.2. Hiring Plans** they had no plans yet.");
    assert!(promoted.starts_with("## 6.2. Hiring Plans\n"), "{promoted}");
    assert!(promoted.contains("they had no plans yet."), "{promoted}");
    let kept = heading_repair::promote_bold_heading_leads("**Rust** is a systems language.");
    assert_eq!(kept, "**Rust** is a systems language.");
}

#[test]
fn a_numbered_bold_lead_ranks_like_the_other_numbered_headings() {
    let promoted = heading_repair::promote_bold_heading_leads(
        "# A Study of Engines\n\n## 1. Introduction\n\nProse.\n\n**2. Method** They ran it twice.",
    );
    assert!(promoted.contains("\n## 2. Method\n"), "{promoted}");
}
