use super::*;

#[test]
fn text_after_a_second_bold_run_on_the_first_line_is_kept() {
    let markdown = concat!(
        "**Executive** firms suffer from a load of rules that is getting in **Summary** the way of ",
        "doing business, and the laws enacted over the years have created barriers to ideas, money ",
        "and the creation of jobs.\n\n",
        "Body starts here.\n"
    );

    let rendered = finalize(markdown);

    assert!(rendered.contains("the creation of jobs"), "{rendered}");
}

#[test]
fn a_citation_in_brackets_is_not_escaped() {
    let line = math_line(&[("as shown in [9] and [12], it holds.", 10.0, false, 100.0)]);
    assert_eq!(
        render_structured_line_record(&line),
        "as shown in [9] and [12], it holds."
    );
}

#[test]
fn text_shaped_like_a_link_stays_text() {
    let line = math_line(&[
        ("see [click]", 10.0, false, 100.0),
        ("(here) and [^1]", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "see [click\\](here) and \\[^1]"
    );
}

#[test]
fn an_emphasis_run_that_wraps_joins_into_one_run() {
    let parts = [
        "***With a focus on structure, the output can improve***".to_string(),
        "***markedly*** A small trial showed it.".to_string(),
    ];

    assert_eq!(
        normalize_joined_parts(&parts),
        "***With a focus on structure, the output can improve markedly*** A small trial showed it."
    );
}

#[test]
fn different_emphasis_runs_on_two_lines_stay_apart() {
    let parts = [
        "**bold end**".to_string(),
        "*italic start* and more".to_string(),
    ];

    assert_eq!(
        normalize_joined_parts(&parts),
        "**bold end** *italic start* and more"
    );
}

#[test]
fn monospace_words_inside_prose_become_inline_code() {
    let line = styled_line(&[
        ("First, if your type implements ", false),
        ("Drop", true),
        (", call ", false),
        ("a_b*c", true),
        (" first.", false),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "First, if your type implements `Drop`, call `a_b*c` first."
    );
}

#[test]
fn the_mark_that_opens_an_item_takes_no_style() {
    let in_code = styled_line(&[("\u{2022}", true), (" ", true), ("Runs first", false)]);
    assert_eq!(
        render_structured_line_record(&in_code),
        "\u{2022} Runs first"
    );
    let mut in_bold = styled_line(&[("\u{2022} Learn the basics", false)]);
    in_bold.spans[0].bold = true;
    assert_eq!(
        render_structured_line_record(&in_bold),
        "\u{2022} **Learn the basics**"
    );
    let named = styled_line(&[("The ", false), ("\u{2022}", true), (" key", false)]);
    assert_eq!(render_structured_line_record(&named), "The `\u{2022}` key");
}

#[test]
fn a_sign_between_two_words_of_a_sentence_keeps_the_style_of_its_line() {
    for (line, written) in [
        ("* price * count", "*\\* price \\* count*"),
        ("- final version", "*- final version*"),
    ] {
        let mut wrapped = styled_line(&[(line, false)]);
        wrapped.spans[0].italic = true;
        assert_eq!(render_structured_line_record(&wrapped), written);
    }
}

#[test]
fn the_code_words_of_a_title_stay_marked_as_code() {
    let title = |parts: &[(&str, bool)]| {
        let line = [styled_line(parts)];
        render_structured_payload_markdown(BlockKind::Heading, Some(3), 1, &line, None).remove(0)
    };
    assert_eq!(
        title(&[
            ("Where The ", false),
            ("?", true),
            (" Goes , and [Why]", false)
        ]),
        "### Where The `?` Goes, and [Why]"
    );
    assert_eq!(title(&[("open()", true)]), "### open()");
}

#[test]
fn the_fence_of_inline_code_is_no_run_of_backticks_in_the_code() {
    let written = |code| {
        let line = styled_line(&[("Write ", false), (code, true), (" here.", false)]);
        render_structured_line_record(&line)
    };
    assert_eq!(written("x"), "Write `x` here.");
    assert_eq!(written("`x`"), "Write `` `x` `` here.");
    assert_eq!(written("``x''"), "Write ` ``x'' ` here.");
    assert_eq!(written("a`b``c"), "Write ```a`b``c``` here.");
}

#[test]
fn a_line_set_entirely_in_monospace_is_not_wrapped() {
    let line = styled_line(&[("let total = 5;", true)]);
    assert_eq!(render_structured_line_record(&line), "let total = 5;");
}

#[test]
fn urls_leave_sentence_punctuation_outside_the_link() {
    assert_eq!(
        linkify_urls_text("Visit https://example.com."),
        "Visit <https://example.com>."
    );
    assert_eq!(
        linkify_urls_text("(see https://x.org/a)"),
        "(see <https://x.org/a>)"
    );
    assert_eq!(
        linkify_urls_text("see *https://x.org/a/fulltext*. Then"),
        "see *<https://x.org/a/fulltext>*. Then"
    );
}

#[test]
fn urls_inside_inline_code_are_not_linked() {
    assert_eq!(
        linkify_urls_text("Run `git clone https://x.org/r` or see https://x.org \\`now\\`."),
        "Run `git clone https://x.org/r` or see <https://x.org> \\`now\\`."
    );
}

fn emphasized(runs: &[(&str, bool, bool)]) -> String {
    let spans = runs
        .iter()
        .map(|&(text, bold, italic)| StructuredSpanRecord {
            text: text.to_string(),
            size: 10.0,
            bold,
            italic,
            is_monospace: false,
            is_math: false,
            bbox: None,
            tex: None,
        })
        .collect();
    render_structured_line_record(&StructuredLineRecord {
        text: runs.iter().map(|run| run.0).collect(),
        spans,
        math_kind: None,
        math_tex: None,
    })
}

#[test]
fn a_style_that_changes_inside_a_word_or_path_is_nested() {
    assert_eq!(
        emphasized(&[
            ("/api/v2/", false, true),
            ("internal", true, true),
            ("/users", false, true),
            (" is open", false, false),
        ]),
        "*/api/v2/**internal**/users* is open"
    );
    assert_eq!(
        emphasized(&[("goto", true, true), ("s", true, false)]),
        "***goto*s**"
    );
    assert_eq!(
        emphasized(&[
            ("do", true, true),
            ("-", true, false),
            ("switch", true, true),
            ("-", true, false),
            ("if", true, true),
        ]),
        "***do*-*switch*-*if***"
    );
}

#[test]
fn punctuation_styled_alone_against_a_word_gets_no_marks() {
    assert_eq!(
        emphasized(&[
            ("behind tunneling", false, false),
            ("\u{2014}", true, false),
            ("a key concept", false, false),
        ]),
        "behind tunneling\u{2014}a key concept"
    );
    assert_eq!(
        emphasized(&[
            ("Press ", false, false),
            ("+", true, false),
            (" to zoom", false, false),
        ]),
        "Press **+** to zoom"
    );
}

#[test]
fn styles_apart_by_a_space_or_with_nothing_in_common_keep_their_own_marks() {
    assert_eq!(
        emphasized(&[("Using ", true, false), ("goto", true, true)]),
        "**Using** ***goto***"
    );
    assert_eq!(
        emphasized(&[("Left", true, false), (": a diagram", false, false)]),
        "**Left**: a diagram"
    );
    assert_eq!(
        emphasized(&[("A", false, true), ("B", true, false)]),
        "*A***B**"
    );
}
