use oximd_core::{
    Bbox, LeftOutLine, LeftOutReason, StructuredBlockRecord, StructuredDocumentRecord,
    StructuredLineRecord, StructuredPageRecord, is_bullet_glyph, median,
};
use oximd_markdown::is_footer_noise;
use std::collections::HashMap;

const SKIPPED_FRONT_PAGES: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransformOptions {
    pub wide_edge_bands: bool,
    pub remove_running_edges: bool,
}

impl TransformOptions {
    fn edge_bands(&self) -> (f64, f64) {
        if self.wide_edge_bands {
            (0.14, 0.12)
        } else {
            (0.08, 0.08)
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TransformedDocument {
    pub pages: StructuredDocumentRecord,
    pub header: Option<String>,
    pub footer: Option<String>,
    pub left_out: Vec<LeftOutLine>,
}

pub fn transform_document(
    pages: &[StructuredPageRecord],
    options: &TransformOptions,
) -> TransformedDocument {
    transform_owned(pages.to_vec(), options)
}

pub fn transform_owned(
    mut pages: StructuredDocumentRecord,
    options: &TransformOptions,
) -> TransformedDocument {
    let edge = |top| {
        if !options.remove_running_edges {
            return None;
        }
        repeated_edge(
            pages
                .iter()
                .enumerate()
                .skip(SKIPPED_FRONT_PAGES)
                .filter_map(|(index, page)| {
                    let line = if top {
                        page.first()?.lines.first()?
                    } else {
                        page.last()?.lines.last()?
                    };
                    Some((index, line.text.trim()))
                }),
        )
    };
    let header = edge(true);
    let footer = edge(false);
    let (top_ratio, bottom_ratio) = options.edge_bands();
    let mut left_out = Vec::new();
    for (number, page) in pages.iter_mut().enumerate() {
        let span = vertical_span(page);
        let last = page.len().saturating_sub(1);
        for (index, block) in page.iter_mut().enumerate() {
            if block.table_grid.is_some()
                || block.lines.is_empty()
                || block
                    .semantic_role
                    .as_deref()
                    .is_some_and(|role| role == "code" || role.starts_with("heading:"))
            {
                continue;
            }
            let before = block.lines.len();
            if options.remove_running_edges
                && (index == 0 || index == last)
                && in_edge_band(block.bbox, span, top_ratio, bottom_ratio)
            {
                let lines = &mut block.lines;
                let mut leave_out = |line: StructuredLineRecord, reason| {
                    left_out.push(LeftOutLine {
                        page: number + 1,
                        text: line.text.trim().to_string(),
                        reason,
                    });
                };
                let closes_entry = before > 1
                    && lines[before - 2].text.trim_end().ends_with(',')
                    && oximd_core::is_page_reference_list(lines[before - 1].text.trim());
                if index == last
                    && !closes_entry
                    && let Some(reason) = edge_reason(&lines[before - 1], number, footer.as_ref())
                {
                    leave_out(lines.remove(before - 1), reason);
                }
                let opens_the_page = lines.first().filter(|_| index == 0);
                if let Some(reason) =
                    opens_the_page.and_then(|line| edge_reason(line, number, header.as_ref()))
                {
                    leave_out(lines.remove(0), reason);
                }
            }
            join_bullets(&mut block.lines);
            if block.lines.len() != before {
                refresh_text(block);
            }
        }
        page.retain(|block| {
            !block.text.is_empty() || !block.lines.is_empty() || block.table_grid.is_some()
        });
    }
    TransformedDocument {
        pages,
        header: header.map(|edge| edge.sample),
        footer: footer.map(|edge| edge.sample),
        left_out,
    }
}

fn edge_reason(
    line: &StructuredLineRecord,
    page: usize,
    edge: Option<&RunningEdge>,
) -> Option<LeftOutReason> {
    let text = line.text.trim();
    if line
        .spans
        .iter()
        .any(|span| span.is_monospace || span.is_math)
    {
        return None;
    }
    if is_footer_noise(text) {
        return Some(LeftOutReason::PageNumber);
    }
    edge.is_some_and(|edge| edge.key == edge_key(text, page))
        .then_some(LeftOutReason::RepeatedLine)
}

fn join_bullets(lines: &mut Vec<StructuredLineRecord>) {
    if lines.len() < 2 {
        return;
    }
    let mut marker: Option<char> = None;
    let mut remaining = lines.len();
    lines.retain_mut(|line| {
        remaining -= 1;
        if let Some(prefix) = marker.take() {
            line.text = format!("{prefix} {}", line.text.trim_start());
            if let Some(first) = line.spans.first_mut() {
                first.text = format!("{prefix} {}", first.text.trim_start());
            }
        } else if remaining > 0 && is_bullet_marker(line.text.trim()) {
            marker = line.text.trim().chars().next();
            return false;
        }
        true
    });
}

fn is_bullet_marker(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|ch| {
        is_bullet_glyph(ch) || matches!(ch, '\u{b7}' | '-' | '\u{2014}' | '\u{2013}')
    }) && chars.next().is_none()
}

fn refresh_text(block: &mut StructuredBlockRecord) {
    block.raw_lines = block
        .lines
        .iter()
        .map(|line| line.text.trim().to_owned())
        .collect();
    block.text = block.raw_lines.join("\n");
    block.line_sizes = block
        .lines
        .iter()
        .map(|line| {
            median(
                line.spans
                    .iter()
                    .filter(|span| span.size > 0.0 && !span.text.trim().is_empty())
                    .map(|span| span.size),
            )
            .unwrap_or(0.0)
        })
        .collect();
}

fn vertical_span(page: &[StructuredBlockRecord]) -> Option<(f64, f64)> {
    let (top, bottom) = page.iter().filter_map(|block| block.bbox).fold(
        (f64::INFINITY, f64::NEG_INFINITY),
        |(top, bottom), (_, y0, _, y1)| (top.min(y0), bottom.max(y1)),
    );
    (top.is_finite() && bottom.is_finite()).then_some((top, bottom))
}

fn in_edge_band(
    bbox: Option<Bbox>,
    page_span: Option<(f64, f64)>,
    top_ratio: f64,
    bottom_ratio: f64,
) -> bool {
    let (Some((_, block_top, _, block_bottom)), Some((page_top, page_bottom))) = (bbox, page_span)
    else {
        return false;
    };
    let height = page_bottom - page_top;
    if height <= 1e-6 {
        return false;
    }
    block_top <= page_top + height * top_ratio
        || block_bottom >= page_bottom - height * bottom_ratio
}

struct RunningEdge {
    key: String,
    sample: String,
}

fn edge_key(text: &str, page: usize) -> String {
    let mut parts: Vec<_> = text.split_whitespace().collect();
    let number = |s: &str| (s.len() <= 4).then(|| s.parse::<u32>().ok()).flatten();
    if let Some(n) = parts.last().and_then(|s| number(s)) {
        parts.pop();
        format!("{} #{}", parts.join(" "), i64::from(n) - page as i64)
    } else if let Some(n) = parts.first().and_then(|s| number(s)) {
        format!("#{} {}", i64::from(n) - page as i64, parts[1..].join(" "))
    } else {
        parts.join(" ")
    }
}

fn repeated_edge<'a>(lines: impl Iterator<Item = (usize, &'a str)>) -> Option<RunningEdge> {
    #[derive(Default)]
    struct Sightings<'a> {
        sample: &'a str,
        first: usize,
        last: usize,
        count: usize,
        run: usize,
        longest: usize,
    }
    let mut groups = HashMap::new();
    let mut total = 0;
    for (page, line) in lines {
        if !line.chars().any(char::is_alphabetic) {
            continue;
        }
        total += 1;
        let seen = groups
            .entry(edge_key(line, page))
            .or_insert_with(|| Sightings {
                sample: line,
                first: page,
                ..Default::default()
            });
        seen.count += 1;
        seen.run = if page == seen.last + 1 {
            seen.run + 1
        } else {
            1
        };
        seen.last = page;
        seen.longest = seen.longest.max(seen.run);
    }
    groups
        .into_iter()
        .filter(|(_, s)| s.count >= 3 && (s.count * 5 >= total || s.longest >= 3))
        .max_by_key(|(_, s)| {
            (
                s.count,
                s.longest,
                s.sample.len(),
                std::cmp::Reverse(s.first),
            )
        })
        .map(|(key, seen)| RunningEdge {
            key,
            sample: seen.sample.to_owned(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_core::StructuredSpanRecord;

    fn edge_of(lines: &[String]) -> Option<String> {
        repeated_edge(lines.iter().enumerate().map(|(i, line)| (i, line.as_str())))
            .map(|edge| edge.sample)
    }

    fn span(text: &str, size: f64) -> StructuredSpanRecord {
        StructuredSpanRecord {
            text: text.to_string(),
            size,
            bold: false,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: None,
        }
    }

    fn line(spans: Vec<StructuredSpanRecord>) -> StructuredLineRecord {
        StructuredLineRecord {
            text: spans
                .iter()
                .map(|span| span.text.as_str())
                .collect::<String>()
                .trim()
                .to_string(),
            spans,
            math_kind: None,
            math_tex: None,
        }
    }

    fn block(lines: Vec<StructuredLineRecord>, bbox: Option<Bbox>) -> StructuredBlockRecord {
        StructuredBlockRecord {
            index: 0,
            text: lines
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            raw_lines: lines.iter().map(|line| line.text.clone()).collect(),
            line_sizes: vec![11.0; lines.len()],
            lines,
            bbox,
            ..Default::default()
        }
    }

    const PLAIN: TransformOptions = TransformOptions {
        wide_edge_bands: false,
        remove_running_edges: false,
    };

    #[test]
    fn repeated_edges_cluster_lines_that_differ_by_page_number() {
        let candidates = [
            "Report Header 1",
            "Report Header 2",
            "Report Header 3",
            "Introduction",
        ]
        .map(str::to_string);
        assert_eq!(edge_of(&candidates).as_deref(), Some("Report Header 1"));
    }

    #[test]
    fn a_closing_brace_that_ends_many_pages_is_not_a_running_edge() {
        let candidates = ["}", "}", "}", "}", "Notes 41"].map(str::to_string);

        let edges = edge_of(&candidates);

        assert!(!edges.iter().any(|edge| edge == "}"), "{edges:?}");
    }

    #[test]
    fn equally_repeated_edges_rank_by_first_appearance() {
        let candidates: Vec<String> = (0..6)
            .map(|page| {
                if page % 2 == 0 {
                    "Chapter Alpha"
                } else {
                    "Chapter Omega"
                }
                .to_string()
            })
            .collect();
        for _ in 0..8 {
            assert_eq!(edge_of(&candidates).unwrap(), "Chapter Alpha");
        }
    }

    #[test]
    fn changing_a_measurement_does_not_make_it_a_page_number() {
        assert_ne!(
            edge_key("Rainfall 145 mm", 1),
            edge_key("Rainfall 146 mm", 2)
        );
        assert_ne!(edge_key("Total 15", 1), edge_key("Total 35", 2));
        assert_eq!(
            edge_key("Report Header 1", 1),
            edge_key("Report Header 2", 2)
        );
    }

    #[test]
    fn the_same_words_in_the_middle_are_not_a_running_head() {
        let pages = (0..10)
            .map(|index| {
                vec![
                    block(
                        vec![line(vec![span("Field results", 9.)])],
                        Some((0., 0., 100., 10.)),
                    ),
                    block(
                        vec![line(vec![span("Field results", 12.)])],
                        Some((0., 120., 100., 132.)),
                    ),
                    block(
                        vec![line(vec![span(BODIES[index], 11.)])],
                        Some((0., 200., 100., 400.)),
                    ),
                ]
            })
            .collect();
        let doc = transform_owned(
            pages,
            &TransformOptions {
                remove_running_edges: true,
                ..PLAIN
            },
        );
        assert!(
            doc.pages
                .iter()
                .all(|p| p.len() == 2 && p[0].text == "Field results")
        );
    }

    #[test]
    fn a_lone_bullet_line_joins_the_item_after_it() {
        let page = vec![block(
            vec![line(vec![span("•", 11.0)]), line(vec![span("Item", 11.0)])],
            None,
        )];
        let document = transform_document(&[page], &PLAIN);
        assert_eq!(document.pages[0][0].lines[0].text, "• Item");
        assert_eq!(document.pages[0][0].text, "• Item");
    }

    #[test]
    fn an_untouched_block_is_returned_as_is() {
        let mut source = block(
            vec![
                line(vec![span("Alpha", 11.0)]),
                line(vec![span("Beta", 11.0)]),
            ],
            None,
        );
        source.text = "kept verbatim".to_string();
        let document = transform_document(&[vec![source.clone()]], &PLAIN);
        assert_eq!(document.pages[0][0], source);
    }

    #[test]
    fn a_page_number_that_ends_an_index_entry_at_the_page_edge_is_kept() {
        let page = vec![
            block(
                vec![
                    line(vec![span("classmethod vs. staticmethod decorators,", 9.0)]),
                    line(vec![span("252", 9.0)]),
                ],
                Some((260.0, 72.0, 430.0, 92.0)),
            ),
            block(
                vec![line(vec![span("formatted displays, 253", 9.0)])],
                Some((260.0, 95.0, 430.0, 400.0)),
            ),
            block(
                vec![line(vec![span("Index", 9.0)]), line(vec![span("763", 9.0)])],
                Some((260.0, 760.0, 430.0, 780.0)),
            ),
        ];
        let texts: Vec<String> = transform_document(
            &[page],
            &TransformOptions {
                remove_running_edges: true,
                ..PLAIN
            },
        )
        .pages[0]
            .iter()
            .map(|block| block.text.clone())
            .collect();
        assert_eq!(
            texts,
            vec![
                "classmethod vs. staticmethod decorators,\n252",
                "formatted displays, 253",
                "Index"
            ]
        );
    }

    #[test]
    fn a_large_initial_letter_stays_in_its_line() {
        let page = vec![block(
            vec![line(vec![span("T", 30.0), span("he story begins", 10.0)])],
            None,
        )];
        assert_eq!(
            transform_document(&[page], &PLAIN).pages[0][0].text,
            "The story begins"
        );
    }

    const BODIES: [&str; 10] = [
        "Rivers carve valleys over long ages.",
        "Markets open before the morning bell.",
        "Compilers translate source into machine code.",
        "Gardens need water during dry summers.",
        "Pilots check instruments before takeoff.",
        "Bakers knead dough until it turns smooth.",
        "Engineers measure loads on every beam.",
        "Painters mix colors on a wooden palette.",
        "Sailors read the wind from the clouds.",
        "Teachers grade essays late into the night.",
    ];

    #[test]
    fn running_headers_are_removed_from_body_pages() {
        let pages: Vec<StructuredPageRecord> = (0..10)
            .map(|page| {
                vec![
                    block(
                        vec![line(vec![span(&format!("Running Title {page}"), 9.0)])],
                        Some((0.0, 0.0, 100.0, 10.0)),
                    ),
                    block(
                        vec![line(vec![span(BODIES[page], 11.0)])],
                        Some((0.0, 20.0, 100.0, 400.0)),
                    ),
                ]
            })
            .collect();
        let options = TransformOptions {
            remove_running_edges: true,
            ..PLAIN
        };
        let document = transform_document(&pages, &options);
        assert_eq!(document.header.as_deref(), Some("Running Title 4"));
        assert!(document.pages.iter().all(|page| page.len() == 1));
        assert_eq!(document.pages[7][0].text, BODIES[7]);
    }
}
