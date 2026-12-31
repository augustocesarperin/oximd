use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use oximd_core::{Bbox, Mark, MarkKind, PageSignals, PlacedImage, bbox_contains, bbox_union};

use super::{Label, Surroundings, overlap, with_margin};

const REACH: f64 = 14.0;
const MIN_WIDTH: f64 = 100.0;
const MIN_HEIGHT: f64 = 50.0;
const MIN_PARTS: usize = 3;
const MIN_PICTURE: f64 = 12.0;
const MIN_LABELS: usize = 2;
const PAGES_WITH_FURNITURE: usize = 3;
const MIN_TIMES_A_PAGE_OF_A_PART: usize = 2;

type Place = [i64; 4];

fn place((left, top, right, bottom): Bbox) -> Place {
    [left, top, right, bottom].map(|side| side.round() as i64)
}

pub(super) fn furniture(signals: &[PageSignals]) -> HashSet<Place> {
    let places = |signal: &PageSignals| signal.marks.iter().map(|mark| place(mark.bbox)).collect();
    let objects = |signal: &PageSignals| signal.images.iter().map(|image| image.object).collect();
    let pictures = || signals.iter().flat_map(|signal| &signal.images);
    let times = count(pictures().map(|image| image.object));
    let pages = count_pages(signals, objects);
    let is_furniture = |image: &&PlacedImage| {
        let pages = pages[&image.object];
        pages >= PAGES_WITH_FURNITURE && times[&image.object] < MIN_TIMES_A_PAGE_OF_A_PART * pages
    };
    let repeated_marks = count_pages(signals, places)
        .into_iter()
        .filter(|&(_, pages)| pages >= PAGES_WITH_FURNITURE)
        .map(|(place, _)| place);
    let repeated_pictures = pictures()
        .filter(is_furniture)
        .map(|image| place(image.bbox));
    repeated_marks.chain(repeated_pictures).collect()
}

fn count_pages<T: Eq + Hash>(
    signals: &[PageSignals],
    shown_on: impl Fn(&PageSignals) -> HashSet<T>,
) -> HashMap<T, usize> {
    count(signals.iter().flat_map(shown_on))
}

fn count<T: Eq + Hash>(items: impl Iterator<Item = T>) -> HashMap<T, usize> {
    let mut times = HashMap::new();
    for item in items {
        *times.entry(item).or_default() += 1;
    }
    times
}

pub(super) fn find(around: &Surroundings, marks: &[Mark], furniture: &HashSet<Place>) -> Vec<Bbox> {
    let (small_print, labels): (Vec<&Label>, Vec<&Label>) =
        around.labels.iter().partition(|label| label.is_prose);
    let small_print = small_print.into_iter().map(|label| label.bbox);
    let text: Vec<Bbox> = around.text.iter().copied().chain(small_print).collect();
    let holds_text = |bbox: Bbox| text.iter().any(|&text| bbox_contains(bbox, text));
    let marks: Vec<Mark> = marks
        .iter()
        .copied()
        .filter(|mark| !furniture.contains(&place(mark.bbox)) && !holds_text(mark.bbox))
        .collect();
    if marks.iter().all(|mark| mark.kind == MarkKind::Straight) {
        return Vec::new();
    }
    let labels = labels.into_iter().map(|label| label.bbox);
    let boxes: Vec<Bbox> = marks.iter().map(|mark| mark.bbox).chain(labels).collect();
    let mut group_of: Vec<usize> = (0..boxes.len()).collect();
    for mark in 0..marks.len() {
        for other in mark + 1..boxes.len() {
            if are_close(boxes[mark], boxes[other]) {
                let (a, b) = (root(&mut group_of, mark), root(&mut group_of, other));
                group_of[a.max(b)] = a.min(b);
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for part in 0..boxes.len() {
        groups
            .entry(root(&mut group_of, part))
            .or_default()
            .push(part);
    }
    let mut figures: Vec<Bbox> = groups
        .into_values()
        .filter_map(|parts| {
            let figure = parts.iter().map(|&part| boxes[part]).reduce(bbox_union)?;
            let (width, height) = (figure.2 - figure.0, figure.3 - figure.1);
            let spans_the_width = |b: Bbox| 2.0 * (b.2 - b.0) >= width;
            let spans_the_height = |b: Bbox| 2.0 * (b.3 - b.1) >= height;
            let (drawn, labels): (Vec<usize>, Vec<usize>) =
                parts.into_iter().partition(|&part| part < marks.len());
            let holds_words = |b: Bbox| labels.iter().any(|&label| overlap(boxes[label], b));
            let drawn: Vec<Bbox> = drawn
                .into_iter()
                .map(|part| marks[part])
                .filter(|mark| match mark.kind {
                    MarkKind::Straight => false,
                    MarkKind::Oblique => true,
                    MarkKind::Picture => {
                        let (left, top, right, bottom) = mark.bbox;
                        (right - left).min(bottom - top) >= MIN_PICTURE
                            && !spans_the_width(mark.bbox)
                            && !spans_the_height(mark.bbox)
                            && !holds_words(mark.bbox)
                    }
                })
                .map(|mark| mark.bbox)
                .collect();
            let whole = drawn.iter().copied().reduce(bbox_union)?;
            let is_a_drawing = if drawn.len() < MIN_PARTS {
                spans_the_width(whole) && spans_the_height(whole)
            } else {
                spans_the_width(whole) || spans_the_height(whole)
            };
            let is_clear_of_text = !text.iter().any(|&text| overlap(text, figure));
            (width >= MIN_WIDTH
                && height >= MIN_HEIGHT
                && labels.len() >= MIN_LABELS
                && is_a_drawing
                && is_clear_of_text)
                .then_some(with_margin(figure))
        })
        .collect();
    figures.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
    figures
}

fn root(group_of: &mut [usize], mut part: usize) -> usize {
    while group_of[part] != part {
        group_of[part] = group_of[group_of[part]];
        part = group_of[part];
    }
    part
}

fn are_close(a: Bbox, b: Bbox) -> bool {
    a.0 - b.2 < REACH && b.0 - a.2 < REACH && a.1 - b.3 < REACH && b.1 - a.3 < REACH
}

#[cfg(test)]
mod tests {
    use super::*;

    use oximd_core::{LeftOutReason, StructuredBlockRecord};

    use crate::pipeline::figures::drawn_figures::Drawings;
    use crate::pipeline::figures::drawn_figures::tests::block;

    const PROSE: &str = "The figure shows how the parts of the program talk to each other";

    fn page(boxes: &[Bbox], arrows: &[Bbox]) -> PageSignals {
        let mark = |kind| move |&bbox: &Bbox| Mark { bbox, kind };
        PageSignals {
            sheet: Some((0.0, 0.0, 600.0, 800.0)),
            marks: boxes
                .iter()
                .map(mark(MarkKind::Straight))
                .chain(arrows.iter().map(mark(MarkKind::Oblique)))
                .collect(),
            ..Default::default()
        }
    }

    fn figures(text: Vec<StructuredBlockRecord>, signal: PageSignals) -> Vec<Bbox> {
        let mut signals = [signal];
        Drawings::find(&[text], &signals).cut_from_pages(&mut signals);
        let [signal] = signals;
        signal.composite_figures
    }

    #[test]
    fn boxes_joined_by_arrows_are_a_drawing_also_without_a_caption() {
        let text = vec![
            block((100.0, 60.0, 500.0, 100.0), PROSE),
            block((110.0, 150.0, 150.0, 160.0), "Client"),
            block((310.0, 150.0, 350.0, 160.0), "Server"),
            block((100.0, 260.0, 500.0, 300.0), PROSE),
        ];
        let boxes = [(100.0, 140.0, 200.0, 200.0), (300.0, 140.0, 400.0, 200.0)];
        let arrow = |top: f64| (200.0, top, 300.0, top + 6.0);

        assert_eq!(
            figures(text, page(&boxes, &[150.0, 165.0, 180.0].map(arrow))),
            [(97.0, 137.0, 403.0, 203.0)]
        );
    }

    #[test]
    fn an_address_printed_on_every_page_does_not_hide_the_drawing_under_it() {
        let mut address = block((210.0, 186.0, 290.0, 196.0), "www.example.com");
        address.leave_out(LeftOutReason::RepeatedLine);
        let text = vec![
            block((100.0, 60.0, 500.0, 100.0), PROSE),
            block((110.0, 150.0, 150.0, 160.0), "Client"),
            block((310.0, 150.0, 350.0, 160.0), "Server"),
            address,
        ];
        let boxes = [(100.0, 140.0, 200.0, 200.0), (300.0, 140.0, 400.0, 200.0)];
        let arrow = |top: f64| (200.0, top, 300.0, top + 6.0);

        assert_eq!(
            figures(text, page(&boxes, &[150.0, 165.0, 180.0].map(arrow))),
            [(97.0, 137.0, 403.0, 203.0)]
        );
    }

    #[test]
    fn a_box_of_code_with_an_icon_is_no_drawing() {
        let code = (0..5)
            .map(|line| 110.0 + 12.0 * f64::from(line))
            .map(|top| block((110.0, top, 220.0, top + 10.0), "let x = 1;"))
            .collect();
        let icon = [0.0, 4.0, 8.0].map(|left| (480.0 + left, 105.0, 484.0 + left, 109.0));

        assert!(figures(code, page(&[(100.0, 100.0, 500.0, 180.0)], &icon)).is_empty());
    }

    fn drawing_with_a_picture_of_every_page(at: &[Bbox]) -> Vec<Bbox> {
        let pages = [0.0, 30.0, 60.0].map(|drop| {
            let lower = |b: Bbox| (b.0, b.1 + drop, b.2, b.3 + drop);
            let boxes = [(100.0, 140.0, 200.0, 200.0), (300.0, 140.0, 400.0, 200.0)];
            let arrows = [150.0, 165.0, 180.0].map(|top| (200.0, top, 300.0, top + 6.0));
            let mut signal = page(&boxes.map(lower), &arrows.map(lower));
            for bbox in at.iter().copied().map(lower) {
                signal.marks.push(Mark {
                    bbox,
                    kind: MarkKind::Picture,
                });
                signal.images.push(PlacedImage {
                    object: (7, 0),
                    bbox,
                    upright: true,
                });
            }
            let text = vec![
                block(lower((110.0, 150.0, 150.0, 160.0)), "Client"),
                block(lower((310.0, 150.0, 350.0, 160.0)), "Server"),
            ];
            (text, signal)
        });
        let (text, mut signals): (Vec<_>, Vec<_>) = pages.into_iter().unzip();
        Drawings::find(&text, &signals).cut_from_pages(&mut signals);
        signals.swap_remove(0).composite_figures
    }

    #[test]
    fn a_picture_shown_again_and_again_on_a_page_is_a_part_of_its_drawing() {
        let screens = [(140.0, 110.0, 160.0, 130.0), (340.0, 110.0, 360.0, 130.0)];
        assert_eq!(
            drawing_with_a_picture_of_every_page(&screens),
            [(97.0, 107.0, 403.0, 203.0)]
        );
    }

    #[test]
    fn a_picture_shown_once_on_each_page_is_no_part_of_the_drawing_under_it() {
        assert_eq!(
            drawing_with_a_picture_of_every_page(&[(140.0, 110.0, 160.0, 130.0)]),
            [(97.0, 137.0, 403.0, 203.0)]
        );
    }

    #[test]
    fn what_every_page_repeats_is_no_drawing() {
        let banner = (0.0, 0.0, 600.0, 60.0);
        let text = || {
            vec![
                block((20.0, 20.0, 80.0, 30.0), "Chapter 3"),
                block((500.0, 20.0, 540.0, 30.0), "Threads"),
            ]
        };
        let mut signals = [(); 3].map(|()| page(&[], &[banner]));

        Drawings::find(&[text(), text(), text()], &signals).cut_from_pages(&mut signals);

        assert!(
            signals
                .iter()
                .all(|signal| signal.composite_figures.is_empty())
        );
    }
}
