//! Reads tables set between horizontal rules of one width, with no rules down their columns.

use super::*;

pub(super) const MAX_BAND_MEAN_CELL_WORDS: f64 = 5.0;
pub(super) const MAX_BAND_VERTICAL_EDGES: usize = 4;
pub(super) const MAX_BAND_TESTS: usize = 4_000;
pub(super) const MAX_BAND_RULE_SCAN: usize = 4_000_000;
pub(super) const MAX_NARROW_BAND_SHARE: f64 = 0.5;
pub(super) const MIN_ROW_RULES: usize = 3;
pub(super) const MIN_ROW_END_GAP_EM: f64 = 0.5;
pub(super) fn rule_bounded_tables(
    horizontal: &[Ruling],
    vertical: &[Ruling],
    pieces: &[TextPiece],
) -> Vec<NativeTable> {
    let page_pieces = pieces
        .iter()
        .filter(|piece| !piece.text.trim().is_empty())
        .count();
    let text_width = pieces
        .iter()
        .filter(|piece| is_visible(piece))
        .fold(None, |extent: Option<(f64, f64)>, piece| {
            Some(
                extent.map_or((piece.bbox.0, piece.bbox.2), |(left, right)| {
                    (left.min(piece.bbox.0), right.max(piece.bbox.2))
                }),
            )
        })
        .map_or(0.0, |(left, right)| right - left);
    let mut rules: Vec<&Ruling> = horizontal.iter().collect();
    rules.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    let mut tables: Vec<NativeTable> = Vec::new();
    let mut tests = 0usize;
    let mut scanned = 0usize;
    for (index, top) in rules.iter().enumerate() {
        let inside_a_table = tables.iter().any(|table| {
            table.bbox.is_some_and(|bbox| {
                bbox.1 - SNAP <= top.pos
                    && top.pos <= bbox.3 + SNAP
                    && bbox.0 < top.end
                    && top.start < bbox.2
            })
        });
        if inside_a_table {
            continue;
        }
        scanned += rules.len() - index;
        if scanned > MAX_BAND_RULE_SCAN {
            return tables;
        }
        let same_width: Vec<&Ruling> = rules[index + 1..]
            .iter()
            .copied()
            .filter(|rule| {
                (rule.start - top.start).abs() <= BAND_EXTENT_TOLERANCE
                    && (rule.end - top.end).abs() <= BAND_EXTENT_TOLERANCE
            })
            .collect();
        for (inner_rules, bottom) in same_width.iter().enumerate().rev() {
            tests += 1;
            if tests > MAX_BAND_TESTS {
                return tables;
            }
            if vertical_edges_within(vertical, top, bottom) >= MAX_BAND_VERTICAL_EDGES {
                continue;
            }
            let narrow = top.end - top.start <= text_width * MAX_NARROW_BAND_SHARE;
            let header_ruled_off = inner_rules > 0 || narrow;
            let find = |top: &Ruling, bottom: &Ruling| {
                band_table(top, bottom, header_ruled_off, pieces, page_pieces)
            };
            if let Some(table) = find(top, bottom) {
                let row_rules: Vec<f64> = std::iter::once(top.pos)
                    .chain(same_width[..=inner_rules].iter().map(|rule| rule.pos))
                    .collect();
                tables
                    .push(with_outer_rows(&table, &row_rules, top, pieces, find).unwrap_or(table));
                break;
            }
        }
    }
    tables
}

pub(super) fn with_outer_rows(
    table: &NativeTable,
    rules: &[f64],
    rule: &Ruling,
    pieces: &[TextPiece],
    find: impl Fn(&Ruling, &Ruling) -> Option<NativeTable>,
) -> Option<NativeTable> {
    let (&top, &bottom) = (rules.first()?, rules.last()?);
    let pitch = (bottom - top) / (rules.len() - 1) as f64;
    let one_row_apart = rules.len() >= MIN_ROW_RULES
        && table.cells.len() == rules.len() - 1
        && rules
            .windows(2)
            .all(|pair| (pair[1] - pair[0] - pitch).abs() <= SNAP);
    if !one_row_apart {
        return None;
    }
    let bbox = table.bbox?;
    let table_size = text_size(pieces.iter().filter(|piece| overlaps(piece.bbox, bbox)))?;
    let at = |pos: f64| Ruling { pos, ..*rule };
    let beside_the_rule = |piece: &&TextPiece| {
        is_visible(piece) && piece.bbox.0 < rule.end && rule.start < piece.bbox.2
    };
    let ends_at = |edge: f64| {
        let (before, after): (Vec<&TextPiece>, Vec<&TextPiece>) = pieces
            .iter()
            .filter(beside_the_rule)
            .partition(|piece| center(piece.bbox).1 < edge);
        let reach = before.iter().map(|piece| piece.bbox.3);
        let next = after.iter().map(|piece| piece.bbox.1);
        let gap = next.fold(f64::INFINITY, f64::min) - reach.fold(f64::NEG_INFINITY, f64::max);
        gap >= table_size * MIN_ROW_END_GAP_EM
    };
    [(1, 1), (1, 0), (0, 1)]
        .into_iter()
        .find_map(|(above, below)| {
            let (top, bottom) = (top - pitch * above as f64, bottom + pitch * below as f64);
            if above > 0 && !ends_at(top) || below > 0 && !ends_at(bottom) {
                return None;
            }
            let wider = find(&at(top), &at(bottom))?;
            let full = |row: &Vec<String>| filled(row) * 2 > row.len();
            let fits = columns(&wider) == columns(table)
                && wider.cells.len() == table.cells.len() + above + below
                && wider.cells.first().is_some_and(full)
                && wider.cells.last().is_some_and(full);
            fits.then_some(wider)
        })
}

pub(super) fn vertical_edges_within(vertical: &[Ruling], top: &Ruling, bottom: &Ruling) -> usize {
    let mut xs: Vec<f64> = vertical
        .iter()
        .filter(|edge| {
            top.start - SNAP <= edge.pos
                && edge.pos <= top.end + SNAP
                && edge.start < bottom.pos
                && edge.end > top.pos
        })
        .map(|edge| edge.pos)
        .collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|next, kept| *next - *kept <= SNAP);
    xs.len()
}

pub(super) fn band_table(
    top: &Ruling,
    bottom: &Ruling,
    header_ruled_off: bool,
    pieces: &[TextPiece],
    page_pieces: usize,
) -> Option<NativeTable> {
    let bbox = (
        top.start - TEXT_MARGIN,
        top.pos,
        top.end + TEXT_MARGIN,
        bottom.pos,
    );
    table_in(
        bbox,
        header_ruled_off,
        pieces,
        page_pieces,
        MAX_BAND_MEAN_CELL_WORDS,
        "rule_bounded",
    )
}
