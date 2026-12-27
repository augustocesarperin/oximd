use std::sync::OnceLock;

use oximd_core::bbox_union;
use oximd_tables::{MAX_TEXTS, PlacedText, Rule, SeenTable, Sheet, TableReader};

use super::*;

#[cfg(test)]
mod tests;

const WIDER_THAN_A_MONOSPACED_SPACE_EM: f64 = 0.65;
const MIN_SPACE_EM: f64 = 0.15;
const EDGE_TOLERANCE: f64 = 0.5;
const MAX_EDGE_SHIFT_EM: f64 = 0.1;
const LINES_AROUND: usize = 3;
const LETTER_TOP_EM: f64 = 0.76;
const LETTER_BOTTOM_EM: f64 = 0.15;
const MIN_PARTED_LINES: usize = 3;
const MIN_KEPT_APART: f64 = 0.6;
const MAX_CODE_SHARE: f64 = 0.5;
const MAX_LOOSE_SHARE: f64 = 0.2;
const MIN_CONTENTS_ENTRIES: usize = 5;
const MIN_CONTENTS_SHARE: f64 = 0.6;
const MIN_RISING_SHARE: f64 = 0.9;
const MIN_FULL_ROWS: usize = 2;
const MIN_FULL_ROW_SHARE: f64 = 0.3;
const MAX_CROSSED_SHARE: f64 = 0.2;
const MIN_CERTAINTY: f64 = 0.8;

type Run<'p> = Vec<&'p TextPiece<'p>>;

pub(crate) fn with_learned_tables(
    mut tables: Vec<NativeTable>,
    pieces: &[TextPiece],
    paths: &PathCollector,
    page_top: f64,
    page: Bbox,
    text_columns: &[Bbox],
) -> Vec<NativeTable> {
    let drawn = rulings(&paths.segments, page_top);
    let lines = lines_of(pieces, &drawn.1);
    let readings: Vec<Reading> = tables
        .iter()
        .map(|table| Reading::of(table, &lines))
        .collect();
    if !leaves_parted_lines(&lines, &readings, text_columns) {
        return tables;
    }
    let mut learned = learned_tables(&lines, pieces, &drawn, page);
    learned.retain(|table| {
        let gives_way = |(ours, reading): (&NativeTable, &Reading)| {
            !overlaps(area_of(table), reading.area)
                || !reading.is_well_drawn && keeps_more_apart(table, ours, &lines)
        };
        !stands_in_two_columns(area_of(table), text_columns)
            && tables.iter().zip(&readings).all(gives_way)
    });
    tables.retain(|ours| {
        let mut others = learned.iter().map(area_of);
        !others.any(|other| overlaps(area_of(ours), other))
    });
    tables.append(&mut learned);
    tables
}

struct Reading {
    area: Bbox,
    missed: usize,
    is_well_drawn: bool,
}

impl Reading {
    fn of(table: &NativeTable, lines: &[Vec<Run>]) -> Self {
        let area = area_of(table);
        let (kept, parted) = lines_kept_apart(table, area, lines);
        Self {
            area,
            missed: parted - kept,
            is_well_drawn: table.table_type == TableType::Ruled
                && kept as f64 >= parted as f64 * MIN_KEPT_APART,
        }
    }
}

fn area_of(table: &NativeTable) -> Bbox {
    table.bbox.unwrap_or_default()
}

fn stands_in_two_columns(table: Bbox, text_columns: &[Bbox]) -> bool {
    let held: Vec<Bbox> = text_columns
        .iter()
        .copied()
        .filter(|&column| overlaps(table, column))
        .collect();
    let is_left_of =
        |left: Bbox, right: Bbox| left.2 <= right.0 + SNAP && left.1 < right.3 && right.1 < left.3;
    held.iter()
        .any(|&left| held.iter().any(|&right| is_left_of(left, right)))
}

fn keeps_more_apart(table: &NativeTable, ours: &NativeTable, lines: &[Vec<Run>]) -> bool {
    let both = bbox_union(area_of(table), area_of(ours));
    let kept = |table| lines_kept_apart(table, both, lines).0;
    kept(table) > kept(ours)
}

fn lines_kept_apart(table: &NativeTable, area: Bbox, lines: &[Vec<Run>]) -> (usize, usize) {
    let bare = |text: &str| -> String { text.split_whitespace().collect() };
    let rows: Vec<Vec<String>> = table
        .cells
        .iter()
        .map(|row| row.iter().map(|cell| bare(cell)).collect())
        .collect();
    let is_inside = |run: &&Run| contains(area, extent(run.iter().map(|piece| piece.bbox)));
    let lines: Vec<Vec<Run>> = lines
        .iter()
        .map(|line| line.iter().filter(is_inside).cloned().collect())
        .filter(|line: &Vec<Run>| !line.is_empty())
        .collect();
    let mut parted = 0;
    let mut kept = 0;
    for (at, runs) in lines.iter().enumerate() {
        let stretched: Vec<f64> = runs
            .windows(2)
            .filter(|pair| is_run_across(&pair[0], &pair[1], lines_around(&lines, at)))
            .map(|pair| blank_between(&pair[0], &pair[1]))
            .collect();
        let first_words: Vec<String> = runs
            .chunk_by(|before, after| {
                let blank = blank_between(before, after);
                stretched
                    .iter()
                    .any(|other| (blank - other).abs() <= EDGE_TOLERANCE)
            })
            .filter_map(|runs| {
                let text = cell_text(runs.concat());
                text.split_whitespace().next().map(str::to_string)
            })
            .collect();
        if first_words.len() < 2 {
            continue;
        }
        parted += 1;
        kept += usize::from(rows.iter().any(|row| {
            let mut cells = row.iter();
            first_words
                .iter()
                .all(|word| cells.any(|cell| cell.contains(word)))
        }));
    }
    (kept, parted)
}

fn blank_between(before: &Run, after: &Run) -> f64 {
    run_extent(after).0 - run_extent(before).1
}

fn is_run_across<'l>(
    before: &Run,
    after: &Run,
    mut around: impl Iterator<Item = &'l Vec<Run<'l>>>,
) -> bool {
    let (from, to) = (run_extent(before).1, run_extent(after).0);
    let goes_across = |(start, end)| start < from && to < end;
    around.any(|runs| places_of(runs).into_iter().any(goes_across))
}

fn places_of(line: &[Run]) -> Vec<(f64, f64)> {
    line.iter().map(|run| run_extent(run)).collect()
}

fn lines_around<L>(lines: &[L], at: usize) -> impl Iterator<Item = &L> {
    let above = lines[..at].iter().rev().take(LINES_AROUND);
    above.chain(lines[at + 1..].iter().take(LINES_AROUND))
}

struct PartedLine {
    texts: Vec<(f64, f64)>,
    blanks: Vec<(f64, f64)>,
    size: f64,
    is_settled: bool,
}

fn leaves_parted_lines(lines: &[Vec<Run>], ours: &[Reading], text_columns: &[Bbox]) -> bool {
    let lines: Vec<PartedLine> = lines
        .iter()
        .filter(|line| !line.is_empty())
        .map(|line| parted_line(line, ours, text_columns))
        .collect();
    (0..lines.len()).any(|at| {
        let mut blanks = lines[at].blanks.iter();
        blanks.any(|&blank| parts_lines_left_open(blank, &lines[at..]))
    })
}

fn parted_line(line: &[Run], ours: &[Reading], text_columns: &[Bbox]) -> PartedLine {
    let box_of = |line: &[Run]| extent(line.iter().flatten().map(|piece| piece.bbox));
    let mut holders = ours.iter().filter(|ours| contains(ours.area, box_of(line)));
    if holders.clone().any(|ours| ours.is_well_drawn) {
        return PartedLine {
            texts: vec![(f64::MIN, f64::MAX)],
            blanks: Vec::new(),
            size: 0.0,
            is_settled: true,
        };
    }
    let blanks_in = |column: &Bbox| {
        let is_held = |run: &&Run| overlaps(*column, box_of(std::slice::from_ref(*run)));
        let held = line.iter().filter(is_held).cloned().collect();
        blanks_of(&without_its_mark(held))
    };
    PartedLine {
        texts: places_of(line),
        blanks: text_columns.iter().flat_map(blanks_in).collect(),
        size: text_size(line.iter().flatten().copied()).unwrap_or_default(),
        is_settled: holders.any(|ours| ours.missed < MIN_PARTED_LINES),
    }
}

fn without_its_mark(mut line: Vec<Run>) -> Vec<Run> {
    let marks_an_item = |run: &Run| {
        let text = cell_text(run.clone());
        let label = text.trim_matches(['(', ')', '.', ':', '[', ']']);
        let is_sign = |ch: char| !ch.is_alphabetic() && !ch.is_ascii_digit();
        label.chars().count() <= 3 && (label.len() < text.len() || text.chars().all(is_sign))
    };
    if line.len() > 1 && marks_an_item(&line[0]) {
        line.remove(0);
    }
    line
}

fn blanks_of(line: &[Run]) -> Vec<(f64, f64)> {
    if line.iter().flatten().all(|piece| piece.monospace) {
        return Vec::new();
    }
    let places = places_of(line);
    places
        .windows(2)
        .map(|pair| (pair[0].1, pair[1].0))
        .collect()
}

fn parts_lines_left_open(mut strip: (f64, f64), lines: &[PartedLine]) -> bool {
    let mut parted = 0;
    let mut is_wide = false;
    let mut is_left_open = false;
    for line in lines {
        for &(start, end) in &line.texts {
            if start < strip.1 && strip.0 < end {
                let is_wider_before = start - strip.0 > strip.1 - end;
                strip = if is_wider_before {
                    (strip.0, start)
                } else {
                    (end, strip.1)
                };
            }
        }
        if strip.1 - strip.0 < SNAP {
            return false;
        }
        let holds_the_strip = |&&(from, to): &&(f64, f64)| from <= strip.0 && strip.1 <= to;
        if let Some((from, to)) = line.blanks.iter().find(holds_the_strip) {
            parted += 1;
            is_wide |= to - from >= line.size * MIN_GUTTER_EM;
            is_left_open |= !line.is_settled;
        }
        if parted >= MIN_PARTED_LINES && is_wide && is_left_open {
            return true;
        }
    }
    false
}

fn learned_tables(
    lines: &[Vec<Run>],
    pieces: &[TextPiece],
    rulings: &(Vec<Ruling>, Vec<Ruling>),
    page: Bbox,
) -> Vec<NativeTable> {
    static READER: OnceLock<Option<TableReader>> = OnceLock::new();
    let Some(reader) = READER.get_or_init(|| TableReader::built_in().ok()) else {
        return Vec::new();
    };
    let runs: Vec<Run> = lines.iter().flatten().cloned().collect();
    let seen = reader.read(&sheet_of(&runs, rulings, page));
    let seen = seen.unwrap_or_default();
    let body_size = text_size(pieces.iter()).unwrap_or_default();
    seen.iter()
        .filter(|table| table.certainty >= MIN_CERTAINTY)
        .filter_map(|table| table_of(table, &runs, pieces))
        .filter(|table| on_the_page(table, Some(page)))
        .filter(|table| set_at_reading_size(table, pieces, body_size, MIN_TABLE_TEXT_RATIO))
        .collect()
}

fn lines_of<'p>(pieces: &'p [TextPiece<'p>], down: &[Ruling]) -> Vec<Vec<Run<'p>>> {
    let level = pieces.iter().filter(|piece| piece.sideways.is_none());
    let (lines, blanks): (Vec<Vec<Run>>, Vec<Run>) = text_lines(level.collect())
        .into_iter()
        .map(|line| {
            let (seen, blank): (Run, Run) = line.into_iter().partition(|piece| is_visible(piece));
            let size = text_size(seen.iter().copied()).unwrap_or_default();
            (
                runs_apart(&seen, size * WIDER_THAN_A_MONOSPACED_SPACE_EM),
                blank,
            )
        })
        .unzip();
    if lines.iter().map(Vec::len).sum::<usize>() > MAX_TEXTS {
        return Vec::new();
    }
    let places: Vec<Vec<(f64, f64)>> = lines.iter().map(|runs| places_of(runs)).collect();
    let parted = lines.iter().enumerate().map(|(at, runs)| {
        let part = |run: &Run<'p>| -> Vec<Run<'p>> {
            run.chunk_by(|before, after| {
                !start_on_two_sides_of_a_line(before, after, down)
                    && !begins_a_column(before, after, lines_around(&places, at))
            })
            .map(<[_]>::to_vec)
            .flat_map(values_apart)
            .collect()
        };
        runs.iter().flat_map(part).collect::<Vec<Run>>()
    });
    parted
        .zip(blanks)
        .map(|(mut runs, blank)| {
            for run in &mut runs {
                let (left, right) = run_extent(run);
                let within = |piece: &&TextPiece| (left..right).contains(&center(piece.bbox).0);
                run.extend(blank.iter().copied().filter(within));
            }
            runs
        })
        .collect()
}

fn start_on_two_sides_of_a_line(before: &TextPiece, after: &TextPiece, down: &[Ruling]) -> bool {
    let (_, y) = center(after.bbox);
    let between = (before.bbox.0 + EDGE_TOLERANCE)..=(after.bbox.0 + EDGE_TOLERANCE);
    down.iter()
        .any(|line| between.contains(&line.pos) && line.start <= y && y <= line.end)
}

fn begins_a_column<'l>(
    before: &TextPiece,
    after: &TextPiece,
    around: impl Iterator<Item = &'l Vec<(f64, f64)>>,
) -> bool {
    let (left, _, right, _) = after.bbox;
    let gap = left - before.bbox.2;
    if gap < before.size * MIN_SPACE_EM || is_a_space_in_code(before, after, gap) {
        return false;
    }
    let slack = after.size * MAX_EDGE_SHIFT_EM;
    let is_near = |a: f64, b: f64| (a - b).abs() <= slack;
    let mut aligned = 0;
    for places in around {
        if places
            .iter()
            .any(|&(start, end)| start < left - slack && end > left)
        {
            return false;
        }
        aligned += usize::from(places.iter().any(|&(start, end)| {
            is_near(start, left) || (is_near(end, right) && start >= left - slack)
        }));
    }
    aligned >= 2
}

fn is_a_space_in_code(before: &TextPiece, after: &TextPiece, gap: f64) -> bool {
    let letters = after.text.trim().chars().count();
    let letter = (after.bbox.2 - after.bbox.0) / letters as f64;
    before.monospace && after.monospace && gap >= 0.8 * letter
}

fn values_apart(run: Run) -> Vec<Run> {
    let is_measured = |piece: &&TextPiece| {
        is_numeric_cell(piece.text)
            && piece
                .text
                .trim_end_matches([' ', ','])
                .contains(['.', ',', '%'])
    };
    if !run.iter().any(is_measured) {
        return vec![run];
    }
    run.chunk_by(|before, after| !are_two_values(before, after))
        .map(<[_]>::to_vec)
        .collect()
}

fn are_two_values(before: &TextPiece, after: &TextPiece) -> bool {
    let is_apart = after.bbox.0 - before.bbox.2 >= before.size * MIN_SPACE_EM;
    let (Some(first), Some(second)) = (
        before.text.split_whitespace().next_back(),
        after.text.split_whitespace().next(),
    ) else {
        return false;
    };
    let digits = |text: &str| text.chars().take_while(char::is_ascii_digit).count();
    let is_one_long_number =
        first.len() <= 3 && digits(first) == first.len() && digits(second) == 3;
    is_apart
        && is_numeric_cell(first)
        && is_numeric_cell(second)
        && !first.ends_with(',')
        && !second.starts_with('(')
        && !is_one_long_number
}

fn sheet_of(runs: &[Run], (across, down): &(Vec<Ruling>, Vec<Ruling>), page: Bbox) -> Sheet {
    let rules = |rulings: &[Ruling], (across, along): (f64, f64)| {
        let rules = rulings.iter().map(|ruling| Rule {
            pos: ruling.pos - across,
            start: ruling.start - along,
            end: ruling.end - along,
        });
        rules.collect()
    };
    let text_of = |run: &Run| {
        let (x0, y0, x1, y1) = extent(run.iter().map(|piece| letters_of(piece)));
        PlacedText {
            bbox: (x0 - page.0, y0 - page.1, x1 - page.0, y1 - page.1),
            text: cell_text(run.clone()),
        }
    };
    Sheet {
        width: page.2 - page.0,
        height: page.3 - page.1,
        texts: runs.iter().map(text_of).collect(),
        across: rules(across, (page.1, page.0)),
        down: rules(down, (page.0, page.1)),
    }
}

fn letters_of(piece: &TextPiece) -> Bbox {
    let (x0, _, x1, baseline) = piece.bbox;
    (
        x0,
        baseline - LETTER_TOP_EM * piece.size,
        x1,
        baseline + LETTER_BOTTOM_EM * piece.size,
    )
}

fn extent(boxes: impl Iterator<Item = Bbox>) -> Bbox {
    let nothing = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    boxes.fold(nothing, bbox_union)
}

fn table_of(seen: &SeenTable, runs: &[Run], pieces: &[TextPiece]) -> Option<NativeTable> {
    let mut cells: Vec<Vec<Run>> = seen
        .cells
        .iter()
        .map(|row| {
            let cell = |held: &Vec<usize>| held.iter().flat_map(|&run| runs[run].clone()).collect();
            row.iter().map(cell).collect()
        })
        .collect();
    if opens_with_a_running_title(&cells, pieces) {
        cells.remove(0);
    }
    let is_full = |row: &&Vec<Run>| row.iter().filter(|cell| !cell.is_empty()).count() >= 2;
    let full = cells.iter().filter(is_full).count();
    if full < MIN_FULL_ROWS || (full as f64) < cells.len() as f64 * MIN_FULL_ROW_SHARE {
        return None;
    }
    let crossed = cells.iter().filter(|row| runs_under_its_neighbour(row));
    if crossed.count() as f64 > full as f64 * MAX_CROSSED_SHARE {
        return None;
    }
    take_in_loose_pieces(&mut cells, pieces)?;
    let bbox = extent_of_cells(&cells);
    let letters = |piece: &&TextPiece| piece.text.trim().chars().count();
    let all: usize = cells.iter().flatten().flatten().map(letters).sum();
    let code = cells
        .iter()
        .flatten()
        .flatten()
        .filter(|piece| piece.monospace);
    if code.map(letters).sum::<usize>() as f64 > all as f64 * MAX_CODE_SHARE {
        return None;
    }
    let cells: Vec<Vec<String>> = cells
        .into_iter()
        .map(|row| row.into_iter().map(cell_text).collect())
        .collect();
    let refers_to_pages =
        lists_page_numbers(&cells) || ends_in_rising_pages(&cells) || is_book_index(&cells);
    (!refers_to_pages).then_some(NativeTable {
        bbox: Some(bbox),
        cells,
        score: (seen.certainty * 100.0).round() / 100.0,
        table_type: TableType::Learned,
    })
}

fn runs_under_its_neighbour(row: &[Run]) -> bool {
    let filled: Vec<(f64, f64)> = row
        .iter()
        .filter(|cell| !cell.is_empty())
        .map(|cell| run_extent(cell))
        .collect();
    filled
        .windows(2)
        .any(|pair| pair[0].1 > (pair[1].0 + pair[1].1) / 2.0)
}

fn extent_of_cells(cells: &[Vec<Run>]) -> Bbox {
    extent(cells.iter().flatten().flatten().map(|piece| piece.bbox))
}

fn opens_with_a_running_title(cells: &[Vec<Run>], pieces: &[TextPiece]) -> bool {
    let [first, _, _, ..] = cells else {
        return false;
    };
    let mut filled = first.iter().filter(|cell| !cell.is_empty());
    let (Some(title), None) = (filled.next(), filled.next()) else {
        return false;
    };
    let top = extent(title.iter().map(|piece| piece.bbox)).1;
    let mut seen = pieces.iter().filter(|piece| is_visible(piece));
    seen.all(|piece| piece.bbox.1 >= top - SNAP)
}

fn ends_in_rising_pages(cells: &[Vec<String>]) -> bool {
    let pages: Vec<u32> = cells
        .iter()
        .filter_map(|row| {
            let last = row.iter().rfind(|cell| !cell.trim().is_empty())?;
            let page = last.split_whitespace().next_back()?;
            (page.len() <= MAX_PAGE_NUMBER_DIGITS).then(|| page.parse().ok())?
        })
        .collect();
    let rising = pages.windows(2).filter(|pair| pair[0] <= pair[1]).count();
    pages.len() >= MIN_CONTENTS_ENTRIES
        && pages.first() < pages.last()
        && pages.len() as f64 >= cells.len() as f64 * MIN_CONTENTS_SHARE
        && rising as f64 >= (pages.len() - 1) as f64 * MIN_RISING_SHARE
}

fn take_in_loose_pieces<'p>(cells: &mut [Vec<Run<'p>>], pieces: &'p [TextPiece<'p>]) -> Option<()> {
    let bbox = extent_of_cells(cells);
    let held = |piece: &TextPiece| {
        let mut held = cells.iter().flatten().flatten();
        held.any(|other| std::ptr::eq(*other, piece))
    };
    let loose: Vec<&TextPiece> = pieces
        .iter()
        .filter(|piece| is_visible(piece) && contains(bbox, piece.bbox) && !held(piece))
        .collect();
    let count = cells.iter().flatten().flatten().count();
    if loose.len() as f64 > count as f64 * MAX_LOOSE_SHARE {
        return None;
    }
    let places: Vec<(usize, usize, Bbox)> = cells
        .iter()
        .enumerate()
        .flat_map(|(row, cells)| {
            cells
                .iter()
                .enumerate()
                .map(move |(col, cell)| (row, col, cell))
        })
        .filter(|(_, _, cell)| !cell.is_empty())
        .map(|(row, col, cell)| (row, col, extent(cell.iter().map(|piece| piece.bbox))))
        .collect();
    for piece in loose {
        let (x, y) = center(piece.bbox);
        let away = |bbox: &Bbox| {
            (bbox.0 - x).max(x - bbox.2).max(0.0) + (bbox.1 - y).max(y - bbox.3).max(0.0)
        };
        let (row, col, _) = places
            .iter()
            .min_by(|a, b| away(&a.2).total_cmp(&away(&b.2)))?;
        cells[*row][*col].push(piece);
    }
    Some(())
}
