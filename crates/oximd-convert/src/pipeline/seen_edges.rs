use std::sync::OnceLock;

use oximd_core::{Bbox, BlockRole, PageSignals, StructuredBlockRecord};
use oximd_document::PageImages;
use oximd_ocr::{EdgeFinder, LineBox};
use oximd_pdf::{page_body_size, reads_as_a_sentence};

use crate::extraction::ocr::on_threads;

const IMAGE_SIDE: f32 = 1024.0;
const EDGE_BAND_SHARE: f64 = 0.15;
const SHAPE_TOLERANCE: f64 = 0.02;
const ANY_DPI: f32 = 72.0;
pub(crate) const SHORT_DOCUMENT_PAGES: usize = 20;
const TITLE_MIN_SIZE: f64 = 1.2;

/// Marks as page edges the blocks a layout model sees as running titles or page numbers, where
/// no other text stands between them and the top or bottom of the page. Only short documents are
/// looked at, as in longer ones the furniture rules see the edges repeat, and of them only the
/// pages with a block standing so. Sentences, captions and the title atop the first page stay.
pub(super) fn mark_edges_seen_on_pages(
    input_pdf: &str,
    pdf_password: Option<&str>,
    pages: &mut [Vec<StructuredBlockRecord>],
    signals: &[PageSignals],
) {
    if pages.len() > SHORT_DOCUMENT_PAGES {
        return;
    }
    let wanted = pages_to_inspect(pages, signals);
    if wanted.is_empty() {
        return;
    }
    let Some(finder) = edge_finder() else {
        return;
    };
    let Ok(images) = PageImages::open(input_pdf, pdf_password, ANY_DPI) else {
        return;
    };
    let seen = on_threads(&wanted, |&(at, sheet)| {
        let image = images.image_within(at, IMAGE_SIDE).ok()?;
        let edges = finder.find(&image.pixels).ok()?;
        let edges = edges_on_sheet(&edges, image.pixels.dimensions(), sheet)?;
        Some((at, edges, sheet))
    });
    for (at, edges, sheet) in seen.into_iter().flatten() {
        mark_edges_seen(&mut pages[at], &edges, sheet, at == 0);
    }
}

pub(crate) fn mark_edges_seen_on_picture(
    page: &mut [StructuredBlockRecord],
    edges: &[LineBox],
    dimensions: (u32, u32),
    sheet: Bbox,
    is_first: bool,
) {
    if let Some(edges) = edges_on_sheet(edges, dimensions, sheet) {
        mark_edges_seen(page, &edges, sheet, is_first);
    }
}

fn edge_finder() -> Option<&'static EdgeFinder> {
    static FINDER: OnceLock<Option<EdgeFinder>> = OnceLock::new();
    FINDER.get_or_init(|| EdgeFinder::built_in().ok()).as_ref()
}

fn edges_on_sheet(
    edges: &[LineBox],
    (width, height): (u32, u32),
    sheet: Bbox,
) -> Option<Vec<Bbox>> {
    let (sheet_width, sheet_height) = (sheet.2 - sheet.0, sheet.3 - sheet.1);
    let (width, height) = (f64::from(width), f64::from(height));
    if sheet_width <= 0.0 || sheet_height <= 0.0 || height <= 0.0 {
        return None;
    }
    let shape = (width / height) / (sheet_width / sheet_height);
    if (shape - 1.0).abs() > SHAPE_TOLERANCE {
        return None;
    }
    let across = |x: f32| sheet.0 + f64::from(x) / width * sheet_width;
    let down = |y: f32| sheet.1 + f64::from(y) / height * sheet_height;
    let on_sheet = |edge: &LineBox| {
        let (left, top, right, bottom) = edge.bounds();
        (across(left), down(top), across(right), down(bottom))
    };
    Some(edges.iter().map(on_sheet).collect())
}

fn matching_edges(
    page: &[StructuredBlockRecord],
    sheet: Bbox,
    is_first: bool,
    recognized: impl Fn(&StructuredBlockRecord) -> bool,
) -> Vec<bool> {
    let title = is_first.then(|| title_size(page)).flatten();
    let band = (sheet.3 - sheet.1) * EDGE_BAND_SHARE;
    let is_title = |block: &StructuredBlockRecord| {
        title.is_some_and(|size| block.largest_size() >= size)
            && block.bbox.is_some_and(|bbox| bbox.3 <= sheet.1 + band)
    };
    let seen: Vec<bool> = page
        .iter()
        .map(|block| may_be_an_edge(block) && !is_title(block) && recognized(block))
        .collect();
    (0..page.len())
        .map(|at| seen[at] && stands_at_an_edge(page, at, sheet, &seen))
        .collect()
}

fn mark_edges_seen(
    page: &mut [StructuredBlockRecord],
    edges: &[Bbox],
    sheet: Bbox,
    is_first: bool,
) {
    let marked = matching_edges(page, sheet, is_first, |block| seen_whole(block, edges));
    let is_left = |(block, &marked): (&StructuredBlockRecord, &bool)| is_text(block) && !marked;
    if is_first && !page.iter().zip(&marked).any(is_left) {
        return;
    }
    for (block, mark) in page.iter_mut().zip(marked) {
        if mark {
            block.role = Some(BlockRole::PageEdge);
        }
    }
}

/// Skip rendering a page when every potential edge is entirely within
/// the reach of non-removable text on enough pages. Even a perfect match
/// there would be restored by settle_page_edges and cannot change the
/// margin decision on another page.
fn pages_to_inspect(
    pages: &[Vec<StructuredBlockRecord>],
    signals: &[PageSignals],
) -> Vec<(usize, Bbox)> {
    let mut frames = Vec::new();
    let mut candidates = Vec::new();
    for (at, page) in pages.iter().enumerate() {
        let Some(sheet) = signals.get(at).and_then(|s| s.sheet) else {
            continue;
        };
        let possible = matching_edges(page, sheet, at == 0, |_| true);
        let mut edges = Vec::new();
        let mut top = f64::MAX;
        let mut bottom = f64::MIN;
        for (block, possible) in page.iter().zip(possible) {
            let Some(bbox) = block.bbox else { continue };
            if possible {
                edges.push(bbox);
            } else if block.role.is_none() {
                top = top.min(bbox.1);
                bottom = bottom.max(bbox.3);
            }
        }
        frames.push((top, bottom));
        if !edges.is_empty() {
            candidates.push((at, sheet, edges));
        }
    }
    let exceptions = pages.len() / super::page_furniture::PAGES_PER_FRAME_EXCEPTION;
    let in_margin = |&(_, top, _, bottom): &Bbox| {
        frames
            .iter()
            .filter(|&&(first, last)| first <= top && bottom <= last)
            .count()
            <= exceptions
    };
    candidates
        .into_iter()
        .filter(|(_, _, edges)| edges.iter().any(in_margin))
        .map(|(at, sheet, _)| (at, sheet))
        .collect()
}

fn may_be_an_edge(block: &StructuredBlockRecord) -> bool {
    let text = block.text.trim_end();
    is_text(block)
        && block.table_grid.is_none()
        && !runs_as_a_sentence(text)
        && !is_a_numbered_note(text)
        && !oximd_core::opens_a_caption(text)
}

fn is_a_numbered_note(text: &str) -> bool {
    text.starts_with(|first: char| first.is_ascii_digit()) && text.ends_with('.')
}

fn runs_as_a_sentence(text: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    let small = words
        .iter()
        .filter(|word| word.chars().next().is_some_and(char::is_lowercase))
        .count();
    reads_as_a_sentence(text) && small * 2 >= words.len()
}

fn title_size(page: &[StructuredBlockRecord]) -> Option<f64> {
    let largest = page
        .iter()
        .map(StructuredBlockRecord::largest_size)
        .fold(0.0, f64::max);
    (largest >= page_body_size(page)? * TITLE_MIN_SIZE).then_some(largest)
}

fn is_text(block: &StructuredBlockRecord) -> bool {
    block.role.is_none() && !block.text.trim().is_empty()
}

fn stands_at_an_edge(
    page: &[StructuredBlockRecord],
    at: usize,
    sheet: Bbox,
    seen: &[bool],
) -> bool {
    let Some(bbox) = page[at].bbox else {
        return false;
    };
    let band = (sheet.3 - sheet.1) * EDGE_BAND_SHARE;
    let text_beyond = |beyond: &dyn Fn(Bbox) -> bool| {
        page.iter().enumerate().any(|(other, block)| {
            other != at && !seen[other] && is_text(block) && block.bbox.is_some_and(beyond)
        })
    };
    let atop = bbox.3 <= sheet.1 + band && !text_beyond(&|other| other.3 <= bbox.1);
    let below = bbox.1 >= sheet.3 - band && !text_beyond(&|other| other.1 >= bbox.3);
    atop || below
}

fn seen_whole(block: &StructuredBlockRecord, edges: &[Bbox]) -> bool {
    let inside = |bbox: Bbox| {
        let (x, y) = ((bbox.0 + bbox.2) / 2.0, (bbox.1 + bbox.3) / 2.0);
        edges
            .iter()
            .any(|edge| (edge.0..=edge.2).contains(&x) && (edge.1..=edge.3).contains(&y))
    };
    let pieces: Vec<Bbox> = block
        .lines
        .iter()
        .flat_map(|line| &line.spans)
        .filter(|span| !span.text.trim().is_empty())
        .filter_map(|span| span.bbox)
        .collect();
    if pieces.is_empty() {
        block.bbox.is_some_and(inside)
    } else {
        pieces.into_iter().all(inside)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_core::{StructuredLineRecord, StructuredSpanRecord};

    const SHEET: Bbox = (0.0, 0.0, 612.0, 792.0);

    fn block(text: &str, bbox: Bbox) -> StructuredBlockRecord {
        StructuredBlockRecord {
            text: text.to_string(),
            raw_lines: vec![text.to_string()],
            bbox: Some(bbox),
            ..Default::default()
        }
    }

    fn roles(page: &[StructuredBlockRecord]) -> Vec<bool> {
        page.iter()
            .map(|block| block.role == Some(BlockRole::PageEdge))
            .collect()
    }

    #[test]
    fn a_running_title_and_a_page_number_seen_at_the_edges_are_page_edges() {
        let mut page = vec![
            block("Notes on Converting Documents", (54.0, 30.0, 172.0, 40.0)),
            block(
                "A converter reads the words a page draws.",
                (54.0, 110.0, 460.0, 700.0),
            ),
            block("27", (299.0, 750.0, 311.0, 761.0)),
        ];
        let edges = [(53.0, 29.0, 173.0, 41.0), (298.0, 749.0, 312.0, 760.0)];

        mark_edges_seen(&mut page, &edges, SHEET, false);

        assert_eq!(roles(&page), [true, false, true]);
    }

    #[test]
    fn what_the_model_sees_only_in_part_or_behind_other_text_stays_text() {
        let mut page = vec![
            block("The Journal of Examples, 2010", (54.0, 20.0, 300.0, 30.0)),
            block("IV. Results", (54.0, 40.0, 200.0, 52.0)),
            block(
                "The first line of a long paragraph and more.",
                (54.0, 60.0, 460.0, 300.0),
            ),
        ];
        let edges = [(53.0, 39.0, 201.0, 53.0), (53.0, 59.0, 461.0, 75.0)];

        mark_edges_seen(&mut page, &edges, SHEET, false);

        assert_eq!(roles(&page), [false, false, false]);
    }

    #[test]
    fn a_running_title_set_in_two_pieces_seen_apart_is_one_page_edge() {
        let piece = |text: &str, bbox: Bbox| StructuredSpanRecord {
            text: text.to_string(),
            size: 10.0,
            bbox: Some(bbox),
            ..Default::default()
        };
        let mut page = vec![
            StructuredBlockRecord {
                lines: vec![StructuredLineRecord {
                    text: "Tate Memoir, 1921-1983 Manuscript Collection No. 117".to_string(),
                    spans: vec![
                        piece("Tate Memoir, 1921-1983", (72.0, 25.0, 210.0, 35.0)),
                        piece("Manuscript Collection No. 117", (445.0, 25.0, 569.0, 35.0)),
                    ],
                    ..Default::default()
                }],
                ..block(
                    "Tate Memoir, 1921-1983 Manuscript Collection No. 117",
                    (72.0, 25.0, 569.0, 35.0),
                )
            },
            block(
                "A converter reads the words a page draws.",
                (72.0, 90.0, 540.0, 700.0),
            ),
        ];
        let edges = [(77.0, 26.0, 217.0, 35.0), (443.0, 26.0, 570.0, 36.0)];

        mark_edges_seen(&mut page, &edges, SHEET, false);

        assert_eq!(roles(&page), [true, false]);
    }

    #[test]
    fn a_sentence_and_the_title_atop_the_first_page_stay_text_however_seen() {
        let sized = |text: &str, bbox: Bbox, size: f64| StructuredBlockRecord {
            line_sizes: vec![size],
            ..block(text, bbox)
        };
        let mut page = vec![
            sized("Operations Review Matrix", (54.0, 37.0, 250.0, 59.0), 18.0),
            sized(
                "Queue Owner ETA Status note alpha-run",
                (54.0, 87.0, 426.0, 600.0),
                10.0,
            ),
            sized(
                "The review closes with a short sentence.",
                (54.0, 717.0, 319.0, 731.0),
                10.0,
            ),
        ];
        let edges = [(53.0, 36.0, 251.0, 60.0), (53.0, 716.0, 320.0, 732.0)];

        mark_edges_seen(&mut page, &edges, SHEET, true);

        assert_eq!(title_size(&page), Some(18.0));
        assert_eq!(roles(&page), [false, false, false]);
    }

    #[test]
    fn the_only_text_of_the_first_page_is_no_page_edge() {
        let line = block("Dummy PDF file", (57.0, 72.0, 200.0, 88.0));
        let edges = [(56.0, 71.0, 201.0, 89.0)];
        let marked = |is_first: bool| {
            let mut page = vec![line.clone()];
            mark_edges_seen(&mut page, &edges, SHEET, is_first);
            roles(&page)
        };

        assert_eq!(marked(true), [false]);
        assert_eq!(marked(false), [true]);
    }

    #[test]
    fn a_numbered_note_at_the_foot_and_a_short_instruction_atop_stay_text_however_seen() {
        let mut page = vec![
            block(
                "Record your observations in Table 13.2.",
                (84.0, 40.0, 260.0, 51.0),
            ),
            block(
                "A converter reads the words a page draws.",
                (57.0, 103.0, 540.0, 690.0),
            ),
            block(
                "6. Compared to 38% in July 2020 and 22% in October 2020.",
                (94.0, 723.0, 400.0, 734.0),
            ),
        ];
        let mut coded_note = vec![block("23 <TwoAFC_rawdata>.", (62.0, 750.0, 300.0, 762.0))];
        let edges = [(50.0, 30.0, 560.0, 60.0), (50.0, 715.0, 560.0, 780.0)];

        mark_edges_seen(&mut page, &edges, SHEET, false);
        mark_edges_seen(&mut coded_note, &edges, SHEET, false);

        assert_eq!(roles(&page), [false, false, false]);
        assert_eq!(roles(&coded_note), [false]);
    }

    #[test]
    fn a_citation_or_an_address_ending_in_a_full_stop_is_no_sentence() {
        assert!(runs_as_a_sentence(
            "The review closes with a short sentence."
        ));
        assert!(!runs_as_a_sentence(
            "Revista Mexicana de Sociología 67, núm. 4 (octubre-diciembre, 2005): 667-702."
        ));
        assert!(!runs_as_a_sentence(
            "BHARATHIDASAN UNIVERSITY TIRUCHIRAPPALI - 620 024."
        ));
    }

    #[test]
    fn only_margins_that_could_change_the_output_need_a_layout_model() {
        let text = || {
            block(
                "A line of ordinary text that cannot be a running head.",
                (70., 88., 530., 698.),
            )
        };
        let page = |top: f64| vec![block("Section Two", (70., top, 160., top + 11.)), text()];
        let mut pages = vec![
            page(23.),
            page(65.),
            vec![block(
                "This is the main text of the other page.",
                (70., 52., 530., 700.),
            )],
        ];
        let candidates = |pages: &[Vec<StructuredBlockRecord>]| {
            let signals = vec![
                PageSignals {
                    sheet: Some(SHEET),
                    ..Default::default()
                };
                pages.len()
            ];
            pages_to_inspect(pages, &signals)
                .into_iter()
                .map(|(at, _)| at)
                .collect::<Vec<_>>()
        };
        assert_eq!(candidates(&pages), [0]);

        pages.resize(10, vec![text()]);
        assert_eq!(candidates(&pages), [0, 1]);
        pages[9] = pages[2].clone();
        assert_eq!(candidates(&pages), [0]);

        pages[0][0].line_sizes = vec![20.];
        pages[0][1].line_sizes = vec![10.];
        assert!(candidates(&pages).is_empty());
    }

    #[test]
    fn a_second_possible_header_does_not_define_the_text_frame() {
        let pages = vec![
            vec![
                block("First part", (70., 36., 300., 47.)),
                block("Second part", (70., 52., 300., 63.)),
                block(
                    "Most of this page is just ordinary prose.",
                    (70., 105., 540., 692.)
                ),
            ];
            3
        ];
        let signals = vec![
            PageSignals {
                sheet: Some(SHEET),
                ..Default::default()
            };
            3
        ];
        assert_eq!(pages_to_inspect(&pages, &signals).len(), 3);
    }

    #[test]
    fn only_a_page_with_a_block_standing_at_an_edge_is_worth_a_look() {
        let body = block(
            "A converter reads the words a page draws.",
            (72.0, 60.0, 540.0, 740.0),
        );
        let number = block("27", (299.0, 750.0, 311.0, 761.0));

        let signal = PageSignals {
            sheet: Some(SHEET),
            ..Default::default()
        };
        assert!(pages_to_inspect(&[vec![body.clone()]], std::slice::from_ref(&signal)).is_empty());
        assert_eq!(
            pages_to_inspect(&[vec![body, number]], &[signal]),
            [(0, SHEET)]
        );
    }

    #[test]
    fn edges_found_on_a_drawing_of_another_shape_are_not_placed_on_the_page() {
        let edges = [LineBox {
            center: (55.0, 15.0),
            along: (1.0, 0.0),
            length: 90.0,
            height: 10.0,
        }];

        assert_eq!(
            edges_on_sheet(&edges, (612, 792), SHEET),
            Some(vec![(10.0, 10.0, 100.0, 20.0)])
        );
        assert_eq!(edges_on_sheet(&edges, (792, 612), SHEET), None);
    }
}
