use super::*;

#[test]
fn a_number_next_to_display_math_stays_beside_it() {
    let mut lines = [
        styled_line(&[("2", false)]),
        StructuredLineRecord {
            text: "x = y".to_string(),
            math_kind: Some(MathKind::Display),
            math_tex: Some("x = y".to_string()),
            ..Default::default()
        },
    ];
    let rendered = render_structured_payload_markdown(BlockKind::Math, None, 0, &lines, None);
    assert_eq!(rendered, ["2", "", "$$x = y$$", ""]);
    lines[0].spans.clear();
    let value =
        render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines[..1], None);
    assert_eq!(value, ["2", ""]);
}

#[test]
fn render_structured_payload_keeps_display_math_on_separate_blocks() {
    let lines = vec![
        StructuredLineRecord {
            text: "Before math".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "Before math".to_string(),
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
            text: "$$\\int_0^1 x^2 dx = 1/3$$".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "$$\\int_0^1 x^2 dx = 1/3$$".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            math_kind: Some(MathKind::Display),
            math_tex: Some("$$\\int_0^1 x^2 dx = 1/3$$".to_string()),
        },
        StructuredLineRecord {
            text: "After math".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "After math".to_string(),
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
    assert_eq!(rendered[0], "Before math");
    assert_eq!(rendered[2], "$$\\int_0^1 x^2 dx = 1/3$$");
    assert_eq!(rendered[4], "After math");
}

#[test]
fn the_variable_sets_the_baseline_even_next_to_a_larger_label() {
    let line = math_line(&[
        ("Panel ", 11.0, false, 100.0),
        ("Score ", 7.0, false, 99.0),
        ("z", 7.0, true, 99.0),
        ("2", 4.5, false, 99.9),
    ]);
    assert_eq!(render_structured_line_record(&line), "Panel Score $z_{2}$");
}

#[test]
fn math_baseline_is_not_a_long_index_or_an_oversized_delimiter() {
    let line = math_line(&[
        ("(", 19.0, true, 106.0),
        ("x", 10.0, true, 100.0),
        ("weekday", 7.0, false, 102.0),
        (")", 19.0, true, 106.0),
        (" = ", 10.0, false, 100.0),
        ("z", 10.0, true, 100.0),
    ]);
    assert_eq!(display_tex(&line).as_deref(), Some("(x_{weekday})=z"));
}

#[test]
fn math_scripts_keep_their_own_indices_and_do_not_swallow_siblings() {
    let line = math_line(&[
        ("Y", 10.0, true, 100.0),
        ("(", 7.0, true, 95.0),
        ("N", 7.0, true, 103.0),
        ("u", 7.0, true, 95.0),
        ("j", 5.0, true, 104.0),
        ("i", 5.0, true, 96.1),
        (")", 7.0, true, 95.0),
        (" = ", 10.0, false, 100.0),
        ("G", 10.0, true, 100.0),
        ("σ", 7.0, true, 101.2),
        ("r", 5.0, true, 102.2),
    ]);
    assert_eq!(
        display_tex(&line).as_deref(),
        Some("Y_{N_{j}}^{(u_{i})}=G_{\\sigma_{r}}")
    );
}

#[test]
fn a_variable_with_a_lowered_index_becomes_inline_math() {
    let line = math_line(&[
        ("where the input ", 10.0, false, 100.0),
        ("x", 10.0, true, 100.0),
        ("i", 7.0, true, 102.0),
        (" grows", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "where the input $x_{i}$ grows"
    );
}

#[test]
fn operators_between_math_pieces_stay_in_the_formula() {
    let line = math_line(&[
        ("so ", 10.0, false, 100.0),
        ("F", 10.0, true, 100.0),
        ("(", 10.0, false, 100.0),
        ("x", 10.0, true, 100.0),
        (") ", 10.0, false, 100.0),
        ("\u{2264}", 10.0, true, 100.0),
        (" ", 10.0, false, 100.0),
        ("\u{03B1}", 10.0, true, 100.0),
        (" holds.", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "so $F(x)\\leq\\alpha$ holds."
    );
}

#[test]
fn the_number_a_relation_compares_against_stays_in_the_formula() {
    let line = math_line(&[
        ("so that ", 10.0, false, 100.0),
        ("\u{03B1}", 10.0, true, 100.0),
        (" > ", 10.0, true, 100.0),
        ("0 holds, and ", 10.0, false, 100.0),
        ("p", 10.0, true, 100.0),
        (" \u{2264} ", 10.0, true, 100.0),
        ("0.05.", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "so that $\\alpha>0$ holds, and $p\\leq0.05$."
    );
}

#[test]
fn a_lone_relation_from_a_math_font_leaves_the_number_after_it_as_text() {
    let line = math_line(&[
        ("Thus, Fan-in", 10.0, false, 100.0),
        (" ", 10.0, false, 100.0),
        ("=", 10.0, true, 100.0),
        (" 3, and if N", 10.0, false, 100.0),
        (" ", 10.0, false, 100.0),
        ("+", 10.0, true, 100.0),
        (" 1 holds.", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "Thus, Fan-in = 3, and if N + 1 holds."
    );
}

#[test]
fn a_bound_or_approximation_takes_its_whole_number_without_an_operand() {
    let line = math_line(&[
        ("only 2 ", 10.0, false, 100.0),
        ("\u{223C}", 10.0, true, 100.0),
        ("4 nodes and ", 10.0, false, 100.0),
        (">", 10.0, true, 100.0),
        ("0 counts, at ", 10.0, false, 100.0),
        ("\u{2248}", 10.0, true, 100.0),
        ("1", 10.0, false, 100.0),
        ("00 pc.", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "only 2 $\\sim4$ nodes and $>0$ counts, at $\\approx100$ pc."
    );
}

#[test]
fn a_number_after_a_formula_without_a_relation_stays_text() {
    let line = math_line(&[
        ("take ", 10.0, false, 100.0),
        ("x", 10.0, true, 100.0),
        (" 2 times, or ", 10.0, false, 100.0),
        ("n", 10.0, true, 100.0),
        (" = ", 10.0, true, 100.0),
        ("0th order", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "take $x$ 2 times, or $n=$ 0th order"
    );
}

#[test]
fn a_raised_index_becomes_a_power() {
    let line = math_line(&[
        ("the cost is ", 10.0, false, 100.0),
        ("n", 10.0, true, 100.0),
        ("2", 7.0, false, 96.0),
        (" steps", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "the cost is $n^{2}$ steps"
    );
}

#[test]
fn an_index_on_a_greek_letter_sits_right_after_it() {
    let line = math_line(&[
        ("denoted by ", 10.0, false, 100.0),
        ("\u{03C6}", 10.0, true, 100.0),
        ("F", 7.0, true, 102.0),
        (" here", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "denoted by $\\varphi_{F}$ here"
    );
}

#[test]
fn a_line_marked_as_inline_math_still_wraps_its_math_spans() {
    let mut line = math_line(&[
        ("ture, ", 10.0, false, 100.0),
        ("\u{03C9}", 10.0, true, 100.0),
        (" = ", 10.0, false, 100.0),
        ("d", 10.0, true, 100.0),
        ("\u{03BB}", 10.0, true, 100.0),
        (". Then it holds.", 10.0, false, 100.0),
    ]);
    line.math_kind = Some(MathKind::Inline);
    line.math_tex = Some(line.text.clone());
    assert_eq!(
        render_structured_line_record(&line),
        "ture, $\\omega=d\\lambda$. Then it holds."
    );
}

#[test]
fn a_lone_angle_bracket_from_a_math_font_stays_text() {
    let line = math_line(&[
        ("the value of the final ", 10.0, false, 100.0),
        ("\u{27E8}", 10.0, true, 100.0),
        ("exp", 10.0, false, 100.0),
        ("\u{27E9}", 10.0, true, 100.0),
        (" is returned", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "the value of the final \u{27E8}exp\u{27E9} is returned"
    );
}

#[test]
fn a_sign_alone_in_a_math_font_stays_text() {
    for (sign, text) in [
        ("\u{2212}", "a point is \u{2212}1 for a saddle"),
        ("\u{2019}", "a point is \u{2019}1 for a saddle"),
        ("\u{2032}", "a point is \u{2032}1 for a saddle"),
    ] {
        let line = math_line(&[
            ("a point is ", 10.0, false, 100.0),
            (sign, 10.0, true, 100.0),
            ("1 for a saddle", 10.0, false, 100.0),
        ]);
        assert_eq!(render_structured_line_record(&line), text);
    }
}

#[test]
fn brackets_with_only_punctuation_between_them_stay_text() {
    let line = math_line(&[
        ("then finds the ", 10.0, false, 100.0),
        ("\u{27E8}", 10.0, true, 100.0),
        ("key", 10.0, false, 100.0),
        ("\u{27E9}", 10.0, true, 100.0),
        (", ", 10.0, false, 100.0),
        ("\u{27E8}", 10.0, true, 100.0),
        ("kind", 10.0, false, 100.0),
        ("\u{27E9}", 10.0, true, 100.0),
        (" pair", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "then finds the \u{27E8}key\u{27E9}, \u{27E8}kind\u{27E9} pair"
    );
}

#[test]
fn a_paragraph_with_an_inline_formula_takes_its_continuation() {
    let joined = join_paragraph_continuation(
        "so the value $x_{i}$ grows without the",
        "optimization that the next page describes.",
        &Vocabulary::default(),
    );
    assert_eq!(
        joined.as_deref(),
        Some("so the value $x_{i}$ grows without the optimization that the next page describes.")
    );
}

#[test]
fn a_line_that_opens_with_a_formula_and_a_stop_is_no_list_item() {
    let vocabulary = Vocabulary::default();
    let join = |previous, current| join_paragraph_continuation(previous, current, &vocabulary);
    assert_eq!(
        join("The limit of the plot stands at", "$D=0.1$. One release").as_deref(),
        Some("The limit of the plot stands at $D=0.1$. One release")
    );
    assert_eq!(
        join("$D=0.1$. One release is over it, so", "it is read again.").as_deref(),
        Some("$D=0.1$. One release is over it, so it is read again.")
    );
    assert_eq!(join("a) The first choice of", "the reader is kept."), None);
}

#[test]
fn a_formula_takes_in_the_bracket_it_left_open() {
    let line = math_line(&[
        ("where ", 10.0, false, 100.0),
        ("z", 10.0, true, 100.0),
        (" ", 10.0, false, 100.0),
        ("\u{223C}", 10.0, true, 100.0),
        (" ", 10.0, false, 100.0),
        ("N", 10.0, true, 100.0),
        ("(0, ", 10.0, false, 100.0),
        ("1).", 10.0, false, 100.0),
        (" Then it holds", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "where $z\\sim N(0,1)$. Then it holds"
    );
}

#[test]
fn a_bullet_set_in_a_math_font_stays_a_bullet() {
    let line = math_line(&[
        ("\u{2022}", 10.0, true, 100.0),
        (" First item of the list", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "\u{2022} First item of the list"
    );
}

#[test]
fn a_display_equation_line_becomes_latex_with_its_number_as_a_tag() {
    let line = math_line(&[
        ("Cal", 10.0, true, 100.0),
        ("M", 7.0, true, 102.0),
        ("(", 10.0, false, 100.0),
        ("\u{03C6}", 10.0, true, 100.0),
        ("F", 7.0, true, 102.0),
        (") = ", 10.0, false, 100.0),
        ("F", 10.0, true, 100.0),
        ("(", 10.0, false, 100.0),
        ("x", 10.0, true, 100.0),
        (")      (3)", 10.0, false, 100.0),
    ]);
    let (math, all) = math_share(&line);
    assert!(math * 10 >= all * 6, "{math}/{all}");
    assert_eq!(
        display_tex(&line).as_deref(),
        Some("Cal_{M}(\\varphi_{F})=F(x)\\tag{3}")
    );
}

#[test]
fn a_formula_is_written_compactly_but_keeps_its_words_apart() {
    let line = math_line(&[
        ("\u{03C0}", 10.0, true, 100.0),
        ("(", 10.0, false, 100.0),
        ("\u{03BE}", 10.0, true, 100.0),
        ("): = \u{2212}", 10.0, false, 100.0),
        ("cQ", 10.0, true, 100.0),
        (" + ", 10.0, false, 100.0),
        ("p", 10.0, true, 100.0),
        (" min(", 10.0, false, 100.0),
        ("Q, \u{03BE}", 10.0, true, 100.0),
        ("), \u{2264} ", 10.0, false, 100.0),
        ("x", 10.0, true, 100.0),
        ("      (1)", 10.0, false, 100.0),
    ]);
    assert_eq!(
        display_tex(&line).as_deref(),
        Some("\\pi(\\xi):=-cQ+p\\min(Q,\\xi),\\leq x\\tag{1}")
    );
}

#[test]
fn a_display_formula_is_written_on_one_line_between_its_delimiters() {
    let line = StructuredLineRecord {
        text: "x = 1".to_string(),
        math_kind: Some(MathKind::Display),
        math_tex: Some("x=1".to_string()),
        ..Default::default()
    };
    assert_eq!(render_structured_line_record(&line), "$$x=1$$");
}

#[test]
fn a_script_set_in_several_fonts_stays_one_script() {
    let line = math_line(&[
        ("S", 10.0, true, 100.0),
        ("(", 10.0, false, 100.0),
        ("e", 10.0, true, 100.0),
        ("j", 7.0, true, 96.0),
        ("2", 7.0, false, 96.0),
        ("\u{03C0}", 7.0, true, 96.0),
        ("\u{03B8}", 7.0, true, 96.0),
        (") + ", 10.0, false, 100.0),
        ("I", 10.0, true, 100.0),
        ("a", 7.0, true, 103.0),
        ("+", 7.0, false, 103.0),
        ("x", 10.0, true, 100.0),
    ]);
    assert_eq!(
        display_tex(&line).as_deref(),
        Some("S(e^{j2\\pi\\theta})+I_{a+}x")
    );
}

#[test]
fn prose_with_a_little_math_is_mostly_not_math() {
    let line = math_line(&[
        ("so the value of ", 10.0, false, 100.0),
        ("x", 10.0, true, 100.0),
        (" grows with every step we take", 10.0, false, 100.0),
    ]);
    let (math, all) = math_share(&line);
    assert!(math * 10 < all * 6, "{math}/{all}");
}

#[test]
fn a_display_block_is_not_joined_to_the_paragraph_before_it() {
    assert_eq!(
        join_paragraph_continuation(
            "admits the Calabi homomorphism:",
            "$$",
            &Vocabulary::default()
        ),
        None
    );
}

#[test]
fn a_display_formula_on_one_line_is_not_joined_to_its_neighbours() {
    let vocabulary = Vocabulary::default();
    assert_eq!(
        join_paragraph_continuation(
            "the directed information is defined as",
            "$$I(x\\rightarrow y)=\\sum_{i}I(x;y_{i})$$",
            &vocabulary
        ),
        None
    );
    assert_eq!(
        join_paragraph_continuation(
            "$$I(x\\rightarrow y)=\\sum_{i}I(x;y_{i})$$",
            "where the sum runs over every step",
            &vocabulary
        ),
        None
    );
}

#[test]
fn display_formulas_one_after_another_are_not_fenced_as_code() {
    let text = "First of all, we have\n\n$$I(y\\rightarrow e)=I(y,e_{i}|e)$$\n\n$$i=1$$\n\n$$=h(e_{i}|e)-h(e_{i}|e,y)$$\n\n$$i=1$$\n\nThen, according to Lemma 1, it holds.\n";
    assert_eq!(crate::code_fences::fence_code_blocks(text), text.trim_end());
}

#[test]
fn a_display_formula_is_not_taken_for_an_orphan_fragment() {
    let text = "**KL-Divergence Loss Random Samples Encoder**\n\n$$Tower \u{1D478}(\u{1D49B}|\u{1D47F},\u{1D480})$$\n\nwhere the noise is white.";
    assert_eq!(crate::text_repair::defragment_orphans_text(text, 80), text);
}

#[test]
fn the_words_of_a_formula_keep_the_space_they_open_with() {
    for text in [
        "$\\{n\\in N:n\\text{ is even}\\}$",
        "$A\\textit{ such that }x>0$",
    ] {
        assert_eq!(tighten_punctuation_spacing(text), text);
    }
}

fn line_with_formulas(parts: &[(&str, bool)]) -> StructuredLineRecord {
    let places: Vec<(&str, f64, bool, f64)> = parts
        .iter()
        .map(|&(text, _)| (text, 10.0, false, 100.0))
        .collect();
    let mut line = math_line(&places);
    for (span, &(text, is_a_formula)) in line.spans.iter_mut().zip(parts) {
        span.is_math = is_a_formula;
        span.tex = is_a_formula.then(|| text.to_string());
    }
    line
}

#[test]
fn words_in_a_display_keep_the_spaces_around_and_between_them() {
    let display = |parts: &[(&str, bool)]| display_tex(&line_with_formulas(parts));
    assert_eq!(
        display(&[
            ("D\\cdot2^{r}", true),
            (" ", false),
            ("XOR", false),
            (" ", false),
            ("R=nG", true),
        ])
        .as_deref(),
        Some("D\\cdot2^{r}\\text{ XOR }R=nG")
    );
    assert_eq!(
        display(&[
            ("loss", false),
            (" ", false),
            ("rate ", false),
            ("=x", true),
            (" if", false),
            (" ", false),
        ])
        .as_deref(),
        Some("\\text{loss rate }=x\\text{ if}")
    );
}

#[test]
fn a_command_and_the_foreign_letter_after_it_stay_apart() {
    let line = line_with_formulas(&[("x\\mapsto \u{434}", true)]);
    assert_eq!(render_structured_line_record(&line), "$x\\mapsto \u{434}$");
}

#[test]
fn the_words_of_a_sentence_stay_outside_its_formulas() {
    let line = line_with_formulas(&[
        ("where ", false),
        ("\\frac{a}{b}", true),
        (" is the rate of ", false),
        ("x_{1}", true),
        (".", false),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "where $\\frac{a}{b}$ is the rate of $x_{1}$."
    );
}

#[test]
fn a_number_after_an_exponent_that_is_a_sign_stays_text() {
    let mut line = line_with_formulas(&[("\\mathrm{Cl}^{-}", true), (" 102 mmol", false)]);
    line.spans[0].text = "Cl\u{2212}".to_string();
    assert_eq!(
        render_structured_line_record(&line),
        "$\\mathrm{Cl}^{-}$ 102 mmol"
    );
}

#[test]
fn the_number_of_an_equation_may_end_in_a_letter() {
    let line = line_with_formulas(&[("x=y", true), (" (10a)", false)]);
    assert_eq!(display_tex(&line).as_deref(), Some("x=y\\tag{10a}"));
    let line = line_with_formulas(&[("x=y", true), (" (odd)", false)]);
    assert!(display_tex(&line).is_some_and(|tex| !tex.contains("\\tag")));
}

#[test]
fn a_raised_mark_after_a_formula_is_no_exponent_of_it() {
    let mut line =
        line_with_formulas(&[("so is ", false), ("x", true), ("3", false), (".", false)]);
    line.spans[2].size = 6.0;
    line.spans[2].bbox = Some((35.0, 90.0, 38.0, 96.0));
    assert_eq!(render_structured_line_record(&line), "so is $x$3.");
}

#[test]
fn words_drawn_letter_by_letter_are_one_word_in_a_display() {
    let line = line_with_formulas(&[("x=y", true), (" i", false), ("f ", false), ("z", true)]);
    assert_eq!(display_tex(&line).as_deref(), Some("x=y\\text{ if }z"));
}

#[test]
fn words_of_a_display_keep_their_face() {
    let display = |style: fn(&mut StructuredSpanRecord)| {
        let mut line = line_with_formulas(&[("x=", true), ("rate", false)]);
        style(&mut line.spans[1]);
        display_tex(&line).unwrap()
    };
    assert_eq!(display(|_| {}), "x=\\text{rate}");
    assert_eq!(display(|span| span.italic = true), "x=\\textit{rate}");
    assert_eq!(display(|span| span.bold = true), "x=\\textbf{rate}");
}

#[test]
fn names_of_functions_and_bold_letters_of_a_display_are_commands() {
    let mut line = line_with_formulas(&[("x=", true), ("log ", false), ("y+", true), ("v", false)]);
    line.spans[3].bold = true;
    assert_eq!(display_tex(&line).as_deref(), Some("x=\\log y+\\mathbf{v}"));
}

#[test]
fn signs_of_tex_inside_words_are_escaped_and_kept_as_written() {
    let line = line_with_formulas(&[("x=", true), ("over 5% of a_rate", false)]);
    assert_eq!(
        display_tex(&line).as_deref(),
        Some("x=\\text{over 5\\% of a\\_rate}")
    );
}

#[test]
fn the_stop_before_the_number_of_an_equation_goes_with_the_sentence() {
    let line = line_with_formulas(&[("x=y", true), (". (7)", false)]);
    assert_eq!(display_tex(&line).as_deref(), Some("x=y\\tag{7}"));
}

#[test]
fn a_line_opens_with_words_when_a_whole_word_stands_before_its_formula() {
    for (parts, wanted) in [
        (&[("where ", false), ("x=y", true)][..], true),
        (&[("no formula", false)], true),
        (&[("x=y", true), (" where", false)], false),
        (&[("log ", false), ("x=y", true)], false),
        (&[("rate", false), ("=x", true)], false),
        (&[("a ", false), ("=x", true)], false),
    ] {
        assert_eq!(
            opens_with_words(&line_with_formulas(parts)),
            wanted,
            "{parts:?}"
        );
    }
}
