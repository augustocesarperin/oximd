use super::*;

#[test]
fn finalize_markdown_keeps_numbered_list_and_page_break_separate() {
    let markdown = "Intro paragraph.\n\n7)  Investment Committee:\n\n---\n\nNext paragraph.\n";
    assert_eq!(
        finalize(markdown),
        "Intro paragraph.\n\n7) Investment Committee:\n\n---\n\nNext paragraph."
    );
}

#[test]
fn finalize_markdown_normalizes_spaced_numbered_prose_lines() {
    let markdown = concat!(
        "7.       Tables         and             figures:                     rules,         grids            and          the          figures       drawn          as      images\n",
        "(Chapter 56 to Chapter 61).\n\n",
        "8.       Advanced       PDF             topics:           fonts                     (Chapter         62);         tagged       PDF           pages          (Chapter 63);\n",
        "for      readers        who             want              to         check what     each             chapter                   has           taught them    so that\n",
        "material.\n",
    );
    let rendered = finalize(markdown);
    assert!(
        rendered.contains("7. Tables and figures: rules, grids and the figures drawn as images"),
        "rendered={rendered}"
    );
    assert!(
        rendered
            .contains("8. Advanced PDF topics: fonts (Chapter 62); tagged PDF pages (Chapter 63);"),
        "rendered={rendered}"
    );
    assert!(
        rendered.contains("for readers who want to check what each chapter has taught them"),
        "rendered={rendered}"
    );
    assert!(!rendered.contains("       "));
}

#[test]
fn render_paragraph_preserves_hierarchical_markers() {
    let lines = vec![
        StructuredLineRecord {
            text: "i) Individual shareholders holding".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "i) Individual shareholders holding".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
        StructuredLineRecord {
            text: "nominal share capital up to 1 lakh".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "nominal share capital up to 1 lakh".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
    ];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert_eq!(
        rendered[0],
        "i) Individual shareholders holding nominal share capital up to 1 lakh"
    );
}

#[test]
fn a_roman_number_that_opens_an_item_stays_in_it() {
    let lines = vec![StructuredLineRecord {
        text: "i) Item".to_string(),
        spans: vec![StructuredSpanRecord {
            text: "i) Item".to_string(),
            size: 10.0,
            bold: false,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: None,
            tex: None,
        }],
        ..Default::default()
    }];

    let rendered = render_structured_payload_markdown(BlockKind::List, None, 0, &lines, None);
    assert_eq!(rendered[0], "- i) Item");
}

#[test]
fn render_list_preserves_uppercase_section_markers() {
    let lines = vec![StructuredLineRecord {
        text: "C. Shares held by Custodian for GDRs & ADRs -".to_string(),
        spans: vec![StructuredSpanRecord {
            text: "C. Shares held by Custodian for GDRs & ADRs -".to_string(),
            size: 10.0,
            bold: false,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: None,
            tex: None,
        }],
        ..Default::default()
    }];

    let rendered = render_structured_payload_markdown(BlockKind::List, None, 0, &lines, None);
    assert_eq!(rendered[0], "C. Shares held by Custodian for GDRs & ADRs -");
}

#[test]
fn render_multiline_list_preserves_entry_breaks() {
    let lines = vec![
        StructuredLineRecord {
            text: "- 2 Getting Started ... 8".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "- 2 Getting Started ... 8".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            math_kind: None,
            math_tex: None,
        },
        StructuredLineRecord {
            text: "- 2.1 Installing Rust ... 9".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "- 2.1 Installing Rust ... 9".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            math_kind: None,
            math_tex: None,
        },
    ];

    let rendered = render_structured_payload_markdown(BlockKind::List, None, 0, &lines, None);
    assert_eq!(
        rendered[0],
        "- 2 Getting Started ... 8\n- 2.1 Installing Rust ... 9"
    );
}

#[test]
fn an_address_cut_at_the_first_line_of_an_item_goes_on_in_it() {
    let lines = [
        "\u{2022} A checklist is at http://",
        "www.example.org/a-page.html",
        "for whoever wants to read on.",
    ]
    .map(|line| styled_line(&[(line, false)]));

    let rendered = render_structured_payload_markdown(BlockKind::List, None, 0, &lines, None);
    assert_eq!(
        rendered[0],
        "- A checklist is at <http://www.example.org/a-page.html> for whoever wants to read on."
    );
}

#[test]
fn an_item_that_opens_with_a_letter_keeps_it() {
    assert_eq!(
        normalize_list_line_text("a. To begin with"),
        "- a. To begin with"
    );
    assert_eq!(normalize_list_line_text("b) To go on"), "- b) To go on");
}

#[test]
fn the_lines_of_an_item_are_written_as_one() {
    let written = |lines: &[&str]| {
        let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
        normalize_rendered_lines_text(&lines, BlockKind::List)
    };

    assert_eq!(
        written(&["\u{2022} Tests of the service", "layer.", "\u{2022} Lists"]),
        "- Tests of the service layer.\n- Lists"
    );
    assert_eq!(
        written(&["1. It goes on.", "Even after a full stop", "it does."]),
        "1. It goes on. Even after a full stop it does."
    );
}

#[test]
fn an_item_has_no_space_before_a_closing_mark() {
    for (item, written) in [
        ("- Normal Form (*BCNF* )", "- Normal Form (*BCNF*)"),
        ("- Check if ( *n + 1* ) holds", "- Check if (*n + 1*) holds"),
        ("- [ ] Call the mill", "- [ ] Call the mill"),
        ("- Set `row [ 0 ]`", "- Set `row [ 0 ]`"),
    ] {
        assert_eq!(normalize_list_line_text(item), written);
    }
}

#[test]
fn an_item_keeps_the_brackets_that_are_spaced_on_both_sides() {
    for item in [
        "- if [ -e notes.txt ]; then",
        "- if (ready) \\{ print(total); \\}",
        "- a point is \\{ x: T \\}",
        "- while ( c ) read the next",
    ] {
        assert_eq!(normalize_list_line_text(item), item);
    }
}

#[test]
fn every_bullet_glyph_becomes_a_markdown_item() {
    for glyph in oximd_core::BULLET_GLYPHS {
        assert_eq!(
            normalize_list_line_text(&format!("{glyph}  Who should read this book")),
            "- Who should read this book",
            "{glyph:?}"
        );
    }
    assert_eq!(
        normalize_list_line_text("\u{2014} a dash item"),
        "- a dash item"
    );
    assert_eq!(normalize_list_line_text("\\* a star item"), "- a star item");
    for (styled, written) in [
        ("**\u{2013}** Learn it", "- Learn it"),
        ("**\u{2013} Learn it**", "- **Learn it**"),
        ("*\\* Learn* it", "- *Learn* it"),
        ("* Learn it", "- Learn it"),
        ("**\u{2013}5 degrees**", "**\u{2013}5 degrees**"),
        ("**Learn** it", "**Learn** it"),
    ] {
        assert_eq!(normalize_list_line_text(styled), written);
    }
    assert_eq!(
        normalize_list_line_text("\u{25a0}tombstone"),
        "\u{25a0}tombstone"
    );
}

#[test]
fn an_item_keeps_a_sign_that_is_no_bullet() {
    for (line, written) in [
        ("\u{2726} Learn it", "- \u{2726} Learn it"),
        ("**\u{2610}** Learn it", "- **\u{2610}** Learn it"),
        ("\u{2022} Learn it", "- Learn it"),
        ("\u{2192}", "\u{2192}"),
    ] {
        assert_eq!(first_list_line_text(line), written);
    }
    assert_eq!(
        normalize_list_line_text("\u{2192} Save it"),
        "\u{2192} Save it"
    );
}

#[test]
fn the_open_shapes_of_a_checklist_are_bullets() {
    for sign in ['\u{274d}', '\u{274f}', '\u{2751}', '\u{25b8}', '\u{25d8}'] {
        assert_eq!(
            first_list_line_text(&format!("{sign} Is it tested?")),
            "- Is it tested?"
        );
    }
}

#[test]
fn a_dash_set_against_a_word_or_a_number_opens_no_item() {
    for line in [
        "-verbose Print every step",
        "-0.5 Simulation Theory, accurate -0.8 Theory",
    ] {
        assert_eq!(finalize(line), line);
    }
}

#[test]
fn a_contents_entry_ends_with_its_page_number() {
    assert!(ends_with_page_number("1. Tutorial 1"));
    assert!(ends_with_page_number("Preface xi"));
    assert!(ends_with_page_number("Introduction.........7"));
    assert!(!ends_with_page_number("The Go Programming Language"));
    assert!(!ends_with_page_number("Public"));
    assert!(!ends_with_page_number("2016"));
}
