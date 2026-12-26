use super::compose::{Composed, compose};
use super::structures::{cloned, extent, joined, joined_rows, remove};
use super::*;

const CELL_GAP_EM: f64 = 0.6;
const CASES_MAX_GAP_EM: f64 = 3.0;

fn array_environment(left: char, right: Option<char>) -> Option<&'static str> {
    Some(match (left, right) {
        ('(', Some(')')) => "pmatrix",
        ('[', Some(']')) => "bmatrix",
        ('{', Some('}')) => "Bmatrix",
        ('|', Some('|')) => "vmatrix",
        ('\u{2016}', Some('\u{2016}')) => "Vmatrix",
        ('{', None) => "cases",
        _ => return None,
    })
}

pub(super) fn fold_arrays(items: &mut Vec<Item>) -> bool {
    let mut folded = false;
    loop {
        let mut lefts: Vec<usize> = (0..items.len())
            .filter(|&index| {
                let item = &items[index];
                item.kind == Kind::Delimiter
                    && item.tall
                    && "([{|\u{2016}".contains(item.first_char())
            })
            .collect();
        lefts.sort_by(|&a, &b| items[b].x0.total_cmp(&items[a].x0));
        let Some((made, consumed)) = lefts.into_iter().find_map(|left| array_from(items, left))
        else {
            return folded;
        };
        remove(items, &consumed);
        items.push(made);
        folded = true;
    }
}

fn row_bases(items: &[Item], members: &[usize], full: f64) -> Vec<f64> {
    let mut bases: Vec<f64> = members
        .iter()
        .map(|&index| &items[index])
        .filter(|item| item.size >= 0.9 * full && !item.tall)
        .map(|item| item.base)
        .collect();
    bases.sort_by(|a, b| b.total_cmp(a));
    let mut rows: Vec<f64> = Vec::new();
    for base in bases {
        if rows.last().is_none_or(|&last| last - base > 0.6 * full) {
            rows.push(base);
        }
    }
    rows
}

fn start_after_the_rows(items: &[Item], members: &[usize], full: f64) -> Option<f64> {
    let on_the_row = |&&index: &&usize, base: f64| {
        let item = &items[index];
        item.size >= 0.9 * full && (item.base - base).abs() <= 0.1 * full
    };
    let extents: Vec<(f64, f64)> = row_bases(items, members, full)
        .into_iter()
        .map(|base| {
            let row: Vec<usize> = members
                .iter()
                .filter(|index| on_the_row(index, base))
                .copied()
                .collect();
            extent(items, &row)
        })
        .collect();
    if extents.len() < 3 {
        return None;
    }
    let is_after = |&(at, &(start, _)): &(usize, &(f64, f64))| {
        let others = extents.iter().enumerate().filter(|&(other, _)| other != at);
        others.map(|(_, extent)| extent.1).all(|end| start >= end)
    };
    extents
        .iter()
        .enumerate()
        .find(is_after)
        .map(|(_, extent)| extent.0)
}

fn start_beside_the_rows(items: &[Item], members: &[usize], full: f64) -> Option<f64> {
    let mut order = members.to_vec();
    order.sort_by(|&a, &b| items[a].x0.total_cmp(&items[b].x0));
    let mut reach = f64::NEG_INFINITY;
    let mut starts = Vec::new();
    for (at, &index) in order.iter().enumerate() {
        if at > 0 && items[index].x0 - reach > CELL_GAP_EM * full {
            starts.push(at);
        }
        reach = reach.max(items[index].x1);
    }
    let lacks_one_of = |bases: &[f64], others: &[f64]| {
        others
            .iter()
            .any(|other| bases.iter().all(|base| (base - other).abs() > 0.1 * full))
    };
    starts
        .iter()
        .enumerate()
        .find(|&(at, &start)| {
            let end = starts.get(at + 1).copied().unwrap_or(order.len());
            let rows = row_bases(items, &order[..start], full);
            let beside = row_bases(items, &order[start..end], full);
            lacks_one_of(&rows, &beside) && lacks_one_of(&beside, &rows)
        })
        .map(|(_, &start)| items[order[start]].x0)
}

fn array_from(items: &[Item], left: usize) -> Option<(Item, Vec<usize>)> {
    let open = &items[left];
    let size = open.size;
    let height = open.top - open.bottom;
    let within = |item: &Item| {
        let middle = (item.base + item.top.min(item.base + 0.7 * item.size)) / 2.0;
        middle > open.bottom && middle < open.top
    };
    let right = (0..items.len())
        .filter(|&index| {
            let item = &items[index];
            index != left
                && item.kind == Kind::Delimiter
                && item.tall
                && item.x0 >= open.x1
                && ")]}|\u{2016}".contains(item.first_char())
                && (item.top - open.top).abs() <= 0.2 * height
                && (item.bottom - open.bottom).abs() <= 0.2 * height
        })
        .min_by(|&a, &b| items[a].x0.total_cmp(&items[b].x0));
    let environment = array_environment(
        open.first_char(),
        right.map(|index| items[index].first_char()),
    )
    .or_else(|| array_environment(open.first_char(), None))?;
    let right = if environment == "cases" { None } else { right };
    let end = right.map_or(f64::INFINITY, |index| items[index].x0 + 0.1 * size);
    let mut members: Vec<usize> = (0..items.len())
        .filter(|&index| {
            let item = &items[index];
            index != left
                && Some(index) != right
                && item.x0 >= open.x1 - 0.1 * size
                && item.x1 <= end
                && within(item)
        })
        .collect();
    let full = members
        .iter()
        .map(|&index| items[index].size)
        .fold(0.0, f64::max);
    if right.is_none() {
        for start in [start_after_the_rows, start_beside_the_rows] {
            if let Some(start) = start(items, &members, full) {
                members.retain(|&index| items[index].x0 < start);
            }
        }
    }
    let mut spans: Vec<(f64, f64)> = members
        .iter()
        .map(|&index| (items[index].x0, items[index].x1))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut columns: Vec<(f64, f64)> = Vec::new();
    for (start, finish) in spans {
        match columns.last_mut() {
            Some(column) if start - column.1 <= CELL_GAP_EM * full => {
                column.1 = column.1.max(finish)
            }
            Some(column) if right.is_none() && start - column.1 > CASES_MAX_GAP_EM * full => break,
            _ => columns.push((start, finish)),
        }
    }
    let reach = columns.last().map_or(f64::NEG_INFINITY, |column| column.1);
    if environment == "cases" && columns.len() > 2 {
        columns.truncate(2);
        columns[1].1 = reach;
    }
    members.retain(|&index| items[index].x1 <= reach);
    let rows = row_bases(items, &members, full);
    if rows.len() < 2 {
        return None;
    }
    let mut cells: Vec<Vec<Vec<usize>>> = vec![vec![Vec::new(); columns.len()]; rows.len()];
    for &index in &members {
        let item = &items[index];
        let row = (0..rows.len()).min_by(|&a, &b| {
            (rows[a] - item.base)
                .abs()
                .total_cmp(&(rows[b] - item.base).abs())
        })?;
        let centre = item.center();
        let column = columns
            .iter()
            .position(|&(start, finish)| centre >= start && centre <= finish)?;
        cells[row][column].push(index);
    }
    let mut body = Vec::with_capacity(rows.len());
    let mut plain = Vec::with_capacity(rows.len());
    for row in &cells {
        let read: Vec<Composed> = row
            .iter()
            .map(|cell| compose(cloned(items, cell)))
            .collect();
        let tex: Vec<&str> = read.iter().map(|cell| cell.tex.as_str()).collect();
        let text: Vec<&str> = read.iter().map(|cell| cell.plain.as_str()).collect();
        body.push(tex.join(" & "));
        plain.push(text.join(" "));
    }
    let mut consumed = members;
    consumed.push(left);
    consumed.extend(right);
    let base = (open.top + open.bottom) / 2.0 - AXIS_HEIGHT_EM * size;
    let tex = format!(
        "\\begin{{{environment}}}{}\\end{{{environment}}}",
        joined_rows(&body, " \\\\ ")
    );
    let array = Item {
        bottom: open.bottom,
        top: open.top,
        ..joined(
            items,
            &consumed,
            (base, full.max(size)),
            tex,
            plain.join("; "),
        )
    };
    Some((array, consumed))
}
