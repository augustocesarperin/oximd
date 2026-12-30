use oximd_core::{Bbox, bbox_union};
use rten_tensor::NdTensor;

use crate::bands::{grouped, without_doubles};
use crate::{SeenTable, Sheet};

const LIKELY: f32 = 0.5;
const MIN_TEXTS: usize = 4;
const MIN_BLANK_BETWEEN_COLUMNS: f64 = 1.2;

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
    let (inside, outside): (Vec<usize>, Vec<usize>) =
        (0..sheet.texts.len()).partition(|&text| told.in_table(text) > LIKELY);
    let mut found = grouped(&inside, |a, b| told.one_table(a, b), |_, _| false);
    for text in outside {
        if let Some(texts) = found
            .iter_mut()
            .find(|texts| stands_between_cells(sheet, told, texts, text))
        {
            texts.push(text);
        }
    }
    found
        .into_iter()
        .filter(|texts| texts.len() >= MIN_TEXTS)
        .filter_map(|texts| table_of(sheet, told, &texts))
        .collect()
}

fn stands_between_cells(sheet: &Sheet, told: &Relations, table: &[usize], text: usize) -> bool {
    let place = sheet.texts[text].bbox;
    let level = Axis::Rows.middle(place);
    let mut row = table
        .iter()
        .filter(|&&other| told.one_band(Axis::Rows, text, other) > LIKELY)
        .map(|&other| sheet.texts[other].bbox)
        .filter(|other| other.1 < level && level < other.3);
    row.clone().any(|other| other.2 <= place.0) && row.any(|other| place.2 <= other.0)
}

fn table_of(sheet: &Sheet, told: &Relations, texts: &[usize]) -> Option<SeenTable> {
    let rows = bands(sheet, told, texts, Axis::Rows);
    let columns = bands(sheet, told, texts, Axis::Columns);
    let mut row_of = vec![None; sheet.texts.len()];
    for (row, texts) in rows.iter().enumerate() {
        for &text in texts {
            row_of[text] = Some(row);
        }
    }
    let in_two_rows = |a: usize, b: usize| {
        let rows = row_of[a].zip(row_of[b]);
        rows.is_some_and(|(one, other)| one != other) && !(told.is_heading(a) && told.is_heading(b))
    };
    let in_two_cells = |a, b| in_two_rows(a, b) || stand_side_by_side(sheet, a, b);
    let cells: Vec<Cell> = grouped(texts, |a, b| told.one_cell(a, b), in_two_cells)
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
    let in_two_bands = |a, b| matches!(axis, Axis::Columns) && stand_side_by_side(sheet, a, b);
    let found = grouped(&single, |a, b| told.one_band(axis, a, b), in_two_bands);
    let mut bands = without_doubles(
        found,
        |text| axis.reach(place(text)),
        |a, b| in_two_bands(a, b) || told.two_cells_across(axis, a, b),
    );
    bands.sort_by(|a, b| middle_of(sheet, a, axis).total_cmp(&middle_of(sheet, b, axis)));
    bands
}

fn stand_side_by_side(sheet: &Sheet, a: usize, b: usize) -> bool {
    let (one, other) = (sheet.texts[a].bbox, sheet.texts[b].bbox);
    let height = (one.3 - one.1).min(other.3 - other.1);
    let shared = one.3.min(other.3) - one.1.max(other.1);
    let blank = one.0.max(other.0) - one.2.min(other.2);
    let says_something = |text: usize| sheet.texts[text].text.contains(char::is_alphanumeric);
    shared > height / 2.0
        && blank > height * MIN_BLANK_BETWEEN_COLUMNS
        && says_something(a)
        && says_something(b)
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
    let held_by = |stands_in: &dyn Fn(&Vec<usize>) -> bool| {
        let first = bands.iter().position(stands_in);
        first.zip(bands.iter().rposition(stands_in))
    };
    let has_a_text_in = |band: &Vec<usize>| cell.iter().any(|text| band.contains(text));
    let goes_with = |band: &Vec<usize>| {
        let pairs = cell.iter().flat_map(|&a| band.iter().map(move |&b| (a, b)));
        let sure: f32 = pairs.map(|(a, b)| told.one_band(axis, a, b)).sum();
        sure / (cell.len() * band.len()) as f32 > LIKELY
    };
    held_by(&has_a_text_in)
        .or_else(|| held_by(&goes_with))
        .unwrap_or_else(|| {
            let middle = middle_of(sheet, cell, axis);
            let away = |band: &usize| (middle_of(sheet, &bands[*band], axis) - middle).abs();
            let nearest = (0..bands.len())
                .min_by(|a, b| away(a).total_cmp(&away(b)))
                .unwrap_or(0);
            (nearest, nearest)
        })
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PlacedText;

    fn told_of(rows: usize, columns: usize) -> (Sheet, Relations) {
        let count = rows * columns;
        let texts = (0..count).map(|at| {
            let (left, top) = (100.0 * (at % columns) as f64, 20.0 * (at / columns) as f64);
            PlacedText {
                bbox: (left, top, left + 40.0, top + 10.0),
                text: at.to_string(),
            }
        });
        let sheet = Sheet {
            width: 400.0,
            height: 200.0,
            texts: texts.collect(),
            ..Sheet::default()
        };
        let mut told = Relations {
            pairs: NdTensor::zeros([1, 4, count, count]),
            kinds: NdTensor::zeros([1, count, 4]),
        };
        let likely = |holds: bool| if holds { 0.99 } else { 0.01 };
        for a in 0..count {
            told.kinds[[0, a, 0]] = 0.99;
            for b in 0..count {
                told.pairs[[0, 0, a, b]] = 0.99;
                told.pairs[[0, 1, a, b]] = likely(a % columns == b % columns);
                told.pairs[[0, 2, a, b]] = likely(a / columns == b / columns);
            }
        }
        (sheet, told)
    }

    #[test]
    fn texts_of_two_rows_are_two_cells_unless_they_are_the_lines_of_a_heading() {
        let (sheet, mut told) = told_of(3, 2);
        (told.pairs[[0, 3, 0, 2]], told.pairs[[0, 3, 2, 0]]) = (0.9, 0.9);

        let rows = tables(&sheet, &told);
        (told.kinds[[0, 0, 1]], told.kinds[[0, 2, 1]]) = (1.0, 1.0);
        let under_a_heading = tables(&sheet, &told);

        let row = |a: usize, b: usize| vec![vec![a], vec![b]];
        assert_eq!(rows[0].cells, [row(0, 1), row(2, 3), row(4, 5)]);
        assert_eq!(under_a_heading[0].cells[0], [vec![0, 2], vec![1]]);
    }

    #[test]
    fn two_numbers_far_apart_on_one_line_stand_in_two_columns_and_a_dollar_sign_in_one() {
        let (mut sheet, mut told) = told_of(3, 3);
        for (a, b) in (0..9).flat_map(|a| (0..9).map(move |b| (a, b))) {
            if a % 3 > 0 && b % 3 > 0 {
                told.pairs[[0, 1, a, b]] = 0.9;
                told.pairs[[0, 3, a, b]] = if a / 3 == b / 3 { 0.9 } else { 0.0 };
            }
        }

        let numbers = tables(&sheet, &told);
        for at in [1, 4, 7] {
            sheet.texts[at].text = "$".to_string();
        }
        let prices = tables(&sheet, &told);

        assert_eq!(numbers[0].cells[0], [vec![0], vec![1], vec![2]]);
        assert_eq!(prices[0].cells[0], [vec![0], vec![1, 2]]);
    }

    #[test]
    fn a_text_between_two_cells_of_a_row_is_in_the_table_and_one_beside_it_is_not() {
        let (mut sheet, mut told) = told_of(3, 4);
        sheet.texts[10].bbox = (200.0, 150.0, 240.0, 160.0);
        for text in [1, 7, 10] {
            told.kinds[[0, text, 0]] = 0.1;
        }
        for other in 0..12 {
            told.pairs[[0, 2, 10, other]] = 0.99;
        }

        let seen = tables(&sheet, &told);

        assert_eq!(seen[0].cells[0], [vec![0], vec![1], vec![2], vec![3]]);
        assert_eq!(seen[0].cells[1], [vec![4], vec![5], vec![6], vec![]]);
        assert_eq!(seen[0].cells[2], [vec![8], vec![9], vec![], vec![11]]);
    }
}
