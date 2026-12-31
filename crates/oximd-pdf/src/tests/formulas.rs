use super::*;

#[test]
fn an_operator_with_a_long_index_at_its_side_stays_inline() {
    let pages = extract_stream(
        b"BT /F7 10 Tf 50 700 Td (y=) Tj \
          1 0 0 1 62 707 Tm /Span << /ActualText <FEFF2211> >> BDC (xx) Tj EMC \
          /F7 7 Tf 1 0 0 1 72 697 Tm (i=first) Tj \
          /F7 10 Tf 1 0 0 1 98 700 Tm (f) Tj ET",
    );
    let lines: Vec<_> = pages[0].iter().flat_map(|b| &b.lines).collect();
    assert_eq!(
        lines.len(),
        1,
        "{:?}",
        lines.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
    assert_eq!(lines[0].text.replace(' ', ""), "y=∑i=firstf");
}

#[test]
fn wide_limits_do_not_interleave_with_the_next_operand() {
    let pages = extract_stream(
        b"BT /F7 10 Tf 40 700 Td (y=) Tj \
        1 0 0 1 61 709 Tm /Span << /ActualText <FEFF2211> >> BDC (xx) Tj EMC \
        /F7 7 Tf 1 0 0 1 47 688 Tm (i=first) Tj 1 0 0 1 78 688 Tm (mn) Tj \
        /F7 10 Tf 1 0 0 1 76 700 Tm (w) Tj ET",
    );
    assert_eq!(text_of(pages).replace(' ', ""), "y=∑i=firstmnw");
}

#[test]
fn tx_math_extension_delimiters_keep_their_math_font() {
    let pages = extract_page_with_resources(
        |_| {
            dictionary! {"Font"=> dictionary! {"F1" => dictionary! {
                "Type"=>"Font", "Subtype"=>"Type1","BaseFont"=>"ABCDEF+txexs",
                "FirstChar"=>0,"LastChar"=>255, "Widths"=>vec![Object::Integer(500); 256],
            }}}
        },
        b"BT /F1 10 Tf 42 700 Td /Span << /ActualText <FEFF2A01> >> BDC (x) Tj EMC ET",
    );
    assert!(pages[0][0].lines[0].spans[0].is_math);
}

#[test]
fn limits_and_tall_parentheses_stay_on_the_operator_line() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 52 718 Td (Separate paragraph above.) Tj ET \
          BT /F7 10 Tf 50 700 Td (y=) Tj \
          1 0 0 1 62 717 Tm (\\() Tj \
          /F7 7 Tf 1 0 0 1 68 712 Tm (n) Tj \
          /F7 10 Tf 1 0 0 1 68 710 Tm /Span << /ActualText <FEFF2211> >> BDC (xx) Tj EMC \
          /F7 7 Tf 1 0 0 1 68 689 Tm (i=1) Tj \
          /F7 10 Tf 1 0 0 1 79 700 Tm (x) Tj \
          1 0 0 1 85 717 Tm (\\)) Tj \
          1 0 0 1 92 700 Tm (+z) Tj ET \
          BT /F1 10 Tf 50 675 Td (Following sentence.) Tj ET",
    );
    let lines: Vec<_> = pages[0].iter().flat_map(|b| &b.lines).collect();
    assert_eq!(
        lines.len(),
        3,
        "{:?}",
        lines.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
    let formula = lines[1].text.replace(' ', "");
    assert!(
        formula.starts_with("y=(∑") && formula.ends_with("x)+z"),
        "{formula}"
    );
    assert!(
        formula.contains('n') && formula.contains("i=1"),
        "{formula}"
    );
}

#[test]
fn a_tall_integral_and_its_limits_follow_their_expression() {
    let pages = extract_stream(
        b"BT /F7 10 Tf 50 700 Td (A=) Tj \
          1 0 0 1 62 713 Tm /Span << /ActualText <FEFF222B> >> BDC (x) Tj EMC \
          /F7 7 Tf 1 0 0 1 71 710 Tm (b) Tj \
          1 0 0 1 67 692 Tm (a) Tj \
          /F7 10 Tf 1 0 0 1 77 700 Tm (f) Tj 5 0 Td (dx) Tj ET \
          BT /F1 10 Tf 50 684 Td (The next line stays separate.) Tj ET",
    );
    let lines = pages[0].iter().flat_map(|b| &b.lines).collect::<Vec<_>>();
    assert_eq!(
        lines.len(),
        2,
        "{:?}",
        lines.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
    assert_eq!(lines[0].text.replace(' ', ""), "A=∫abfdx");
    assert_eq!(lines[0].spans[0].tex.as_deref(), Some("A=\\int_{a}^{b}fdx"));
    assert_eq!(lines[1].text, "The next line stays separate.");
}

#[test]
fn stacked_math_bar_segments_read_as_one_delimiter_but_not_in_a_listing() {
    let pages = extract_stream(
        b"BT /F7 10 Tf 48 708 Td (|) Tj 0 -6 Td (|) Tj \
          5 -2 Td (x) Tj 5 8 Td (|) Tj 0 -6 Td (|) Tj ET \
          BT /F3 10 Tf 48 650 Td (|) Tj 0 -6 Td (|) Tj ET",
    );
    let text = text_of(pages);
    assert_eq!(text.matches('|').count(), 4, "{text}");
    assert!(text.replace(' ', "").contains("|x|"), "{text}");
}

#[test]
fn tall_norm_fences_stay_with_the_middle_row() {
    let mut stream = String::from("BT /F7 10 Tf 40 700 Td (A=) Tj ");
    for (x, dy) in [(52, -5), (62, 5)] {
        for n in -3..=3 {
            stream.push_str(&format!(
                "1 0 0 1 {x} {} Tm /Span << /ActualText <FEFF2016> >> BDC (x) Tj EMC ",
                700 + n * dy
            ));
        }
        if x == 52 {
            stream.push_str("1 0 0 1 57 700 Tm (x) Tj ");
        }
    }
    stream.push_str("ET");
    assert_eq!(
        text_of(extract_stream(stream.as_bytes())).replace(' ', ""),
        "A=‖x‖"
    );
}

#[test]
fn a_mixed_fraction_in_prose_requires_a_drawn_bar() {
    let read = |bar: &str| {
        let stream = format!(
            "BT /F1 11 Tf 50 700 Td (1) Tj /F1 8 Tf 7 5 Td (1) Tj ET {bar} BT /F1 8 Tf 57 695 Td (2) Tj /F1 11 Tf 8 5 Td (feet) Tj ET"
        );
        text_of(extract_stream(stream.as_bytes()))
    };
    let text = read("57 702 m 61.45 702 l S");
    assert!(text.contains("1 1⁄2"), "{text}");
    assert!(!read("").contains('⁄'));
}

#[test]
fn math_bars_do_not_migrate_to_the_neighbouring_column() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 30 703 Td (Printed at left.) Tj ET \
          BT /F7 10 Tf 310 700 Td (A=) Tj 12 8 Td (|) Tj 0 -6 Td (|) Tj \
          5 -2 Td (x) Tj 5 8 Td (|) Tj 0 -6 Td (|) Tj 5 -2 Td (,) Tj ET",
    );
    let lines: Vec<_> = pages[0].iter().flat_map(|block| &block.raw_lines).collect();
    assert!(
        lines.iter().any(|l| l.replace(' ', "").contains("A=|x|,")),
        "{lines:?}"
    );
}

#[test]
fn raised_scripts_beside_bars_do_not_detach_the_delimiters() {
    for foot in [2, 3] {
        let bar = format!("(|) Tj 0 -6 Td (|) Tj 5 -{foot} Td");
        let stream = format!(
            "BT /F7 10 Tf 310 700 Td (A=) Tj 12 {} Td {bar} (x) Tj \
             /F7 7 Tf 5 5 Td (2) Tj /F7 10 Tf 4 {} Td {bar} (,) Tj ET",
            foot + 6,
            foot + 1,
        );
        let pages = extract_stream(stream.as_bytes());
        let lines: Vec<_> = pages[0].iter().flat_map(|block| &block.raw_lines).collect();
        assert!(
            lines.iter().any(|l| l.replace(' ', "").contains("A=|x2|,")),
            "{foot}: {lines:?}"
        );
    }
}

#[test]
fn a_drawn_fraction_follows_the_expression_not_the_two_nearest_rows() {
    let read = |stroke: &str| {
        let stream = format!(
            "BT /F7 10 Tf 52.5 707 Td (a) Tj ET {stroke} \
             BT /F7 10 Tf 50 693 Td [(b)3(c)] TJ 12 7 Td (x=y) Tj ET"
        );
        extract_stream(stream.as_bytes())[0]
            .iter()
            .flat_map(|b| &b.raw_lines)
            .map(|s| s.replace(' ', ""))
            .collect::<Vec<_>>()
    };
    assert_eq!(read("50 702.5 m 60 702.5 l S"), ["a⁄bcx=y"]);
    assert_eq!(
        read("50 702.5 m 60 702.5 l S 40 692 m 120 692 l S"),
        ["a⁄bcx=y"]
    );
    for stroke in ["", "50 702.5 m 180 702.5 l S", "50 710 m 60 710 l S"] {
        assert!(!read(stroke).join("").contains('⁄'));
    }
    let pages = extract_stream(
        b"BT /F7 10 Tf 50 707 Td [(d)2(v)] TJ ET 60 702.5 m 50 702.5 l S \
          BT /F7 10 Tf 50 693 Td [(d)3(t)] TJ 13 7 Td (=a) Tj ET",
    );
    let formula = &pages[0][0].lines[0].spans[0];
    assert!(formula.is_math);
    assert_eq!(formula.text.replace(' ', ""), "dv⁄dt=a");
    assert_eq!(formula.tex.as_deref(), Some("\\frac{dv}{dt}=a"));
}

#[test]
fn a_series_may_start_with_a_fraction_before_the_first_operator() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 55 707 Td (1) Tj ET 50 702.5 m 65 702.5 l S \
          BT /F1 10 Tf 50 693 Td (2) Tj /F7 10 Tf 5 0 Td (+) Tj /F1 10 Tf 5 0 Td (3) Tj \
          8 7 Td (+) Tj ET",
    );
    assert!(
        pages[0]
            .iter()
            .flat_map(|b| &b.raw_lines)
            .any(|s| s.contains("1⁄(2+3)"))
    );
}

#[test]
fn decimal_fractions_can_use_unmarked_text_fonts() {
    let read = |rule: &str| {
        let stream = format!(
            "BT /F1 10 Tf 50 704.5 Td (3.5) Tj ET {rule} \
             BT /F1 10 Tf 55 695.5 Td (K) Tj /F1 12 Tf 12 4.5 Td (,) Tj ET"
        );
        extract_stream(stream.as_bytes())[0]
            .iter()
            .flat_map(|b| &b.lines)
            .flat_map(|l| &l.spans)
            .any(|s| s.is_math && s.text.trim() == "3.5⁄K")
    };
    assert!(read("50 702.5 m 65 702.5 l S"));
    assert!(!read("50 702.5 m 80 702.5 l S"));
    assert!(!read(""));
}

#[test]
fn a_centered_fraction_has_two_local_script_baselines() {
    let extract = |left: f64, rule: &str| {
        let stream = format!(
            "BT /F7 10 Tf 42 700 Td (=) Tj ET {rule} \
             BT /F7 10 Tf {left} 707 Td (4) Tj /F7 8 Tf 5 3 Td (2.5) Tj ET \
             BT /F7 10 Tf 50 693 Td (a+b+c) Tj /F7 8 Tf 25 -2 Td (ij) Tj ET"
        );
        extract_stream(stream.as_bytes())[0]
            .iter()
            .flat_map(|b| &b.raw_lines)
            .map(|s| s.replace(' ', ""))
            .collect::<String>()
    };
    let rule = "50 702.5 m 83 702.5 l S";
    assert_eq!(extract(58., rule), "=(4^{2.5})⁄(a+b+c_{ij})");
    assert!(!extract(51., rule).contains('⁄'));
    assert!(!extract(58., "").contains('⁄'));
}

#[test]
fn a_span_set_in_a_math_font_is_marked_as_math() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 64 700 Td (where the input ) Tj /F7 10 Tf (x) Tj /F1 10 Tf ( grows quickly) Tj ET",
    );
    let spans: Vec<(&str, bool)> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .map(|span| (span.text.trim(), span.is_math))
        .collect();
    assert!(spans.contains(&("x", true)), "{spans:?}");
    assert!(
        spans.iter().filter(|(_, math)| *math).count() == 1,
        "{spans:?}"
    );
}

#[test]
fn a_formula_set_close_to_the_words_around_it_keeps_its_spaces() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 64 700 Td [(the cost of) -110] TJ /F7 10 Tf (x) Tj \
          /F1 10 Tf [-110 (and ) (\\() -110] TJ /F7 10 Tf (y) Tj /F1 10 Tf [-110 (\\).)] TJ ET",
    );
    assert_eq!(pages[0][0].lines[0].text, "the cost of x and (y).");
}

#[test]
fn a_page_crowded_beyond_reason_keeps_its_text_without_formulas() {
    let formulas_after = |letters: usize| {
        let row = "x".repeat(letters);
        let stream = format!("BT /F7 10 Tf 50 700 Td ({row}) Tj 0 -50 Td (a=b) Tj ET");
        let pages = extract_stream(stream.as_bytes());
        let line = pages[0].last().unwrap().lines.last().unwrap().clone();
        assert_eq!(line.text.replace(' ', ""), "a=b");
        line.spans.into_iter().find_map(|span| span.tex)
    };
    assert_eq!(formulas_after(10).as_deref(), Some("a=b"));
    assert_eq!(formulas_after(30_000), None);
}

#[test]
fn a_mark_set_in_a_math_font_between_two_digits_is_part_of_the_number_or_the_list() {
    let pages = extract_stream(
        b"BT /F7 10 Tf 64 700 Td (x) Tj /F1 10 Tf ( is 0) Tj /F7 10 Tf (.) Tj /F1 10 Tf (5 of 1) Tj \
          /F7 10 Tf (,) Tj /F1 10 Tf (024) Tj /F7 10 Tf (,) Tj /F1 10 Tf (576 in [0) Tj \
          /F7 10 Tf (,) Tj /F1 10 Tf [-170 (1])] TJ ET",
    );
    let spans: Vec<(&str, bool)> = pages[0][0].lines[0]
        .spans
        .iter()
        .map(|span| (span.text.as_str(), span.is_math))
        .collect();
    assert_eq!(
        spans,
        [
            ("x", true),
            (" is 0.5 of 1,024,576 in [0", false),
            (",", false),
            ("1]", false)
        ]
    );
}

#[test]
fn a_comma_in_an_index_marks_a_formula() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 64 700 Td (A) Tj -1.5 Ts /F1 7 Tf (1) Tj /F7 7 Tf (,) Tj /F1 7 Tf (1) Tj ET \
          BT 4 Ts /F1 7 Tf 71 700 Td (0) Tj /F7 7 Tf (,) Tj /F1 7 Tf (2) Tj ET \
          BT /F1 10 Tf 64 600 Td (B) Tj /F1 7 Tf 30 -5 Td (4) Tj /F7 7 Tf (,) Tj /F1 7 Tf (5) Tj ET",
    );
    let spans = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans);
    let marks: Vec<(&str, bool)> = spans
        .filter(|span| span.text.contains(','))
        .map(|span| (span.text.as_str(), span.is_math))
        .collect();
    assert_eq!(marks, [(",", true); 3]);
}

#[test]
fn prose_set_in_a_math_named_font_is_not_math() {
    let pages = extract_stream(
        b"BT /F7 10 Tf 64 700 Td (They are responsible for designing and implementing highly scalable) Tj ET \
          BT /F7 10 Tf 64 688 Td (and robust systems. They work closely with software development) Tj ET \
          BT /F1 10 Tf 64 676 Td (teams, providing insights into design ) Tj /F7 10 Tf (x) Tj ET",
    );
    let math: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_math)
        .map(|span| span.text.as_str())
        .collect();
    assert_eq!(math, ["x"]);
}

#[test]
fn the_apostrophes_and_dashes_of_prose_set_in_a_math_named_font_are_not_math() {
    let pages = extract_stream(
        b"BT /F7 10 Tf 64 700 Td (This shows how the service) Tj (\\222) Tj (s load grows over the years) Tj \
          (\\226) Tj (and what it costs) Tj ET",
    );
    let math: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_math)
        .map(|span| span.text.as_str())
        .collect();
    assert_eq!(math, [""; 0]);
}

#[test]
fn prose_drawn_letter_by_letter_in_a_math_named_font_is_not_math() {
    let pages = extract_stream(b"BT 64 700 Td /F7 10 Tf [(H)(i)(s)(t)(o)(r)(i)(c)(a)(l)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(c)(o)(n)(t)(e)(x)(t)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(a)(n)(d)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(o)(r)(i)(g)(i)(n)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(o)(f)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(t)(h)(e)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(r)(o)(l)(e)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(T)(y)(p)(e)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(o)(f)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(t)(e)(a)(m)(s)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(i)(n)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(d)(i)(f)(f)(e)(r)(e)(n)(t)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(c)(o)(m)(p)(a)(n)(i)(e)(s)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(R)(o)(l)(e)(s)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(a)(n)(d)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(r)(e)(s)(p)(o)(n)(s)(i)(b)(i)(l)(i)(t)(i)(e)(s)] TJ /F1 10 Tf ( ) Tj ET");
    let math = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_math)
        .count();
    assert_eq!(math, 0);
}

#[test]
fn identifiers_written_in_a_math_font_stay_math() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 64 700 Td (The overlap section computes ) Tj /F7 10 Tf (col.overlap) Tj /F1 10 Tf ( for every column; if it is larger than ) Tj /F7 10 Tf (col.min) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (overlap) Tj ET \
          BT /F1 10 Tf 64 688 Td (it belongs to a range of ) Tj /F7 10 Tf (n) Tj /F1 10 Tf ( \\() Tj /F7 10 Tf (winners) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (set) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (size) Tj /F1 10 Tf (\\) columns with the highest ) Tj /F7 10 Tf (boosted) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (overlap) Tj ET",
    );
    let math: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_math)
        .map(|span| span.text.trim())
        .collect();
    assert!(
        math.contains(&"col.overlap") && math.iter().any(|text| text.contains("winners set size")),
        "{math:?}"
    );
}

#[test]
fn a_long_run_of_words_in_a_math_font_is_prose() {
    let pages = extract_stream(b"BT 64 700 Td /F7 10 Tf (infrastructure) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (demands,) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (SREs) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (rigorously) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (analyze) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (system) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (data,) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (usage) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (trends,) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (business) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (estimates) Tj /F1 10 Tf ( ) Tj ET");
    let math = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_math)
        .count();
    assert_eq!(math, 0);
}

#[test]
fn an_identifier_drawn_letter_by_letter_in_a_math_font_stays_math() {
    let pages = extract_stream(
        b"BT 64 700 Td /F1 10 Tf (The overlap section computes ) Tj /F7 10 Tf [(c)(o)(l)(.)(o)(v)(e)(r)(l)(a)(p)] TJ /F1 10 Tf ( for every column and compares it with ) Tj /F7 10 Tf [(m)(i)(n)(o)(v)(e)(r)(l)(a)(p)] TJ /F1 10 Tf ( each time.) Tj ET",
    );
    let math = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_math)
        .count();
    assert!(math > 0);
}

#[test]
fn an_index_that_spells_a_word_is_no_sign_of_prose() {
    let terms = ["Y", "D", "X", "Z", "U", "V"].map(|letter| {
        format!("/F7 10 Tf ({letter}) Tj /F7 7 Tf -1.5 Ts (it) Tj 0 Ts /F1 10 Tf ( = ) Tj ")
    });
    let stream = format!("BT 64 700 Td {}/F7 10 Tf (T) Tj ET", terms.concat());
    let pages = extract_stream(stream.as_bytes());
    let tex: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter_map(|span| span.tex.as_deref())
        .collect();
    assert_eq!(tex, ["Y_{it}=D_{it}=X_{it}=Z_{it}=U_{it}=V_{it}=T"]);
}

#[test]
fn a_long_formula_of_single_letters_stays_math() {
    let pages = extract_stream(
        b"BT 64 700 Td /F1 10 Tf (We sum the terms ) Tj /F7 10 Tf (a) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (b) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (c) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (d) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (e) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (f) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (g) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (h) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (i) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (j) Tj /F1 10 Tf ( + ) Tj /F1 10 Tf (to get the total.) Tj ET",
    );
    let math: String = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_math)
        .map(|span| span.text.replace(' ', ""))
        .collect();
    assert!(math.starts_with("a+b+c+d+e+f+g+h+i+j"), "{math}");
}

#[test]
fn a_subscript_is_measured_from_the_letter_it_is_set_on() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (The cost q) Tj /F1 5 Tf 2.7 Ts (i) Tj /F1 10 Tf 0 Ts ( of r) Tj \
          /F1 7 Tf -1.5 Ts (w) Tj /F1 10 Tf 0 Ts (, which grows.) Tj ET \
          BT /F1 10 Tf 330 697.5 Td (and the other column goes on.) Tj ET",
    );
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert!(
        lines.iter().any(|line| line.contains("of rw, which")),
        "{lines:?}"
    );
}

#[test]
fn a_superscript_after_a_subscript_is_measured_from_the_letter_both_are_set_on() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (Returns on investments r) Tj /F1 8 Tf -1.2 Ts (t) Tj \
          4.9 Ts (p) Tj /F1 10 Tf 0 Ts ( and on a new one) Tj ET",
    );
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(lines.len(), 1, "{lines:?}");
}
