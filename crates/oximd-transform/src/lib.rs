use std::collections::HashMap;
use std::sync::LazyLock;

use oximd_core::is_bullet_glyph;
use oximd_core::{
    StructuredBlockRecord, StructuredDocumentRecord, StructuredLineRecord, StructuredPageRecord,
    StructuredSpanRecord,
};
use oximd_markdown::is_footer_noise;
use regex::Regex;
use strsim::normalized_levenshtein;

static PAGE_LABEL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:page|p\.)\s*\d+\b").unwrap());
static NUMBER_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\d+\b").unwrap());
static ROMAN_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[ivxlcdm]{1,8}\b").unwrap());

const EDGE_CLUSTER_SIMILARITY: f64 = 0.9;
const EDGE_LINE_SIMILARITY: f64 = 0.93;
const FUZZY_CLUSTER_MAX_CANDIDATES: usize = 400;
const SKIPPED_FRONT_PAGES: usize = 4;
const DROP_CAP_SIZE_RATIO: f64 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransformOptions {
    pub strip_drop_caps: bool,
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
}

pub fn transform_document(
    pages: &[StructuredPageRecord],
    options: &TransformOptions,
) -> TransformedDocument {
    let prepared: Vec<Vec<PreparedBlock>> = pages
        .iter()
        .map(|page| {
            page.iter()
                .map(|block| PreparedBlock::new(block, options.strip_drop_caps))
                .collect()
        })
        .collect();
    let (header, footer) = if options.remove_running_edges {
        let body_pages = || prepared.iter().skip(SKIPPED_FRONT_PAGES);
        (
            most_repeated_edge(body_pages().filter_map(|page| page_edge_line(page, Edge::Top))),
            most_repeated_edge(body_pages().filter_map(|page| page_edge_line(page, Edge::Bottom))),
        )
    } else {
        (None, None)
    };
    let edges = RunningEdges {
        header: header.as_deref(),
        footer: footer.as_deref(),
    };
    let (top_ratio, bottom_ratio) = options.edge_bands();

    let pages = pages
        .iter()
        .zip(&prepared)
        .map(|(page, prepared_page)| {
            let span = vertical_span(page);
            page.iter()
                .zip(prepared_page)
                .filter_map(|(block, prepared_block)| {
                    let in_edge_band = in_edge_band(block.bbox, span, top_ratio, bottom_ratio);
                    let lines = &prepared_block.lines;
                    let keep: Vec<bool> = lines
                        .iter()
                        .enumerate()
                        .map(|(at, line)| {
                            let ends_an_entry = at
                                .checked_sub(1)
                                .is_some_and(|before| lines[before].text.trim_end().ends_with(','))
                                && oximd_core::is_page_reference_list(line.text.trim());
                            ends_an_entry || edges.keeps(&line.text, in_edge_band)
                        })
                        .collect();
                    prepared_block.apply(block, &keep)
                })
                .collect()
        })
        .collect();
    TransformedDocument {
        pages,
        header,
        footer,
    }
}

struct RunningEdges<'a> {
    header: Option<&'a str>,
    footer: Option<&'a str>,
}

impl RunningEdges<'_> {
    fn keeps(&self, line: &str, in_edge_band: bool) -> bool {
        let line = line.trim();
        if line.is_empty() {
            return true;
        }
        let repeats = |edge: Option<&str>| {
            edge.is_some_and(|edge| edge_similarity(line, edge) >= EDGE_LINE_SIMILARITY)
        };
        !(repeats(self.header) || repeats(self.footer) || (in_edge_band && is_footer_noise(line)))
    }
}

enum MergedLine {
    Line(usize),
    Bullet { marker: String, item: usize },
}

struct PreparedLine {
    source: MergedLine,
    text: String,
}

struct PreparedBlock {
    dropped_span: Vec<Option<usize>>,
    lines: Vec<PreparedLine>,
}

impl PreparedBlock {
    fn new(block: &StructuredBlockRecord, strip_drop_caps: bool) -> Self {
        let dropped_span: Vec<Option<usize>> = block
            .lines
            .iter()
            .map(|line| {
                strip_drop_caps
                    .then(|| drop_cap_span(&line.spans))
                    .flatten()
            })
            .collect();
        let texts: Vec<String> = block
            .lines
            .iter()
            .zip(&dropped_span)
            .map(|(line, dropped)| {
                kept_spans(&line.spans, *dropped)
                    .map(|span| span.text.as_str())
                    .collect::<String>()
                    .trim()
                    .to_string()
            })
            .collect();

        let mut lines = Vec::with_capacity(texts.len());
        let mut index = 0;
        while index < texts.len() {
            if is_bullet_marker(&texts[index]) && index + 1 < texts.len() {
                let marker = texts[index].clone();
                lines.push(PreparedLine {
                    text: format!("{marker} {}", texts[index + 1].trim_start()),
                    source: MergedLine::Bullet {
                        marker,
                        item: index + 1,
                    },
                });
                index += 2;
            } else {
                lines.push(PreparedLine {
                    text: texts[index].clone(),
                    source: MergedLine::Line(index),
                });
                index += 1;
            }
        }
        Self {
            dropped_span,
            lines,
        }
    }

    fn is_identity(&self, keep: &[bool]) -> bool {
        keep.iter().all(|&kept| kept)
            && self.dropped_span.iter().all(Option::is_none)
            && self
                .lines
                .iter()
                .all(|line| matches!(line.source, MergedLine::Line(_)))
    }

    fn apply(&self, block: &StructuredBlockRecord, keep: &[bool]) -> Option<StructuredBlockRecord> {
        if self.is_identity(keep) {
            return Some(block.clone());
        }
        let lines = self
            .lines
            .iter()
            .zip(keep)
            .filter(|(_, &kept)| kept)
            .map(|(line, _)| match &line.source {
                MergedLine::Line(index) => self.dropped_line(block, *index),
                MergedLine::Bullet { marker, item } => self.bullet_line(block, marker, *item),
            })
            .collect();
        rebuild_block(block, lines)
    }

    fn dropped_line(&self, block: &StructuredBlockRecord, index: usize) -> StructuredLineRecord {
        let line = &block.lines[index];
        match self.dropped_span[index] {
            None => line.clone(),
            Some(dropped) => rebuild_line(
                kept_spans(&line.spans, Some(dropped)).cloned().collect(),
                line,
            ),
        }
    }

    fn bullet_line(
        &self,
        block: &StructuredBlockRecord,
        marker: &str,
        item: usize,
    ) -> StructuredLineRecord {
        let item_line = self.dropped_line(block, item);
        let mut spans = item_line.spans.clone();
        match spans.first_mut() {
            Some(first) => first.text = format!("{marker} {}", first.text.trim_start()),
            None => {
                let style = self.dropped_line(block, item - 1).spans.into_iter().next();
                spans.push(StructuredSpanRecord {
                    text: marker.to_string(),
                    size: style.as_ref().map_or(0.0, |span| span.size),
                    bold: style.as_ref().is_some_and(|span| span.bold),
                    italic: style.as_ref().is_some_and(|span| span.italic),
                    is_monospace: style.as_ref().is_some_and(|span| span.is_monospace),
                    is_math: style.as_ref().is_some_and(|span| span.is_math),
                    bbox: None,
                });
            }
        }
        rebuild_line(spans, &item_line)
    }
}

fn kept_spans(
    spans: &[StructuredSpanRecord],
    dropped: Option<usize>,
) -> impl Iterator<Item = &StructuredSpanRecord> {
    spans
        .iter()
        .enumerate()
        .filter(move |(index, _)| Some(*index) != dropped)
        .map(|(_, span)| span)
}

fn is_bullet_marker(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|ch| {
        is_bullet_glyph(ch) || matches!(ch, '\u{b7}' | '-' | '\u{2014}' | '\u{2013}')
    }) && chars.next().is_none()
}

fn drop_cap_span(spans: &[StructuredSpanRecord]) -> Option<usize> {
    let (index, first) = spans
        .iter()
        .enumerate()
        .find(|(_, span)| !span.text.trim().is_empty())?;
    let mut letter = first.text.trim().chars();
    if !letter.next().is_some_and(char::is_alphabetic)
        || letter.next().is_some()
        || first.size <= 0.0
    {
        return None;
    }
    let body = median(
        spans[index + 1..]
            .iter()
            .map(|span| span.size)
            .filter(|size| *size > 0.0),
    )?;
    (first.size >= DROP_CAP_SIZE_RATIO * body).then_some(index)
}

fn median(values: impl Iterator<Item = f64>) -> Option<f64> {
    let mut values: Vec<f64> = values.collect();
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    Some(if values.len() % 2 == 1 {
        values[mid]
    } else {
        0.5 * (values[mid - 1] + values[mid])
    })
}

fn rebuild_line(
    spans: Vec<StructuredSpanRecord>,
    source: &StructuredLineRecord,
) -> StructuredLineRecord {
    StructuredLineRecord {
        text: spans
            .iter()
            .map(|span| span.text.as_str())
            .collect::<String>()
            .trim()
            .to_string(),
        spans,
        math_kind: source.math_kind.clone(),
        math_tex: source.math_tex.clone(),
    }
}

fn rebuild_block(
    block: &StructuredBlockRecord,
    lines: Vec<StructuredLineRecord>,
) -> Option<StructuredBlockRecord> {
    let has_table = block
        .table_grid
        .as_ref()
        .is_some_and(|grid| !grid.is_empty());
    if lines.is_empty() && !has_table {
        return None;
    }
    let raw_lines: Vec<String> = lines
        .iter()
        .map(|line| line.text.trim())
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .collect();
    let line_sizes = lines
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
    Some(StructuredBlockRecord {
        index: block.index,
        text: raw_lines.join("\n"),
        raw_lines,
        line_sizes,
        lines,
        bbox: block.bbox,
        table_grid: block.table_grid.clone(),
        table_type: block.table_type.clone(),
        table_score: block.table_score,
        semantic_role: block.semantic_role.clone(),
    })
}

#[derive(Clone, Copy)]
enum Edge {
    Top,
    Bottom,
}

fn page_edge_line(page: &[PreparedBlock], edge: Edge) -> Option<String> {
    let nonblank = |line: &PreparedLine| {
        let text = line.text.trim();
        (!text.is_empty()).then(|| text.to_string())
    };
    match edge {
        Edge::Top => page
            .iter()
            .flat_map(|block| &block.lines)
            .find_map(nonblank),
        Edge::Bottom => page
            .iter()
            .rev()
            .flat_map(|block| block.lines.iter().rev())
            .find_map(nonblank),
    }
}

fn vertical_span(page: &[StructuredBlockRecord]) -> Option<(f64, f64)> {
    let (top, bottom) = page.iter().filter_map(|block| block.bbox).fold(
        (f64::INFINITY, f64::NEG_INFINITY),
        |(top, bottom), (_, y0, _, y1)| (top.min(y0), bottom.max(y1)),
    );
    (top.is_finite() && bottom.is_finite()).then_some((top, bottom))
}

fn in_edge_band(
    bbox: Option<(f64, f64, f64, f64)>,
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

struct EdgeCluster {
    normalized: String,
    raw: String,
    pages: Vec<usize>,
}

fn most_repeated_edge(candidates: impl Iterator<Item = String>) -> Option<String> {
    common_edge_texts(&candidates.collect::<Vec<_>>())
        .into_iter()
        .next()
}

fn common_edge_texts(candidates: &[String]) -> Vec<String> {
    let prepared: Vec<(usize, &str, String)> = candidates
        .iter()
        .enumerate()
        .map(|(index, raw)| (index, raw.trim(), normalize_edge_text(raw)))
        .filter(|(_, _, normalized)| normalized.chars().any(char::is_alphabetic))
        .collect();
    if prepared.len() < 3 {
        return Vec::new();
    }

    let mut exact: Vec<EdgeCluster> = Vec::new();
    let mut slots: HashMap<&str, usize> = HashMap::new();
    for (index, raw, normalized) in &prepared {
        let slot = *slots.entry(normalized.as_str()).or_insert_with(|| {
            exact.push(EdgeCluster {
                normalized: normalized.clone(),
                raw: raw.to_string(),
                pages: Vec::new(),
            });
            exact.len() - 1
        });
        exact[slot].pages.push(*index);
    }
    let exact_common = rank_repeated(exact, prepared.len());
    if !exact_common.is_empty() || prepared.len() > FUZZY_CLUSTER_MAX_CANDIDATES {
        return exact_common;
    }

    let mut fuzzy: Vec<EdgeCluster> = Vec::new();
    for (index, raw, normalized) in &prepared {
        let best = fuzzy
            .iter_mut()
            .map(|cluster| (similarity(normalized, &cluster.normalized), cluster))
            .filter(|(score, _)| *score >= EDGE_CLUSTER_SIMILARITY)
            .reduce(|best, next| if next.0 > best.0 { next } else { best });
        match best {
            Some((_, cluster)) => cluster.pages.push(*index),
            None => fuzzy.push(EdgeCluster {
                normalized: normalized.clone(),
                raw: raw.to_string(),
                pages: vec![*index],
            }),
        }
    }
    rank_repeated(fuzzy, prepared.len())
}

fn rank_repeated(clusters: Vec<EdgeCluster>, total: usize) -> Vec<String> {
    let mut repeated: Vec<(usize, usize, EdgeCluster)> = clusters
        .into_iter()
        .map(|cluster| (cluster.pages.len(), longest_run(&cluster.pages), cluster))
        .filter(|(count, run, _)| *count >= 3 && (*count as f64 / total as f64 >= 0.2 || *run >= 3))
        .collect();
    repeated.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| right.1.cmp(&left.1))
            .then_with(|| right.2.raw.len().cmp(&left.2.raw.len()))
    });
    repeated
        .into_iter()
        .map(|(_, _, cluster)| cluster.raw)
        .collect()
}

fn longest_run(pages: &[usize]) -> usize {
    let mut ordered = pages.to_vec();
    ordered.sort_unstable();
    ordered.dedup();
    let mut best = usize::from(!ordered.is_empty());
    let mut run = best;
    for pair in ordered.windows(2) {
        run = if pair[1] == pair[0] + 1 { run + 1 } else { 1 };
        best = best.max(run);
    }
    best
}

fn edge_similarity(left: &str, right: &str) -> f64 {
    similarity(&normalize_edge_text(left), &normalize_edge_text(right))
}

fn similarity(left: &str, right: &str) -> f64 {
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    if left == right {
        return 1.0;
    }
    let (left_len, right_len) = (left.chars().count(), right.chars().count());
    if (left_len.min(right_len) as f64 / left_len.max(right_len) as f64) < EDGE_CLUSTER_SIMILARITY {
        return 0.0;
    }
    normalized_levenshtein(left, right)
}

fn normalize_edge_text(text: &str) -> String {
    let lowered = collapse_whitespace(&text.to_lowercase());
    if lowered.is_empty() {
        return lowered;
    }
    let without_page = PAGE_LABEL_RE.replace_all(&lowered, " ");
    let without_numbers = NUMBER_RE.replace_all(&without_page, " ");
    collapse_whitespace(&ROMAN_RE.replace_all(&without_numbers, " "))
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn block(
        lines: Vec<StructuredLineRecord>,
        bbox: Option<(f64, f64, f64, f64)>,
    ) -> StructuredBlockRecord {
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
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        }
    }

    const PLAIN: TransformOptions = TransformOptions {
        strip_drop_caps: false,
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
        assert_eq!(
            common_edge_texts(&candidates).first().map(String::as_str),
            Some("Report Header 1")
        );
    }

    #[test]
    fn a_closing_brace_that_ends_many_pages_is_not_a_running_edge() {
        let candidates = ["}", "}", "}", "}", "Notes 41"].map(str::to_string);

        let edges = common_edge_texts(&candidates);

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
            assert_eq!(common_edge_texts(&candidates)[0], "Chapter Alpha");
        }
    }

    #[test]
    fn edge_similarity_rejects_lengths_that_cannot_match() {
        assert_eq!(
            edge_similarity(
                "A long body line with many unrelated words and sentences",
                "A long body"
            ),
            0.0
        );
        assert!(edge_similarity("Report Header 1", "Report Header 2") >= 0.9);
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
        let texts: Vec<String> = transform_document(&[page], &PLAIN).pages[0]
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
    fn a_large_initial_letter_is_dropped_from_its_line() {
        let page = vec![block(
            vec![line(vec![span("T", 30.0), span("he story begins", 10.0)])],
            None,
        )];
        let options = TransformOptions {
            strip_drop_caps: true,
            ..PLAIN
        };
        assert_eq!(
            transform_document(&[page], &options).pages[0][0].text,
            "he story begins"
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
