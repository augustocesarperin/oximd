use oximd_core::{Bbox, bbox_union};
use rten_tensor::NdTensor;

use crate::bands::{grouped, without_doubles};
use crate::{SeenTable, Sheet};

const LIKELY: f32 = 0.5;
const MIN_TEXTS: usize = 4;

pub(crate) struct Relations {
    pub pairs: NdTensor<f32, 4>,
    pub kinds: NdTensor<f32, 3>,
}

#[derive(Clone, Copy)]
enum Axis {
    Columns,
    Rows,
}

struct Cell {
    texts: Vec<usize>,
    rows: (usize, usize),
    columns: (usize, usize),
}

impl Relations {
    fn in_table(&self, text: usize) -> f32 {
        self.kinds[[0, text, 0]] + self.kinds[[0, text, 1]]
    }

    fn is_heading(&self, text: usize) -> bool {
        self.kinds[[0, text, 1]] > self.kinds[[0, text, 0]]
    }

    fn spans_several(&self, axis: Axis, text: usize) -> bool {
        self.kinds[[0, text, 2 + axis as usize]] > LIKELY
    }

    fn one_table(&self, a: usize, b: usize) -> f32 {
        self.pairs[[0, 0, a, b]]
    }

    fn one_band(&self, axis: Axis, a: usize, b: usize) -> f32 {
        self.pairs[[0, 1 + axis as usize, a, b]]
    }

    fn one_cell(&self, a: usize, b: usize) -> f32 {
        self.pairs[[0, 3, a, b]]
    }

    fn certainty(&self, texts: &[usize]) -> f64 {
        let decided = |likely: f32| f64::from((likely - LIKELY).abs() / LIKELY);
        let mean = |values: Vec<f64>| values.iter().sum::<f64>() / values.len() as f64;
        let pairs = texts.iter().enumerate().flat_map(|(at, &a)| {
            texts[at + 1..].iter().map(move |&b| {
                let band = |axis| decided(self.one_band(axis, a, b));
                (band(Axis::Rows) + band(Axis::Columns)) / 2.0
            })
        });
        let inside = texts.iter().map(|&text| decided(self.in_table(text)));
        mean(pairs.collect()).min(mean(inside.collect()))
    }

    fn two_cells_across(&self, axis: Axis, a: usize, b: usize) -> bool {
        let other = match axis {
            Axis::Columns => Axis::Rows,
            Axis::Rows => Axis::Columns,
        };
        self.one_band(other, a, b) > LIKELY && self.one_cell(a, b) < LIKELY
    }
}

impl Axis {
    fn reach(self, bbox: Bbox) -> (f64, f64) {
        match self {
            Axis::Columns => (bbox.0, bbox.2),
            Axis::Rows => (bbox.1, bbox.3),
        }
    }

    fn middle(self, bbox: Bbox) -> f64 {
        let (start, end) = self.reach(bbox);
        (start + end) / 2.0
    }
}

pub(crate) fn tables(sheet: &Sheet, told: &Relations) -> Vec<SeenTable> {
    let inside: Vec<usize> = (0..sheet.texts.len())
        .filter(|&text| told.in_table(text) > LIKELY)
        .collect();
    grouped(&inside, |a, b| told.one_table(a, b), |_, _| false)
        .into_iter()
        .filter(|texts| texts.len() >= MIN_TEXTS)
        .filter_map(|texts| table_of(sheet, told, &texts))
        .collect()
}

fn table_of(sheet: &Sheet, told: &Relations, texts: &[usize]) -> Option<SeenTable> {
    let rows = bands(sheet, told, texts, Axis::Rows);
    let columns = bands(sheet, told, texts, Axis::Columns);
    let cells: Vec<Cell> = grouped(texts, |a, b| told.one_cell(a, b), |_, _| false)
        .into_iter()
        .map(|texts| Cell {
            rows: first_and_last_band(sheet, told, &texts, &rows, Axis::Rows),
            columns: first_and_last_band(sheet, told, &texts, &columns, Axis::Columns),
            texts,
        })
        .collect();
    let placed = laid_out(sheet, cells, rows.len(), columns.len());
    let heading_rows = heading_rows(told, &placed);
    let (cells, heading_rows) = without_empty_bands(placed, heading_rows);
    if cells.len() < 2 || cells[0].len() < 2 {
        return None;
    }
    let bbox = texts
        .iter()
        .map(|&text| sheet.texts[text].bbox)
        .reduce(bbox_union)?;
    Some(SeenTable {
        bbox,
        cells,
        heading_rows,
        certainty: told.certainty(texts),
    })
}

fn bands(sheet: &Sheet, told: &Relations, texts: &[usize], axis: Axis) -> Vec<Vec<usize>> {
    let place = |text: usize| sheet.texts[text].bbox;
    let mut single: Vec<usize> = texts
        .iter()
        .copied()
        .filter(|&text| !told.spans_several(axis, text))
        .collect();
    if single.is_empty() {
        single = texts.to_vec();
    }
    let found = grouped(&single, |a, b| told.one_band(axis, a, b), |_, _| false);
    let mut bands = without_doubles(
        found,
        |text| axis.reach(place(text)),
        |a, b| told.two_cells_across(axis, a, b),
    );
    bands.sort_by(|a, b| middle_of(sheet, a, axis).total_cmp(&middle_of(sheet, b, axis)));
    bands
}

fn middle_of(sheet: &Sheet, texts: &[usize], axis: Axis) -> f64 {
    let mut middles: Vec<f64> = texts
        .iter()
        .map(|&text| axis.middle(sheet.texts[text].bbox))
        .collect();
    middles.sort_by(f64::total_cmp);
    middles[middles.len() / 2]
}

fn first_and_last_band(
    sheet: &Sheet,
    told: &Relations,
    cell: &[usize],
    bands: &[Vec<usize>],
    axis: Axis,
) -> (usize, usize) {
    let stands_in = |band: &Vec<usize>| {
        let sure: f32 = cell
            .iter()
            .flat_map(|&a| band.iter().map(move |&b| (a, b)))
            .map(|(a, b)| {
                if a == b {
                    0.0
                } else {
                    told.one_band(axis, a, b)
                }
            })
            .sum();
        cell.iter().any(|text| band.contains(text))
            || sure / (cell.len() * band.len()) as f32 > LIKELY
    };
    let mut held = (0..bands.len()).filter(|&band| stands_in(&bands[band]));
    match held.next() {
        Some(first) => (first, held.next_back().unwrap_or(first)),
        None => {
            let middle = middle_of(sheet, cell, axis);
            let away = |band: &usize| (middle_of(sheet, &bands[*band], axis) - middle).abs();
            let nearest = (0..bands.len())
                .min_by(|a, b| away(a).total_cmp(&away(b)))
                .unwrap_or(0);
            (nearest, nearest)
        }
    }
}

fn laid_out(
    sheet: &Sheet,
    mut cells: Vec<Cell>,
    rows: usize,
    columns: usize,
) -> Vec<Vec<Vec<usize>>> {
    let area =
        |cell: &Cell| (cell.rows.1 - cell.rows.0 + 1) * (cell.columns.1 - cell.columns.0 + 1);
    let top = |cell: &Cell| {
        let tops = cell.texts.iter().map(|&text| sheet.texts[text].bbox.1);
        tops.fold(f64::MAX, f64::min)
    };
    cells.sort_by(|a, b| {
        area(a)
            .cmp(&area(b))
            .then_with(|| top(a).total_cmp(&top(b)))
    });
    let mut owner: Vec<Vec<Option<(usize, usize)>>> = vec![vec![None; columns]; rows];
    let mut grid = vec![vec![Vec::new(); columns]; rows];
    for cell in cells {
        let mut places = (cell.rows.0..=cell.rows.1)
            .flat_map(|row| (cell.columns.0..=cell.columns.1).map(move |column| (row, column)));
        let first = places
            .clone()
            .find(|&(row, column)| owner[row][column].is_none());
        let Some((row, column)) = first else {
            if let Some((row, column)) = places.next().and_then(|(row, column)| owner[row][column])
            {
                grid[row][column].extend(cell.texts);
            }
            continue;
        };
        let free = |owner: &[Vec<Option<(usize, usize)>>], row: usize, column: usize| {
            row <= cell.rows.1 && column <= cell.columns.1 && owner[row][column].is_none()
        };
        let last_row = (row..)
            .take_while(|&row| free(&owner, row, column))
            .last()
            .unwrap_or(row);
        let last_column = (column..)
            .take_while(|&column| (row..=last_row).all(|row| free(&owner, row, column)))
            .last()
            .unwrap_or(column);
        for line in &mut owner[row..=last_row] {
            line[column..=last_column].fill(Some((row, column)));
        }
        grid[row][column] = cell.texts;
    }
    grid
}

fn heading_rows(told: &Relations, grid: &[Vec<Vec<usize>>]) -> usize {
    grid.iter()
        .take_while(|row| {
            let mut cells = 0;
            let mut headings = 0;
            for texts in row.iter().filter(|texts| !texts.is_empty()) {
                let heads = texts.iter().filter(|&&text| told.is_heading(text)).count();
                cells += 1;
                headings += usize::from(heads * 2 >= texts.len());
            }
            headings * 2 > cells
        })
        .count()
}

fn without_empty_bands(
    mut grid: Vec<Vec<Vec<usize>>>,
    heading_rows: usize,
) -> (Vec<Vec<Vec<usize>>>, usize) {
    let filled = |row: &Vec<Vec<usize>>| row.iter().any(|texts| !texts.is_empty());
    let headings = grid[..heading_rows]
        .iter()
        .filter(|row| filled(row))
        .count();
    grid.retain(filled);
    let columns = grid.first().map_or(0, Vec::len);
    let used: Vec<bool> = (0..columns)
        .map(|column| grid.iter().any(|row| !row[column].is_empty()))
        .collect();
    for row in &mut grid {
        let mut used = used.iter();
        row.retain(|_| *used.next().unwrap_or(&true));
    }
    (grid, headings)
}
