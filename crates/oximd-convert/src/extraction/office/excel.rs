use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

use oximd_markdown::Block;

use super::drawing::{TextStyle, read_body};
use super::flow::{Item, blocks_of};
use super::package::{Package, Relations, of_kind};
use super::pictures::Pictures;
use super::text::{Breaks, Look as TextLook, RichText};
use super::xml::{Element, Tree};
use super::{Hidden, chart, hidden_notice};
use crate::extraction::MarkupDocument;
use crate::extraction::assets::Assets;
use crate::extraction::charset::decode_markup;

mod areas;
mod layout;
mod sheet;
mod styles;

use areas::Area;
use layout::{Island, Kind, Line, Phrase, Placed, Words, island, islands};
use sheet::{Cell, Columns, Row, SharedText, Sheet, Value, shared_texts};
use styles::{Look, Styles};

const SHEET_LEVEL: usize = 2;
const MAX_DEPTH: usize = 32;
const MOST_LINKED_CELLS: u32 = 1000;
const YEARS: std::ops::RangeInclusive<f64> = 1900.0..=2100.0;
/// Cells share their texts: a file of 1 MB can name one long text a million times.
const MOST_TEXT: usize = 1 << 27;

struct Book<'a> {
    package: &'a mut Package,
    pictures: Pictures<'a>,
    styles: Styles,
    texts: Vec<Text>,
    starts_in_1904: bool,
    length: usize,
    hidden: Hidden,
    trimmed: Vec<String>,
    missing: Vec<String>,
}

struct Text {
    phrase: Rc<Phrase>,
    shared: SharedText,
}

struct Table {
    area: Area,
    heads: usize,
}

pub(super) fn read(
    package: &mut Package,
    main: &str,
    tree: &Tree,
    assets: &mut Assets,
) -> MarkupDocument {
    let root = tree.root();
    let relations = package.relations(main);
    let styles = of_kind(&relations, "styles").and_then(|part| package.tree(part).ok());
    let starts_in_1904 = root
        .child("x:workbookPr")
        .is_some_and(|book| matches!(book.attr("date1904"), Some("1" | "true")));
    let mut book = Book {
        package,
        pictures: Pictures::new(assets),
        styles: styles.map_or_else(Styles::default, |tree| Styles::read(&tree)),
        texts: Vec::new(),
        starts_in_1904,
        length: 0,
        hidden: Hidden::default(),
        trimmed: Vec::new(),
        missing: Vec::new(),
    };
    if let Some(part) = of_kind(&relations, "sharedStrings") {
        book.read_texts(part);
    }
    let mut document = MarkupDocument::default();
    let mut unseen = Vec::new();
    let sheets = root
        .child("x:sheets")
        .into_iter()
        .flat_map(Element::children);
    for (at, sheet) in sheets.enumerate() {
        let name = sheet.attr("name").unwrap_or_default();
        let part = sheet.attr("r:id").and_then(|id| relations.get(id));
        if matches!(sheet.attr("state"), Some("hidden" | "veryHidden")) {
            unseen.push(name.to_owned());
            continue;
        }
        let Some(part) = part else {
            book.missing.push(format!("sheet {name}"));
            continue;
        };
        if !matches!(part.kind.as_str(), "worksheet" | "chartsheet") {
            book.missing.push(format!("sheet {name}"));
            continue;
        }
        let blocks = book.sheet(&part.target, name, at + 1);
        if !blocks.is_empty() {
            document.pages.push(at + 1);
            document.chapters.push(blocks);
        }
    }
    document.notices.extend(hidden_notice("Sheet", &unseen));
    if !book.trimmed.is_empty() {
        let names = book.trimmed.join(", ");
        document
            .notices
            .push(format!("Hidden rows or columns were left out of: {names}."));
    }
    document.hidden = book.hidden.lines;
    document.missing_chapters = book.missing;
    document
}

impl Book<'_> {
    fn read_texts(&mut self, part: &str) {
        let bytes = self.package.part(part).ok().flatten().unwrap_or_default();
        match shared_texts(&decode_markup(&bytes)) {
            Ok(texts) => {
                let texts = texts.into_iter().map(|mut shared| Text {
                    phrase: Rc::new(Phrase::new(std::mem::take(&mut shared.whole))),
                    shared,
                });
                self.texts = texts.collect();
            }
            Err(_) => self.missing.push("the texts of the cells".to_owned()),
        }
    }

    fn sheet(&mut self, part: &str, name: &str, page: usize) -> Vec<Block> {
        let relations = self.package.relations(part);
        let Ok(Some(bytes)) = self.package.part(part) else {
            self.missing.push(format!("sheet {name}"));
            return Vec::new();
        };
        let (mut sheet, end) = Sheet::read(&decode_markup(&bytes));
        drop(bytes);
        if end.is_err() {
            self.missing.push(format!("a part of sheet {name}"));
        }
        let drawings = std::mem::take(&mut sheet.drawings);
        let mut islands = self.cells(sheet, &relations, name, page);
        for id in drawings {
            if let Some(drawing) = relations.get(&id) {
                for drawn in self.drawing(&drawing.target, page) {
                    put(&mut islands, drawn);
                }
            }
        }
        let items = islands.into_iter().flat_map(|island| island.items);
        let mut blocks = blocks_of(items.collect());
        if !blocks.is_empty() {
            let mut text = RichText::default();
            text.push(name, TextLook::default(), None);
            blocks.insert(
                0,
                Block::Heading {
                    level: SHEET_LEVEL,
                    text: text.markdown(Breaks::Spaces),
                },
            );
        }
        blocks
    }

    fn table(&mut self, part: &str) -> Option<(Table, bool)> {
        let tree = self.package.tree(part).ok()?;
        let root = tree.root();
        let heads = root
            .attr("headerRowCount")
            .and_then(|count| count.parse().ok());
        let table = Table {
            area: Area::parse(root.attr("ref")?)?,
            heads: heads.unwrap_or(1),
        };
        Some((table, root.child("x:autoFilter").is_some()))
    }

    fn tables(&mut self, sheet: &mut Sheet, relations: &Relations) -> Vec<Table> {
        let mut tables = Vec::new();
        for id in &sheet.tables {
            let table = relations.get(id).and_then(|part| self.table(&part.target));
            if let Some((table, is_filtered)) = table {
                sheet.filtered.extend(is_filtered.then_some(table.area));
                tables.push(table);
            }
        }
        tables
    }

    fn cells(
        &mut self,
        mut sheet: Sheet,
        relations: &Relations,
        name: &str,
        page: usize,
    ) -> Vec<Island> {
        let tables = self.tables(&mut sheet, relations);
        let view = View::new(&mut sheet, relations);
        let mut outside = Vec::new();
        let mut inside: Vec<Vec<Line>> = tables.iter().map(|_| Vec::new()).collect();
        let mut hidden_rows = 0;
        let mut is_trimmed = false;
        'rows: for row in sheet.rows {
            if view.hides(&row) {
                hidden_rows += 1;
                is_trimmed |= !row.cells.is_empty();
                continue;
            }
            let is_here = |&at: &usize| tables[at].area.holds_row(row.number);
            let here: Vec<usize> = (0..tables.len()).filter(is_here).collect();
            let reaches = self.reaches(&row.cells);
            for (cell, reach) in row.cells.into_iter().zip(reaches) {
                let first = cell.column;
                let is_in = |&&at: &&usize| tables[at].area.holds(row.number, first);
                let table = here.iter().find(is_in);
                let Some(column) = view.column_of(row.number, first) else {
                    is_trimmed |= !cell.is_blank();
                    continue;
                };
                let place = (row.number, column);
                let Some(mut placed) = self.placed(cell, place, &view, table.is_some(), page)
                else {
                    continue;
                };
                if !view.merged.contains_key(&(row.number, first)) {
                    placed.reach = view.width(first, first.saturating_add(reach - 1));
                }
                self.length += placed.words.plain().len();
                if self.length > MOST_TEXT {
                    self.missing.push(format!("the rest of sheet {name}"));
                    break 'rows;
                }
                let lines = table.map_or(&mut outside, |&at| &mut inside[at]);
                add(lines, row.number.saturating_sub(hidden_rows), placed);
            }
        }
        if is_trimmed {
            self.trimmed.push(name.to_owned());
        }
        let mut islands = islands(outside);
        for (table, lines) in tables.iter().zip(inside) {
            if let Some(island) = island(lines, Some(table.heads)) {
                put(&mut islands, island);
            }
        }
        islands
    }

    fn shown(
        &self,
        value: &Value,
        look: &Look,
        is_on_paper: bool,
    ) -> (Option<(Words, Kind)>, String) {
        let (words, kind, source) = match value {
            Value::Number(number) => {
                let text = look.number(*number, self.starts_in_1904);
                let is_a_year = number.fract() == 0.0 && YEARS.contains(number) && text.len() == 4;
                let is_a_date = is_a_year || look.is_date();
                let kind = if is_a_date { Kind::Date } else { Kind::Value };
                (number_words(text), kind, "")
            }
            Value::Sign(sign) => {
                let is_a_date = sign.starts_with(|ch: char| ch.is_ascii_digit());
                let kind = if is_a_date { Kind::Date } else { Kind::Value };
                (phrase(sign), kind, "")
            }
            Value::Text(text) => (phrase(&look.text(text)), Kind::Text, text.as_str()),
            Value::Shared(at) => {
                let Some(text) = self.texts.get(*at) else {
                    return (None, String::new());
                };
                let parts = text.shared.seen_and_hidden(look.is_white);
                if let Some((seen, hidden)) = parts.filter(|_| is_on_paper) {
                    let seen = Words::Phrase(Rc::new(Phrase::new(seen)));
                    return (Some((seen, Kind::Text)), hidden);
                }
                let words = match look.text(&text.phrase.plain) {
                    Cow::Borrowed(_) => Words::Phrase(Rc::clone(&text.phrase)),
                    Cow::Owned(text) => phrase(&text),
                };
                (words, Kind::Text, text.phrase.plain.as_str())
            }
        };
        if words.plain().trim().is_empty() {
            return (None, source.to_owned());
        }
        if look.is_white && is_on_paper {
            return (None, words.plain().to_owned());
        }
        (Some((words, kind)), String::new())
    }

    fn placed(
        &mut self,
        cell: Cell,
        (row, column): (u32, u32),
        view: &View,
        is_in_a_table: bool,
        page: usize,
    ) -> Option<Placed> {
        let look = self.styles.look(cell.style);
        let is_colored = || view.colored.iter().any(|area| area.holds(row, cell.column));
        let is_on_paper = look.fill.is_none() && !is_in_a_table && !is_colored();
        let (shown, hidden) = self.shown(&cell.value, look, is_on_paper);
        if hidden.contains(char::is_alphanumeric) {
            self.hidden.push(&hidden);
            self.hidden.end_line(page);
        }
        let (words, kind) = shown.filter(|(words, _)| !words.plain().trim().is_empty())?;
        let link = cell
            .link
            .as_ref()
            .or_else(|| view.links.get(&(row, cell.column)));
        let words = match (link, words) {
            (Some(url), Words::Phrase(phrase)) => {
                let text = phrase.text().clone().linked(url);
                Words::Phrase(Rc::new(Phrase::new(text)))
            }
            (_, words) => words,
        };
        let merged = view.merged.get(&(row, cell.column));
        let across = merged.map_or(1, |area| view.width(area.left, area.right));
        Some(Placed {
            column,
            across,
            down: merged.map_or(1, |area| area.bottom - area.top + 1),
            reach: across,
            kind,
            is_bold: look.is_bold,
            is_filled: look.fill.is_some(),
            words,
        })
    }

    /// A colour that begins with a blank cell tells nothing: its names may stand in the middle of
    /// their columns.
    fn reaches(&self, cells: &[Cell]) -> Vec<u32> {
        let mut reaches = vec![1; cells.len()];
        let mut name: Option<usize> = None;
        let mut before: Option<(u32, &Look)> = None;
        for (at, cell) in cells.iter().enumerate() {
            let look = self.styles.look(cell.style);
            let goes_on = before.is_some_and(|(column, before)| {
                let is_same_color = look.fill.is_some() && look.fill == before.fill;
                cell.column == column + 1 && (is_same_color || look.is_spread && before.is_spread)
            });
            name = name.filter(|_| goes_on);
            if !cell.is_blank() {
                let is_first = !goes_on || name.is_some() || look.is_spread;
                name = is_first.then_some(at);
            } else if let Some(name) = name {
                reaches[name] += 1;
            }
            before = Some((cell.column, look));
        }
        reaches
    }

    fn drawing(&mut self, part: &str, page: usize) -> Vec<Island> {
        let Ok(tree) = self.package.tree(part) else {
            return Vec::new();
        };
        let relations = self.package.relations(part);
        let mut drawn = Vec::new();
        for anchor in tree.root().children() {
            let place = |name: &str| {
                let text = anchor.down(&["xdr:from", name])?.text();
                text.trim().parse::<u32>().ok()?.checked_add(1)
            };
            let mut items = Vec::new();
            self.shapes(anchor, &relations, page, &mut items, 0);
            if !items.is_empty() {
                drawn.push(Island {
                    row: place("xdr:row").unwrap_or(1),
                    column: place("xdr:col").unwrap_or(1),
                    items,
                });
            }
        }
        drawn
    }

    fn shapes(
        &mut self,
        container: Element<'_>,
        relations: &Relations,
        page: usize,
        items: &mut Vec<Item>,
        depth: usize,
    ) {
        for shape in container.children() {
            let named = shape.children().find_map(|node| node.child("xdr:cNvPr"));
            if named.and_then(|node| node.attr("hidden")) == Some("1") {
                continue;
            }
            match shape.name() {
                "xdr:sp" if shape.attr("macro").is_none_or(str::is_empty) => {
                    if let Some(text) = shape.child("xdr:txBody") {
                        let body = read_body(text, &TextStyle::default(), relations);
                        items.extend(body.items);
                        for line in body.hidden {
                            self.hidden.push(&line);
                            self.hidden.end_line(page);
                        }
                    }
                }
                "xdr:pic" => {
                    let about = named
                        .and_then(|node| node.attr("descr"))
                        .unwrap_or_default();
                    let blip = shape.down(&["xdr:blipFill", "a:blip"]);
                    let picture = blip
                        .and_then(|blip| relations.get(blip.attr("r:embed")?))
                        .and_then(|to| self.pictures.markdown(self.package, to, about));
                    items.extend(picture.map(|text| Item::Block(Block::Paragraph(text))));
                }
                "xdr:graphicFrame" => {
                    let is_a_chart = |node: &Element<'_>| node.is("c:chart") || node.is("cx:chart");
                    let chart = shape.descendants().find(is_a_chart);
                    let title = chart
                        .and_then(|chart| relations.get(chart.attr("r:id")?))
                        .and_then(|to| self.package.tree(&to.target).ok())
                        .and_then(|tree| chart::title(&tree));
                    items.extend(
                        title.map(|title| Item::Block(Block::Paragraph(format!("Chart: {title}")))),
                    );
                }
                "xdr:grpSp" if depth < MAX_DEPTH => {
                    self.shapes(shape, relations, page, items, depth + 1);
                }
                _ => {}
            }
        }
    }
}

fn add(lines: &mut Vec<Line>, row: u32, cell: Placed) {
    match lines.last_mut().filter(|line| line.row == row) {
        Some(line) => line.cells.push(cell),
        None => lines.push(Line {
            row,
            cells: vec![cell],
        }),
    }
}

fn put(islands: &mut Vec<Island>, island: Island) {
    let later = |other: &Island| (other.row, other.column) > (island.row, island.column);
    let at = islands.iter().position(later).unwrap_or(islands.len());
    islands.insert(at, island);
}

fn phrase(text: &str) -> Words {
    let mut words = RichText::default();
    words.push_lines(text, TextLook::default());
    Words::Phrase(Rc::new(Phrase::new(words)))
}

fn number_words(text: String) -> Words {
    if text.contains(['*', '_', '`', '[', '<', '\\', '~']) {
        return phrase(&text);
    }
    Words::Number(text)
}

struct View {
    hidden: Vec<Columns>,
    merged: HashMap<(u32, u32), Area>,
    filtered: Vec<Area>,
    colored: Vec<Area>,
    links: HashMap<(u32, u32), Rc<str>>,
}

impl View {
    fn new(sheet: &mut Sheet, relations: &Relations) -> Self {
        let mut hidden = std::mem::take(&mut sheet.hidden_columns);
        hidden.sort_by_key(|columns| columns.first);
        let merged = std::mem::take(&mut sheet.merged).into_iter();
        let mut links = HashMap::new();
        for (area, id) in std::mem::take(&mut sheet.links) {
            let Some(link) = relations.get(&id).filter(|link| link.is_external) else {
                continue;
            };
            let url: Rc<str> = Rc::from(link.target.as_str());
            let rows = area.top..=area.bottom.min(area.top.saturating_add(MOST_LINKED_CELLS));
            for row in rows {
                let last = area.right.min(area.left.saturating_add(MOST_LINKED_CELLS));
                for column in area.left..=last {
                    links.insert((row, column), Rc::clone(&url));
                    if links.len() > (MOST_LINKED_CELLS * MOST_LINKED_CELLS) as usize {
                        break;
                    }
                }
            }
        }
        Self {
            hidden,
            merged: merged.map(|area| ((area.top, area.left), area)).collect(),
            filtered: std::mem::take(&mut sheet.filtered),
            colored: std::mem::take(&mut sheet.colored),
            links,
        }
    }

    fn seen(&self, column: u32) -> Option<u32> {
        let mut hidden = 0;
        for columns in self
            .hidden
            .iter()
            .take_while(|columns| columns.first <= column)
        {
            if column <= columns.last {
                return None;
            }
            hidden += columns.last - columns.first + 1;
        }
        Some(column - hidden)
    }

    /// A text set over several columns is seen even if the first of them is hidden.
    fn column_of(&self, row: u32, column: u32) -> Option<u32> {
        self.seen(column).or_else(|| {
            let area = self.merged.get(&(row, column))?;
            (column..=area.right).find_map(|column| self.seen(column))
        })
    }

    fn width(&self, first: u32, last: u32) -> u32 {
        let hidden = self.hidden.iter().map(|columns| {
            let (first, last) = (columns.first.max(first), columns.last.min(last));
            (last + 1).saturating_sub(first)
        });
        (last - first + 1).saturating_sub(hidden.sum()).max(1)
    }

    /// A reader can open a folded row and one that a filter leaves out.
    fn hides(&self, row: &Row) -> bool {
        let is_filtered = || self.filtered.iter().any(|area| area.holds_row(row.number));
        row.is_hidden && !row.is_folded && !is_filtered()
    }
}

#[cfg(test)]
mod tests;
