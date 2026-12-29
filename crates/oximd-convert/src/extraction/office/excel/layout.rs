use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use oximd_markdown::Block;
use oximd_pdf::reads_as_a_sentence;

use crate::extraction::office::flow::{Item, Paragraph};
use crate::extraction::office::text::{Breaks, RichText};

const MOST_CUTS: usize = 64;
const DEEPEST_HEAD: usize = 5;
const LONGEST_LABEL: usize = 80;
const LONGEST_TITLE: usize = 160;
const SHORT_LINE: usize = 40;
const LINES_OF_A_LIST: usize = 20;
const LINES_UNDER_A_HEAD: usize = 4;
/// Two tables side by side are about as full as this from their first row to their last.
const FULL: f64 = 0.8;
const MOSTLY: f64 = 0.6;
const SMALL_GRID: usize = 1 << 16;
const MOST_GRID_TO_CELLS: usize = 64;

pub(super) struct Phrase {
    pub(super) plain: String,
    text: RichText,
    in_a_table: OnceCell<String>,
}

impl Phrase {
    pub(super) fn new(text: RichText) -> Self {
        Self {
            plain: text.plain().trim().to_owned(),
            text,
            in_a_table: OnceCell::new(),
        }
    }

    pub(super) fn text(&self) -> &RichText {
        &self.text
    }
}

#[derive(Clone)]
pub(super) enum Words {
    Number(String),
    Phrase(Rc<Phrase>),
}

impl Words {
    pub(super) fn plain(&self) -> &str {
        match self {
            Self::Number(number) => number,
            Self::Phrase(phrase) => &phrase.plain,
        }
    }

    fn in_a_table(&self) -> String {
        match self {
            Self::Number(number) => number.clone(),
            Self::Phrase(phrase) => phrase
                .in_a_table
                .get_or_init(|| phrase.text.markdown(Breaks::Tags))
                .clone(),
        }
    }

    fn paragraph(&self, is_bold: bool) -> Item {
        let mut text = match self {
            Self::Number(number) => {
                let mut text = RichText::default();
                text.push(number, Default::default(), None);
                text
            }
            Self::Phrase(phrase) => phrase.text.clone(),
        };
        if is_bold && self.plain().chars().count() <= LONGEST_TITLE {
            text = text.in_bold();
        }
        Item::Paragraph(Paragraph {
            text,
            ..Paragraph::default()
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Text,
    /// A year or a date: a value that may as well name a column.
    Date,
    Value,
}

pub(super) struct Placed {
    pub(super) column: u32,
    pub(super) across: u32,
    pub(super) down: u32,
    pub(super) kind: Kind,
    pub(super) reach: u32,
    pub(super) is_bold: bool,
    pub(super) is_filled: bool,
    pub(super) words: Words,
}

impl Placed {
    fn stands_out(&self) -> bool {
        self.is_bold || self.is_filled
    }

    fn end(&self) -> u32 {
        self.column.saturating_add(self.across)
    }

    fn covers(&self, column: u32) -> bool {
        (self.column..self.end()).contains(&column)
    }

    fn reaches(&self, column: u32) -> bool {
        (self.column..self.column.saturating_add(self.reach)).contains(&column)
    }
}

pub(super) struct Line {
    pub(super) row: u32,
    pub(super) cells: Vec<Placed>,
}

impl Line {
    fn is_wide(&self) -> bool {
        self.cells.len() > 1
    }

    fn has_values(&self) -> bool {
        self.cells.iter().any(|cell| cell.kind == Kind::Value)
    }

    fn first_column(&self) -> u32 {
        self.cells.first().map_or(0, |cell| cell.column)
    }
}

pub(super) struct Island {
    pub(super) row: u32,
    pub(super) column: u32,
    pub(super) items: Vec<Item>,
}

pub(super) fn islands(lines: Vec<Line>) -> Vec<Island> {
    enum Work {
        Region(Vec<Line>),
        Group(Vec<Line>),
    }
    let mut islands = Vec::new();
    let mut pending = vec![Work::Region(lines)];
    let mut cuts = 0;
    while let Some(work) = pending.pop() {
        match work {
            Work::Region(lines) => {
                pending.extend(groups(lines).into_iter().rev().map(Work::Group));
            }
            Work::Group(lines) => match column_between(&lines).filter(|_| cuts < MOST_CUTS) {
                Some(column) => {
                    cuts += 1;
                    let (left, right) = cut(lines, column);
                    pending.push(Work::Region(right));
                    pending.push(Work::Region(left));
                }
                None => islands.extend(island(lines, None)),
            },
        }
    }
    islands
}

pub(super) fn island(lines: Vec<Line>, heads: Option<usize>) -> Option<Island> {
    Some(Island {
        row: lines.first()?.row,
        column: lines.iter().map(Line::first_column).min()?,
        items: items_of(lines, heads),
    })
}

#[derive(Default)]
struct Group {
    lines: Vec<Line>,
    columns: BTreeSet<u32>,
    columns_of_values: BTreeSet<u32>,
    wide_lines: usize,
}

impl Group {
    fn new(lines: Vec<Line>) -> Self {
        let mut group = Self::default();
        group.add(lines);
        group
    }

    fn add(&mut self, lines: Vec<Line>) {
        for line in lines.iter().filter(|line| line.is_wide()) {
            for cell in &line.cells {
                self.columns.insert(cell.column);
                if cell.kind == Kind::Value {
                    self.columns_of_values.insert(cell.column);
                }
            }
            self.wide_lines += 1;
        }
        self.lines.extend(lines);
    }

    fn may_go_on(&self) -> bool {
        self.wide_lines > 1 || self.columns_of_values.is_empty() && self.columns.len() > 2
    }

    /// Statements leave a blank row between the parts of one table, some also below its head.
    fn goes_on_in(&self, band: &Self) -> bool {
        let is_its_head = || {
            self.columns_of_values.is_empty()
                && band.columns_of_values.len() > 1
                && band.columns_of_values.is_subset(&self.columns)
        };
        let is_its_beginning = || {
            self.wide_lines > 1
                && band.columns.first() == self.columns.first()
                && band.columns.is_subset(&self.columns)
        };
        band.wide_lines > 0
            && (is_its_head() || is_its_beginning())
            && !opens_with_a_head(&band.lines)
    }

    fn may_head_the_next_part(&self) -> bool {
        self.wide_lines == 0
            && self.lines.iter().flat_map(|line| &line.cells).all(|cell| {
                let text = cell.words.plain();
                cell.kind == Kind::Text
                    && text.chars().count() <= LONGEST_LABEL
                    && !reads_as_a_sentence(text)
            })
    }
}

fn groups(lines: Vec<Line>) -> Vec<Vec<Line>> {
    let mut groups: Vec<Group> = Vec::new();
    let mut labels: Vec<Group> = Vec::new();
    for band in bands(lines).map(Group::new) {
        match groups.last_mut() {
            Some(above) if above.goes_on_in(&band) => {
                for label in labels.drain(..) {
                    above.add(label.lines);
                }
                above.add(band.lines);
            }
            Some(above) if above.may_go_on() && band.may_head_the_next_part() => {
                labels.push(band);
            }
            _ => {
                groups.append(&mut labels);
                groups.push(band);
            }
        }
    }
    groups.append(&mut labels);
    groups.into_iter().map(|group| group.lines).collect()
}

fn bands(lines: Vec<Line>) -> impl Iterator<Item = Vec<Line>> {
    let mut lines = lines.into_iter().peekable();
    std::iter::from_fn(move || {
        let mut band = vec![lines.next()?];
        while let Some(line) = lines.next_if(|line| line.row <= band[band.len() - 1].row + 1) {
            band.push(line);
        }
        Some(band)
    })
}

fn opens_with_a_head(lines: &[Line]) -> bool {
    let mut wide = lines.iter().filter(|line| line.is_wide());
    let Some(first) = wide.next() else {
        return false;
    };
    if first.cells[1..].iter().any(|cell| cell.kind == Kind::Value) {
        return false;
    }
    let named: BTreeSet<u32> = first.cells[1..].iter().map(|cell| cell.column).collect();
    let is_a_value = |cell: &Placed| cell.kind == Kind::Value && named.contains(&cell.column);
    let mut below = wide.take(SHORT_LINE).peekable();
    let is_set_apart = first.cells.iter().all(Placed::stands_out)
        && below
            .peek()
            .is_some_and(|next| !next.cells.iter().all(Placed::stands_out));
    is_set_apart || below.any(|line| line.cells.iter().any(is_a_value))
}

fn column_between(lines: &[Line]) -> Option<u32> {
    let wide = || lines.iter().filter(|line| line.is_wide());
    let mut used = BTreeSet::new();
    for cell in wide().flat_map(|line| &line.cells) {
        used.extend(
            cell.column
                ..cell
                    .end()
                    .min(cell.column.saturating_add(LONGEST_LABEL as u32)),
        );
    }
    let columns: Vec<u32> = used.into_iter().collect();
    let gaps = columns.windows(2).filter(|pair| pair[1] > pair[0] + 1);
    gaps.map(|pair| pair[1])
        .take(MOST_CUTS)
        .find(|&column| stands_apart(lines, column))
}

fn stands_apart(lines: &[Line], column: u32) -> bool {
    let mut left = Side::default();
    let mut right = Side::default();
    let mut shared = 0;
    let mut labels = 0;
    for (at, line) in lines.iter().enumerate() {
        let parted = line.cells.partition_point(|cell| cell.column < column);
        let (before, after) = line.cells.split_at(parted);
        left.add(at, before);
        right.add(at, after);
        shared += usize::from(!before.is_empty() && !after.is_empty());
        labels += usize::from(
            after
                .first()
                .is_some_and(|cell| cell.column == column && cell.kind == Kind::Text),
        );
    }
    let longest = left.lines.max(right.lines);
    let have_other_rows = (shared as f64) < longest as f64 * FULL;
    left.lines > 1
        && right.wide_lines > 1
        && right.is_full()
        && labels as f64 >= right.lines as f64 * MOSTLY
        && (have_other_rows || left.has_the_heads_of(&right))
}

#[derive(Default)]
struct Side {
    first: Option<usize>,
    last: usize,
    lines: usize,
    wide_lines: usize,
    heads: Vec<String>,
}

impl Side {
    fn add(&mut self, at: usize, cells: &[Placed]) {
        if cells.is_empty() {
            return;
        }
        self.first.get_or_insert(at);
        self.last = at;
        self.lines += 1;
        if cells.len() > 1 {
            if self.wide_lines == 0 {
                let texts = cells.iter().map(|cell| cell.words.plain().to_owned());
                self.heads = texts.collect();
            }
            self.wide_lines += 1;
        }
    }

    fn is_full(&self) -> bool {
        let span = self.last + 1 - self.first.unwrap_or(0);
        self.lines as f64 >= span as f64 * FULL
    }

    fn has_the_heads_of(&self, other: &Self) -> bool {
        self.heads.len() > 1 && self.heads == other.heads
    }
}

fn cut(lines: Vec<Line>, column: u32) -> (Vec<Line>, Vec<Line>) {
    let mut left = Vec::new();
    let mut right = Vec::new();
    for mut line in lines {
        let parted = line.cells.partition_point(|cell| cell.column < column);
        let after = line.cells.split_off(parted);
        for (side, cells) in [(&mut left, line.cells), (&mut right, after)] {
            if !cells.is_empty() {
                side.push(Line {
                    row: line.row,
                    cells,
                });
            }
        }
    }
    (left, right)
}

fn items_of(mut lines: Vec<Line>, heads: Option<usize>) -> Vec<Item> {
    let Some(first) = lines.iter().position(Line::is_wide) else {
        return column_of_texts(lines);
    };
    let last = lines.iter().rposition(Line::is_wide).unwrap_or(first);
    let after = lines.split_off(last + 1);
    let first = match heads {
        None if is_a_caption(&lines[first..]) => {
            let below = lines[first + 1..].iter().position(Line::is_wide);
            first + 1 + below.unwrap_or(0)
        }
        _ => first,
    };
    let left = lines[first..].iter().map(Line::first_column).min();
    let is_a_head = |&above: &usize| {
        let line = &lines[above];
        Some(line.first_column()) > left && names_groups(line, &lines[first..])
    };
    let titles = first.checked_sub(1).filter(is_a_head).unwrap_or(first);
    let mut body = lines.split_off(titles);
    if titles < first {
        put_the_section_behind_the_head(&mut body);
    }
    let mut items: Vec<Item> = texts(lines).collect();
    items.push(Item::Block(table(body, heads)));
    items.extend(texts(after));
    items
}

/// "Percentages" at the left and "England, 2024" at the right, above the names of the columns.
fn is_a_caption(lines: &[Line]) -> bool {
    let [line, rest @ ..] = lines else {
        return false;
    };
    let [left, right] = line.cells.as_slice() else {
        return false;
    };
    let cells = || rest.iter().flat_map(|line| &line.cells);
    let first = cells().map(|cell| cell.column).min();
    let last = cells().map(Placed::end).max();
    let is_text = |cell: &Placed| cell.kind != Kind::Value && cell.across == 1;
    is_text(left)
        && is_text(right)
        && right.column > left.end()
        && Some(left.column) <= first
        && Some(right.end()) >= last
        && opens_with_a_head(rest)
}

/// A name above all columns that comes again further below is the title of the rows under it.
fn put_the_section_behind_the_head(lines: &mut [Line]) {
    let extent = |line: &Line| match line.cells.as_slice() {
        [name] => Some((name.column, name.reach)),
        _ => None,
    };
    let section = extent(&lines[0]);
    if section.is_some() && lines[1..].iter().any(|line| extent(line) == section) {
        let depth = depth_of_the_head(&lines[1..]);
        lines[..=depth].rotate_left(1);
    }
}

fn texts(lines: Vec<Line>) -> impl Iterator<Item = Item> {
    let cells = lines.into_iter().flat_map(|line| line.cells);
    cells.map(|cell| cell.words.paragraph(cell.is_bold))
}

fn column_of_texts(lines: Vec<Line>) -> Vec<Item> {
    let length = |line: &Line| {
        let texts = line.cells.iter().map(|cell| cell.words.plain());
        texts.map(|text| text.chars().count()).sum::<usize>()
    };
    let column = lines.first().map(Line::first_column);
    let is_short = lines
        .iter()
        .all(|line| Some(line.first_column()) == column && length(line) <= SHORT_LINE);
    let stands_out = |line: &Line| line.cells.iter().all(Placed::stands_out);
    let has_a_head = lines.len() >= LINES_UNDER_A_HEAD
        && lines.first().is_some_and(stands_out)
        && !lines[1..].iter().any(stands_out);
    if !is_short || !has_a_head && lines.len() < LINES_OF_A_LIST {
        return texts(lines).collect();
    }
    let rows = lines.into_iter().map(|line| {
        let cells = line.cells.into_iter().map(|cell| cell.words.in_a_table());
        cells.collect()
    });
    vec![Item::Block(Block::Table(rows.collect()))]
}

fn table(lines: Vec<Line>, heads: Option<usize>) -> Block {
    let used: BTreeSet<u32> = lines
        .iter()
        .flat_map(|line| line.cells.iter().map(|cell| cell.column))
        .collect();
    let places: HashMap<u32, usize> = used.iter().copied().zip(0..).collect();
    let cells: usize = lines.iter().map(|line| line.cells.len()).sum();
    if lines.len() * used.len() > SMALL_GRID.max(cells * MOST_GRID_TO_CELLS) {
        let rows = lines.iter().map(|line| {
            let texts = line.cells.iter().map(|cell| cell.words.in_a_table());
            texts.collect::<Vec<_>>().join(" | ")
        });
        return Block::Paragraph(rows.collect::<Vec<_>>().join("\n"));
    }
    if let [Line { cells, .. }] = lines.as_slice()
        && let [name, value] = cells.as_slice()
    {
        return Block::Paragraph(pair(name, value));
    }
    let depth = heads.unwrap_or_else(|| depth_of_the_head(&lines)).max(1);
    let depth = depth.min(lines.len());
    let mut grid = Vec::with_capacity(lines.len());
    grid.push(joined_head(&lines[..depth], &used));
    for line in &lines[depth..] {
        let mut row = vec![String::new(); used.len()];
        for cell in &line.cells {
            row[places[&cell.column]] = cell.words.in_a_table();
        }
        grid.push(row);
    }
    Block::Table(grid)
}

fn pair(name: &Placed, value: &Placed) -> String {
    let text = name.words.in_a_table();
    let is_named = value.kind != Kind::Text
        || value.column == name.end() && !(name.stands_out() && value.stands_out());
    let between = match text.ends_with([':', '=', '?']) {
        true => " ",
        false if is_named => ": ",
        false => " | ",
    };
    let text = format!("{text}{between}{}", value.words.in_a_table());
    text.replace("<br>", "\n")
}

fn depth_of_the_head(lines: &[Line]) -> usize {
    let mut depth = 1;
    while depth < DEEPEST_HEAD {
        let (Some(line), Some(next)) = (lines.get(depth - 1), lines.get(depth)) else {
            break;
        };
        let goes_down = lines[..depth].iter().enumerate().any(|(at, line)| {
            let mut cells = line.cells.iter();
            cells.any(|cell| cell.down as usize > depth - at)
        });
        let is_a_head = goes_down && next.row == line.row + 1 && !next.has_values();
        if !is_a_head && !names_groups(line, &lines[depth..]) {
            break;
        }
        depth += 1;
    }
    depth
}

fn names_groups(line: &Line, below: &[Line]) -> bool {
    let is_next = |next: &&Line| next.row == line.row + 1 && !next.has_values();
    let Some(next) = below.first().filter(is_next) else {
        return false;
    };
    let count_below = |name: &Placed| {
        let below = next.cells.iter();
        below.filter(|cell| name.reaches(cell.column)).count()
    };
    let (groups, names): (Vec<&Placed>, Vec<&Placed>) =
        line.cells.iter().partition(|cell| cell.reach > 1);
    let is_above_a_row_of_texts = names.into_iter().any(|name| count_below(name) > 0);
    groups.into_iter().any(|name| count_below(name) > 1)
        && (!is_above_a_row_of_texts || opens_with_a_head(below))
}

fn joined_head(lines: &[Line], columns: &BTreeSet<u32>) -> Vec<String> {
    let name = |&column: &u32| {
        let mut names: Vec<String> = Vec::new();
        for (at, line) in lines.iter().enumerate() {
            let is_last = at + 1 == lines.len();
            let mut cells = line.cells.iter();
            let cell = cells.find(|cell| cell.covers(column) || !is_last && cell.reaches(column));
            let text = cell.map(|cell| cell.words.in_a_table()).unwrap_or_default();
            if !text.is_empty() && names.last() != Some(&text) {
                names.push(text);
            }
        }
        let last = names.pop().unwrap_or_default();
        let above = names
            .iter()
            .map(|name| format!("{}: ", name.trim_end_matches(':')));
        above.collect::<String>() + &last
    };
    columns.iter().map(name).collect()
}
