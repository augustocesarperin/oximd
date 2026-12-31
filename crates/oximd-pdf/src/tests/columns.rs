use super::*;
use oximd_core::{BlockRole, LeftOutReason};

const RIVER: &str = "the river runs along a wide valley where small farms keep their fields green \
     and every village holds a market in spring until first snow closes over pass people stay at \
     home mend tools tell old stories about sea that nobody there has ever seen";
const ENGINE: &str = "engine builders check each valve before steam enters its cylinder because \
     metal expands under heat so gauges must read low while pumps fill boilers slowly then workers \
     open vents by hand raise pressure step after step log numbers inside thick paper books";
const SIZE: f64 = 10.0;
const GLYPH_EM: f64 = 0.5;
const PITCH: f64 = 12.0;

fn fill(text: &str, measure: f64, count: usize) -> Vec<String> {
    let most = (measure / (SIZE * GLYPH_EM)) as usize;
    let mut words = text.split_whitespace().cycle().peekable();
    (0..count)
        .map(|_| {
            let mut line = words.next().unwrap_or_default().to_string();
            while let Some(word) = words.next_if(|word| line.len() + 1 + word.len() <= most) {
                line.push(' ');
                line.push_str(word);
            }
            line
        })
        .collect()
}

fn justified(x: f64, top: f64, lines: &[String], measure: f64) -> String {
    let last = lines.len().saturating_sub(1);
    lines
        .iter()
        .enumerate()
        .map(|(row, line)| {
            let room = measure - line.len() as f64 * SIZE * GLYPH_EM;
            let blanks = line.matches(' ').count().max(1);
            let stretch = if row < last {
                room / blanks as f64
            } else {
                0.0
            };
            let y = top - row as f64 * PITCH;
            format!("BT /F1 {SIZE} Tf {stretch:.3} Tw 1 0 0 1 {x} {y} Tm ({line}) Tj 0 Tw ET\n")
        })
        .collect()
}

fn text(x: f64, y: f64, size: f64, words: &str) -> String {
    format!("BT /F1 {size} Tf 1 0 0 1 {x} {y} Tm ({words}) Tj ET\n")
}

fn running_up(x: f64, y: f64, size: f64, words: &str) -> String {
    format!("BT /F1 {size} Tf 0 1 -1 0 {x} {y} Tm ({words}) Tj ET\n")
}

fn slanted(x: f64, y: f64, size: f64, words: &str) -> String {
    format!("BT /F1 {size} Tf 0.7071 0.7071 -0.7071 0.7071 {x} {y} Tm ({words}) Tj ET\n")
}

fn sides(page: &str) -> String {
    let has = |text: &str, word: &str| text.split_whitespace().any(|other| other == word);
    let mut runs = String::new();
    for block in block_texts(&extract_stream(page.as_bytes())) {
        for word in block.split_whitespace() {
            let side = match (has(RIVER, word), has(ENGINE, word)) {
                (true, false) => 'L',
                (false, true) => 'R',
                _ => continue,
            };
            if !runs.ends_with(side) {
                runs.push(side);
            }
        }
    }
    runs
}

#[test]
fn print_turned_in_the_gutter_stays_out_of_the_lines_of_both_columns() {
    let stamp: String = (0..64)
        .map(|word| {
            let words = ["part", "nine"][word % 2];
            running_up(296.0, 465.0 + 5.25 * word as f64, 1.8, words)
        })
        .collect();
    let page = justified(50.0, 740.0, &fill(RIVER, 240.0, 24), 240.0)
        + &justified(301.0, 743.0, &fill(ENGINE, 240.0, 24), 240.0)
        + &stamp;
    assert_eq!(sides(&page), "LR");
}

#[test]
fn the_name_of_an_axis_drawn_letter_by_letter_reads_as_one_text() {
    let ticks: String = [(500.0, "40"), (480.0, "30"), (460.0, "20"), (440.0, "10")]
        .map(|(y, number)| text(92.0, y, 8.0, number))
        .concat();
    let name: String = "Flow rate"
        .char_indices()
        .filter(|(_, letter)| *letter != ' ')
        .map(|(at, letter)| {
            let word_gap = if at > 4 { 1.0 } else { 0.0 };
            running_up(
                80.0,
                448.0 + at as f64 * 4.0 + word_gap,
                8.0,
                &letter.to_string(),
            )
        })
        .collect();
    let page = justified(72.0, 700.0, &fill(RIVER, 460.0, 6), 460.0)
        + &ticks
        + &name
        + &justified(72.0, 380.0, &fill(ENGINE, 460.0, 6), 460.0);
    let blocks = block_texts(&extract_stream(page.as_bytes()));
    assert!(
        blocks.iter().any(|block| block == "Flow rate"),
        "{blocks:#?}"
    );
    let numbers: Vec<&str> = blocks
        .iter()
        .flat_map(|block| block.lines())
        .filter(|line| line.contains(|ch: char| ch.is_ascii_digit()))
        .collect();
    assert_eq!(numbers, ["40", "30", "20", "10"]);
}

#[test]
fn print_that_runs_up_beside_a_picture_stays_in_the_column_of_the_picture() {
    let river = fill(RIVER, 240.0, 24);
    let page = justified(50.0, 740.0, &river[..8], 240.0)
        + &running_up(288.0, 530.0, 6.0, "Courtesy of the harbour office")
        + &text(50.0, 516.0, 8.0, "Figure 3. The old mill at dawn")
        + &justified(50.0, 490.0, &river[8..], 240.0)
        + &justified(310.0, 743.0, &fill(ENGINE, 240.0, 36), 240.0);
    let blocks = block_texts(&extract_stream(page.as_bytes()));
    let at = |opening: &str| blocks.iter().position(|block| block.starts_with(opening));
    let (caption, credit, engine) = (at("Figure 3."), at("Courtesy"), at("engine builders"));
    assert!(
        caption < credit && credit < engine && caption.is_some(),
        "{blocks:#?}"
    );
}

#[test]
fn labels_at_half_a_right_angle_all_stay_out_of_the_line_beside_them() {
    let dates: String = (0..12)
        .map(|month| slanted(310.3 + 17.1 * month as f64, 500.0, 6.0, "May 12"))
        .collect();
    let page = text(50.0, 500.0, SIZE, "the river runs along a wide valley")
        + &text(50.0, 488.0, SIZE, "where small farms keep their fields")
        + &dates;
    let blocks = block_texts(&extract_stream(page.as_bytes()));
    assert!(
        blocks.iter().any(|block| block
            == "the river runs along a wide valley\nwhere small farms keep their fields"),
        "{blocks:#?}"
    );
}

#[test]
fn a_stamp_whose_letters_end_where_the_text_begins_is_left_out_with_the_margin() {
    let page = running_up(
        32.0,
        232.0,
        20.0,
        "arXiv:2109.03537v2  [cs.CL]  18 Feb 2022",
    ) + &justified(38.0, 740.0, &fill(RIVER, 500.0, 40), 500.0);
    let pages = extract_stream(page.as_bytes());
    let stamp = pages[0].iter().find(|block| block.text.contains("arXiv"));
    assert_eq!(
        stamp.and_then(|block| block.left_out),
        Some(LeftOutReason::Margin)
    );
}

#[test]
fn the_name_of_an_axis_is_text_of_its_figure() {
    let page = justified(72.0, 700.0, &fill(RIVER, 460.0, 6), 460.0)
        + &running_up(110.0, 448.0, 14.0, "Flow rate")
        + &justified(72.0, 380.0, &fill(ENGINE, 460.0, 6), 460.0);
    let pages = extract_stream(page.as_bytes());
    let name = pages[0].iter().find(|block| block.text == "Flow rate");
    assert_eq!(
        name.and_then(|block| block.role),
        Some(BlockRole::FigureText)
    );
}

fn column(x: f64, top: f64, lines: &[String]) -> String {
    lines
        .iter()
        .enumerate()
        .map(|(row, line)| text(x, top - row as f64 * PITCH, SIZE, line))
        .collect()
}

fn ragged(words: &str, fewest: usize, count: usize) -> Vec<String> {
    let words: Vec<&str> = words.split_whitespace().collect();
    (0..count)
        .map(|row| {
            let length = fewest + row * 7 % 4;
            let word = |at| words[(row * 5 + at) % words.len()];
            (0..length).map(word).collect::<Vec<_>>().join(" ")
        })
        .collect()
}

fn code_text(x: f64, y: f64, code: &str) -> String {
    let code = code.replace('(', "\\(").replace(')', "\\)");
    format!("BT /F3 {SIZE} Tf 1 0 0 1 {x} {y} Tm ({code}) Tj ET\n")
}

fn ruled(y: f64, left: f64, right: f64) -> String {
    format!("0.8 w {left} {y} m {right} {y} l S\n")
}

fn lines_of(page: &str) -> Vec<String> {
    block_texts(&extract_stream(page.as_bytes()))
        .iter()
        .flat_map(|block| block.lines().map(str::to_string).collect::<Vec<_>>())
        .collect()
}

fn two_stories() -> String {
    let (river, engine) = (fill(RIVER, 240.0, 16), fill(ENGINE, 240.0, 16));
    [(740.0, 0..8), (632.0, 8..16)]
        .map(|(top, rows)| {
            justified(50.0, top, &river[rows.clone()], 240.0)
                + &justified(322.0, top, &engine[rows], 240.0)
        })
        .concat()
}

fn table_beside_text() -> String {
    let cells = [
        ("valley", "fields"),
        ("farms", "village"),
        ("market", "spring"),
        ("tools", "stories"),
    ];
    let rows: String = cells
        .iter()
        .enumerate()
        .map(|(row, (left, right))| {
            let y = 700.0 - 16.0 * row as f64;
            text(60.0, y, SIZE, left) + &text(250.0, y, SIZE, right)
        })
        .collect();
    rows + &justified(322.0, 700.0, &fill(ENGINE, 240.0, 5), 240.0)
}

#[test]
fn columns_whose_lists_stand_a_little_higher_or_lower_are_read_one_after_the_other() {
    let options = |words: &str, x: f64, top: f64| {
        let lines: Vec<String> = ragged(words, 2, 5)
            .iter()
            .zip(["A", "B", "C", "D", "E"])
            .map(|(line, label)| format!("{label}  {line}"))
            .collect();
        column(x, top, &lines)
    };
    let (river, engine) = (fill(RIVER, 240.0, 14), fill(ENGINE, 240.0, 12));
    let page = justified(50.0, 740.0, &river[..8], 240.0)
        + &options(RIVER, 50.0, 640.0)
        + &justified(50.0, 570.0, &river[8..], 240.0)
        + &options(RIVER, 50.0, 494.0)
        + &justified(301.0, 743.0, &engine[..4], 240.0)
        + &options(ENGINE, 301.0, 691.0)
        + &justified(301.0, 621.0, &engine[4..], 240.0)
        + &options(ENGINE, 301.0, 521.0);
    assert_eq!(sides(&page), "LR");
}

#[test]
fn a_column_of_short_lines_is_read_apart_from_the_wide_one_beside_it() {
    let page = column(50.0, 740.0, &fill(RIVER, 110.0, 14))
        + &column(200.0, 743.0, &fill(ENGINE, 300.0, 14));
    assert_eq!(sides(&page), "LR");
}

#[test]
fn a_title_over_two_columns_ends_the_columns_above_it() {
    let (river, engine) = (fill(RIVER, 240.0, 8), fill(ENGINE, 240.0, 8));
    let page = column(50.0, 740.0, &river[..4])
        + &column(322.0, 740.0, &engine[..4])
        + &text(120.0, 684.0, 12.0, "A heading set over both of the columns")
        + &column(50.0, 664.0, &river[4..])
        + &column(322.0, 664.0, &engine[4..]);
    assert_eq!(sides(&page), "LRLR");
}

#[test]
fn blanks_drawn_after_a_line_do_not_reach_into_the_next_column() {
    let padded: Vec<String> = fill(RIVER, 240.0, 24)
        .iter()
        .map(|line| format!("{line:<50}"))
        .collect();
    let page = column(50.0, 740.0, &padded) + &column(300.0, 743.0, &fill(ENGINE, 240.0, 24));
    assert_eq!(sides(&page), "LR");
}

#[test]
fn ragged_lines_on_baselines_of_their_own_are_two_columns() {
    let page =
        column(50.0, 740.0, &ragged(RIVER, 2, 12)) + &column(322.0, 743.0, &ragged(ENGINE, 2, 12));
    assert_eq!(sides(&page), "LR");
}

#[test]
fn lines_broken_at_the_edge_of_both_sides_are_two_columns_on_one_baseline() {
    let page = column(50.0, 740.0, &fill(RIVER, 240.0, 6))
        + &column(322.0, 740.0, &fill(ENGINE, 240.0, 6));
    assert_eq!(sides(&page), "LR");
}

#[test]
fn a_note_in_small_print_is_read_beside_the_lines_it_stands_at() {
    let words = [
        "engine builders check",
        "valve before steam",
        "metal expands under",
        "heat so gauges",
    ];
    let note: String = words
        .iter()
        .enumerate()
        .map(|(row, line)| text(50.0, 695.0 - 8.5 * row as f64, 7.0, line))
        .collect();
    let page = justified(180.0, 740.0, &fill(RIVER, 380.0, 20), 380.0) + &note;
    assert_eq!(sides(&page), "LRL");
}

#[test]
fn lines_drawn_over_one_side_that_stop_at_the_gutter_prove_two_columns() {
    let table = table_beside_text();
    let rules = [712.0, 696.0, 648.0]
        .map(|y| ruled(y, 50.0, 290.0))
        .concat();
    assert_eq!(sides(&(rules + &table)), "LR");
}

#[test]
fn a_narrow_gutter_takes_twelve_lines_or_lines_that_all_start_at_one_place() {
    let page = |count: usize, indent: f64| {
        let engine: String = fill(ENGINE, 225.0, count)
            .iter()
            .enumerate()
            .map(|(row, line)| {
                let x = 298.0 + if row % 3 == 2 { indent } else { 0.0 };
                text(x, 740.0 - row as f64 * PITCH, SIZE, line)
            })
            .collect();
        sides(&(column(50.0, 740.0, &fill(RIVER, 240.0, count)) + &engine))
    };
    assert_eq!(page(14, 9.0), "LR");
    assert_eq!(page(8, 0.0), "LR");
    assert_ne!(page(8, 9.0), "LR");
}

#[test]
fn a_line_of_text_that_goes_on_across_the_gutter_ends_the_columns_above_it() {
    let (river, engine) = (fill(RIVER, 240.0, 16), fill(ENGINE, 240.0, 16));
    let wide =
        "once upon a time all those who dwelt here had only some water for food but went away";
    let blank = wide
        .match_indices(' ')
        .map(|(at, _)| 50.0 + 5.0 * at as f64);
    assert!(blank.clone().any(|x| (290.0..317.0).contains(&x)));
    let page = column(50.0, 740.0, &river[..8])
        + &column(322.0, 740.0, &engine[..8])
        + &text(50.0, 632.0, SIZE, wide)
        + &column(50.0, 608.0, &river[8..])
        + &column(322.0, 608.0, &engine[8..]);
    assert_eq!(sides(&page), "LRLR");
    assert!(lines_of(&page).iter().any(|line| line == wide));
}

#[test]
fn a_line_drawn_across_the_gutter_parts_two_stories() {
    let page = two_stories();
    assert_eq!(sides(&page), "LR");
    assert_eq!(sides(&(page + &ruled(646.0, 50.0, 562.0))), "LRLR");
}

#[test]
fn the_edge_of_a_painted_ground_is_no_line_across_the_gutter() {
    let ground = |paint: &str| format!("0.9 g 0.5 G 40 536 532 110 re {paint}\n0 g 0 G\n");
    assert_eq!(sides(&(ground("B") + &two_stories())), "LR");
    assert_eq!(sides(&(ground("S") + &two_stories())), "LRLR");
}

#[test]
fn a_gutter_that_drifts_with_a_crooked_scan_is_followed() {
    let crooked = |x: f64, top: f64, lines: &[String]| -> String {
        lines
            .iter()
            .enumerate()
            .map(|(row, line)| {
                let row = row as f64;
                text(x + 0.6 * row, top - row * PITCH, SIZE, line)
            })
            .collect()
    };
    let page = crooked(50.0, 740.0, &fill(RIVER, 240.0, 40))
        + &crooked(302.0, 743.0, &fill(ENGINE, 240.0, 40));
    assert_eq!(sides(&page), "LR");
}

#[test]
fn short_runs_of_columns_between_titles_prove_each_other() {
    let run = |row: usize| {
        let top = 740.0 - 96.0 * row as f64;
        let lines = |words: &str| ragged(words, 3, 12)[3 * row..3 * row + 3].to_vec();
        column(50.0, top, &lines(RIVER))
            + &column(322.0, top + 3.0, &lines(ENGINE))
            + &text(
                130.0,
                top - 50.0,
                SIZE,
                "Title for both columns with ten further words",
            )
    };
    let page: String = (0..4).map(run).collect();
    assert_eq!(sides(&page), "LRLRLRLR");
    assert_ne!(sides(&run(0)), "LR");
}

#[test]
fn a_few_lines_are_two_columns_where_both_sides_wrap_on_baselines_of_their_own() {
    let page = |top: f64| {
        column(50.0, 740.0, &fill(RIVER, 110.0, 4)) + &column(200.0, top, &fill(ENGINE, 170.0, 4))
    };
    assert_eq!(sides(&page(745.0)), "LR");
    assert_ne!(sides(&page(740.0)), "LR");
}

fn in_two_strings(x: f64, top: f64, lines: &[(&str, &str)], blank: f64) -> String {
    let draw = |(row, (start, rest)): (usize, &(&str, &str))| {
        let y = top - row as f64 * PITCH;
        let next = x + start.len() as f64 * SIZE * GLYPH_EM + blank;
        text(x, y, SIZE, start) + &text(next, y, SIZE, rest)
    };
    lines.iter().enumerate().map(draw).collect()
}

fn assert_reads_whole(page: &str, lines: &[(&str, &str)]) {
    let read = lines_of(page);
    for (start, rest) in lines {
        assert!(read.contains(&format!("{start} {rest}")), "{read:#?}");
    }
}

#[test]
fn blanks_one_above_the_other_part_no_column_that_stands_beside_another() {
    let lines = [
        ("builders check each", "engine builders check each"),
        ("before steam enters", "its cylinder because metal"),
        ("heat so gauges must", "gauges must read low while"),
    ];
    let engine = fill(ENGINE, 240.0, 20);
    let page = justified(50.0, 740.0, &fill(RIVER, 240.0, 24), 240.0)
        + &justified(301.0, 738.5, &engine[..10], 240.0)
        + &in_two_strings(301.0, 618.5, &lines, 7.0)
        + &justified(301.0, 582.5, &engine[10..], 240.0);
    assert_reads_whole(&page, &lines);
}

#[test]
fn blanks_one_above_the_other_part_no_text_over_the_numbers_of_a_figure() {
    let lines = [
        (
            "the river runs along a wide valley where",
            "builders check each",
        ),
        (
            "wide valley where small farms keep their",
            "before steam enters",
        ),
    ];
    let numbers: String = (0..4)
        .map(|row| {
            let y = 670.0 - 20.0 * row as f64;
            text(60.0, y, 8.0, "0.5") + &text(330.0, y - 7.0, 8.0, "0.9")
        })
        .collect();
    let page = in_two_strings(50.0, 740.0, &lines, 6.0)
        + &text(50.0, 716.0, SIZE, "market in spring")
        + &text(262.0, 697.0, 8.0, "snow over pass now")
        + &text(262.0, 687.0, 8.0, "snow over farm now")
        + &numbers;
    assert_reads_whole(&page, &lines);
}

#[test]
fn blanks_one_above_the_other_part_no_paragraph_whose_halves_end_as_sentences() {
    let lines = [
        (
            "the river runs along a wide valley where",
            "builders check each",
        ),
        (
            "wide valley where small farms keep their",
            "before steam enters",
        ),
        (
            "people stay at home mend tools tell old.",
            "workers open vents.",
        ),
    ];
    let page = in_two_strings(50.0, 740.0, &lines, 6.0);
    assert_reads_whole(&page, &lines);
}

#[test]
fn a_few_lines_far_apart_are_two_columns_where_each_is_a_sentence() {
    let page = |mark: &str| -> String {
        let lines = |words: &str| ragged(words, 4, 3).join(&format!("{mark}\n")) + mark;
        let cells = |x: f64, words: &str| -> String {
            lines(words)
                .lines()
                .enumerate()
                .map(|(row, line)| text(x, 740.0 - 32.0 * row as f64, SIZE, &format!("A {line}")))
                .collect()
        };
        cells(50.0, RIVER) + &cells(322.0, ENGINE)
    };
    assert_eq!(sides(&page(".")), "LR");
    assert_eq!(sides(&page("")), "LRLRLR");
}

#[test]
fn the_dots_that_lead_to_a_page_number_are_no_sentence() {
    let dots = ". ".repeat(12);
    let page: String = [
        "The river valley",
        "Small farms and fields",
        "A village market",
    ]
    .iter()
    .enumerate()
    .map(|(row, title)| {
        let y = 740.0 - 14.0 * row as f64;
        let left = text(50.0, y, SIZE, &format!("{title} {dots}"));
        let right = text(330.0, y, SIZE, dots.trim_end());
        left + &right + &text(480.0, y, SIZE, &format!("{}", 17 + row))
    })
    .collect();
    let numbered = |line: &String| line.ends_with(|ch: char| ch.is_ascii_digit());
    assert_eq!(
        lines_of(&page).iter().filter(|line| numbered(line)).count(),
        3
    );
}

#[test]
fn the_gutter_of_the_text_goes_on_through_the_small_print_below_it() {
    let notes = |x: f64, words: &str| -> String {
        ragged(words, 2, 9)
            .iter()
            .enumerate()
            .map(|(row, line)| {
                let hanging = if row % 3 == 0 { 0.0 } else { 12.0 };
                text(x + hanging, 600.0 - 10.0 * row as f64, 8.0, line)
            })
            .collect()
    };
    let page = |lines: fn(&str) -> Vec<String>, below: f64| {
        column(50.0, 740.0, &lines(RIVER))
            + &column(322.0, 743.0, &lines(ENGINE))
            + &ruled(625.0, 150.0, 450.0)
            + &notes(50.0, RIVER)
            + &notes(below, ENGINE)
    };
    let text = |words: &str| fill(words, 240.0, 8);
    let list = |words: &str| {
        let words: Vec<&str> = words.split_whitespace().collect();
        (1..9).map(|count| words[..count].join(" ")).collect()
    };
    assert_eq!(sides(&page(text, 322.0)), "LRLR");
    assert_ne!(sides(&page(text, 350.0)), "LRLR");
    assert_ne!(sides(&page(list, 322.0)), "LRLR");
}

#[test]
fn a_quotation_in_a_frame_is_read_apart_from_the_few_lines_beside_it() {
    let quotation = ["river valley where", "farms keep fields"];
    let names = ["village holds", "market"];
    let lines = |top: f64, size: f64, x: [f64; 2], lines: [&str; 2]| -> String {
        let line = |row: usize| text(x[row], top - 1.5 * size * row as f64, size, lines[row]);
        line(0) + &line(1)
    };
    let page = "0.5 G 50 628 120 92 re S\n58 670 m 162 670 l S\n0 G\n".to_string()
        + &lines(700.0, 12.0, [58.0, 58.0], quotation)
        + &lines(655.0, 8.0, [110.0, 134.0], names)
        + &column(230.0, 712.0, &fill(ENGINE, 200.0, 8));
    assert_eq!(sides(&page), "LR");
}

#[test]
fn the_two_halves_of_an_index_are_columns_on_one_baseline() {
    let entries = |words: &str| -> Vec<String> {
        let mut words: Vec<&str> = words.split_whitespace().collect();
        words.sort_unstable();
        words.dedup();
        (0..12)
            .map(|row| {
                let more = if row % 5 == 2 {
                    ", 45, 93, 107, 113, 204"
                } else {
                    ""
                };
                let (word, next) = (words[3 * row], words[3 * row + 1]);
                format!("{word} {next}, {}{more}", 11 + 7 * row)
            })
            .collect()
    };
    let page = column(50.0, 740.0, &entries(RIVER)) + &column(322.0, 740.0, &entries(ENGINE));
    assert_eq!(sides(&page), "LR");
}

#[test]
fn labels_beside_the_first_lines_of_their_entries_are_no_column_though_they_stand_higher() {
    let labels = ["river", "valley", "farms", "fields", "village", "market"];
    let page = |size: f64, count: usize| -> String {
        let lines = fill(ENGINE, 300.0, labels.len() * count);
        let entry = |(row, (label, lines)): (usize, (&&str, &[String]))| -> String {
            let y = 740.0 - 60.0 * row as f64;
            let line =
                |(at, line): (usize, &String)| text(130.0, y - 1.2 * size * at as f64, size, line);
            code_text(50.0, y + 2.0, label)
                + &lines.iter().enumerate().map(line).collect::<String>()
        };
        let entries = labels.iter().zip(lines.chunks(count));
        entries.enumerate().map(entry).collect()
    };
    assert_eq!(sides(&page(SIZE, 1)), "LR".repeat(6));
    assert_eq!(sides(&page(12.0, 2)), "LR".repeat(6));
}

#[test]
fn tags_beside_the_first_lines_of_a_few_paragraphs_are_read_apart_from_them() {
    let page: String = (0..6)
        .map(|row| {
            let y = 740.0 - 60.0 * row as f64;
            let paragraph = column(180.0, y, &fill(RIVER, 330.0, 3));
            let tag = text(50.0, y + 2.0, 7.0, "engine boilers");
            paragraph + if row % 2 == 0 { &tag } else { "" }
        })
        .collect();
    let alone = |line: &&String| line.as_str() == "engine boilers";
    assert_eq!(lines_of(&page).iter().filter(alone).count(), 3);
}

#[test]
fn remarks_beside_lines_in_the_middle_of_a_text_are_read_apart_from_it() {
    let remarks: String = ragged(ENGINE, 2, 6)
        .iter()
        .enumerate()
        .map(|(row, line)| text(50.0, 720.0 - 48.0 * row as f64, SIZE, line))
        .collect();
    let page = column(260.0, 740.0, &fill(RIVER, 300.0, 26)) + &remarks;
    assert_eq!(sides(&page), "RL");
}

#[test]
fn a_head_and_a_foot_set_off_from_the_columns_are_no_part_of_them() {
    let page = text(50.0, 776.0, SIZE, "river farms fields")
        + &text(500.0, 776.0, SIZE, "engine")
        + &column(50.0, 730.0, &fill(RIVER, 240.0, 12))
        + &column(322.0, 730.0, &fill(ENGINE, 240.0, 12))
        + &text(50.0, 540.0, SIZE, "village market")
        + &text(500.0, 540.0, SIZE, "boilers");
    assert_eq!(sides(&page), "LRLRLR");
}

#[test]
fn the_rows_of_a_table_on_one_baseline_are_not_columns() {
    let page: String = ragged(RIVER, 1, 9)
        .iter()
        .zip(ragged(ENGINE, 1, 9))
        .enumerate()
        .map(|(row, (left, right))| {
            let y = 740.0 - 16.0 * row as f64;
            text(50.0, y, SIZE, left) + &text(322.0, y, SIZE, &right)
        })
        .collect();
    assert_eq!(sides(&page), "LR".repeat(9));
}

#[test]
fn a_list_with_its_labels_beside_it_is_not_two_columns() {
    let items = fill(ENGINE, 400.0, 6);
    let page: String = ["river", "valley", "farms", "fields", "village", "market"]
        .iter()
        .zip(&items)
        .enumerate()
        .map(|(row, (label, item))| {
            let y = 740.0 - 30.0 * row as f64;
            text(50.0, y, SIZE, label)
                + &text(130.0, y, SIZE, item)
                + &text(130.0, y - PITCH, SIZE, "pumps fill boilers slowly")
        })
        .collect();
    assert_eq!(sides(&page), "LR".repeat(6));
}

#[test]
fn a_page_of_short_lines_whose_words_line_up_is_one_text() {
    let words: Vec<&str> =
        "river valley farms fields green market until spring first closes stays \
         people tools stories about nobody there ever small village holds market every spring"
            .split_whitespace()
            .collect();
    let lines: Vec<String> = words.chunks(2).map(|pair| pair.join(" ")).collect();
    assert_eq!(lines_of(&column(50.0, 740.0, &lines)), lines);
}

fn typed(rows: &[(&str, &str)]) -> String {
    let drawn = |x: f64, row: usize, words: &str| {
        (!words.is_empty()).then(|| code_text(x, 740.0 - row as f64 * PITCH, words))
    };
    rows.iter()
        .enumerate()
        .flat_map(|(row, (line, beside))| [drawn(50.0, row, line), drawn(250.0, row, beside)])
        .flatten()
        .collect()
}

fn assert_read_line_by_line(rows: &[(&str, &str)]) {
    let words = |line: &str| line.split_whitespace().collect::<Vec<_>>().join(" ");
    let read: Vec<String> = lines_of(&typed(rows))
        .iter()
        .map(|line| words(line))
        .filter(|line| !line.is_empty())
        .collect();
    let drawn: Vec<String> = rows
        .iter()
        .map(|(line, beside)| words(&format!("{line} {beside}")))
        .collect();
    assert_eq!(read, drawn);
}

#[test]
fn remarks_beside_the_lines_of_a_listing_stay_in_them() {
    assert_read_line_by_line(&[
        ("let mut row = 0;", "// count from the first row"),
        ("while row < last {", ""),
        ("    row += 1;", "// go on to the next one"),
        ("    if row == stop {", "// nothing left to draw"),
        ("        break;", ""),
        ("    }", ""),
        ("}", ""),
        ("draw(row, last);", "// draw what was found"),
    ]);
}

#[test]
fn remarks_that_wrap_beside_the_lines_of_a_listing_stay_in_them() {
    assert_read_line_by_line(&[
        (
            "open_the_book(name);",
            "/* The file stays open until its last",
        ),
        ("", "   page has been drawn */"),
        (
            "find_all_pages(book);",
            "/* They need not stand in their order */",
        ),
        (
            "read_next_page(book);",
            "/* Every letter with its place and size,",
        ),
        ("", "   the blanks between words left out */"),
        (
            "part_the_columns(page);",
            "/* From the top of the page to its foot */",
        ),
        (
            "write_every_line(page);",
            "/* A blank line after each paragraph */",
        ),
        (
            "close_the_book(book);",
            "/* Nothing is read from it after this */",
        ),
    ]);
}

#[test]
fn the_options_a_program_lists_keep_their_descriptions_beside_them() {
    assert_read_line_by_line(&[
        (
            "--output-directory PATH",
            "write the pages into this directory and",
        ),
        ("", "make it where there is none"),
        (
            "--first-page NUMBER",
            "leave out every page that stands before",
        ),
        (
            "--last-page NUMBER",
            "stop after this page however many follow",
        ),
        (
            "--keep-line-breaks",
            "end the lines of a paragraph where those",
        ),
        ("", "of the page end"),
        (
            "--no-page-numbers",
            "take the numbers of the pages out of the",
        ),
        (
            "--picture-size WIDTH",
            "make no picture wider than so many dots",
        ),
        (
            "--quiet-if-nothing-fails",
            "write nothing on the screen but warnings",
        ),
    ]);
}

#[test]
fn columns_in_a_fixed_pitch_are_parted_where_their_baselines_differ() {
    let typed_column = |x: f64, top: f64, words: &str| -> String {
        fill(words, 200.0, 12)
            .iter()
            .enumerate()
            .map(|(row, line)| code_text(x, top - row as f64 * PITCH, line))
            .collect()
    };
    let page = typed_column(50.0, 740.0, RIVER) + &typed_column(322.0, 743.0, ENGINE);
    assert_eq!(sides(&page), "LR");
}

#[test]
fn the_words_of_a_title_under_a_giant_numeral_stay_on_their_line() {
    let page = text(260.0, 446.0, 120.0, "2")
        + "BT /F1 16 Tf 250 399 Td (Valleys ) Tj (and ) Tj (rivers) Tj ET\n"
        + &justified(72.0, 340.0, &fill(RIVER, 460.0, 6), 460.0);
    let lines = lines_of(&page);
    assert!(
        lines.iter().any(|line| line == "Valleys and rivers"),
        "{lines:#?}"
    );
}

#[test]
fn blanks_drawn_on_their_own_fill_the_room_before_the_code() {
    let page: String = ["speed = 1.0", "width = 3", "height = 15"]
        .iter()
        .enumerate()
        .map(|(row, code)| {
            let y = 740.0 - row as f64 * PITCH;
            format!("BT /F3 {SIZE} Tf 1 0 0 1 50 {y} Tm (    ) Tj (    {code}) Tj ET\n")
        })
        .collect();
    for line in extract_stream(page.as_bytes())[0]
        .iter()
        .flat_map(|block| &block.lines)
    {
        let [blank, code] = &line.spans[..] else {
            panic!("{line:#?}");
        };
        let room = code.bbox.unwrap().0 - blank.bbox.unwrap().2;
        assert!(room.abs() < 0.1, "{line:#?}");
    }
}

#[test]
fn words_moved_apart_behind_a_blank_taken_back_stay_apart() {
    let page = "BT /F1 10 Tf -5 Tw 50 700 Td [(River )-500(towns)] TJ ET";
    assert_eq!(lines_of(page), ["River towns"]);
}

#[test]
fn a_title_word_space_aligned_with_the_gutter_does_not_split_the_title() {
    let pages = extract_stream(
        b"BT /F1 24 Tf 60 780 Td (A wide headline) Tj 188 0 Td (about science) Tj ET \
          BT /F1 10 Tf \
          40 690 Td (The left column opens with text and) Tj 235 0 Td (The right column opens with text and) Tj \
          -235 -12 Td (continues with more text over here) Tj 235 0 Td (continues with more text over there) Tj \
          -235 -12 Td (until the first paragraph is done.) Tj 235 0 Td (until the second paragraph is done.) Tj ET",
    );
    assert_eq!(pages[0][0].text, "A wide headline about science");
}

#[test]
fn a_plot_beside_a_caption_does_not_break_the_page_gutter() {
    let pages = extract_stream(
        b"BT /F1 10 Tf \
          40 740 Td (The left column opens with text and) Tj 235 0 Td (The right column opens with text and) Tj \
          -235 -12 Td (continues with more text over here) Tj 235 0 Td (continues with more text over there) Tj \
          -235 -12 Td (until the first paragraph is done.) Tj 235 0 Td (until the second paragraph is done.) Tj \
          -235 -12 Td (Another one follows it right away) Tj 235 0 Td (Another one follows it just as soon) Tj \
          -235 -12 Td (and says somewhat more about the) Tj 235 0 Td (and says somewhat more about those) Tj \
          -235 -12 Td (samples before the figure is shown.) Tj 235 0 Td (that remain at the end of the week.) Tj ET \
          BT /F1 10 Tf 40 620 Td (Figure 1: The effects on the samples) Tj ET \
          BT /F1 5 Tf 414 620 Td (Group A) Tj ET \
          BT /F1 5 Tf 414 613 Td (Group B) Tj ET \
          BT /F1 10 Tf 275 530 Td (Figure 2: The remainder) Tj ET",
    );
    let blocks = &pages[0];
    let position = |part: &str| {
        blocks
            .iter()
            .position(|block| block.text.contains(part))
            .unwrap()
    };
    assert_eq!(
        blocks[position("Figure 1:")].text,
        "Figure 1: The effects on the samples"
    );
    assert!(position("Figure 1:") < position("right column"));
    assert!(position("right column") < position("Group A"));
}

#[test]
fn a_space_inside_one_column_does_not_interrupt_reading_order() {
    let pages = extract_stream(
        b"BT /F1 12 Tf \
          40 740 Td (Intro sentence that runs across the full width of this page here.) Tj \
          0 -30 Td (The left column opens and) Tj 280 0 Td (The right column opens and) Tj \
          -280 -14 Td (keeps the sentence going on) Tj 280 0 Td (keeps its own sentence going) Tj \
          -280 -14 Td (for as many lines as it needs) Tj 280 0 Td (for as many lines as it takes) Tj \
          -280 -14 Td (to say what it has to say) Tj 280 0 Td (to say something else again) Tj \
          -280 -14 Td (until the left column ends.) Tj 280 0 Td (until the right column ends.) Tj ET \
          BT /F1 10 Tf 390 689 Td ( ) Tj ET",
    );
    let text = pages[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        text.find("left column ends").unwrap() < text.find("right column opens").unwrap(),
        "{text}"
    );
}

#[test]
fn two_column_rows_become_column_blocks_in_reading_order() {
    let pages = extract_stream(
        b"BT /F1 12 Tf \
          40 740 Td (Intro sentence that runs across the full width of this page here.) Tj \
          0 -30 Td (The left column opens and) Tj 280 0 Td (The right column opens and) Tj \
          -280 -14 Td (keeps the sentence going on) Tj 280 0 Td (keeps its own sentence going) Tj \
          -280 -14 Td (for as many lines as it needs) Tj 280 0 Td (for as many lines as it takes) Tj \
          -280 -14 Td (to say what it has to say) Tj 280 0 Td (to say something else again) Tj \
          -280 -14 Td (until it stops right here.) Tj 280 0 Td (until it also stops here.) Tj \
          -280 -100 Td (Outro.) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "Intro sentence that runs across the full width of this page here.",
            "The left column opens and\nkeeps the sentence going on\nfor as many lines as it needs\nto say what it has to say\nuntil it stops right here.",
            "The right column opens and\nkeeps its own sentence going\nfor as many lines as it takes\nto say something else again\nuntil it also stops here.",
            "Outro.",
        ]
    );
    let right = &pages[0][2];
    assert_eq!(right.bbox.unwrap().0, 320.0);
}

#[test]
fn headings_side_by_side_over_two_columns_stay_with_their_column() {
    let pages = extract_stream(
        b"BT /F1 16 Tf 40 740 Td (1. Left Topic) Tj 280 0 Td (2. Right Topic) Tj ET \
          BT /F1 12 Tf 40 712 Td (The left column opens and) Tj 280 0 Td (The right column opens and) Tj \
          -280 -14 Td (keeps the sentence going on) Tj 280 0 Td (keeps its own sentence going) Tj \
          -280 -14 Td (for as many lines as it needs) Tj 280 0 Td (for as many lines as it takes) Tj \
          -280 -14 Td (to say what it has to say) Tj 280 0 Td (to say something else again) Tj \
          -280 -14 Td (until it stops right here.) Tj 280 0 Td (until it also stops here.) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "1. Left Topic",
            "The left column opens and\nkeeps the sentence going on\nfor as many lines as it needs\nto say what it has to say\nuntil it stops right here.",
            "2. Right Topic",
            "The right column opens and\nkeeps its own sentence going\nfor as many lines as it takes\nto say something else again\nuntil it also stops here.",
        ]
    );
}

#[test]
fn lines_above_two_columns_split_at_the_gutter_even_when_one_side_is_short() {
    let pages = extract_stream(
        b"BT /F1 16 Tf 40 740 Td (Notes) Tj ET \
          BT /F1 12 Tf 320 740 Td (and the right column ends here.) Tj ET \
          BT /F1 12 Tf 40 718 Td (The left column opens and) Tj ET \
          BT /F1 16 Tf 320 718 Td (Next Part) Tj ET \
          BT /F1 12 Tf 40 704 Td (keeps the sentence going on) Tj 280 0 Td (The right column opens and) Tj \
          -280 -14 Td (still keeps the sentence going) Tj 280 0 Td (keeps its own sentence going) Tj \
          -280 -14 Td (for as many lines as it needs) Tj 280 0 Td (for as many lines as it takes) Tj \
          -280 -14 Td (to say what it has to say) Tj 280 0 Td (to say something else again) Tj \
          -280 -14 Td (until it stops right here.) Tj 280 0 Td (until it also stops here.) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert!(
        texts.iter().all(|text| !text.contains("Notes and")),
        "{texts:?}"
    );
    let at = |needle: &str| texts.iter().position(|text| text.contains(needle)).unwrap();
    assert!(at("Notes") < at("until it stops right here."), "{texts:?}");
    assert!(
        at("until it stops right here.") < at("right column ends here."),
        "{texts:?}"
    );
    assert!(
        at("right column ends here.") <= at("Next Part"),
        "{texts:?}"
    );
}

#[test]
fn a_sidebar_set_a_little_lower_keeps_its_own_lines() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 170 700 Td (The main column holds) Tj 0 -14 Td (the longer lines that) Tj \
          0 -14 Td (the reader follows on) Tj 0 -14 Td (to the end of it all) Tj \
          0 -14 Td (on the page after it.) Tj ET \
          BT /F1 10 Tf 30 696 Td (Sidebars that carry) Tj 0 -14 Td (some shorter notes) Tj \
          0 -14 Td (are set alongside) Tj 0 -14 Td (the running text of) Tj 0 -14 Td (many a new book.) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "Sidebars that carry\nsome shorter notes\nare set alongside\nthe running text of\nmany a new book.",
            "The main column holds\nthe longer lines that\nthe reader follows on\nto the end of it all\non the page after it.",
        ]
    );
}

#[test]
fn aligned_single_spaces_in_a_fixed_pitch_listing_are_not_a_gutter() {
    let text = text_of(extract_stream(
        b"BT /F1 6 Tf 28 710 Td (1) Tj 0 -12 Td (2) Tj 0 -12 Td (3) Tj ET \
          BT /F3 10 Tf \
          40 710 Td (Read all three inputs) Tj 132 0 Td (in the same order.) Tj \
          -132 -12 Td (Keep all three values) Tj 132 0 Td (in the same array.) Tj \
          -132 -12 Td (Send all three values) Tj 132 0 Td (to the next stage.) Tj ET",
    ));
    assert!(
        text.contains("Read all three inputs in the same order."),
        "{text}"
    );
}

#[test]
fn a_narrow_gutter_still_separates_columns() {
    let pages = extract_stream(
        b"BT /F1 10 Tf \
          40 740 Td (A heading line that crosses the gutter of the page) Tj \
          0 -24 Td (Left one alpha words here) Tj 131 0 Td (Right one alpha words here) Tj \
          -131 -12 Td (Left two betas words here) Tj 131 0 Td (Right two betas words here) Tj \
          -131 -12 Td (Left six gamma words here) Tj 131 0 Td (Right six gamma words here) Tj \
          -131 -12 Td (Left ten delta words here) Tj 131 0 Td (Right ten delta words here) Tj \
          -131 -12 Td (Left one sigma words here) Tj 131 0 Td (Right one sigma words) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "A heading line that crosses the gutter of the page",
            "Left one alpha words here\nLeft two betas words here\nLeft six gamma words here\nLeft ten delta words here\nLeft one sigma words here",
            "Right one alpha words here\nRight two betas words here\nRight six gamma words here\nRight ten delta words here\nRight one sigma words",
        ]
    );
}

fn side_by_side(size: f64, columns: &[(f64, &[&str])]) -> String {
    let rows = columns
        .iter()
        .map(|(_, lines)| lines.len())
        .max()
        .unwrap_or(0);
    (0..rows)
        .flat_map(|row| {
            columns.iter().filter_map(move |(x, lines)| {
                let y = 700.0 - row as f64 * size * 1.2;
                let line = lines.get(row)?;
                Some(format!("BT /F1 {size} Tf {x} {y} Td ({line}) Tj ET "))
            })
        })
        .collect()
}

const HARBOUR: [&str; 5] = [
    "The harbour wakes before the sun does",
    "and the first boats leave while the",
    "streets behind the docks stay silent",
    "for another hour or so each morning,",
    "until the first nets are carried in.",
];
const MARKET: [&str; 5] = [
    "Markets open later on the high square",
    "where farmers bring fruit and bread",
    "from villages scattered over the hills",
    "that close the valley to the north",
    "and keep the wind out of its streets.",
];
const STATION: [&str; 5] = [
    "Trains arrive at noon with the papers",
    "and the few visitors who come to walk",
    "along the old walls until the evening",
    "bells call everyone back for dinner",
    "in the one inn that has a warm stove.",
];
const THEATRE: [&str; 5] = [
    "The theatre opens its doors at eight",
    "and fills with people from the whole",
    "region who talk until the lights are",
    "dimmed and the first actor walks in",
    "to tell them what the play is about.",
];

#[test]
fn three_columns_of_text_are_read_one_after_the_other() {
    let stream = side_by_side(
        8.0,
        &[(54.0, &HARBOUR), (226.0, &MARKET), (398.0, &STATION)],
    );
    let pages = extract_stream(stream.as_bytes());
    assert_eq!(
        block_texts(&pages),
        [HARBOUR, MARKET, STATION].map(|lines| lines.join("\n"))
    );
}

#[test]
fn columns_of_an_invisible_ocr_layer_are_read_one_after_the_other() {
    let stream = side_by_side(6.0, &[(54.0, &HARBOUR), (226.0, &MARKET)]);
    let pages = extract_scan(&stream.replace("/F1", "3 Tr /F3"));
    assert_eq!(
        block_texts(&pages),
        [HARBOUR, MARKET].map(|lines| lines.join("\n"))
    );
}

#[test]
fn four_columns_of_text_are_read_one_after_the_other() {
    let stream = side_by_side(
        6.0,
        &[
            (54.0, &HARBOUR),
            (182.0, &MARKET),
            (310.0, &STATION),
            (438.0, &THEATRE),
        ],
    );
    let pages = extract_stream(stream.as_bytes());
    assert_eq!(
        block_texts(&pages),
        [HARBOUR, MARKET, STATION, THEATRE].map(|lines| lines.join("\n"))
    );
}

#[test]
fn word_gaps_that_line_up_inside_one_of_two_columns_do_not_split_it() {
    let left = [
        "The harbour wakes before the sun does",
        "and the first boats leave while the",
        "streets behind the docks stay silent",
        "for another hour or so each morning",
        "before the gulls come back to land",
        "and the nets are hung along the pier",
        "where children run between the poles",
        "until the school bell calls them in.",
    ];
    let mut stream = side_by_side(8.0, &[(54.0, &left)]);
    let right = [
        ("Markets open later", "on the high square"),
        ("where farmers come", "with fruit and bread"),
        ("from many villages", "spread over the hills"),
    ];
    for row in 0..left.len() {
        let y = 700.0 - row as f64 * 9.6;
        stream += &match right.get(row) {
            Some((start, end)) => format!(
                "BT /F1 8 Tf 320 {y} Td ({start}) Tj ET BT /F1 8 Tf 397 {y} Td ({end}) Tj ET "
            ),
            None => {
                format!("BT /F1 8 Tf 320 {y} Td (that close the valley to the north side,) Tj ET ")
            }
        };
    }
    let texts = block_texts(&extract_stream(stream.as_bytes()));
    assert!(
        texts.iter().any(|text| text.contains(
            "Markets open later on the high square\nwhere farmers come with fruit and bread"
        )),
        "{texts:?}"
    );
}

#[test]
fn word_spaces_as_wide_as_the_shared_gutter_stay_in_one_column() {
    let pages = extract_stream(
        b"BT /F1 10 Tf \
          40 700 Td [(left) -510 (side) -510 (has) -510 (text) -470 (and) -510 (more) -510 (words) -510 (here)] TJ \
          0 -12 Td [(left) -510 (side) -510 (has) -510 (text) -470 (so) -510 (more) -510 (words) -510 (fit)] TJ \
          0 -12 Td [(left) -510 (side) -510 (has) -510 (text) -470 (to) -510 (show) -510 (the) -510 (point.)] TJ ET",
    );
    let text = text_of(pages);
    assert!(text.contains("has text and more words here"), "{text}");
    assert!(text.contains("has text to show the point."), "{text}");
}

#[test]
fn justified_word_gaps_that_line_up_are_not_a_gutter() {
    let pages = extract_stream(
        b"BT /F1 10 Tf \
          40 700 Td (Left one alpha words here) Tj 131 0 Td (and then more words here) Tj \
          -131 -12 Td (Left two betas words here) Tj 136 0 Td (and then more words here) Tj \
          -136 -12 Td (Left six gamma words here) Tj 141 0 Td (and then more words here) Tj ET",
    );
    let text = text_of(pages);
    assert!(
        text.contains("Left one alpha words here and then more words here"),
        "{text}"
    );
    assert!(
        text.contains("Left six gamma words here and then more words here"),
        "{text}"
    );
}

#[test]
fn table_rows_are_not_mistaken_for_columns() {
    let pages = extract_stream(
        b"BT /F1 10 Tf \
          40 700 Td (Alpha row label one) Tj 191 0 Td (Bravo value with five words) Tj \
          -191 -12 Td (Charlie row label two) Tj 191 0 Td (Delta value with five words) Tj \
          -191 -12 Td (Echo row label three) Tj 191 0 Td (Foxtrot value with four) Tj \
          -191 -12 Td (Golf row label four) Tj 191 0 Td (Hotel value with four) Tj ET",
    );
    let text = text_of(pages).replace(" | ", " ");
    assert!(
        text.contains("Alpha row label one Bravo value with five words"),
        "{text}"
    );
    assert!(
        text.contains("Golf row label four Hotel value with four"),
        "{text}"
    );
}

#[test]
fn single_wide_gap_line_is_not_split_into_columns() {
    let pages = extract_stream(
        b"BT /F1 12 Tf 40 700 Td (Some words on the left.) Tj 280 0 Td (Some words on the right.) Tj ET",
    );
    assert_eq!(pages[0].len(), 1);
    assert_eq!(
        pages[0][0].text,
        "Some words on the left. Some words on the right."
    );
}
