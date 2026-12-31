use super::*;

fn line(text: &str, center: (f32, f32), degrees: f32, length: f32, height: f32) -> ReadLine {
    let angle = degrees.to_radians();
    ReadLine {
        place: LineBox {
            center,
            along: (angle.cos(), angle.sin()),
            length,
            height,
        },
        words: vec![ReadWord {
            text: text.to_string(),
            start: 0.0,
            end: length,
        }],
        confidence: 0.9,
        code: false,
    }
}

fn laid_out(lines: &[ReadLine], rules: &[Rule], pixels: (u32, u32), scale: f64) -> ReadPage {
    let picture = ReadPicture {
        lines: lines.to_vec(),
        ..ReadPicture::default()
    };
    page_from_reading(&picture, rules, pixels, scale)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.5
}

#[test]
fn a_line_lands_in_points_on_its_baseline() {
    let lines = [line("Alpha", (500.0, 200.0), 0.0, 400.0, 54.0)];

    let page = laid_out(&lines, &[], (1000, 2000), 0.5);

    let text = &page.texts[0];
    assert_eq!((page.width, page.height), (500.0, 1000.0));
    assert!(near(text.left, 150.0) && near(text.right, 350.0));
    assert!(near(text.baseline, (200.0 - 27.0 + 41.6) * 0.5));
    assert!(near(text.size, 22.7));
}

#[test]
fn a_tilted_scan_is_set_straight_with_its_rules() {
    let tilt = 2.0f32;
    let slope = tilt.to_radians().tan();
    let lines: Vec<ReadLine> = (0..5)
        .map(|row| {
            line(
                "words of a row",
                (500.0, 300.0 + row as f32 * 60.0),
                tilt,
                600.0,
                40.0,
            )
        })
        .collect();
    let rule = (200.0, 700.0 - 300.0 * slope, 800.0, 700.0 + 300.0 * slope);

    let page = laid_out(&lines, &[rule], (1000, 1000), 1.0);

    let (x0, y0, x1, y1) = page.rules[0];
    assert_eq!(y0, y1);
    assert!(x1 - x0 > 599.0);
    assert!(near(page.texts[1].baseline - page.texts[0].baseline, 60.0));
}

#[test]
fn a_rule_of_a_table_read_as_a_letter_is_no_text() {
    let mut row = line("", (500.0, 100.0), 0.0, 400.0, 40.0);
    let word = |(text, start): (&str, f32)| ReadWord {
        text: text.to_string(),
        start,
        end: start + 20.0,
    };
    row.words = [
        ("a", 0.0),
        ("|", 90.0),
        ("b", 180.0),
        ("|", 290.0),
        ("c", 380.0),
    ]
    .map(word)
    .to_vec();
    let rules = [(402.0, 40.0, 402.0, 400.0), (300.0, 80.0, 700.0, 80.0)];

    let page = laid_out(&[row], &rules, (1000, 1000), 1.0);

    let texts: Vec<&str> = page.texts.iter().map(|text| text.text.trim()).collect();
    assert_eq!(texts, ["a", "b", "|", "c"]);
}

#[test]
fn a_page_scanned_on_its_side_is_turned_upright() {
    let lines = [
        line("first row of text", (100.0, 500.0), 270.0, 600.0, 40.0),
        line("second row of text", (160.0, 500.0), 270.0, 600.0, 40.0),
    ];

    let page = laid_out(&lines, &[], (800, 1000), 1.0);

    assert_eq!((page.width, page.height), (1000.0, 800.0));
    assert!(page.texts.iter().all(|text| text.turn == TextTurn::Level));
    assert!(page.texts[0].baseline < page.texts[1].baseline);
    assert!(page.texts[0].left < page.texts[0].right);
}

#[test]
fn lines_of_code_that_open_at_nearly_one_place_open_at_one_place() {
    let opening = |left: f32, row: f32| ReadLine {
        code: true,
        ..line(
            "count += 1",
            (left + 50.0, 100.0 + row * 30.0),
            0.0,
            100.0,
            20.0,
        )
    };
    let lines = [
        opening(200.0, 0.0),
        opening(240.0, 1.0),
        opening(205.0, 2.0),
        opening(236.0, 3.0),
        opening(202.0, 4.0),
    ];

    let page = laid_out(&lines, &[], (1000, 1000), 1.0);

    let lefts: Vec<f64> = page.texts.iter().map(|text| text.left).collect();
    assert_eq!(lefts, [202.0, 240.0, 202.0, 240.0, 202.0]);
    assert!(page.texts.iter().all(|text| text.code));
}

#[test]
fn a_label_running_up_the_margin_keeps_its_turn() {
    let lines = [
        line("a long row of body text", (500.0, 100.0), 0.0, 800.0, 40.0),
        line("label", (20.0, 500.0), 270.0, 200.0, 40.0),
    ];

    let page = laid_out(&lines, &[], (1000, 1000), 1.0);

    assert_eq!(page.texts[0].turn, TextTurn::Level);
    assert_eq!(page.texts[1].turn, TextTurn::Up);
}

#[test]
fn body_lines_of_nearly_one_size_share_it_and_a_title_keeps_its_own() {
    let lines = [
        line("a title", (500.0, 50.0), 0.0, 900.0, 80.0),
        line("body text one", (500.0, 150.0), 0.0, 800.0, 40.0),
        line("body text two", (500.0, 200.0), 0.0, 800.0, 43.0),
        line("body text six", (500.0, 250.0), 0.0, 800.0, 38.0),
    ];

    let page = laid_out(&lines, &[], (1000, 1000), 1.0);

    let sizes: Vec<f64> = page.texts.iter().map(|text| text.size).collect();
    assert!(sizes[1] == sizes[2] && sizes[2] == sizes[3]);
    assert!(sizes[0] > sizes[1] * 1.5);
}

#[test]
fn a_tall_box_around_letters_of_the_usual_width_is_no_title() {
    let lines = [
        line("body text one", (500.0, 50.0), 0.0, 800.0, 70.0),
        line("body text two", (500.0, 150.0), 0.0, 800.0, 40.0),
        line("body text six", (500.0, 200.0), 0.0, 800.0, 40.0),
    ];

    let page = laid_out(&lines, &[], (1000, 1000), 1.0);

    assert_eq!(page.texts[0].size, page.texts[1].size);
}

#[test]
fn a_brace_alone_has_the_size_and_the_baseline_of_the_text_beside_it() {
    let lines = [
        line("if (a == b)", (300.0, 100.0), 0.0, 220.0, 40.0),
        line("{", (200.0, 150.0), 0.0, 28.0, 62.0),
        line("count += 1;", (300.0, 200.0), 0.0, 220.0, 40.0),
        line("W", (100.0, 300.0), 0.0, 100.0, 120.0),
    ];

    let page = laid_out(&lines, &[], (1000, 1000), 1.0);

    let [first, brace, last, capital] = &page.texts[..] else {
        panic!("four texts");
    };
    assert_eq!(brace.size, first.size);
    assert!(near(brace.baseline - first.baseline, 50.0));
    assert!(near(last.baseline - brace.baseline, 50.0));
    assert!(capital.size > first.size * 2.0);
}

#[test]
fn the_lines_of_a_listing_have_one_size_whatever_their_length() {
    let code = |text: &str, row: f32, length: f32, height: f32| ReadLine {
        code: true,
        ..line(text, (300.0, 400.0 + row * 25.0), 0.0, length, height)
    };
    let prose = "a long line of the text around the listing";
    let lines = [
        line(prose, (500.0, 100.0), 0.0, 840.0, 40.0),
        line(prose, (500.0, 150.0), 0.0, 840.0, 40.0),
        code("if (a == b)", 0.0, 130.0, 24.0),
        code("{", 1.0, 10.0, 36.0),
        code("count += 1;", 2.0, 130.0, 24.0),
        code("print(a);", 3.0, 200.0, 24.0),
    ];

    let page = laid_out(&lines, &[], (1000, 1000), 1.0);

    let sizes: Vec<f64> = page.texts.iter().map(|text| text.size).collect();
    assert!(sizes[2..].iter().all(|size| *size == sizes[2]));
    assert!(sizes[2] < sizes[0] * 0.7);
}

#[test]
fn text_that_was_seen_but_not_read_is_told() {
    let mut scrawl = line("ley Dernt", (300.0, 300.0), 0.0, 200.0, 40.0);
    scrawl.confidence = 0.3;
    let unsure = |text: &str, length: f32, height: f32| ReadLine {
        confidence: 0.3,
        ..line(text, (300.0, 400.0), 0.0, length, height)
    };
    let read = [
        line("printed", (300.0, 100.0), 0.0, 200.0, 40.0),
        unsure("x", 40.0, 40.0),
        unsure("dirt", 200.0, 20.0),
        unsure("ink", 90.0, 30.0),
        scrawl,
    ];

    assert!(holds_unread_text(&read, 1000));
    assert!(!holds_unread_text(&read[..4], 1000));
}

#[test]
fn strokes_of_a_drawing_are_no_text_of_the_figure() {
    let read = |text: &str, confidence: f32, code: bool| ReadLine {
        confidence,
        code,
        ..line(text, (300.0, 100.0), 0.0, 200.0, 40.0)
    };

    let texts_left = |mut lines: Vec<ReadLine>| {
        leave_out_strokes_of_a_figure(&mut lines);
        lines.iter().map(ReadLine::text).collect::<Vec<_>>()
    };
    let label = read("High Change", 0.95, false);
    let code = read("let x = 1;", 0.7, true);
    let unsure = read("JhtL(P.", 0.7, false);

    let drawing = vec![label.clone(), code, unsure.clone()];
    assert_eq!(texts_left(drawing), ["High Change", "let x = 1;"]);
    let table = [vec![label; 9], vec![unsure]].concat();
    assert_eq!(texts_left(table).len(), 10);
}

#[test]
fn a_line_in_letters_the_reader_does_not_know_is_left_out_and_told() {
    let of_words = |words: &[&str]| {
        let mut read = line("", (300.0, 100.0), 0.0, 400.0, 40.0);
        read.words = words
            .iter()
            .enumerate()
            .map(|(at, word)| ReadWord {
                text: word.to_string(),
                start: at as f32 * 100.0,
                end: at as f32 * 100.0 + 80.0,
            })
            .collect();
        read
    };
    let foreign = of_words(&["\u{fffd}", "\u{fffd}", "2026"]);
    let quoted = of_words(&["The", "word", "\u{fffd}", "means"]);

    let page = laid_out(&[foreign.clone(), quoted.clone()], &[], (1000, 1000), 1.0);

    let texts: Vec<&str> = page.texts.iter().map(|text| text.text.as_str()).collect();
    assert_eq!(texts.concat().matches('\u{fffd}').count(), 1);
    assert!(!texts.concat().contains("2026"));
    assert!(holds_unread_text(&[foreign], 1000));
    assert!(!holds_unread_text(&[quoted], 1000));
}

#[test]
fn a_doubtful_reading_is_left_out() {
    let mut stain = line("x;1", (300.0, 300.0), 0.0, 90.0, 40.0);
    stain.confidence = 0.3;

    assert!(laid_out(&[stain], &[], (1000, 1000), 1.0).texts.is_empty());
}
