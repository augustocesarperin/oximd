use super::*;

use oximd_core::{BlockKind, BlockRole};
use oximd_markdown::code_line_signals;

use crate::pipeline::compile::block_semantics::code::{
    annotate_code_related_semantics, annotate_pre_repair_semantic_roles,
};
use crate::pipeline::compile::page_plan::estimate_body_sizes_from_structured_document_records;
use crate::pipeline::prepare::math;
use crate::pipeline::prepare::math::annotate_math_document_records;
use crate::pipeline::prepare::tables::page_fragments::assemble_adjacent_page_fragments;
use crate::test_pdf::Font;

#[test]
fn author_emails_are_text_even_in_math_and_listing_fonts() {
    let contacts = [
        "{105, 206, 307, team}@lab.example",
        "{a_b,cd,ef,gh}@dept.example",
        "a.b@lab.example, team+papers@dept.example",
    ];
    let mut page = vec![spans_block(0, &[(contacts[0], 10.0, true, 0.0)], 125.0)];
    for address in &contacts[1..] {
        page.push(monospace_block(page.len(), vec![address], None));
    }
    let source = "let mail = \"user@lab.example\";";
    page.push(monospace_block(3, vec![source], None));
    let mut pages = annotate_math_document_records(vec![page]);
    let page = &mut pages[0];
    let mut kinds = vec![BlockSemantics::default(); page.len()];
    annotate_code_related_semantics(page, &mut kinds, true);
    for (index, address) in contacts.iter().enumerate() {
        assert_eq!(page[index].lines[0].math_kind, None, "{address}");
        assert_eq!(kinds[index].kind, BlockKind::Paragraph, "{address}");
        let lines = oximd_markdown::render_structured_payload_markdown(
            kinds[index].kind,
            None,
            0,
            &page[index].lines,
            None,
            true,
        );
        assert_eq!(lines[0], *address);
    }
    assert_eq!(kinds[3].kind, BlockKind::Code);
}

#[test]
fn a_branch_joins_the_listing_but_does_not_start_one() {
    let lines = [
        "if (x)",
        "a = x;",
        "else",
        "a = y;",
        "elsewhere in this chapter",
    ];
    let mut signals = lines.map(|s| code_line_signals(s, 0.0));
    assert!(!signals[2].is_code);
    oximd_markdown::take_in_notation_beside_code(&mut signals);
    assert_eq!(signals.map(|s| s.is_code), [true, true, true, true, false]);
}

#[test]
fn preprocessor_and_shebang_lines_are_code_and_not_headings() {
    let flags = |line: &str| {
        let code = code_line_signals(line, 0.0);
        (code.is_code, code.is_strong)
    };
    for line in [
        "# include \"point.h\"",
        "#include <stdlib.h>",
        "#!/usr/bin/env sh",
        "typedef Uint_32 uint32_t;",
        "void say_hi()",
    ] {
        assert_eq!(flags(line), (true, true), "{line}");
    }
    assert_eq!(flags("# Architecture"), (false, false));
    assert!(code_line_signals("# include \"point.h\"", 0.0).structural);
    assert!(code_line_signals("typedef Uint_32 uint32_t;", 0.0).structural);
    assert!(!code_line_signals("# Architecture", 0.0).structural);
}

#[test]
fn a_short_block_that_is_mostly_math_becomes_display_math() {
    let equation = spans_block(
        0,
        &[
            ("F", 10.0, true, 0.0),
            ("(", 10.0, false, 0.0),
            ("x", 10.0, true, 0.0),
            (") = ", 10.0, false, 0.0),
            ("x", 10.0, true, 0.0),
            ("2", 7.0, false, -4.0),
        ],
        300.0,
    );
    let prose = spans_block(
        1,
        &[
            ("so the value of ", 10.0, false, 0.0),
            ("x", 10.0, true, 0.0),
            (" grows with every step we take here", 10.0, false, 0.0),
        ],
        340.0,
    );
    let annotated = annotate_math_document_records(vec![vec![equation, prose]]);
    let line = &annotated[0][0].lines[0];
    assert_eq!(line.math_kind, Some(MathKind::Display));
    assert_eq!(line.math_tex.as_deref(), Some("F(x)=x^{2}"));
    assert_eq!(annotated[0][1].lines[0].math_kind, None);
}

fn block_of_lines(lines: &[&[(&str, f64, bool)]]) -> StructuredBlockRecord {
    let records: Vec<StructuredLineRecord> = lines
        .iter()
        .enumerate()
        .map(|(row, pieces)| {
            let bottom = 110.0 + 12.0 * row as f64;
            StructuredLineRecord {
                text: pieces.iter().map(|(text, ..)| *text).collect(),
                spans: pieces
                    .iter()
                    .map(|&(text, x, is_math)| StructuredSpanRecord {
                        text: text.to_string(),
                        size: 10.0,
                        is_math,
                        bbox: Some((
                            x,
                            bottom - 10.0,
                            x + 5.0 * text.chars().count() as f64,
                            bottom,
                        )),
                        ..StructuredSpanRecord::default()
                    })
                    .collect(),
                ..StructuredLineRecord::default()
            }
        })
        .collect();
    StructuredBlockRecord {
        text: records
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        raw_lines: records.iter().map(|line| line.text.clone()).collect(),
        line_sizes: vec![10.0; records.len()],
        lines: records,
        ..StructuredBlockRecord::default()
    }
}

fn math_kinds(block: StructuredBlockRecord) -> Vec<Option<MathKind>> {
    annotate_math_document_records(vec![vec![block]])[0][0]
        .lines
        .iter()
        .map(|line| line.math_kind)
        .collect()
}

#[test]
fn a_formula_set_in_from_both_sides_of_its_paragraph_is_displayed() {
    let weight = [
        ("w", 180.0, true),
        (" = ", 185.0, false),
        ("a", 200.0, true),
        (" + ", 205.0, false),
        ("b", 220.0, true),
    ];
    let numbered_after = [&weight[..], &[(" (2.1)", 350.0, false)]].concat();
    let numbered_before = [&[("(2.1) ", 100.0, false)], &weight[..]].concat();
    for formula in [&weight[..], &numbered_after, &numbered_before] {
        let kinds = math_kinds(block_of_lines(&[
            &[(
                "The weight of a rule is the sum of its two sides, as in",
                100.0,
                false,
            )],
            formula,
            &[(
                "where the sides are weighed by the words they are made of",
                100.0,
                false,
            )],
        ]));
        assert_eq!(kinds, [None, Some(MathKind::Display), None], "{formula:?}");
    }
}

pub(super) fn block_with_formulas(lines: &[(f64, &str)]) -> StructuredBlockRecord {
    let pieces: Vec<Vec<(&str, f64, bool)>> = lines
        .iter()
        .map(|&(left, line)| {
            let mut x = left;
            line.split('$')
                .enumerate()
                .filter(|(_, text)| !text.is_empty())
                .map(|(at, text)| {
                    let start = x;
                    x += 5.0 * text.chars().count() as f64;
                    (text, start, at % 2 == 1)
                })
                .collect()
        })
        .collect();
    let mut block = block_of_lines(&pieces.iter().map(Vec::as_slice).collect::<Vec<_>>());
    for span in block.lines.iter_mut().flat_map(|line| &mut line.spans) {
        span.tex = span.is_math.then(|| span.text.clone());
    }
    block.bbox = block
        .lines
        .iter()
        .filter_map(StructuredLineRecord::bbox)
        .reduce(oximd_core::bbox_union);
    block
}

fn lines_with_their_formulas(block: &StructuredBlockRecord) -> Vec<String> {
    let written = |span: &StructuredSpanRecord| match &span.tex {
        Some(tex) => format!("${tex}$"),
        None => span.text.clone(),
    };
    block
        .lines
        .iter()
        .map(|line| line.spans.iter().map(written).collect())
        .collect()
}

#[test]
fn a_formula_broken_at_the_end_of_a_line_is_made_whole() {
    for (above, below, whole) in [
        ("so $x=$", "$y+z$ in all", ["so $x= y+z$", " in all"]),
        ("so $x$", "$=y+z$ in all", ["so $x =y+z$", " in all"]),
        ("so $f(x,$", "$y)$ in all", ["so $f(x, y)$", " in all"]),
        (
            "so $f:$",
            "$A\u{2192}B$ in all",
            ["so $f: A\u{2192}B$", " in all"],
        ),
        (
            "so $a\\bullet$",
            "$b$ in all",
            ["so $a\\bullet b$", " in all"],
        ),
        ("so $g\\circ$", "$f$ in all", ["so $g\\circ f$", " in all"]),
        (
            "so $x,y\\Big[$",
            "$f$ in all",
            ["so $x,y\\Big[ f$", " in all"],
        ),
        ("so $x=$", "24, in all", ["so $x= 24$", ", in all"]),
        ("so $x=$", "24 + 8 in all", ["so $x= 24 + 8$", " in all"]),
        ("so $x$", "$y$ in all", ["so $x$", "$y$ in all"]),
        ("so $x:$", "$y$ in all", ["so $x:$", "$y$ in all"]),
        ("so $x=$", "all in all", ["so $x=$", "all in all"]),
        ("so $x$", "24, in all", ["so $x$", "24, in all"]),
        ("so $x\\leq$", "24, in all", ["so $x\\leq 24$", ", in all"]),
        ("1. so $x^{*}$", "2. in all", ["1. so $x^{*}$", "2. in all"]),
        ("so $x$", "$\\|x\\|$ in all", ["so $x$", "$\\|x\\|$ in all"]),
        ("so $\\oplus$", "24, in all", ["so $\\oplus$", "24, in all"]),
        (
            "so $x\\in[0,1[$",
            "$f$ in all",
            ["so $x\\in[0,1[$", "$f$ in all"],
        ),
        ("so $a,b[.$", "$f$ in all", ["so $a,b[.$", "$f$ in all"]),
        (
            "so $x\\in B.$",
            "$\\Leftarrow$ in all",
            ["so $x\\in B.$", "$\\Leftarrow$ in all"],
        ),
    ] {
        let mut pages = vec![vec![block_with_formulas(&[(100.0, above), (100.0, below)])]];
        math::rejoin_broken_formulas(&mut pages);
        let block = &pages[0][0];
        assert_eq!(lines_with_their_formulas(block), whole);
        let texts: Vec<&str> = block.lines.iter().map(|line| line.text.trim()).collect();
        assert_eq!(block.raw_lines, texts);
        assert_eq!(block.text, texts.join("\n"));
        assert_eq!(block.lines[1].bbox().map(|bbox| bbox.0), Some(100.0));
    }
}

#[test]
fn a_line_left_empty_by_the_formula_it_ended_goes_away() {
    let mut pages = vec![vec![block_with_formulas(&[
        (100.0, "so $x=$"),
        (100.0, "$y+z$"),
    ])]];
    math::rejoin_broken_formulas(&mut pages);
    let block = &pages[0][0];
    assert_eq!(lines_with_their_formulas(block), ["so $x= y+z$"]);
    assert_eq!(block.raw_lines.len(), 1);
}

fn displays(lines: &[(f64, &str)]) -> Vec<bool> {
    annotate_math_document_records(vec![vec![block_with_formulas(lines)]])[0][0]
        .lines
        .iter()
        .map(|line| line.math_kind == Some(MathKind::Display))
        .collect()
}

#[test]
fn a_line_that_ends_the_formula_of_the_line_above_is_no_display() {
    let wide = "the sum of everything that was counted here is";
    let line = format!("{wide} $x=a+$");
    assert_eq!(displays(&[(100.0, &line), (130.0, "$b+c+d$")]), [false]);
    assert_eq!(
        displays(&[(100.0, wide), (130.0, "$x=b+c+d$")]),
        [false, true]
    );
}

#[test]
fn a_row_as_wide_as_the_text_goes_with_the_other_rows_of_its_formula() {
    let text = "The weight of a rule is the sum of its two sides, as in";
    let sum = "a+b+".repeat(12);
    let (first, third) = (format!("$x={sum}c$"), format!("$+{sum}c$"));
    let rows = [
        (100.0, text),
        (100.0, first.as_str()),
        (120.0, "$\\leq c+d$"),
        (120.0, third.as_str()),
    ];
    assert_eq!(displays(&rows), [false, true]);
    assert_eq!(displays(&rows[..2]), [false, false]);
    let words = format!("so $x={sum}c$");
    assert_eq!(
        displays(&[(100.0, text), (100.0, &words), (120.0, "$\\leq c+d$")]),
        [false, false, true]
    );
}

#[test]
fn rows_of_figures_are_no_formula_on_a_line_of_its_own() {
    for line in ["0.5 1.0 1.5", "$x$ 0.5 \u{2212}1.0 $y+z+w$", "2024"] {
        assert_eq!(displays(&[(100.0, line)]), [false], "{line}");
    }
    assert_eq!(displays(&[(100.0, "$x+y+z+w$ 0.5")]), [true]);
}

#[test]
fn an_item_of_a_list_is_no_formula_on_a_line_of_its_own() {
    for line in [
        "1. $x=a+b+c$",
        "a) $x=a+b+c$",
        "(a) $x=a+b+c$",
        "(iii) $x=a+b+c$",
        "\u{2022} by $x=a+b+c$",
        "\u{2022} $|x|=a+b+c$",
        "\u{2022} $\u{2212}x=a+b+c$",
        "\u{2013} $x+y=a+b+c$",
        "$x=a+b+c+d+e+f$. So on",
    ] {
        assert_eq!(displays(&[(100.0, line)]), [false], "{line}");
    }
    for line in [
        "$x=a+b+c$",
        "(1) $x=a+b+c$",
        "$x=a+b+c$ (1)",
        "\u{2022} $=a+b+c+d$",
    ] {
        assert_eq!(displays(&[(100.0, line)]), [true], "{line}");
    }
}

#[test]
fn a_formula_beside_a_name_in_the_code_font_stays_in_the_text() {
    let mut block = block_with_formulas(&[(100.0, "$x=a+b+c+d+e$ in f")]);
    block.lines[0].spans[1].is_monospace = true;
    let pages = annotate_math_document_records(vec![vec![block]]);
    assert_ne!(pages[0][0].lines[0].math_kind, Some(MathKind::Display));
}

#[test]
fn a_formula_that_opens_with_words_is_displayed_when_it_stands_apart() {
    let formula = block_with_formulas(&[(200.0, "if $x+y+z+w=0$")]);
    let below = |left: f64| {
        let mut text = block_with_formulas(&[(
            left,
            "The text of the page fills the whole of its column, edge to edge.",
        )]);
        let bbox = text.bbox.as_mut().unwrap();
        (bbox.1, bbox.3) = (130.0, 140.0);
        text
    };
    let is_display = |left: f64| {
        let pages = annotate_math_document_records(vec![vec![formula.clone(), below(left)]]);
        pages[0][0].lines[0].math_kind == Some(MathKind::Display)
    };
    assert!(is_display(100.0));
    assert!(!is_display(200.0));
}

#[test]
fn the_rows_of_one_formula_are_aligned_at_their_relations() {
    let rows = |lines: &[(f64, &str)]| {
        let pages = annotate_math_document_records(vec![vec![block_with_formulas(lines)]]);
        let lines = &pages[0][0].lines;
        lines
            .iter()
            .map(|line| line.math_tex.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        rows(&[(100.0, "$x=a+b$"), (110.0, "$=c+d$ (7)")]),
        [Some(
            "\\begin{aligned}x&=a+b\\\\&=c+d\\end{aligned}\\tag{7}".to_string()
        )]
    );
    assert_eq!(
        rows(&[(100.0, "$x=a+b$"), (110.0, "$\\overset{(a)}{=}c+d$")]),
        [Some(
            "\\begin{aligned}x&=a+b\\\\&\\overset{(a)}{=}c+d\\end{aligned}".to_string()
        )]
    );
    assert_eq!(
        rows(&[(100.0, "$x=a+b$"), (110.0, "$=c+$"), (110.0, "$d+e$")]),
        [Some(
            "\\begin{aligned}x&=a+b\\\\&=c+\\\\&d+e\\end{aligned}".to_string()
        )]
    );
    for apart in [
        ["x=a+b", "y=c+d"],
        ["x=a^{+}", "y=b^{+}"],
        ["\\|x\\|=1", "\\|y\\|=2"],
        ["x\\in[0,1[", "y=c+d"],
    ] {
        let lines = apart.map(|tex| (100.0, format!("${tex}$")));
        let lines: Vec<(f64, &str)> = (lines.iter().map(|(x, tex)| (*x, tex.as_str()))).collect();
        assert_eq!(rows(&lines), apart.map(|tex| Some(tex.to_string())));
    }
}

#[test]
fn a_formula_at_the_margin_of_its_paragraph_stays_in_the_sentence() {
    let kinds = math_kinds(block_of_lines(&[
        &[(
            "The weight of a rule is the sum of its two sides, that is",
            100.0,
            false,
        )],
        &[
            ("w", 100.0, true),
            (" = ", 105.0, false),
            ("a", 120.0, true),
            (" + ", 125.0, false),
            ("b", 140.0, true),
            (".", 145.0, false),
        ],
    ]));
    assert_ne!(kinds[1], Some(MathKind::Display));
}

#[test]
fn structured_plan_marks_code_blocks_and_renders_language_fence() {
    let body = "This section explains how the document interleaves prose and code examples so the structured pipeline must preserve both semantic kinds without flattening the code listing into paragraph text. "
        .repeat(2);
    let page = vec![
        record_block(
            0,
            body.as_str(),
            vec![body.as_str()],
            Some((72.0, 72.0, 522.0, 156.0)),
            None,
            0.0,
        ),
        monospace_block(
            1,
            vec![
                "package main",
                "import \"fmt\"",
                "func main() {",
                "    fmt.Println(\"hi\")",
                "}",
            ],
            Some((92.0, 180.0, 420.0, 272.0)),
        ),
    ];

    let plan = structured_plan_from_records(std::slice::from_ref(&page), &[11.0], &[]);
    assert_eq!(plan[0][0].kind, BlockKind::Paragraph);
    assert_eq!(plan[0][1].kind, BlockKind::Code);

    let markdown = render_document_markdown_records(&[page], &[11.0], &[]);
    assert!(
        markdown.contains("```go"),
        "expected explicit go fence for structured code block: {markdown}"
    );
}

#[test]
fn classify_block_does_not_promote_a_code_fragment_to_heading() {
    let semantics = classify_test_block("open()", &[String::from("open()")], &[12.0], 11.0, 8);
    assert_eq!(semantics.kind, BlockKind::Paragraph);
}

#[test]
fn adjacent_fragment_assembly_merges_code_continuations_for_fenced_rendering() {
    let left = monospace_block(
        0,
        vec!["file, err := os.OpenFile(path,"],
        Some((24.0, 20.0, 220.0, 38.0)),
    );
    let right = monospace_block(1, vec!["O_RDONLY, 0644)"], Some((40.0, 40.0, 210.0, 58.0)));

    let page = assemble_adjacent_page_fragments(vec![left, right]);
    assert_eq!(page.len(), 1);
    assert_eq!(
        page[0].raw_lines,
        vec!["file, err := os.OpenFile(path,", "O_RDONLY, 0644)"]
    );

    let markdown = render_document_markdown_records(&[page], &[10.0], &[]);
    let finalized = finalize(&markdown);
    assert!(
        finalized.contains("```")
            && finalized.contains("os.OpenFile(path,")
            && finalized.contains("O_RDONLY, 0644)"),
        "markdown={finalized}"
    );
}

#[test]
fn a_lone_line_set_in_the_code_font_is_code() {
    let prose = "Programs often list their imports near the top of the file, which keeps them easy to find again.";
    let listing = [
        "fn post_sum(form: web::Form<Pair>) -> HttpResponse {",
        "    if form.left == 0 && form.right == 0 {",
        "        return HttpResponse::BadRequest().finish();",
        "    }",
        "    HttpResponse::Ok().body(format!(\"{}\", form.left + form.right))",
        "}",
        "fn main() {",
        "    let server = HttpServer::new(|| App::new().route(\"/sum\", web::post().to(post_sum)));",
        "    server.bind(\"127.0.0.1:8080\").expect(\"bind\").run().expect(\"run\");",
        "}",
    ];
    let prose_block = |index| block_from_lines(index, vec![styled_line(&[(prose, false)])]);
    let mut page = vec![block_from_lines(
        0,
        listing
            .iter()
            .map(|line| styled_line(&[(line, true)]))
            .collect(),
    )];
    page.extend((1..6).map(prose_block));
    page.push(block_from_lines(
        6,
        vec![styled_line(&[("use serde::Deserialize;", true)])],
    ));
    page.push(prose_block(7));
    page.push(block_from_lines(
        8,
        vec![styled_line(&[("Then declare the input type:", false)])],
    ));
    page.push(prose_block(9));

    let pages = annotate_pre_repair_semantic_roles(vec![page]);
    let role_of = |text: &str| {
        pages[0]
            .iter()
            .find(|block| block.text == text)
            .and_then(|block| block.role)
    };
    assert_eq!(role_of("use serde::Deserialize;"), Some(BlockRole::Code));
    assert_ne!(
        role_of("Then declare the input type:"),
        Some(BlockRole::Code)
    );
    assert_ne!(role_of(prose), Some(BlockRole::Code));
}

#[test]
fn a_sentence_quoting_code_between_two_listings_is_not_code() {
    let prose = "Each report gathers the totals of a quarter and lays them out in a table of rows.";
    let listing = [
        "report := Report{",
        "    Quarter: \"spring\",",
        "    Totals: map[string]int{\"north\": 12, \"south\": 30},",
        "    Notes: []string{",
        "        \"late figures from the south office\",",
        "        \"north office closed for a week\",",
        "    },",
        "}",
    ];
    let output = [
        "Render report (main.Report):",
        "report.Quarter = \"spring\"",
        "report.Totals[\"north\"] = 12",
        "report.Totals[\"south\"] = 30",
    ];
    let mono_block = |index, lines: &[&str]| {
        block_from_lines(
            index,
            lines
                .iter()
                .map(|line| styled_line(&[(line, true)]))
                .collect(),
        )
    };
    let sentences: [&[(&str, bool)]; 2] = [
        &[
            ("The call ", false),
            ("Render(\"quarterly\", report) ", true),
            ("prints:", false),
        ],
        &[
            ("Both of them come from ", false),
            ("SheetWriter", true),
            (" (not ", false),
            ("ColumnWriter", true),
            (" or ", false),
            ("RowWriterOf<Sheet>", true),
            (").", false),
        ],
    ];
    for spans in sentences {
        let sentence: String = spans.iter().map(|(text, _)| *text).collect();
        let mut page: Vec<StructuredBlockRecord> = (0..6)
            .map(|index| block_from_lines(index, vec![styled_line(&[(prose, false)])]))
            .collect();
        page.push(mono_block(6, &listing));
        page.push(block_from_lines(7, vec![styled_line(spans)]));
        page.push(mono_block(8, &output));
        page.extend(
            (9..13).map(|index| block_from_lines(index, vec![styled_line(&[(prose, false)])])),
        );

        let pages = annotate_pre_repair_semantic_roles(vec![page]);
        let role_of = |text: &str| {
            pages[0]
                .iter()
                .find(|block| block.text == text)
                .and_then(|block| block.role)
        };
        assert_ne!(role_of(&sentence), Some(BlockRole::Code), "{sentence}");
        assert_eq!(role_of(&output.join("\n")), Some(BlockRole::Code));
    }
}

#[test]
fn a_row_that_opens_with_code_between_two_listings_stays_code() {
    let prose = "Each report gathers the totals of a quarter and lays them out in a table of rows.";
    let listing = [
        "report := Report{",
        "    Quarter: \"spring\",",
        "    Totals: map[string]int{\"north\": 12, \"south\": 30, \"east\": 21, \"west\": 18},",
        "}",
    ];
    let mono_block = |index, lines: &[&str]| {
        block_from_lines(
            index,
            lines
                .iter()
                .map(|line| styled_line(&[(line, true)]))
                .collect(),
        )
    };
    let row = "Lookup finds the entry for table.Get(key)";
    let mut page: Vec<StructuredBlockRecord> = (0..6)
        .map(|index| block_from_lines(index, vec![styled_line(&[(prose, false)])]))
        .collect();
    page.push(mono_block(6, &listing));
    page.push(block_from_lines(
        7,
        vec![styled_line(&[
            ("Lookup", true),
            (" finds the entry for ", false),
            ("table.Get(key)", true),
        ])],
    ));
    page.push(mono_block(8, &listing));
    page.extend((9..13).map(|index| block_from_lines(index, vec![styled_line(&[(prose, false)])])));

    let pages = annotate_pre_repair_semantic_roles(vec![page]);
    let role = pages[0]
        .iter()
        .find(|block| block.text == row)
        .and_then(|block| block.role);
    assert_eq!(role, Some(BlockRole::Code));
}

#[test]
fn console_output_set_in_the_code_font_stays_one_listing() {
    let prose = "With the program written, cargo fetches each crate, builds the whole thing and then starts it.";
    let console = [
        "$ cargo run",
        "    Updating crates.io index",
        " Downloading crates ...",
        "  Downloaded serde v1.0.190",
        "  Downloaded actix-web v4.4.0",
        "  Downloaded serde_derive v1.0.190",
        "   Compiling serde_json v1.0.108",
        "   Compiling actix-router v0.5.1",
        "    Finished dev [unoptimized + debuginfo] target(s) in 52s",
        "Listening on http://localhost:8080...",
    ];
    let mut page: Vec<StructuredBlockRecord> = (0..8)
        .map(|index| block_from_lines(index, vec![styled_line(&[(prose, false)])]))
        .collect();
    page.insert(
        4,
        block_from_lines(
            4,
            console
                .iter()
                .map(|line| styled_line(&[(line, true)]))
                .collect(),
        ),
    );

    let pages = annotate_pre_repair_semantic_roles(vec![page]);
    let listings: Vec<&StructuredBlockRecord> = pages[0]
        .iter()
        .filter(|block| block.text.contains("cargo run") || block.text.contains("Downloaded"))
        .collect();
    assert_eq!(listings.len(), 1, "{listings:?}");
    assert_eq!(listings[0].role, Some(BlockRole::Code));
    assert!(
        listings[0]
            .text
            .ends_with("Listening on http://localhost:8080...")
    );
}

#[test]
fn prose_lines_with_inline_code_stay_in_their_paragraph() {
    let lines = vec![
        styled_line(&[
            ("In short, when the record also carries a ", false),
            ("Token", true),
            (",", false),
        ]),
        styled_line(&[
            ("record that has no ", false),
            ("Token", true),
            (" is skipped by the reader, and", false),
        ]),
        styled_line(&[("callers may keep any handles it returns.", false)]),
    ];
    let pages = annotate_pre_repair_semantic_roles(vec![vec![block_from_lines(0, lines)]]);
    assert_eq!(pages[0].len(), 1);
    assert_ne!(pages[0][0].role, Some(BlockRole::Code));
}

#[test]
fn a_page_of_short_code_lines_keeps_the_body_size_of_the_book() {
    let sized = |text: &str, size: f64| StructuredBlockRecord {
        line_sizes: vec![size],
        ..record_block(0, text, vec![text], None, None, 0.0)
    };
    let prose = |text: &str| sized(text, 11.0);
    let code = |text: &str| sized(text, 8.0);
    let prose_page = vec![prose(
        "A paragraph long enough to set the size the book is read at.",
    )];
    let code_page = vec![
        code("(define (f x)"),
        code("  (* x x))"),
        code("(f 2)"),
        code("(f 3)"),
        prose("We can read it this way:"),
    ];
    let sizes = estimate_body_sizes_from_structured_document_records(&[prose_page, code_page]);
    assert_eq!(sizes, [11.0, 11.0]);
}

#[test]
fn a_literal_fence_in_prose_does_not_open_a_code_block() {
    let line = |text: &str| StructuredLineRecord {
        text: text.to_string(),
        spans: vec![StructuredSpanRecord {
            text: text.to_string(),
            size: 10.5,
            bold: false,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: None,
            tex: None,
        }],
        ..Default::default()
    };
    let block = |index: usize, texts: &[&str], role| StructuredBlockRecord {
        index,
        text: texts.join("\n"),
        raw_lines: texts.iter().map(|text| text.to_string()).collect(),
        line_sizes: vec![10.5; texts.len()],
        lines: texts.iter().map(|text| line(text)).collect(),
        role: Some(role),
        ..Default::default()
    };
    let page = vec![
        block(
            0,
            &["To mark a snippet, wrap it in backticks like this:"],
            BlockRole::Paragraph,
        ),
        block(1, &["```python"], BlockRole::Paragraph),
        block(2, &["print(total)"], BlockRole::Paragraph),
        block(3, &["```"], BlockRole::Paragraph),
        block(
            4,
            &["Later the build runs these commands:"],
            BlockRole::Paragraph,
        ),
        block(5, &["$ make build", "$ make install"], BlockRole::Code),
        block(
            6,
            &["Both commands must succeed before release."],
            BlockRole::Paragraph,
        ),
    ];

    let markdown = render_document_markdown_records(&[page], &[10.5], &[]);

    let fences: Vec<&str> = markdown
        .lines()
        .filter(|line| line.starts_with("```"))
        .collect();
    assert_eq!(fences.len(), 2, "{markdown}");
    assert!(markdown.contains("\\```python"), "{markdown}");
    assert!(markdown.lines().any(|line| line == "\\```"), "{markdown}");
    let commands = markdown.find("$ make build").expect("commands");
    let fence = markdown[..commands].rfind("```").expect("opening fence");
    assert!(!markdown[fence..commands].contains("\n\n"), "{markdown}");
}

#[test]
fn raised_digits_after_numbers_survive_markdown_and_search() {
    let block = spans_block(
        0,
        &[
            ("There are 2", 11., false, 0.),
            ("5 ", 8., false, -4.),
            ("options and 2", 11., false, 0.),
            ("5 ", 8., false, 0.),
            ("observations at 10", 11., false, 0.),
            ("−12", 8., false, -4.),
            (".", 11., false, 0.),
        ],
        80.,
    );
    let (md, json, chunks) = compile_extracted_document_outputs(
        vec![vec![block]],
        &Options {
            export_json: true,
            export_chunks: true,
            ..Options::default()
        },
    )
    .unwrap();
    for s in [md, json, chunks] {
        assert!(s.contains("2⁵ options and 25 observations at 10⁻¹²"), "{s}");
    }
}

#[test]
fn a_raised_power_after_a_group_is_not_a_citation_mark() {
    let block = spans_block(
        0,
        &[
            ("Use the expression (", 11., false, 0.),
            ("x ", 11., false, 0.),
            ("− 5)", 11., false, 0.),
            ("2 ", 8., false, -4.),
            ("as in (Smith, 2020)", 11., false, 0.),
            ("3", 8., false, -4.),
            (".", 11., false, 0.),
        ],
        74.,
    );
    let pages = annotate_math_document_records(vec![vec![block]]);
    assert_eq!(
        pages[0][0].text,
        "Use the expression (x − 5)² as in (Smith, 2020)3."
    );
}

#[test]
fn a_paragraph_with_one_word_in_a_code_font_is_no_code_in_a_document_without_listings() {
    let block = block_from_lines(
        0,
        vec![
            styled_line(&[(
                "For the priors we take log a = N(-2.7, 0.6), log b = N(0.1, 0.4);",
                false,
            )]),
            styled_line(&[
                ("the draws are kept in ", false),
                ("simpar", true),
                (" = 1000n = 9000 rows.", false),
            ]),
            styled_line(&[(
                "We set d = 0.25 (this is not d(0), which stays the same);",
                false,
            )]),
        ],
    );
    let page = &annotate_pre_repair_semantic_roles(vec![vec![block]])[0];
    assert_eq!(page.len(), 1, "{page:?}");
    assert_ne!(page[0].role, Some(BlockRole::Code));
}

fn fences_of_a_listing_under_prose(
    listing: &[&[(crate::test_pdf::Font, f64, &str)]],
) -> Vec<String> {
    use crate::test_pdf::{Font, pdf_of_pages, text};
    let mut runs: Vec<_> = (0..12)
        .map(|line| {
            let words = "Each step of the machine reads one word of the store and sets another.";
            text(
                Font::Helvetica,
                10.0,
                72.0,
                80.0 + 13.0 * line as f64,
                words,
            )
        })
        .collect();
    for (at, line) in listing.iter().enumerate() {
        for &(font, x, words) in *line {
            runs.push(text(font, 9.0, x, 260.0 + 11.0 * at as f64, words));
        }
    }
    let markdown = markdown_of_pdf(&pdf_of_pages(&[runs]), Options::default());
    let fences = markdown.split("```").skip(1).step_by(2);
    fences.map(str::to_string).collect()
}

#[test]
fn the_remarks_of_a_listing_set_in_the_text_font_stay_in_it() {
    use crate::test_pdf::Font::{Courier, Helvetica};
    let fences = fences_of_a_listing_under_prose(&[
        &[(Courier, 90.0, "(controller")],
        &[(Courier, 101.0, "(assign next (label done))")],
        &[(Helvetica, 101.0, ";; set up the smaller sum")],
        &[(Courier, 101.0, "(save next)")],
        &[
            (Courier, 101.0, "(save n)"),
            (Helvetica, 220.0, "; keep the old value of n"),
        ],
        &[
            (Courier, 101.0, "(goto (label loop))"),
            (Helvetica, 220.0, "; run it again"),
        ],
        &[(Courier, 101.0, "(restore n)")],
        &[(Courier, 90.0, "done)")],
    ]);
    assert_eq!(fences.len(), 1, "{fences:?}");
    for remark in [
        ";; set up",
        "(save n)",
        "; keep the old value",
        "; run it again",
    ] {
        assert!(fences[0].contains(remark), "{remark} in {fences:?}");
    }
}

#[test]
fn the_dots_that_stand_for_lines_left_out_stay_in_their_listing() {
    use crate::test_pdf::Font::{Courier, Helvetica};
    let step = [(
        Courier,
        101.0,
        "(assign total (op +) (reg total) (reg next))",
    )];
    let end = [
        (Courier, 90.0, "done"),
        (Helvetica, 118.0, "... ; as before"),
    ];
    let fences = fences_of_a_listing_under_prose(&[
        &[(Courier, 90.0, "(controller")],
        &step,
        &step,
        &step,
        &[(Helvetica, 101.0, "...")],
        &step,
        &step,
        &step,
        &end,
    ]);
    assert_eq!(fences.len(), 1, "{fences:?}");
    assert!(fences[0].contains("\n  ...\n"), "{fences:?}");
    assert!(
        fences[0].ends_with("\ndone ... ; as before\n"),
        "{fences:?}"
    );
}

const COLUMN_LINES: [&str; 4] = [
    "The reader keeps one record of settings for the whole run, and",
    "every worker that needs a value from it asks for the record by",
    "name, so that a change made while the program is running comes",
    "to all of them at once and no worker is left with an old value.",
];

fn page_that_ends_with(lines: &[&[(crate::test_pdf::Font, f64, &str)]]) -> Vec<u8> {
    use crate::test_pdf::{Font, pdf_of_pages, text};
    let mut runs = Vec::new();
    for paragraph in 0..3 {
        for (at, line) in COLUMN_LINES.iter().enumerate() {
            let baseline = 80.0 + 70.0 * paragraph as f64 + 13.0 * at as f64;
            runs.push(text(Font::Helvetica, 10.0, 72.0, baseline, *line));
        }
    }
    for line in 0..8 {
        let code = format!("let total_{line} = settings.read({line}).unwrap_or(0);");
        runs.push(text(
            Font::Courier,
            9.0,
            90.0,
            300.0 + 11.0 * line as f64,
            code,
        ));
    }
    for (at, line) in lines.iter().enumerate() {
        for &(font, x, words) in *line {
            runs.push(text(font, 10.0, x, 420.0 + 13.0 * at as f64, words));
        }
    }
    pdf_of_pages(&[runs])
}

#[test]
fn rows_of_signs_set_in_the_code_font_are_a_listing_and_no_formula() {
    let rows = [
        "PFX A Y 1",
        "PFX A   0     re         .",
        "SFX T N 4",
        "SFX T   y     iest       [^aeiou]y",
        "SFX T   0     est        [^ey]",
    ];
    let lines = rows.map(|row| [(Font::Courier, 72.0, row)]);
    let lines: Vec<&[_]> = lines.iter().map(|line| &line[..]).collect();
    let markdown = markdown_of_pdf(&page_that_ends_with(&lines), Options::default());
    assert!(markdown.contains(&rows.join("\n")), "{markdown}");
}

#[test]
fn code_that_a_sentence_runs_onto_stays_in_its_paragraph() {
    use crate::test_pdf::Font::{Courier, Helvetica};
    let opening = "A worker that starts late can still read the record if it calls";
    let next = [(Helvetica, 72.0, "The call never waits.")];
    let closed_in_text: &[_] = &[
        (Courier, 72.0, "settings::shared::current()"),
        (Helvetica, 234.5, "."),
    ];
    let all_in_code: &[_] = &[(Courier, 72.0, "settings::shared::current()")];
    let closed_in_code: &[_] = &[(Courier, 72.0, "settings::shared::current().")];
    for (tail, expected) in [
        (closed_in_text, "if it calls settings::shared::current()."),
        (all_in_code, "if it calls settings::shared::current()"),
        (closed_in_code, "if it calls settings::shared::current()."),
    ] {
        let pdf = page_that_ends_with(&[&[(Helvetica, 72.0, opening)], tail, &[], &next]);
        let markdown = markdown_of_pdf(&pdf, Options::default());
        assert!(markdown.contains(expected), "{markdown}");
        assert!(markdown.contains("\n\nThe call never waits."), "{markdown}");
    }
}

#[test]
fn items_set_in_the_code_font_are_a_list_and_no_listing() {
    use crate::test_pdf::Font::{Courier, Helvetica};
    let item = |name| [(Helvetica, 72.0, "\u{2022}"), (Courier, 84.0, name)];
    let pdf = page_that_ends_with(&[
        &[(
            Helvetica,
            72.0,
            "These calls read the record without a lock:",
        )],
        &item("settings::current"),
        &item("settings::previous(name, value, prepend, append, workers,"),
        &[(Courier, 84.0, "last)")],
        &item("settings::next"),
        &[],
        &[(Helvetica, 72.0, "None of them waits.")],
    ]);
    let markdown = markdown_of_pdf(&pdf, Options::default());
    let list = "- `settings::current`\n- `settings::previous(name, value, prepend, append, workers,` \
                `last)`\n- `settings::next`\n";
    assert!(markdown.contains(list), "{markdown}");
}

#[test]
fn a_bullet_on_the_grid_of_a_listing_stays_in_it() {
    use crate::test_pdf::Font::{Courier, Helvetica};
    let detail = |words| {
        [
            (Courier, 72.0, "    "),
            (Helvetica, 96.0, "\u{2022}"),
            (Courier, 99.5, words),
        ]
    };
    let pdf = page_that_ends_with(&[
        &[(Courier, 72.0, "[x] Tools of the shared settings")],
        &detail(" Tools version 2.1"),
        &detail(" All licenses accepted."),
        &[(Courier, 72.0, "[x] Devices of the shared settings")],
        &detail(" Two devices"),
    ]);
    let markdown = markdown_of_pdf(&pdf, Options::default());
    let listing = "[x] Tools of the shared settings\n    \u{2022} Tools version 2.1\n    \u{2022} All \
                   licenses accepted.\n[x] Devices of the shared settings\n    \u{2022} Two devices\n```";
    assert!(markdown.contains(listing), "{markdown}");
}

#[test]
fn a_listing_under_a_line_with_room_left_stays_a_listing() {
    use crate::test_pdf::Font::{Courier, Helvetica};
    let pdf = page_that_ends_with(&[
        &[(Helvetica, 72.0, "The record is then read with")],
        &[(Courier, 72.0, "let value = settings.value;")],
        &[],
        &[(Helvetica, 72.0, "The call never waits.")],
    ]);
    let markdown = markdown_of_pdf(&pdf, Options::default());
    assert!(
        markdown.contains("\nlet value = settings.value;\n```"),
        "{markdown}"
    );
}

#[test]
fn a_listing_under_a_rule_that_holds_the_name_of_its_file_stays_a_listing() {
    use crate::test_pdf::Font::{Courier, Helvetica};
    let rule = "_____________________________________";
    let pdf = page_that_ends_with(&[
        &[(
            Helvetica,
            72.0,
            "Listing 4: How the reader opens the shared settings",
        )],
        &[(Helvetica, 72.0, rule), (Courier, 290.0, "files/read.c")],
        &[(Courier, 72.0, "#include <settings.h>")],
    ]);
    let markdown = markdown_of_pdf(&pdf, Options::default());
    assert!(
        markdown.contains("\n#include <settings.h>\n```"),
        "{markdown}"
    );
}

#[test]
fn an_entry_of_an_index_does_not_run_onto_the_code_that_opens_the_next() {
    use crate::test_pdf::Font::{Courier, Helvetica};
    let pdf = page_that_ends_with(&[
        &[(Helvetica, 400.0, "shared values 181")],
        &[(Courier, 400.0, "settings::Decoder 111")],
        &[(Helvetica, 400.0, "shared map 9, 93")],
    ]);
    let markdown = markdown_of_pdf(&pdf, Options::default());
    assert!(!markdown.contains("181 settings"), "{markdown}");
    assert!(!markdown.contains("181 `settings"), "{markdown}");
}

#[test]
fn a_numbered_listing_with_its_semicolons_set_apart_is_code() {
    let listing = [
        "2) public class Pair extends Node {",
        "3) public void write(int start, int end) {",
        "4) int middle = label( ) ;",
        "5) place(middle) ;",
        "6) second . write(middle , end) ;",
    ];
    let lines = listing.map(|line| styled_line(&[(line, true)])).to_vec();
    let pages = annotate_pre_repair_semantic_roles(vec![vec![block_from_lines(0, lines)]]);
    assert_eq!(pages[0][0].role, Some(BlockRole::Code));
}

#[test]
fn lines_of_code_with_a_remark_each_are_no_paragraph() {
    use crate::test_pdf::{
        Font::{Courier, Helvetica},
        pdf_of_pages, text,
    };
    let prose = |top: f64| {
        COLUMN_LINES
            .iter()
            .enumerate()
            .map(move |(at, line)| text(Helvetica, 10.0, 72.0, top + 13.0 * at as f64, *line))
    };
    let code =
        |(at, line): (usize, &str)| text(Courier, 10.0, 90.0, 300.0 + 12.0 * at as f64, line);
    let mut first: Vec<_> = prose(80.0).chain(prose(150.0)).collect();
    first.extend(
        ["(define (turn painter shared)"; 10]
            .into_iter()
            .enumerate()
            .map(code),
    );
    let mut second = Vec::new();
    for (at, (place, edge)) in [
        ("(place 1.0 1.0)", "edge_one"),
        ("(place 0.0 0.0)", "edge_two"),
    ]
    .into_iter()
    .enumerate()
    {
        let baseline = 80.0 + 12.0 * at as f64;
        second.push(text(Courier, 10.0, 150.0, baseline, place));
        second.push(text(Helvetica, 10.0, 250.0, baseline, "; new end of"));
        second.push(text(Courier, 10.0, 310.0, baseline, edge));
    }
    second.extend(prose(150.0));
    let markdown = markdown_of_pdf(&pdf_of_pages(&[first, second]), Options::default());
    assert!(!markdown.contains("`edge_one`"), "{markdown}");
    assert!(markdown.contains("new end of edge_two\n```"), "{markdown}");
}

#[test]
fn a_title_over_items_that_quote_code_is_a_heading() {
    use crate::test_pdf::{
        Font::{Helvetica, HelveticaBold},
        pdf_of_pages, text,
    };
    let lines = [
        "In summary, all the tests call the readers of the shared settings",
        "for readers in parts, which include:",
        "1. Reading the record of a test with",
        "`@settings.mark.shared_values_of_all_workers`",
        "2. Using readers with `@settings.reader(shared=())`",
        "3. Calling `settings_generate_tests` for the dynamic",
        "readers",
        "Each of these three ways makes all of the tests much shorter",
        "and easier to read, because a worker names only what it",
    ];
    let mut runs = Vec::new();
    for (at, line) in COLUMN_LINES.into_iter().chain(COLUMN_LINES).enumerate() {
        runs.push(text(Helvetica, 10.0, 72.0, 80.0 + 13.0 * at as f64, line));
    }
    runs.push(text(
        HelveticaBold,
        10.0,
        72.0,
        215.0,
        "Review of the readers",
    ));
    for (at, line) in lines.into_iter().enumerate() {
        runs.push(text(Helvetica, 10.0, 72.0, 240.0 + 13.0 * at as f64, line));
    }
    let markdown = markdown_of_pdf(&pdf_of_pages(&[runs]), Options::default());
    assert!(markdown.contains("# Review of the readers\n"), "{markdown}");
}

#[test]
fn a_listing_under_a_full_line_stays_a_listing() {
    use crate::test_pdf::Font::{Courier, Helvetica};
    let opening = "A worker that starts late can still read the record if it calls";
    let pdf = page_that_ends_with(&[
        &[(Helvetica, 72.0, opening)],
        &[(Courier, 72.0, "settings::shared::current()")],
        &[(Courier, 72.0, "worker.read()")],
        &[],
        &[(Helvetica, 72.0, "The call never waits.")],
    ]);
    let markdown = markdown_of_pdf(&pdf, Options::default());
    assert!(
        markdown.contains("\nsettings::shared::current()\nworker.read()\n```"),
        "{markdown}"
    );
}

#[test]
fn code_that_fills_two_lines_of_a_sentence_stays_in_its_paragraph() {
    use crate::test_pdf::Font::{Courier, Helvetica};
    let opening = "A worker that starts late can still read the record if it calls";
    let pdf = page_that_ends_with(&[
        &[(Helvetica, 72.0, opening)],
        &[(Courier, 72.0, "settings::shared::current(worker)")],
        &[(Courier, 72.0, "settings::shared::value(worker)")],
        &[],
        &[(Helvetica, 72.0, "The call never waits.")],
    ]);
    let markdown = markdown_of_pdf(&pdf, Options::default());
    let expected =
        "if it calls settings::shared::current(worker) settings::shared::value(worker)\n";
    assert!(markdown.contains(expected), "{markdown}");
}

#[test]
fn a_remark_in_a_listing_does_not_run_onto_the_code_below_it() {
    use crate::test_pdf::{
        Font::{Courier, Helvetica},
        pdf_of_pages, text,
    };
    let mut runs = Vec::new();
    for paragraph in 0..3 {
        for (at, line) in COLUMN_LINES.iter().enumerate() {
            let baseline = 80.0 + 70.0 * paragraph as f64 + 13.0 * at as f64;
            runs.push(text(Helvetica, 10.0, 72.0, baseline, *line));
        }
    }
    let session = [
        (Courier, "$ ./login reader"),
        (Courier, "Writing entries for reader, line 7"),
        (Helvetica, "Press Control-Z to stop the program"),
        (Courier, "[1]+  Stopped    ./login reader"),
        (Courier, "$ ./logout"),
    ];
    for (at, (font, line)) in session.into_iter().enumerate() {
        runs.push(text(font, 8.0, 90.0, 300.0 + 10.0 * at as f64, line));
    }
    let markdown = markdown_of_pdf(&pdf_of_pages(&[runs]), Options::default());
    assert!(!markdown.contains("stop the program [1]+"), "{markdown}");
}

#[test]
fn formulas_that_read_like_code_are_no_listing() {
    let formulas = block_with_formulas(&[
        (100.0, "int f(int $x$) {"),
        (110.0, "int $y$ = g($x$);"),
        (110.0, "return $x+y$;"),
        (100.0, "}"),
    ]);
    let mut code = formulas.clone();
    for span in code.lines.iter_mut().flat_map(|line| &mut line.spans) {
        (span.tex, span.is_math) = (None, false);
    }
    let kind_of = |block: StructuredBlockRecord| {
        structured_plan_from_records(&[vec![block]], &[10.0], &[])[0][0].kind
    };
    assert_eq!(kind_of(code), BlockKind::Code);
    assert_ne!(kind_of(formulas), BlockKind::Code);
}
