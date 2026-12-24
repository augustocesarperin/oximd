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
    let rotated = pieces.iter().any(|p| p.sideways.is_some());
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
        if rotated && same_width.len() >= MIN_ROW_RULES {
            scanned += pieces.len();
            if scanned > MAX_BAND_RULE_SCAN {
                return tables;
            }
            if let Some(table) = measures::grouped(top, &same_width, vertical, pieces) {
                tables.push(table);
                continue;
            }
        }
        for (inner_rules, bottom) in same_width.iter().enumerate().rev() {
            tests += 1;
            if tests > MAX_BAND_TESTS {
                return tables;
            }
            if vertical_edges_within(vertical, top, bottom) >= MAX_BAND_VERTICAL_EDGES {
                continue;
            }
            let whole_region = inner_rules + 1 == same_width.len();
            if whole_region
                && let Some(table) = grouped_rows(top, &same_width, pieces, &rules[index + 1..])
            {
                tables.push(table);
                break;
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

pub(super) fn grouped_rows(
    top: &Ruling,
    ends: &[&Ruling],
    pieces: &[TextPiece],
    rules: &[&Ruling],
) -> Option<NativeTable> {
    if ends.len() < 2 {
        return None;
    }
    let bbox = (
        top.start - TEXT_MARGIN,
        top.pos,
        top.end + TEXT_MARGIN,
        ends.last()?.pos,
    );
    let mut bands = vec![Vec::new(); ends.len()];
    for piece in pieces {
        let (x, y) = center(piece.bbox);
        if bbox.0 <= x && x <= bbox.2 && bbox.1 < y && y < bbox.3 {
            bands[ends.partition_point(|rule| rule.pos < y)].push(piece);
        }
    }
    if bands.iter().any(|band| !band.iter().any(|p| is_visible(p))) {
        return None;
    }
    let size = text_size(bands[0].iter().copied())?;
    let header = unbroken_runs(&bands[0], size);
    if header.len() >= MIN_ALIGNED_TABLE_CELLS {
        if header.len() >= 4
            && let Some(cells) = nested_groups(&bands, &header, ends, rules, size)
        {
            return Some(NativeTable {
                bbox: Some(bbox),
                score: grid_support(&cells),
                cells,
                table_type: TableType::RuleBounded,
            });
        }
        return aligned_bands(bbox, bands, header, size);
    }
    if ends.len() < MIN_ROW_RULES {
        return None;
    }
    let [names, entries] = header.as_slice() else {
        return None;
    };
    let name_x = names.first()?.bbox.0;
    let value_x = entries.first()?.bbox.0;
    let start = |line: &[&TextPiece]| line.iter().map(|p| p.bbox.0).fold(f64::INFINITY, f64::min);
    let mut cells = Vec::new();
    let mut spanning = false;
    for (index, band) in bands.into_iter().enumerate() {
        let (left, right): (Vec<_>, Vec<_>) = band
            .into_iter()
            .filter(|p| is_visible(p))
            .partition(|p| p.bbox.0 < value_x - SNAP);
        if left
            .iter()
            .any(|p| p.bbox.2 > value_x - size * MIN_ALIGNED_GUTTER_EM)
        {
            return None;
        }
        let labels = text_rows(left);
        let values = text_rows(right);
        if values.is_empty() || labels.len() > 1 || (index == 0 && values.len() != 1) {
            return None;
        }
        let continues_the_page_before = index == 1;
        let mut label = if let Some(line) = labels.into_iter().next() {
            let (y0, y1) = row_extent(&line);
            let midpoint = (row_extent(values.first()?).0 + row_extent(values.last()?).1) / 2.0;
            if (start(&line) - name_x).abs() > SNAP || !(y0..=y1).contains(&midpoint) {
                return None;
            }
            spanning |= values.len() > 1;
            cell_text(line)
        } else if continues_the_page_before {
            String::new()
        } else {
            return None;
        };
        for line in values {
            if (start(&line) - value_x).abs() > SNAP || unbroken_runs(&line, size).len() != 1 {
                return None;
            }
            let value = cell_text(line);
            if value.split_whitespace().count() > MAX_BAND_CELL_WORDS {
                return None;
            }
            cells.push(vec![std::mem::take(&mut label), value]);
        }
    }
    (spanning && !lists_page_numbers(&cells)).then_some(NativeTable {
        bbox: Some(bbox),
        score: grid_support(&cells),
        cells,
        table_type: TableType::RuleBounded,
    })
}

fn nested_groups<'p>(
    bands: &[Vec<&'p TextPiece<'p>>],
    header: &[Vec<&'p TextPiece<'p>>],
    ends: &[&Ruling],
    rules: &[&Ruling],
    size: f64,
) -> Option<Vec<Vec<String>>> {
    let starts: Vec<_> = header.iter().map(|run| run[0].bbox.0).collect();
    let last = starts.len() - 1;
    let dividers: Vec<_> = rules
        .iter()
        .filter(|rule| {
            (rule.start - starts[0]).abs() <= SNAP
                && rule.end > starts[last - 1]
                && rule.end < starts[last] - SNAP
                && rule.pos > ends[0].pos
                && rule.pos < ends[ends.len() - 1].pos
        })
        .map(|rule| rule.pos)
        .collect();
    if dividers.is_empty() || bands[0].iter().any(|p| !same_line(bands[0][0], p)) {
        return None;
    }
    let mut cells = vec![header.iter().cloned().map(cell_text).collect::<Vec<_>>()];
    for (band, pair) in bands[1..].iter().zip(ends.windows(2)) {
        let (top, bottom) = (pair[0].pos, pair[1].pos);
        let mut columns = vec![Vec::new(); starts.len()];
        for &p in band.iter().filter(|p| is_visible(p)) {
            let col = starts
                .partition_point(|x| *x <= p.bbox.0 + SNAP)
                .checked_sub(1)?;
            if p.sideways.is_some() || col < last && p.bbox.2 > starts[col + 1] - SNAP {
                return None;
            }
            columns[col].push(p);
        }
        let mut lines: Vec<_> = columns.into_iter().map(text_rows).collect();
        let mut outer = lines.pop()?;
        let mut inner = lines.remove(0).into_iter();
        let rows = lines.first()?.len();
        if rows == 0 || outer.len() != 1 || lines.iter().any(|col| col.len() != rows) {
            return None;
        }
        let centered = |v: Vec<&TextPiece>, a: f64, b: f64| {
            let (y0, y1) = row_extent(&v);
            (y0 >= a - SNAP && y1 <= b + SNAP && (y0 + y1 - a - b).abs() <= 2. * size)
                .then(|| cell_text(v))
        };
        let mut right = centered(outer.pop()?, top, bottom)?;
        let mut left = top;
        let mut index = 0;
        for edge in dividers
            .iter()
            .copied()
            .filter(|y| *y > top && *y < bottom)
            .chain([bottom])
        {
            let mut label = centered(inner.next()?, left, edge)?;
            let start = index;
            while index < rows {
                let y = center(lines[0][index].first()?.bbox).1;
                if y >= edge {
                    break;
                }
                let mut row = vec![std::mem::take(&mut label)];
                for (col, values) in lines.iter_mut().enumerate() {
                    let line = std::mem::take(&mut values[index]);
                    let x = line.iter().map(|p| p.bbox.0).reduce(f64::min)?;
                    if (x - starts[col + 1]).abs() > SNAP
                        || line
                            .iter()
                            .any(|p| (center(p.bbox).1 - y).abs() > size * 0.3)
                    {
                        return None;
                    }
                    row.push(cell_text(line));
                }
                row.push(std::mem::take(&mut right));
                cells.push(row);
                index += 1;
            }
            if start == index {
                return None;
            }
            left = edge;
        }
        if inner.next().is_some() || index != rows {
            return None;
        }
    }
    Some(cells)
}

fn aligned_bands<'p>(
    bbox: Bbox,
    bands: Vec<Vec<&'p TextPiece<'p>>>,
    header: Vec<Vec<&'p TextPiece<'p>>>,
    size: f64,
) -> Option<NativeTable> {
    if bands[0]
        .iter()
        .any(|p| p.sideways.is_some() || !same_line(bands[0][0], p))
        || bands.iter().flatten().any(|p| p.monospace)
    {
        return None;
    }
    let mut rows = vec![header];
    let mut labels = Vec::new();
    let mut label_origin: Option<f64> = None;
    let groups = bands.len() - 1;
    for band in bands.into_iter().skip(1) {
        let (rotated, body): (Vec<_>, Vec<_>) =
            band.into_iter().partition(|p| p.sideways.is_some());
        let left = body.iter().map(|p| p.bbox.0).reduce(f64::min)?;
        if !rotated.is_empty() {
            let origin = rotated.iter().map(|p| p.bbox.0).reduce(f64::min)?;
            if (origin - *label_origin.get_or_insert(origin)).abs() > SNAP {
                return None;
            }
            labels.push((rows.len(), side_label(rotated, left)?));
        }
        for line in text_rows(body) {
            let runs = unbroken_runs(&line, size);
            let row_names_have_no_header = rows.len() == 1 && runs.len() == rows[0].len() + 1;
            if row_names_have_no_header {
                rows[0].insert(0, Vec::new());
            }
            if runs.len() != rows[0].len() {
                return None;
            }
            rows.push(runs);
        }
    }
    if rows.len() <= MIN_ALIGNED_ROWS || (!labels.is_empty() && labels.len() != groups) {
        return None;
    }
    let columns = rows[0].len();
    for col in 0..columns {
        let mut ranges = [(f64::INFINITY, f64::NEG_INFINITY); 3];
        for run in rows.iter().map(|row| &row[col]).filter(|r| !r.is_empty()) {
            let left = run.first()?.bbox.0;
            let right = run.iter().map(|p| p.bbox.2).reduce(f64::max)?;
            for ((min, max), x) in ranges.iter_mut().zip([left, (left + right) / 2.0, right]) {
                *min = min.min(x);
                *max = max.max(x);
            }
        }
        if ranges.iter().all(|(min, max)| max - min > SNAP) {
            return None;
        }
    }
    let mut cells: Vec<Vec<_>> = rows
        .into_iter()
        .map(|row| row.into_iter().map(cell_text).collect())
        .collect();
    if !labels.is_empty() {
        for row in &mut cells {
            row.insert(0, String::new());
        }
        for (index, label) in labels {
            cells[index][0] = label;
        }
    }
    let mut words = 0;
    for cell in cells.iter().flatten() {
        let count = cell.split_whitespace().count();
        if count > MAX_BAND_CELL_WORDS {
            return None;
        }
        words += count;
    }
    (words as f64 <= MAX_BAND_MEAN_CELL_WORDS * (cells.len() * columns) as f64
        && is_labelled(&cells)
        && !lists_page_numbers(&cells))
    .then_some(NativeTable {
        bbox: Some(bbox),
        score: grid_support(&cells),
        cells,
        table_type: TableType::RuleBounded,
    })
}

pub(super) fn side_label(mut parts: Vec<&TextPiece>, left: f64) -> Option<String> {
    let direction = parts.first()?.sideways?;
    let letters = parts
        .iter()
        .all(|p| (p.bbox.0 - parts[0].bbox.0).abs() <= SNAP && p.text.trim().chars().count() == 1);
    if letters {
        parts.sort_by(|a, b| b.bbox.3.total_cmp(&a.bbox.3));
    } else {
        parts.sort_by(|a, b| a.bbox.0.total_cmp(&b.bbox.0));
    }
    if direction == SidewaysText::RunsDown {
        parts.reverse();
    }
    let mut label = String::new();
    for part in parts {
        if part.sideways != Some(direction) || part.bbox.0 + SNAP > left {
            return None;
        }
        if !letters && !label.is_empty() && !label.ends_with('-') {
            label.push(' ');
        }
        label.push_str(part.text.trim());
    }
    Some(label)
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
        TableType::RuleBounded,
    )
}
