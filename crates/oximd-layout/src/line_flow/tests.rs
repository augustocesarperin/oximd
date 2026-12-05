use super::Flow::{Elsewhere, GoesOn, MayGoOn, MayOpen, Opens};
use super::*;

const LEFT: f64 = 72.0;
const RIGHT: f64 = 372.0;

fn line(left: f64, right: f64, steps: f64) -> TextLine {
    let mut words = Vec::new();
    let mut start = left;
    while start < right {
        let end = if right - start < 43.0 {
            right
        } else {
            start + 40.0
        };
        words.push(Word {
            left: start,
            right: end,
        });
        start = end + 3.0;
    }
    TextLine {
        opening: words[0].right - words[0].left,
        words,
        baseline: 100.0 + 12.0 * steps,
        sizes: vec![10.0],
        ..TextLine::default()
    }
}

fn lines(edges: &[(f64, f64)]) -> Vec<TextLine> {
    let placed = edges.iter().enumerate();
    placed
        .map(|(step, &(left, right))| line(left, right, step as f64))
        .collect()
}

fn marked(mark: Mark, line: TextLine) -> TextLine {
    TextLine { mark, ..line }
}

fn flow_of(page: Vec<TextLine>) -> Vec<Flow> {
    line_flow(&[page]).remove(0)
}

#[test]
fn a_line_that_had_room_for_the_next_word_ends_its_paragraph() {
    let page = lines(&[
        (LEFT, RIGHT),
        (LEFT, RIGHT),
        (LEFT, 200.0),
        (LEFT, RIGHT),
        (LEFT, RIGHT),
    ]);

    assert_eq!(flow_of(page), [GoesOn, GoesOn, Opens, GoesOn]);
}

#[test]
fn a_ragged_line_may_go_on_where_the_next_word_had_no_room() {
    let mut page = lines(&[
        (LEFT, 360.0),
        (LEFT, 352.0),
        (LEFT, RIGHT),
        (LEFT, 341.0),
        (LEFT, 230.0),
    ]);
    page[3].words = vec![
        Word {
            left: LEFT,
            right: 200.0,
        },
        Word {
            left: 203.0,
            right: 341.0,
        },
    ];
    page[3].opening = 128.0;

    assert_eq!(flow_of(page), [MayGoOn; 4]);
}

#[test]
fn an_indented_line_may_open_a_paragraph_even_under_a_full_one() {
    let page = lines(&[
        (LEFT + 15.0, RIGHT),
        (LEFT, RIGHT),
        (LEFT, 180.0),
        (LEFT + 15.0, RIGHT),
        (LEFT, RIGHT),
        (LEFT + 15.0, RIGHT),
        (LEFT, RIGHT),
    ]);

    assert_eq!(
        flow_of(page),
        [GoesOn, GoesOn, Opens, GoesOn, MayOpen, GoesOn]
    );
}

#[test]
fn an_entry_with_a_hanging_indent_goes_on_under_its_first_line() {
    let page = lines(&[
        (LEFT, 150.0),
        (LEFT, RIGHT),
        (LEFT + 15.0, 180.0),
        (LEFT, RIGHT),
        (LEFT + 15.0, 240.0),
        (LEFT, RIGHT),
        (LEFT + 15.0, 160.0),
    ]);

    assert_eq!(flow_of(page), [Opens, GoesOn, Opens, GoesOn, Opens, GoesOn]);
}

#[test]
fn a_wider_step_opens_something_but_may_be_one_of_the_text_under_a_full_line() {
    let page_with = |last_end: f64| {
        [
            line(LEFT, RIGHT, 0.0),
            line(LEFT, RIGHT, 1.0),
            line(LEFT, last_end, 2.0),
            line(LEFT, RIGHT, 3.6),
            line(LEFT, RIGHT, 4.6),
            line(LEFT, RIGHT, 5.6),
        ]
    };

    assert_eq!(flow_of(page_with(RIGHT - 60.0).to_vec())[2], Opens);
    assert_eq!(flow_of(page_with(RIGHT).to_vec())[2], MayOpen);
}

#[test]
fn a_formula_that_makes_a_step_taller_parts_nothing_below_a_full_line() {
    let steps = [0.0, 1.0, 2.35, 3.35, 4.35, 5.35];
    let page = steps.map(|step| line(LEFT, RIGHT, step));

    assert_eq!(flow_of(page.to_vec()), [GoesOn; 5]);
}

#[test]
fn an_item_opens_where_its_number_follows_the_last_one_at_its_edge() {
    let mut page = lines(&[(LEFT, RIGHT); 5]);
    for (at, number) in [(0, 3), (1, 4), (3, 9)] {
        page[at].mark = Mark::Number(number);
    }

    assert_eq!(flow_of(page), [Opens, GoesOn, GoesOn, GoesOn]);
}

#[test]
fn a_number_under_a_full_line_of_text_may_be_one_of_the_text() {
    let mut page = lines(&[(LEFT, RIGHT); 5]);
    page[0].mark = Mark::Number(3);
    page[2].mark = Mark::Number(4);

    assert_eq!(flow_of(page), [GoesOn, MayOpen, GoesOn, GoesOn]);
}

#[test]
fn a_bullet_opens_an_item_under_a_full_line() {
    let mut page = lines(&[(LEFT, RIGHT), (LEFT, RIGHT), (LEFT, RIGHT)]);
    page[2].mark = Mark::Bullet;

    assert_eq!(flow_of(page), [GoesOn, Opens]);
}

#[test]
fn text_goes_on_under_the_text_of_an_item_and_not_under_its_mark() {
    let item = |step: f64| {
        let mut words = vec![Word {
            left: LEFT,
            right: LEFT + 5.0,
        }];
        words.extend(line(LEFT + 18.0, RIGHT, step).words);
        TextLine {
            words,
            opening: 5.0,
            ..marked(Mark::Bullet, line(LEFT, RIGHT, step))
        }
    };
    let page = vec![
        item(0.0),
        line(LEFT + 18.0, 200.0, 1.0),
        item(2.0),
        line(LEFT + 18.0, 150.0, 3.0),
    ];

    assert_eq!(flow_of(page), [GoesOn, Opens, GoesOn]);
}

#[test]
fn centred_lines_may_go_on_with_each_other() {
    let page = lines(&[(LEFT, RIGHT), (LEFT, RIGHT), (112.0, 332.0), (152.0, 292.0)]);

    assert_eq!(flow_of(page)[2], MayGoOn);
}

#[test]
fn an_entry_ends_with_the_number_that_a_leader_runs_to() {
    let entry = |step: f64| TextLine {
        has_leader: true,
        ..line(LEFT, RIGHT, step)
    };

    assert_eq!(
        flow_of(vec![entry(0.0), entry(1.0), entry(2.0)]),
        [Opens, Opens]
    );
}

#[test]
fn an_entry_ends_with_a_last_word_set_far_apart() {
    let entry = |step: f64| {
        let mut entry = line(LEFT, 200.0, step);
        entry.words.push(Word {
            left: RIGHT - 10.0,
            right: RIGHT,
        });
        entry
    };

    assert_eq!(
        flow_of(vec![entry(0.0), entry(1.0), entry(2.0)]),
        [Opens, Opens]
    );
}

#[test]
fn a_last_word_set_far_apart_on_one_line_alone_may_end_nothing() {
    let mut page = lines(&[(LEFT, RIGHT), (LEFT, 200.0), (LEFT, RIGHT), (LEFT, RIGHT)]);
    page[1].words.push(Word {
        left: RIGHT - 10.0,
        right: RIGHT,
    });

    assert_eq!(flow_of(page), [GoesOn, MayOpen, GoesOn]);
}

#[test]
fn an_indent_under_the_first_line_of_a_column_may_be_that_of_a_paragraph() {
    let page = lines(&[
        (LEFT, RIGHT),
        (LEFT + 15.0, RIGHT),
        (LEFT, RIGHT),
        (LEFT, RIGHT),
    ]);

    assert_eq!(flow_of(page)[0], MayGoOn);
}

#[test]
fn a_full_line_may_end_what_it_says_where_the_others_at_its_edge_end_early() {
    let ends = [150.0, 210.0, 170.0, 130.0, 190.0, 360.0, 140.0, 200.0];
    let page = lines(&ends.map(|end| (LEFT, end)));

    assert_eq!(
        flow_of(page),
        [Opens, Opens, Opens, Opens, Opens, MayOpen, Opens]
    );
}

#[test]
fn a_column_starts_apart_from_the_text_beside_it() {
    let left = [0.0, 1.0, 2.0].map(|step| line(LEFT, 200.0, step));
    let right = [0.0, 1.0, 2.0].map(|step| line(230.0, RIGHT, step));

    assert_eq!(
        flow_of([left, right].concat()),
        [GoesOn, GoesOn, Elsewhere, GoesOn, GoesOn]
    );
}

#[test]
fn text_set_from_right_to_left_ends_on_the_left() {
    let mut page = lines(&[
        (LEFT, RIGHT),
        (LEFT, RIGHT),
        (250.0, RIGHT),
        (LEFT, RIGHT),
        (LEFT, RIGHT),
    ]);
    for line in &mut page {
        line.right_to_left = true;
    }

    assert_eq!(flow_of(page), [GoesOn, GoesOn, Opens, GoesOn]);
}

#[test]
fn a_word_too_long_to_be_broken_may_go_on_with_the_short_line_above_it() {
    let mut page = lines(&[(LEFT, RIGHT), (LEFT, 240.0), (LEFT, RIGHT), (LEFT, RIGHT)]);
    page[2].words = vec![
        Word {
            left: LEFT,
            right: LEFT + 180.0,
        },
        Word {
            left: LEFT + 183.0,
            right: RIGHT,
        },
    ];
    page[2].opening = 180.0;

    assert_eq!(flow_of(page), [GoesOn, MayGoOn, GoesOn]);
}

#[test]
fn a_title_in_small_capitals_keeps_its_lines_at_the_step_of_its_capitals() {
    let mut page = lines(&[
        (LEFT, RIGHT),
        (LEFT, RIGHT),
        (LEFT, RIGHT),
        (LEFT, RIGHT),
        (LEFT, RIGHT),
    ]);
    let note = |step: f64| TextLine {
        sizes: vec![8.0],
        baseline: 300.0 + 9.6 * step,
        ..line(LEFT, RIGHT, 0.0)
    };
    let title = |step: f64| TextLine {
        sizes: vec![8.0, 10.0],
        baseline: 200.0 + 12.0 * step,
        ..line(LEFT, RIGHT, 0.0)
    };
    page.extend([title(0.0), title(1.0)]);
    page.extend([0.0, 1.0, 2.0, 3.0].map(note));

    assert_eq!(flow_of(page)[5], GoesOn);
}

#[test]
fn another_size_of_type_may_open_something() {
    let mut page = lines(&[(LEFT, RIGHT), (LEFT, RIGHT), (LEFT, RIGHT), (LEFT, RIGHT)]);
    page[0].sizes = vec![14.0];

    assert_eq!(flow_of(page), [MayOpen, GoesOn, GoesOn]);
}

#[test]
fn a_page_without_lines_has_no_flow() {
    assert!(line_flow(&[Vec::new()])[0].is_empty());
    assert!(flow_of(lines(&[(LEFT, RIGHT)])).is_empty());
}
