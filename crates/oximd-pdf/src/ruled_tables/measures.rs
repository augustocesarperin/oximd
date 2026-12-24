use super::*;

type Run<'p> = Vec<&'p TextPiece<'p>>;

fn midpoint(run: &Run<'_>) -> f64 {
    let right = run.iter().map(|p| p.bbox.2).fold(f64::MIN, f64::max);
    (run[0].bbox.0 + right) / 2.
}

pub(super) fn grouped(
    top: &Ruling,
    ends: &[&Ruling],
    vertical: &[Ruling],
    pieces: &[TextPiece],
) -> Option<NativeTable> {
    let mut bands = vec![Vec::new(); ends.len()];
    for piece in pieces.iter().filter(|p| is_visible(p)) {
        let (x, y) = center(piece.bbox);
        if top.start <= x && x <= top.end && top.pos < y && y < ends.last()?.pos {
            bands[ends.partition_point(|r| r.pos < y)].push(piece);
        }
    }
    let labelled = |band: &Run<'_>| band.iter().any(|p| p.sideways.is_some());
    let first = bands.iter().position(labelled)?;
    if !(1..=MAX_HEADER_ROWS).contains(&first) {
        return None;
    }
    let mut headers = text_rows(bands[..first].concat());
    let leaf = headers.pop()?;
    let size = text_size(leaf.iter().copied())?;
    let runs = unbroken_runs(&leaf, size);
    if runs.len() < MIN_ANCHORED_COLUMNS + 1 || headers.len() >= MAX_HEADER_ROWS {
        return None;
    }
    let x: Vec<_> = runs.iter().map(midpoint).collect();
    let mut names: Vec<_> = runs.into_iter().map(cell_text).collect();
    for level in headers.into_iter().rev() {
        prefix_groups(&mut names, &x, unbroken_runs(&level, size))?;
    }
    let mut cells = vec![names];
    let mut end = first;
    let mut shared = None;
    while end < bands.len() && labelled(&bands[end]) {
        let band = std::mem::take(&mut bands[end]);
        let (rotated, values): (Vec<_>, Vec<_>) =
            band.into_iter().partition(|p| p.sideways.is_some());
        let label = side_label(rotated, x[1] - SNAP)?;
        let (rows, spanning) = records(values, &x, size, vertical, &label)?;
        if *shared.get_or_insert(spanning) != spanning {
            return None;
        }
        cells.extend(rows);
        end += 1;
    }
    if end - first < MIN_ANCHORED_ROWS {
        return None;
    }
    while let Some(summary) = bands.get(end).and_then(|b| summary_row(b, &x, size)) {
        cells.push(summary);
        end += 1;
    }
    let bbox = (
        top.start - TEXT_MARGIN,
        top.pos - TEXT_MARGIN,
        top.end + TEXT_MARGIN,
        ends[end - 1].pos + TEXT_MARGIN,
    );
    Some(NativeTable {
        bbox: Some(bbox),
        score: grid_support(&cells),
        cells,
        table_type: TableType::RuleBounded,
    })
}

fn prefix_groups(names: &mut [String], x: &[f64], groups: Vec<Run<'_>>) -> Option<()> {
    let width = (1..=x.len().checked_div(groups.len())?).find(|&n| {
        let start = x.len() - groups.len() * n;
        groups.iter().enumerate().all(|(i, run)| {
            let at = start + n * i;
            (midpoint(run) - (x[at] + x[at + n - 1]) / 2.).abs() <= SNAP
        })
    })?;
    let start = names.len() - width * groups.len();
    for (group, columns) in groups
        .into_iter()
        .zip(names[start..].chunks_exact_mut(width))
    {
        let title = cell_text(group);
        if title.is_empty() || title.split_whitespace().count() > MAX_SPANNING_HEADER_WORDS {
            return None;
        }
        for name in columns {
            *name = format!("{title} {name}");
        }
    }
    Some(())
}

fn records(
    values: Run<'_>,
    x: &[f64],
    size: f64,
    vertical: &[Ruling],
    label: &str,
) -> Option<(Vec<Vec<String>>, Option<usize>)> {
    let lines = text_rows(values);
    if lines.len() < MIN_ANCHORED_ROWS {
        return None;
    }
    let y = |line: &Run<'_>| center(line[0].bbox).1;
    let (top, bottom) = (y(lines.first()?), y(lines.last()?));
    let mut rows = Vec::with_capacity(lines.len());
    let mut shared = None;
    for line in &lines {
        let runs = unbroken_runs(line, size);
        if runs.len() < MIN_ANCHORED_COLUMNS || !(x.len() - 2..x.len()).contains(&runs.len()) {
            return None;
        }
        let mut row = vec![String::new(); x.len()];
        row[0] = label.to_owned();
        let mut col = 1;
        for run in runs {
            let at = midpoint(&run);
            if (at - x.get(col)?).abs() > SNAP {
                if col == 1 || *shared.get_or_insert(col) != col {
                    return None;
                }
                col += 1;
            }
            if (at - x.get(col)?).abs() > SNAP {
                return None;
            }
            let value = cell_text(run);
            if !is_numeric_cell(&value) || value.contains(char::is_whitespace) {
                return None;
            }
            row[col] = value;
            col += 1;
        }
        if col != x.len() {
            return None;
        }
        rows.push(row);
    }
    if let Some(col) = shared {
        let mut filled = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| !row[col].is_empty());
        let (index, row) = filled.next()?;
        let divided = |left, right| {
            vertical
                .iter()
                .any(|r| left < r.pos && r.pos < right && r.covers(top) && r.covers(bottom))
        };
        let stands_alone = filled.next().is_none();
        let is_centred = (y(&lines[index]) - (top + bottom) / 2.).abs() <= SNAP;
        let has_dividers = divided(x[col - 1], x[col]) && divided(x[col], x[col + 1]);
        if lines.len() < MIN_ALIGNED_ROWS || !stands_alone || !is_centred || !has_dividers {
            return None;
        }
        let value = row[col].clone();
        for record in &mut rows {
            record[col].clone_from(&value);
        }
    }
    Some((rows, shared))
}

fn summary_row(line: &Run<'_>, x: &[f64], size: f64) -> Option<Vec<String>> {
    let base = line.first()?;
    if line
        .iter()
        .any(|p| p.sideways.is_some() || !same_line(base, p))
    {
        return None;
    }
    let mut runs = unbroken_runs(line, size).into_iter();
    let title = runs.next()?;
    if runs.len() + 2 != x.len() || midpoint(&title) >= x[1] {
        return None;
    }
    let mut row = vec![cell_text(title), String::new()];
    if !row[0].chars().any(char::is_alphabetic) {
        return None;
    }
    for (run, at) in runs.zip(&x[2..]) {
        if (midpoint(&run) - at).abs() > SNAP {
            return None;
        }
        let value = cell_text(run);
        if !is_numeric_cell(&value) {
            return None;
        }
        row.push(value);
    }
    Some(row)
}
