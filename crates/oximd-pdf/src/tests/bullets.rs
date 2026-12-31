use super::*;

#[test]
fn a_bullet_printed_twice_or_with_its_blank_is_one_bullet() {
    for (drawn, bullet) in [
        ("/F1 10 Tf -2 Tc (\\225\\225) Tj 0 Tc", "\u{2022}"),
        ("/F1 10 Tf (\\225) Tj 3 0 Td (\\225) Tj", "\u{2022}"),
        ("/F14 10 Tf (\\036\\037) Tj", "\u{25cf}"),
        (
            "/F14 10 Tf 7.91 0 Td (\\037) Tj -7.91 0 Td (\\036) Tj",
            "\u{25cf}",
        ),
        ("/F1 10 Tf (\\225\\225) Tj", "\u{2022}\u{2022}"),
    ] {
        let stream = format!("BT 40 700 Td {drawn} ET BT /F1 10 Tf 60 700 Td (A point) Tj ET");
        assert_eq!(
            block_texts(&extract_stream(stream.as_bytes())),
            [format!("{bullet} A point")]
        );
    }
}

#[test]
fn a_bullet_drawn_as_a_dot_starts_its_list_item() {
    let dot = |cy: f64| {
        format!(
            "79 {cy} m 79 {a} 78.1 {b} 77 {b} c 75.9 {b} 75 {a} 75 {cy} c \
             75 {c} 75.9 {d} 77 {d} c 78.1 {d} 79 {c} 79 {cy} c f ",
            a = cy + 1.1,
            b = cy + 2.0,
            c = cy - 1.1,
            d = cy - 2.0
        )
    };
    let stream = format!(
        "{}{}BT /F1 10 Tf 90 700 Td (Out-of-bounds array access) Tj ET \
         BT /F1 10 Tf 90 684 Td (Integer division by zero) Tj ET \
         BT /F1 10 Tf 72 660 Td (A ratio 3 \\267 4 is not a list.) Tj ET",
        dot(703.5),
        dot(687.5)
    );
    let pages = extract_stream(stream.as_bytes());
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(
        lines,
        [
            "\u{2022} Out-of-bounds array access",
            "\u{2022} Integer division by zero",
            "A ratio 3 \u{b7} 4 is not a list."
        ]
    );
}

fn circle_path(cx: f64, cy: f64, r: f64, paint: &str) -> String {
    let k = r * 0.55;
    format!(
        "{} {cy} m {} {} {} {} {cx} {} c {} {} {} {} {} {cy} c \
         {} {} {} {} {cx} {} c {} {} {} {} {} {cy} c {paint} ",
        cx + r,
        cx + r,
        cy + k,
        cx + k,
        cy + r,
        cy + r,
        cx - k,
        cy + r,
        cx - r,
        cy + k,
        cx - r,
        cx - r,
        cy - k,
        cx - k,
        cy - r,
        cy - r,
        cx + k,
        cy - r,
        cx + r,
        cy - k,
        cx + r
    )
}

fn bullet_lines(stream: &str) -> Vec<String> {
    extract_stream(stream.as_bytes())[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.clone())
        .collect()
}

#[test]
fn a_ring_bullet_drawn_as_two_circles_gives_one_bullet() {
    let stream = format!(
        "{}{}{}{}BT /F1 10 Tf 1 0 0 1 90 700 Tm (Out-of-bounds array access) Tj ET \
         BT /F1 10 Tf 1 0 0 1 90 684 Tm (Integer division by zero) Tj ET",
        circle_path(77.0, 703.5, 2.0, "f"),
        circle_path(77.0, 703.5, 1.0, "f"),
        circle_path(77.0, 687.5, 2.0, "f"),
        circle_path(77.0, 687.5, 1.0, "f")
    );
    assert_eq!(
        bullet_lines(&stream),
        [
            "\u{2022} Out-of-bounds array access",
            "\u{2022} Integer division by zero"
        ]
    );
}

#[test]
fn a_bullet_filled_and_stroked_is_still_a_bullet() {
    let stream = format!(
        "{}{}BT /F1 10 Tf 1 0 0 1 90 700 Tm (Out-of-bounds array access) Tj ET \
         BT /F1 10 Tf 1 0 0 1 90 684 Tm (Integer division by zero) Tj ET",
        circle_path(77.0, 703.5, 2.0, "B"),
        circle_path(77.0, 687.5, 2.0, "B")
    );
    assert_eq!(
        bullet_lines(&stream),
        [
            "\u{2022} Out-of-bounds array access",
            "\u{2022} Integer division by zero"
        ]
    );
}

#[test]
fn each_bullet_item_keeps_its_wrapped_lines_and_starts_its_own_block() {
    let pages = extract_stream(
        b"BT /F1 12 Tf 1 0 0 1 72 760 Tm (The advent of personal computers transformed word processing.) Tj ET \
          BT /F1 10 Tf 1 0 0 1 90 732 Tm (\\225 ) Tj /F2 12 Tf 1 0 0 1 108 732 Tm (WordStar \\(1978\\)) Tj \
          /F1 12 Tf 1 0 0 1 195 732 Tm (: Developed for the CP/M operating system, was one of) Tj ET \
          BT /F1 12 Tf 1 0 0 1 108 718 Tm (the first widely used word processing programs. It featured) Tj ET \
          BT /F1 12 Tf 1 0 0 1 108 704 Tm (features like cut, copy, and paste.) Tj ET \
          BT /F1 10 Tf 1 0 0 1 90 690 Tm (\\225 ) Tj /F2 12 Tf 1 0 0 1 108 690 Tm (Microsoft Word \\(1983\\)) Tj \
          /F1 12 Tf 1 0 0 1 230 690 Tm (: Microsoft launched Word in 1983, introducing) Tj ET \
          BT /F1 12 Tf 1 0 0 1 108 676 Tm (a graphical user interface and mouse support.) Tj ET",
    );
    let firsts: Vec<(String, usize)> = pages[0]
        .iter()
        .map(|block| {
            (
                block.raw_lines[0].chars().take(6).collect(),
                block.raw_lines.len(),
            )
        })
        .collect();
    let expected = [("The ad", 1), ("\u{2022} Word", 3), ("\u{2022} Micr", 2)]
        .map(|(start, lines)| (start.to_string(), lines));
    assert_eq!(firsts, expected);
}

#[test]
fn dots_in_a_figure_are_not_bullets() {
    let dot = |x: f64, cy: f64| {
        format!(
            "{r} {cy} m {r} {a} {m} {b} {x} {b} c {l} {b} {xl} {a} {xl} {cy} c \
             {xl} {c} {l} {d} {x} {d} c {m} {d} {r} {c} {r} {cy} c f ",
            r = x + 2.0,
            m = x + 1.1,
            l = x - 1.1,
            xl = x - 2.0,
            a = cy + 1.1,
            b = cy + 2.0,
            c = cy - 1.1,
            d = cy - 2.0
        )
    };
    let stream = format!(
        "BT /F1 10 Tf 72 740 Td (Body text sets the size of this page for the reader here.) Tj ET \
         BT /F1 10 Tf 72 726 Td (More body text keeps the size of this page for the reader.) Tj ET \
         {}BT /F1 10 Tf 1 0 0 1 90 700 Tm (u4) Tj ET \
         {}BT /F1 10 Tf 1 0 0 1 90 680 Tm (w4) Tj ET \
         {}BT /F1 7 Tf 1 0 0 1 220 700 Tm (Approximate, N=5, E=0.0003) Tj ET \
         {}BT /F1 7 Tf 1 0 0 1 220 690 Tm (Analytic solution of the model) Tj ET \
         {}BT /F1 10 Tf 1 0 0 1 90 650 Tm (A lone dot before words is not a list) Tj ET \
         300 623.5 m 324 623.5 l S {}BT /F1 10 Tf 1 0 0 1 332 620 Tm (Approximate, N=10) Tj ET \
         300 603.5 m 324 603.5 l S {}BT /F1 10 Tf 1 0 0 1 332 600 Tm (Approximate, N=15) Tj ET",
        dot(80.0, 703.5),
        dot(80.0, 683.5),
        dot(212.0, 702.5),
        dot(212.0, 692.5),
        dot(80.0, 653.5),
        dot(312.0, 623.5),
        dot(312.0, 603.5)
    );
    let pages = extract_stream(stream.as_bytes());
    let bullets = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .filter(|line| line.text.contains('\u{2022}'))
        .count();
    assert_eq!(bullets, 0);
}
