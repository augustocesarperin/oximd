use super::*;

use oximd_core::{LeftOutReason, Mark, MarkKind, PlacedImage, StructuredSpanRecord};

const SHEET: Bbox = (0.0, 0.0, 600.0, 800.0);
const PROSE: &str = "The figure shows how the parts of the program talk to each other";

pub(crate) fn block(bbox: Bbox, text: &str) -> StructuredBlockRecord {
    let line = StructuredLineRecord {
        text: text.into(),
        spans: vec![span(bbox, text)],
        ..Default::default()
    };
    StructuredBlockRecord {
        text: text.into(),
        lines: vec![line],
        bbox: Some(bbox),
        ..Default::default()
    }
}

fn span(bbox: Bbox, text: &str) -> StructuredSpanRecord {
    StructuredSpanRecord {
        text: text.into(),
        size: 10.0,
        bbox: Some(bbox),
        ..Default::default()
    }
}

fn drawn(marks: &[Bbox]) -> PageSignals {
    PageSignals {
        sheet: Some(SHEET),
        marks: marks
            .iter()
            .map(|&bbox| Mark {
                bbox,
                kind: MarkKind::Straight,
            })
            .collect(),
        ..Default::default()
    }
}

fn figures(page: Vec<StructuredBlockRecord>, signal: PageSignals) -> Vec<Bbox> {
    let mut signals = [signal];
    Drawings::find(&[page], &signals).cut_from_pages(&mut signals);
    let [signal] = signals;
    signal.composite_figures
}

#[test]
fn boxes_arrows_and_labels_above_a_caption_are_one_figure() {
    let page = vec![
        block((100.0, 60.0, 500.0, 100.0), PROSE),
        block((150.0, 120.0, 220.0, 130.0), "Compiler"),
        block((160.0, 150.0, 200.0, 160.0), "int c;"),
        block((100.0, 300.0, 250.0, 310.0), "Figure 4-1: Code levels"),
        block(
            (100.0, 330.0, 500.0, 370.0),
            "Figure 4-1 is a simple model, but real systems have more layers",
        ),
    ];
    let boxes = [
        (150.0, 134.0, 230.0, 180.0),
        (230.0, 180.0, 300.0, 240.0),
        (300.0, 240.0, 380.0, 280.0),
    ];

    assert_eq!(figures(page, drawn(&boxes)), [(147.0, 119.0, 383.0, 283.0)]);
}

#[test]
fn neither_the_names_in_a_drawing_nor_the_text_close_to_it_are_titles() {
    let set_in = |size: f64, bbox: Bbox, text: &str| {
        let mut set = StructuredBlockRecord {
            line_sizes: vec![size],
            raw_lines: vec![text.into()],
            ..block(bbox, text)
        };
        set.lines[0].spans[0].size = size;
        set
    };
    let mut pages = [vec![
        set_in(
            10.0,
            (100.0, 60.0, 500.0, 70.0),
            "3.2 The layers of a system",
        ),
        set_in(10.0, (150.0, 122.0, 290.0, 132.0), "as the drawing shows."),
        set_in(9.0, (150.0, 155.0, 220.0, 165.0), "Kernel"),
        set_in(10.0, (150.0, 166.0, 220.0, 176.0), "It never sleeps."),
        set_in(9.0, (302.0, 135.0, 380.0, 145.0), "Two layers."),
        set_in(10.0, (302.0, 155.0, 380.0, 165.0), "They share the memory."),
        set_in(9.0, (100.0, 200.0, 250.0, 210.0), "Figure 4-1: Layers"),
    ]];
    let line_under_a_word = (170.0, 131.0, 200.0, 131.5);
    let frame = (140.0, 134.0, 300.0, 180.0);

    Drawings::find(&pages, &[drawn(&[line_under_a_word, frame])])
        .keep_labels_out_of_titles(&mut pages);

    assert_eq!(
        pages[0]
            .iter()
            .map(|block| block.no_title)
            .collect::<Vec<_>>(),
        [
            None,
            Some(NoTitle::PartOfAText),
            Some(NoTitle::DrawingLabel),
            Some(NoTitle::DrawingLabel),
            Some(NoTitle::DrawingLabel),
            Some(NoTitle::PartOfAText),
            None
        ]
    );
}

#[test]
fn the_names_in_a_row_of_boxes_are_no_paragraph() {
    let boxes: Vec<Bbox> = (0..12)
        .map(|at| 40.0 * f64::from(at) + 60.0)
        .map(|left| (left, 100.0, left + 38.0, 120.0))
        .collect();
    let row = StructuredBlockRecord {
        lines: vec![StructuredLineRecord {
            spans: boxes
                .iter()
                .map(|b| span((b.0 + 9.0, 105.0, b.0 + 24.0, 115.0), "row "))
                .collect(),
            ..Default::default()
        }],
        ..block((69.0, 105.0, 524.0, 115.0), "")
    };
    let arrow = (90.0, 120.0, 95.0, 150.0);
    let page = vec![
        row,
        block((60.0, 180.0, 200.0, 190.0), "Figure 11-60 A log"),
    ];

    assert_eq!(
        figures(page, drawn(&[boxes, vec![arrow]].concat())),
        [(57.0, 97.0, 541.0, 153.0)]
    );
}

#[test]
fn a_caption_read_together_with_the_last_labels_still_ends_the_figure() {
    let line = |bbox: Bbox, text: &str| block(bbox, text).lines.remove(0);
    let labels_and_caption = StructuredBlockRecord {
        lines: vec![
            line((100.0, 160.0, 300.0, 170.0), "t = 0"),
            line((100.0, 172.0, 300.0, 182.0), "Figure 4.14 A queue"),
        ],
        ..block((100.0, 160.0, 300.0, 182.0), "t = 0\nFigure 4.14 A queue")
    };

    assert_eq!(
        figures(
            vec![labels_and_caption],
            drawn(&[(100.0, 90.0, 400.0, 155.0)])
        ),
        [(97.0, 87.0, 403.0, 174.0)]
    );
}

#[test]
fn a_drawing_goes_to_the_side_where_the_document_puts_its_captions() {
    let caption = |top: f64, text: &str| block((100.0, top, 250.0, top + 10.0), text);
    let first = vec![caption(300.0, "Figure 1. Layers")];
    let second = vec![
        caption(100.0, "Figure 2. Before"),
        caption(300.0, "Figure 3. After"),
    ];
    let above = (100.0, 200.0, 300.0, 280.0);
    let below = (100.0, 330.0, 300.0, 380.0);
    let mut signals = [drawn(&[above]), drawn(&[above, below])];

    Drawings::find(&[first, second], &signals).cut_from_pages(&mut signals);

    let around = |b: Bbox| (b.0 - MARGIN, b.1 - MARGIN, b.2 + MARGIN, b.3 + MARGIN);
    assert_eq!(signals[1].composite_figures, [around(above)]);
}

#[test]
fn a_caption_at_the_side_names_the_drawing_next_to_it() {
    let page = vec![
        block((100.0, 60.0, 500.0, 100.0), PROSE),
        block((100.0, 120.0, 180.0, 130.0), "Figure 12.19 Progress"),
        block((100.0, 300.0, 500.0, 340.0), PROSE),
    ];
    let axes = (220.0, 125.0, 400.0, 280.0);

    assert_eq!(
        figures(page, drawn(&[axes])),
        [(217.0, 122.0, 403.0, 283.0)]
    );
}

#[test]
fn letters_here_and_there_are_a_drawing_and_lines_of_code_are_not() {
    let caption = || block((100.0, 200.0, 250.0, 210.0), "Figure 4.14: Two trees");
    let tree = |left: f64| {
        [
            block((left + 20.0, 100.0, left + 30.0, 110.0), "S"),
            block((left, 130.0, left + 10.0, 140.0), "c"),
            block((left + 40.0, 130.0, left + 50.0, 140.0), "d"),
        ]
    };
    let trees = [&tree(100.0)[..], &tree(250.0), &[caption()]].concat();
    let code = (0..5)
        .map(|line| 100.0 + 12.0 * f64::from(line))
        .map(|top| block((100.0, top, 220.0, top + 10.0), "let x = 1;"))
        .chain([caption()])
        .collect();

    assert_eq!(figures(trees, drawn(&[])).len(), 1);
    assert!(figures(code, drawn(&[])).is_empty());
}

#[test]
fn a_running_head_does_not_narrow_the_figure_under_it() {
    let head = StructuredBlockRecord {
        role: Some(BlockRole::PageEdge),
        ..block((60.0, 30.0, 180.0, 40.0), "Chapter 3")
    };
    let page = vec![
        head,
        block((250.0, 300.0, 400.0, 310.0), "Figure 1-1. Order"),
    ];

    assert_eq!(
        figures(page, drawn(&[(100.0, 60.0, 500.0, 290.0)])),
        [(97.0, 57.0, 503.0, 293.0)]
    );
}

#[test]
fn a_running_head_beside_an_ornament_stays_out_of_the_figure() {
    let mut head = block((95.0, 30.0, 240.0, 40.0), "Chapter 3");
    head.leave_out(LeftOutReason::RepeatedLine);
    let caption = block((250.0, 300.0, 400.0, 310.0), "Figure 1-1. Order");
    let ornament = (60.0, 30.0, 90.0, 52.0);
    let drawing = (100.0, 60.0, 500.0, 290.0);

    assert_eq!(
        figures(vec![head, caption], drawn(&[ornament, drawing])),
        [(97.0, 57.0, 503.0, 293.0)]
    );
}

#[test]
fn numbers_in_the_frame_of_a_figure_do_not_cut_it() {
    let mut bits = block((110.0, 60.0, 490.0, 70.0), "63 3 2 1 0");
    bits.leave_out(LeftOutReason::PageNumber);
    let caption = block((100.0, 300.0, 250.0, 310.0), "Figure 17-2. Flags");
    let frame = (100.0, 50.0, 500.0, 290.0);

    assert_eq!(
        figures(vec![bits, caption], drawn(&[frame])),
        [(97.0, 47.0, 503.0, 293.0)]
    );
}

#[test]
fn a_name_at_the_side_of_a_drawing_belongs_to_it() {
    let mut name = block((60.0, 60.0, 90.0, 70.0), "Tree");
    name.leave_out(LeftOutReason::Margin);
    let caption = block((100.0, 300.0, 250.0, 310.0), "Figure 3: Steps");
    let drawing = (100.0, 50.0, 500.0, 290.0);

    assert_eq!(
        figures(vec![name, caption], drawn(&[drawing])),
        [(57.0, 47.0, 503.0, 293.0)]
    );
}

#[test]
fn a_sentence_in_small_letters_belongs_to_the_drawing() {
    let mut note = block((120.0, 250.0, 480.0, 256.0), PROSE);
    note.lines[0].spans[0].size = 6.0;
    let page = vec![
        block((100.0, 60.0, 500.0, 100.0), PROSE),
        note,
        block((100.0, 300.0, 250.0, 310.0), "Figure 5: Layers"),
    ];

    assert_eq!(
        figures(page, drawn(&[(100.0, 120.0, 500.0, 290.0)])),
        [(97.0, 117.0, 503.0, 293.0)]
    );
}

#[test]
fn sentences_in_the_frame_of_a_figure_belong_to_it() {
    let page = vec![
        block((110.0, 120.0, 490.0, 160.0), PROSE),
        block((100.0, 300.0, 250.0, 310.0), "Figure 13: Two tasks"),
    ];
    let frame = (100.0, 100.0, 500.0, 290.0);

    assert_eq!(figures(page, drawn(&[frame])), [(97.0, 97.0, 503.0, 293.0)]);
}

#[test]
fn a_line_that_goes_on_with_the_name_of_a_figure_is_no_caption() {
    let line = |bbox: Bbox, text: &str| block(bbox, text).lines.remove(0);
    let paragraph = StructuredBlockRecord {
        lines: vec![
            line((100.0, 100.0, 500.0, 110.0), PROSE),
            line((100.0, 112.0, 160.0, 122.0), "Figure 1-1."),
        ],
        ..block((100.0, 100.0, 500.0, 122.0), PROSE)
    };

    let plot = (100.0, 135.0, 500.0, 200.0);
    assert!(figures(vec![paragraph], drawn(&[plot])).is_empty());
}

#[test]
fn a_list_of_figures_names_no_drawing() {
    let entries = (0..4).map(|at| {
        let top = 200.0 + 15.0 * f64::from(at);
        block(
            (100.0, top, 400.0, top + 10.0),
            &format!("Figure 1-{at}. A name"),
        )
    });
    let ornament = (100.0, 100.0, 400.0, 190.0);

    assert!(figures(entries.collect(), drawn(&[ornament])).is_empty());
}

#[test]
fn the_other_column_keeps_its_own_drawing() {
    let page = vec![
        block((40.0, 60.0, 290.0, 100.0), PROSE),
        block((60.0, 300.0, 270.0, 310.0), "Figure 1: Left"),
        block((330.0, 300.0, 540.0, 310.0), "Figure 2: Right"),
    ];
    let (left, right) = ((60.0, 150.0, 280.0, 290.0), (320.0, 150.0, 540.0, 290.0));

    assert_eq!(figures(page, drawn(&[left, right])).len(), 2);
}

#[test]
fn text_between_two_rules_is_no_drawing() {
    let page = vec![
        block((100.0, 110.0, 200.0, 180.0), "return x;"),
        block((100.0, 190.0, 250.0, 200.0), "Figure 1.3 A listing"),
    ];
    let rules = [(100.0, 100.0, 500.0, 100.5), (100.0, 185.0, 500.0, 185.5)];

    assert!(figures(page, drawn(&rules)).is_empty());
}

#[test]
fn a_framed_picture_is_copied_and_one_with_an_arrow_on_it_is_cut() {
    let page = || {
        vec![block(
            (100.0, 300.0, 250.0, 310.0),
            "Figure 2-1. The window",
        )]
    };
    let picture = (100.0, 100.0, 400.0, 280.0);
    let with = |marks: &[Bbox]| PageSignals {
        images: vec![PlacedImage {
            object: (1, 0),
            bbox: picture,
            upright: true,
        }],
        ..drawn(marks)
    };
    let frame = (99.0, 99.0, 401.0, 281.0);
    let arrow = (150.0, 150.0, 200.0, 180.0);

    assert!(figures(page(), with(&[picture, frame])).is_empty());
    assert!(figures(page(), with(&[picture, SHEET])).is_empty());
    assert_eq!(figures(page(), with(&[picture, arrow])).len(), 1);
}
