use super::*;

pub(super) const AXIS_TOLERANCE: f64 = 1.0;
pub(super) const JOIN_GAP: f64 = 2.0;
pub(super) const TOUCH: f64 = 2.5;
pub(super) const MIN_BOUNDARIES: usize = 3;
pub(super) const MIN_OCCUPANCY: f64 = 0.4;
pub(super) const MAX_CROSSING_SHARE: f64 = 0.1;
pub(super) const MIN_ROWS_TO_JOIN_COLUMNS: usize = 5;
pub(super) const MAX_STRAY_DIVIDER_SHARE: f64 = 0.25;
pub(super) const MIN_LIST_ROWS: usize = 3;
pub(super) const MIN_ANCHORED_COLUMNS: usize = 3;
pub(super) const MIN_ANCHORED_ROWS: usize = 2;
pub(super) const MAX_LIST_CELL_WORDS: usize = 12;
#[derive(Clone, Copy)]
pub(super) struct Ruling {
    pub(super) pos: f64,
    pub(super) start: f64,
    pub(super) end: f64,
}

impl Ruling {
    pub(super) fn covers(&self, at: f64) -> bool {
        self.start - TOUCH <= at && at <= self.end + TOUCH
    }
}

pub(super) fn detect_in<'s>(
    segments: impl IntoIterator<Item = &'s Segment>,
    page_top: f64,
    page_area: Option<Bbox>,
    pieces: &[TextPiece],
    max_cell_words: Option<usize>,
) -> Vec<NativeTable> {
    let (horizontal, vertical) = rulings(segments, page_top);
    let Some(body_size) = text_size(pieces.iter()) else {
        return Vec::new();
    };
    if horizontal.len() < 2
        || vertical.len() < 2
        || horizontal.len() * vertical.len() > MAX_INTERSECTION_TESTS
    {
        return Vec::new();
    }
    grid_tables(&horizontal, &vertical, pieces)
        .into_iter()
        .filter(|table| on_the_page(table, page_area))
        .filter(|table| {
            let ratio = if max_cell_words.is_none() && repeated_numeric_rows(&table.cells) {
                MIN_RULE_BOUNDED_TEXT_RATIO
            } else {
                MIN_TABLE_TEXT_RATIO
            };
            set_at_reading_size(table, pieces, body_size, ratio)
        })
        .filter(|table| max_cell_words.is_none() || columns(table) >= 2)
        .filter(|table| {
            max_cell_words.is_none_or(|limit| {
                table
                    .cells
                    .iter()
                    .flatten()
                    .all(|cell| cell.split_whitespace().count() <= limit)
            })
        })
        .collect()
}

/// A ruled matrix of labeled values is still a table in small type.
/// Require repeated filled rows, not stray coordinates inside a chart.
fn repeated_numeric_rows(grid: &[Vec<String>]) -> bool {
    grid.iter()
        .filter(|row| {
            row.len() >= MIN_ANCHORED_COLUMNS
                && row[0].chars().any(char::is_alphabetic)
                && row[1..].iter().all(|cell| is_numeric_cell(cell))
        })
        .nth(MIN_ALIGNED_ROWS - 1)
        .is_some()
}

pub(super) fn grid_tables(
    horizontal: &[Ruling],
    vertical: &[Ruling],
    pieces: &[TextPiece],
) -> Vec<NativeTable> {
    let extended: Vec<NativeTable> = connected_grids(horizontal, vertical)
        .into_iter()
        .filter_map(|(hs, vs)| grid_table(&hs, &vs, pieces, true))
        .collect();
    let bounds = |table: &NativeTable| table.bbox.unwrap_or_default();
    let crossing: Vec<NativeTable> = grids_of(horizontal, vertical, false)
        .into_iter()
        .filter_map(|(hs, vs)| table_from_grid(&hs, &vs, pieces))
        .filter(|table| {
            !extended
                .iter()
                .any(|kept| overlaps(bounds(kept), bounds(table)))
        })
        .collect();
    extended.into_iter().chain(crossing).collect()
}

pub(super) fn rulings<'s>(
    segments: impl IntoIterator<Item = &'s Segment>,
    page_top: f64,
) -> (Vec<Ruling>, Vec<Ruling>) {
    let mut horizontal = Vec::new();
    let mut vertical = Vec::new();
    for segment in segments {
        let (x0, y0) = (segment.from.0, page_top - segment.from.1);
        let (x1, y1) = (segment.to.0, page_top - segment.to.1);
        let (dx, dy) = ((x1 - x0).abs(), (y1 - y0).abs());
        if dy <= AXIS_TOLERANCE && dx >= MIN_RULING_LENGTH {
            horizontal.push(Ruling {
                pos: (y0 + y1) / 2.0,
                start: x0.min(x1),
                end: x0.max(x1),
            });
        } else if dx <= AXIS_TOLERANCE && dy >= MIN_RULING_LENGTH {
            vertical.push(Ruling {
                pos: (x0 + x1) / 2.0,
                start: y0.min(y1),
                end: y0.max(y1),
            });
        }
    }
    (merge_collinear(horizontal), merge_collinear(vertical))
}

pub(super) fn merge_collinear(mut rulings: Vec<Ruling>) -> Vec<Ruling> {
    rulings.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    let mut merged = Vec::with_capacity(rulings.len());
    let mut rest = rulings.as_mut_slice();
    while let Some(first) = rest.first() {
        let anchor = first.pos;
        let len = rest
            .iter()
            .position(|ruling| ruling.pos - anchor > SNAP)
            .unwrap_or(rest.len());
        let (group, tail) = rest.split_at_mut(len);
        group.sort_by(|a, b| a.start.total_cmp(&b.start));
        let pos = group.iter().map(|ruling| ruling.pos).sum::<f64>() / group.len() as f64;
        let mut current: Option<Ruling> = None;
        for ruling in group.iter() {
            match current.as_mut() {
                Some(open) if ruling.start <= open.end + JOIN_GAP => {
                    open.end = open.end.max(ruling.end);
                }
                _ => {
                    merged.extend(current.take());
                    current = Some(Ruling {
                        pos,
                        start: ruling.start,
                        end: ruling.end,
                    });
                }
            }
        }
        merged.extend(current);
        rest = tail;
    }
    merged
}

pub(super) fn connected_grids(
    horizontal: &[Ruling],
    vertical: &[Ruling],
) -> Vec<(Vec<Ruling>, Vec<Ruling>)> {
    grids_of(horizontal, vertical, true)
}

pub(super) fn grids_of(
    horizontal: &[Ruling],
    vertical: &[Ruling],
    join_column_rules: bool,
) -> Vec<(Vec<Ruling>, Vec<Ruling>)> {
    let mut parent: Vec<usize> = (0..horizontal.len() + vertical.len()).collect();
    let mut crossed = vec![false; vertical.len()];
    for (h_index, h) in horizontal.iter().enumerate() {
        if let Some(next) = horizontal.get(h_index + 1) {
            if (next.pos - h.pos).abs() <= TOUCH
                && (h.start - next.start).abs() <= SNAP
                && (h.end - next.end).abs() <= SNAP
            {
                let current = root(&mut parent, h_index);
                parent[current] = h_index + 1;
            }
        }
        for (v_index, v) in vertical.iter().enumerate() {
            if h.covers(v.pos) && v.covers(h.pos) {
                crossed[v_index] = true;
                let a = root(&mut parent, h_index);
                let b = root(&mut parent, horizontal.len() + v_index);
                parent[a] = b;
            }
        }
    }
    let mut by_extent: Vec<usize> = (0..vertical.len()).collect();
    by_extent.sort_by(|&a, &b| vertical[a].start.total_cmp(&vertical[b].start));
    let mut tests = 0usize;
    for (rank, &a) in by_extent.iter().enumerate().filter(|_| join_column_rules) {
        for &b in &by_extent[rank + 1..] {
            tests += 1;
            if vertical[b].start - vertical[a].start > SNAP || tests > MAX_INTERSECTION_TESTS {
                break;
            }
            if !(crossed[a] && crossed[b]) && (vertical[a].end - vertical[b].end).abs() <= SNAP {
                let ra = root(&mut parent, horizontal.len() + a);
                let rb = root(&mut parent, horizontal.len() + b);
                parent[ra] = rb;
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, (Vec<Ruling>, Vec<Ruling>)> =
        std::collections::BTreeMap::new();
    for (index, h) in horizontal.iter().enumerate() {
        let key = root(&mut parent, index);
        groups.entry(key).or_default().0.push(*h);
    }
    for (index, v) in vertical.iter().enumerate() {
        let key = root(&mut parent, horizontal.len() + index);
        groups.entry(key).or_default().1.push(*v);
    }
    groups
        .into_values()
        .filter(|(hs, vs)| hs.len() >= 2 && vs.len() >= 2)
        .collect()
}

pub(super) fn root(parent: &mut [usize], mut node: usize) -> usize {
    while parent[node] != node {
        parent[node] = parent[parent[node]];
        node = parent[node];
    }
    node
}

pub(super) fn boundaries(rulings: &[Ruling]) -> Vec<f64> {
    let mut positions: Vec<f64> = rulings.iter().map(|ruling| ruling.pos).collect();
    positions.sort_by(f64::total_cmp);
    positions.dedup_by(|next, kept| *next - *kept <= SNAP);
    positions
}

pub(super) fn table_from_grid(
    hs: &[Ruling],
    vs: &[Ruling],
    pieces: &[TextPiece],
) -> Option<NativeTable> {
    grid_table(hs, vs, pieces, false)
}

pub(super) fn grid_table(
    hs: &[Ruling],
    vs: &[Ruling],
    pieces: &[TextPiece],
    anchored_only: bool,
) -> Option<NativeTable> {
    let (xs, ys, one_column) = grid_lines(hs, vs)?;
    let bbox = (
        xs[0] - TEXT_MARGIN,
        ys[0] - TEXT_MARGIN,
        xs[xs.len() - 1] + TEXT_MARGIN,
        ys[ys.len() - 1] + TEXT_MARGIN,
    );
    let cols = xs.len() - 1;
    let label_rules_only = cols >= MIN_ANCHORED_COLUMNS
        && ys[1..ys.len() - 1].iter().all(|&y| {
            has_ruling(hs, y, (xs[0] + xs[1]) / 2.0)
                && !has_ruling(hs, y, (xs[cols - 1] + xs[cols]) / 2.0)
        });
    let placed = place_pieces(pieces, bbox, &xs, &ys, hs, vs);
    let ruled_bands = placed
        .cells
        .iter()
        .filter(|row| row.iter().any(|cell| !cell.is_empty()))
        .count();
    let single_lines = placed
        .cells
        .iter()
        .flatten()
        .all(|cell| line_centers(cell).len() <= 1 && cell.iter().all(|piece| !piece.monospace));
    let anchored = label_rules_only
        .then(|| rows_anchored_on_values(&placed.by_own_line, &ys[1..ys.len() - 1], cols))
        .flatten();
    if anchored_only && anchored.is_none() {
        return None;
    }
    let (cells, split_cells): (Cells, Cells) = match anchored {
        Some(rows) => (rows.clone(), rows),
        None => {
            let split = placed
                .cells
                .iter()
                .cloned()
                .flat_map(|row| split_unruled_rows(row, ruled_bands))
                .collect();
            (placed.cells, split)
        }
    };
    let grid = text_grid(cells, &vec![false; cols]);
    let joined = text_grid(split_cells, &stray_dividers(&xs, &ys, vs));
    let cells_hold_the_text = placed.crossing as f64 <= placed.count as f64 * MAX_CROSSING_SHARE;
    let lists_short_lines = one_column && single_lines && lists_short_entries(&grid);
    (cells_hold_the_text && holds_a_table(&grid, &joined, lists_short_lines)).then_some(
        NativeTable {
            bbox: Some(bbox),
            score: grid_support(&joined)
                * (1.0 - placed.crossing as f64 / placed.count.max(1) as f64),
            cells: joined,
            table_type: "ruled",
        },
    )
}

fn grid_lines(hs: &[Ruling], vs: &[Ruling]) -> Option<(Vec<f64>, Vec<f64>, bool)> {
    let mut xs = boundaries(vs);
    let mut ys = boundaries(hs);
    if xs.len() < 2 || ys.len() < 2 {
        return None;
    }
    extend_to_crossing_rulings(&mut ys, vs);
    extend_to_crossing_rulings(&mut xs, hs);
    let one_column = xs.len() == 2
        && ys.len() > MIN_LIST_ROWS
        && ys
            .iter()
            .all(|&y| has_ruling(hs, y, xs[0] + TOUCH) && has_ruling(hs, y, xs[1] - TOUCH));
    if (xs.len() < MIN_BOUNDARIES && !one_column) || ys.len() < MIN_BOUNDARIES {
        return None;
    }
    Some((xs, ys, one_column))
}

struct PlacedPieces<'p> {
    cells: Cells<'p>,
    by_own_line: Vec<(usize, &'p TextPiece<'p>)>,
    count: usize,
    crossing: usize,
}

fn place_pieces<'p>(
    pieces: &'p [TextPiece<'p>],
    bbox: Bbox,
    xs: &[f64],
    ys: &[f64],
    hs: &[Ruling],
    vs: &[Ruling],
) -> PlacedPieces<'p> {
    let mut placed = PlacedPieces {
        cells: vec![vec![Vec::new(); xs.len() - 1]; ys.len() - 1],
        by_own_line: Vec::new(),
        count: 0,
        crossing: 0,
    };
    for piece in pieces {
        let (cx, cy) = center(piece.bbox);
        if cx < bbox.0 || cx > bbox.2 || cy < bbox.1 || cy > bbox.3 {
            continue;
        }
        placed.count += 1;
        let runs_across_a_border = xs[1..xs.len() - 1].iter().any(|&x| {
            piece.bbox.0 < x - TOUCH && piece.bbox.2 > x + TOUCH && has_ruling(vs, x, cy)
        });
        if runs_across_a_border {
            placed.crossing += 1;
        }
        let mut own_col = band(xs, cx);
        while own_col > 0 && !has_ruling(vs, xs[own_col], cy) {
            own_col -= 1;
        }
        placed.by_own_line.push((own_col, piece));
        let mut col = band(xs, cx);
        let mut row = band(ys, cy);
        let row_mid = (ys[row] + ys[row + 1]) / 2.0;
        while col > 0 && !has_ruling(vs, xs[col], row_mid) {
            col -= 1;
        }
        if row == 0 {
            col = col.max(own_col);
        }
        let col_mid = (xs[col] + xs[col + 1]) / 2.0;
        while row > 0 && !has_ruling(hs, ys[row], col_mid) {
            row -= 1;
        }
        placed.cells[row][col].push(piece);
    }
    share_header_labels(&mut placed.cells[0], xs, ys, vs);
    placed
}

fn share_header_labels<'p>(
    cells: &mut [Vec<&'p TextPiece<'p>>],
    xs: &[f64],
    ys: &[f64],
    vs: &[Ruling],
) {
    let partial = |col: usize| {
        vs.iter()
            .find(|v| {
                (v.pos - xs[col]).abs() <= SNAP
                    && v.start > ys[0] + SNAP
                    && v.start < ys[1] - SNAP
                    && v.covers(ys[1])
            })
            .map(|v| v.start)
    };
    let mut col = 1;
    while col < cells.len() {
        let Some(start) = partial(col) else {
            col += 1;
            continue;
        };
        let first = col - 1;
        col += 1;
        while col < cells.len() && partial(col).is_some_and(|y| (y - start).abs() <= SNAP) {
            col += 1;
        }
        let group = &mut cells[first..col];
        let below = |p: &&TextPiece| center(p.bbox).1 >= start;
        if group.iter().any(|cell| !cell.iter().any(below)) {
            continue;
        }
        let label: Vec<_> = group
            .iter()
            .flatten()
            .copied()
            .filter(|p| !below(p))
            .collect();
        if label.iter().flat_map(|p| p.text.split_whitespace()).count() > MAX_SPANNING_HEADER_WORDS
            || !label
                .iter()
                .any(|p| p.text.chars().any(char::is_alphabetic))
        {
            continue;
        }
        for cell in group {
            cell.retain(below);
            cell.extend(&label);
        }
    }
}

fn stray_dividers(xs: &[f64], ys: &[f64], vs: &[Ruling]) -> Vec<bool> {
    let rows = ys.len() - 1;
    xs[..xs.len() - 1]
        .iter()
        .map(|&x| {
            let ruled_rows = ys
                .windows(2)
                .filter(|row| has_ruling(vs, x, (row[0] + row[1]) / 2.0))
                .count();
            rows >= MIN_ROWS_TO_JOIN_COLUMNS
                && ruled_rows as f64 <= rows as f64 * MAX_STRAY_DIVIDER_SHARE
        })
        .collect()
}

fn lists_short_entries(grid: &[Vec<String>]) -> bool {
    grid.len() >= MIN_LIST_ROWS
        && grid
            .iter()
            .flatten()
            .all(|cell| !cell.is_empty() && cell.split_whitespace().count() <= MAX_LIST_CELL_WORDS)
}

fn holds_a_table(grid: &[Vec<String>], joined: &[Vec<String>], lists_short_lines: bool) -> bool {
    let columns = grid.first().map_or(0, Vec::len);
    let cells_total = grid.len() * columns;
    let filled = grid
        .iter()
        .flatten()
        .filter(|cell| !cell.is_empty())
        .count();
    let occupied = filled as f64 >= MIN_OCCUPANCY * cells_total as f64;
    let multi_cell_rows = grid
        .iter()
        .filter(|row| row.iter().filter(|cell| !cell.is_empty()).count() >= 2)
        .count();
    let fullest_column = (0..columns)
        .map(|col| grid.iter().filter(|row| !row[col].is_empty()).count())
        .max()
        .unwrap_or(0);
    let columns_are_real = multi_cell_rows * 4 >= grid.len() || fullest_column * 3 > grid.len() * 2;
    let shaped = joined.first().is_some_and(|row| row.len() >= 2) || lists_short_lines;
    columns_are_real && grid.len() >= 2 && shaped && occupied
}

pub(super) fn text_grid(cells: Cells, stray_divider: &[bool]) -> Vec<Vec<String>> {
    let grid: Vec<Vec<String>> = cells
        .into_iter()
        .map(|row| row.into_iter().map(cell_text).collect())
        .collect();
    let never_beside = |left: &[usize], right: &[usize]| {
        let filled =
            |row: &[String], group: &[usize]| group.iter().any(|&col| !row[col].is_empty());
        !grid
            .iter()
            .any(|row| filled(row, left) && filled(row, right))
    };
    let mut columns: Vec<Vec<usize>> = Vec::new();
    let mut ruled_apart = false;
    for (col, &stray_divider) in stray_divider.iter().enumerate() {
        ruled_apart |= !stray_divider;
        if grid.iter().all(|row| row[col].is_empty()) {
            continue;
        }
        let joins = !ruled_apart
            && match columns.as_slice() {
                [.., outer, group] => never_beside(group, &[col]) && !never_beside(outer, group),
                [group] => never_beside(group, &[col]),
                [] => false,
            };
        match columns.last_mut() {
            Some(group) if joins => group.push(col),
            _ => columns.push(vec![col]),
        }
        ruled_apart = false;
    }
    grid.iter()
        .filter(|row| row.iter().any(|cell| !cell.is_empty()))
        .map(|row| {
            columns
                .iter()
                .map(|group| group.iter().map(|&col| row[col].as_str()).collect())
                .collect()
        })
        .collect()
}

pub(super) type Cells<'p> = Vec<Vec<Vec<&'p TextPiece<'p>>>>;

pub(super) fn rows_anchored_on_values<'p>(
    pieces: &[(usize, &'p TextPiece<'p>)],
    sections: &[f64],
    cols: usize,
) -> Option<Cells<'p>> {
    let key = pieces.iter().map(|&(col, _)| col).min()?;
    let lines_of = |in_key: bool| {
        let chosen: Vec<&TextPiece> = pieces
            .iter()
            .filter(|&&(col, _)| (col == key) == in_key)
            .map(|&(_, piece)| piece)
            .collect();
        line_centers(&chosen)
    };
    let anchors = lines_of(false);
    let key_lines = lines_of(true);
    if anchors.len() < MIN_ANCHORED_ROWS {
        return None;
    }
    let slot = key_line_slots(&key_lines, &anchors, sections);
    let target = anchor_targets(&anchors, &slot, sections);
    let (row_of_key, rows) = key_line_rows(&key_lines, &anchors, &slot, &target, sections);

    let nearest = |lines: &[(f64, f64)], y: f64| {
        (0..lines.len()).min_by(|&a, &b| (lines[a].0 - y).abs().total_cmp(&(lines[b].0 - y).abs()))
    };
    let mut cells: Cells<'p> = vec![vec![Vec::new(); cols]; rows.len()];
    for &(col, piece) in pieces {
        let y = center(piece.bbox).1;
        let row = if col == key {
            row_of_key[nearest(&key_lines, y)?]
        } else {
            target[nearest(&anchors, y)?]
        };
        cells[row][col].push(piece);
    }
    if !holds_enough_valued_rows(&cells, &target) {
        return None;
    }
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| rows[a].total_cmp(&rows[b]));
    Some(
        order
            .into_iter()
            .map(|row| std::mem::take(&mut cells[row]))
            .filter(|row| row.iter().any(|cell| !cell.is_empty()))
            .collect(),
    )
}

fn section_of(sections: &[f64], y: f64) -> usize {
    sections.partition_point(|&rule| rule <= y)
}

fn key_line_slots(
    key_lines: &[(f64, f64)],
    anchors: &[(f64, f64)],
    sections: &[f64],
) -> Vec<Option<usize>> {
    let aligned = |(y, height): (f64, f64), (other, other_height): (f64, f64)| {
        (y - other).abs() <= height.min(other_height) / 2.0
    };
    let section = |y: f64| section_of(sections, y);
    let mut slot: Vec<Option<usize>> = key_lines
        .iter()
        .map(|&line| anchors.iter().position(|&anchor| aligned(line, anchor)))
        .collect();
    for part in 0..=sections.len() {
        let in_part: Vec<usize> = (0..key_lines.len())
            .filter(|&index| section(key_lines[index].0) == part)
            .collect();
        let Some(&first) = in_part.first() else {
            continue;
        };
        let anchors_in_part = |y: f64, below: bool| {
            anchors.iter().enumerate().filter(move |&(_, &(at, _))| {
                section(at) == part && if below { at > y } else { at < y }
            })
        };
        let bottom_aligned =
            slot[first].is_none() && anchors_in_part(key_lines[first].0, true).next().is_some();
        for &index in &in_part {
            if slot[index].is_none() {
                let y = key_lines[index].0;
                slot[index] = if bottom_aligned {
                    anchors_in_part(y, true).next()
                } else {
                    anchors_in_part(y, false).next_back()
                }
                .map(|(anchor, _)| anchor);
            }
        }
    }
    slot
}

fn anchor_targets(anchors: &[(f64, f64)], slot: &[Option<usize>], sections: &[f64]) -> Vec<usize> {
    let keyed: Vec<bool> = (0..anchors.len())
        .map(|anchor| slot.contains(&Some(anchor)))
        .collect();
    let mut target: Vec<usize> = (0..anchors.len()).collect();
    for anchor in 1..anchors.len() {
        if !keyed[anchor]
            && section_of(sections, anchors[anchor].0)
                == section_of(sections, anchors[anchor - 1].0)
        {
            target[anchor] = target[anchor - 1];
        }
    }
    target
}

fn key_line_rows(
    key_lines: &[(f64, f64)],
    anchors: &[(f64, f64)],
    slot: &[Option<usize>],
    target: &[usize],
    sections: &[f64],
) -> (Vec<usize>, Vec<f64>) {
    let mut row_of_key: Vec<usize> = Vec::with_capacity(key_lines.len());
    let mut rows: Vec<f64> = anchors.iter().map(|&(y, _)| y).collect();
    for (index, assigned) in slot.iter().enumerate() {
        let row = match assigned {
            Some(anchor) => target[*anchor],
            None if index > 0
                && slot[index - 1].is_none()
                && section_of(sections, key_lines[index].0)
                    == section_of(sections, key_lines[index - 1].0) =>
            {
                row_of_key[index - 1]
            }
            None => {
                rows.push(key_lines[index].0);
                rows.len() - 1
            }
        };
        row_of_key.push(row);
    }
    (row_of_key, rows)
}

fn holds_enough_valued_rows(cells: &Cells<'_>, target: &[usize]) -> bool {
    let valued: Vec<usize> = (0..target.len())
        .filter(|&anchor| target[anchor] == anchor)
        .map(|anchor| cells[anchor].iter().filter(|cell| !cell.is_empty()).count())
        .collect();
    let dense = valued
        .iter()
        .filter(|&&count| count >= MIN_ANCHORED_COLUMNS)
        .count();
    dense >= MIN_ANCHORED_ROWS && dense * 2 >= valued.len()
}

pub(super) fn split_unruled_rows<'p>(
    row: Vec<Vec<&'p TextPiece<'p>>>,
    ruled_bands: usize,
) -> Vec<Vec<Vec<&'p TextPiece<'p>>>> {
    let Some(key) = row.iter().position(|cell| !cell.is_empty()) else {
        return vec![row];
    };
    let starts = line_centers(&row[key]);
    let other_columns: Vec<Vec<(f64, f64)>> = row
        .iter()
        .enumerate()
        .filter(|&(col, cell)| col != key && !cell.is_empty())
        .map(|(_, cell)| line_centers(cell))
        .collect();
    let shared_stub = match (starts.as_slice(), other_columns.first()) {
        ([(middle, height)], Some(lines)) if lines.len() >= 2 && other_columns.len() >= 2 => {
            let midpoint = (lines[0].0 + lines[lines.len() - 1].0) / 2.0;
            (middle - midpoint).abs() <= height / 2.0
                && other_columns.iter().skip(1).all(|column| {
                    column.len() == lines.len()
                        && column
                            .iter()
                            .zip(lines)
                            .all(|(&(y, h), &(start, size))| (y - start).abs() <= h.min(size) / 2.0)
                })
        }
        _ => false,
    };
    let starts = if shared_stub {
        &other_columns[0]
    } else {
        if starts.len() < 2
            || starts.len() <= ruled_bands
            || other_columns.is_empty()
            || !starts.iter().all(|&(start, height)| {
                other_columns.iter().all(|lines| {
                    lines
                        .iter()
                        .any(|&(y, h)| (y - start).abs() <= height.min(h) / 2.0)
                })
            })
        {
            return vec![row];
        }
        &starts
    };
    let mut rows = vec![vec![Vec::new(); row.len()]; starts.len()];
    for (col, cell) in row.iter().enumerate() {
        if shared_stub && col == key {
            for record in &mut rows {
                record[col] = cell.clone();
            }
            continue;
        }
        for &piece in cell {
            let (y, height) = (center(piece.bbox).1, piece_height(piece));
            let index = starts
                .partition_point(|&(start, _)| start <= y + height / 2.0)
                .saturating_sub(1);
            rows[index][col].push(piece);
        }
    }
    if shared_stub {
        let mut measures = (key + 1..row.len()).filter(|&col| {
            rows.iter()
                .all(|record| is_numeric_cell(&cell_text(record[col].clone())))
        });
        if measures.nth(1).is_none() {
            return vec![row];
        }
    }
    rows
}

pub(super) fn line_centers(pieces: &[&TextPiece]) -> Vec<(f64, f64)> {
    let mut sorted: Vec<&TextPiece> = pieces.to_vec();
    sorted.sort_by(|a, b| center(a.bbox).1.total_cmp(&center(b.bbox).1));
    let mut lines: Vec<&TextPiece> = Vec::new();
    for piece in sorted {
        if lines.last().is_none_or(|first| !same_line(first, piece)) {
            lines.push(piece);
        }
    }
    lines
        .into_iter()
        .map(|piece| (center(piece.bbox).1, piece_height(piece)))
        .collect()
}

pub(super) fn piece_height(piece: &TextPiece) -> f64 {
    piece.bbox.3 - piece.bbox.1
}

pub(super) fn extend_to_crossing_rulings(boundaries: &mut Vec<f64>, crossing: &[Ruling]) {
    let first = crossing
        .iter()
        .map(|ruling| ruling.start)
        .fold(f64::MAX, f64::min);
    let last = crossing
        .iter()
        .map(|ruling| ruling.end)
        .fold(f64::MIN, f64::max);
    if first < boundaries[0] - SNAP {
        boundaries.insert(0, first);
    }
    if last > boundaries[boundaries.len() - 1] + SNAP {
        boundaries.push(last);
    }
}

pub(super) fn band(boundaries: &[f64], at: f64) -> usize {
    boundaries[1..boundaries.len() - 1]
        .partition_point(|&boundary| boundary <= at)
        .min(boundaries.len() - 2)
}

pub(super) fn has_ruling(rulings: &[Ruling], pos: f64, across: f64) -> bool {
    rulings
        .iter()
        .any(|ruling| (ruling.pos - pos).abs() <= SNAP && ruling.covers(across))
}
