use oximd_markdown::Block;

use super::styles::is_shaded;
use super::{Reader, is_kept};
use crate::extraction::grid::Cell;
use crate::extraction::office::flow::{Item, cell_text, table_items};
use crate::extraction::office::xml::Element;

const MAX_SPAN: usize = 256;

struct Content {
    items: Vec<Item>,
    across: usize,
}

impl Content {
    fn holds_a_title(&self) -> bool {
        let is_a_title =
            |item: &Item| matches!(item, Item::Paragraph(paragraph) if paragraph.is_a_title());
        self.items.iter().any(is_a_title)
    }

    fn holds_a_block(&self) -> bool {
        let sets_the_page =
            |item: &Item| matches!(item, Item::Block(Block::Table(_) | Block::Heading { .. }));
        self.items.iter().any(sets_the_page)
    }
}

impl Reader<'_> {
    pub(super) fn table(&mut self, table: Element<'_>, out: &mut Vec<Item>) {
        let properties = table.child("w:tblPr");
        let style = properties.and_then(|node| node.child("w:tblStyle")?.attr("w:val"));
        let is_ground = style
            .and_then(|id| self.styles.named(id))
            .is_some_and(|style| style.is_shaded)
            || properties
                .and_then(|node| node.child("w:shd"))
                .is_some_and(is_shaded);
        let outer = self.is_shaded;
        self.is_shaded |= is_ground;
        let mut rows = Vec::new();
        for row in rows_of(table) {
            let row = self.row(row);
            if !row.is_empty() {
                rows.push(row);
            }
        }
        self.is_shaded = outer;

        let names = usize::from(has_names_on_top(&rows));
        let is_layout = rows.iter().all(|row| filled(row) < 2)
            || only_sets_side_by_side(&rows)
            || rows.iter().flatten().any(Content::holds_a_block)
            || rows[names..].iter().flatten().any(Content::holds_a_title);
        if is_layout {
            out.extend(rows.into_iter().flatten().flat_map(|cell| cell.items));
            return;
        }
        if has_a_name_of_its_own(&rows) {
            out.extend(rows.remove(0).into_iter().flat_map(|cell| cell.items));
        }
        let rows: Vec<Vec<Cell>> = rows
            .into_iter()
            .enumerate()
            .map(|(at, row)| {
                let cells = row.into_iter().map(|cell| Cell {
                    text: cell_text(cell.items, at == 0),
                    across: cell.across,
                    down: 1,
                });
                cells.collect()
            })
            .collect();
        out.extend(table_items(rows));
    }

    fn row(&mut self, row: Element<'_>) -> Vec<Content> {
        let properties = row.child("w:trPr");
        let number = |node: Option<Element<'_>>| {
            node.and_then(|node| node.attr("w:val")?.parse::<usize>().ok())
                .unwrap_or(0)
                .min(MAX_SPAN)
        };
        if properties.is_some_and(|node| node.child("w:del").is_some()) {
            return Vec::new();
        }
        let before = number(properties.and_then(|node| node.child("w:gridBefore")));
        let mut cells = Vec::new();
        if before > 0 {
            cells.push(Content {
                items: Vec::new(),
                across: before,
            });
        }
        for cell in cells_of(row) {
            let properties = cell.child("w:tcPr");
            let setting = |name: &str| properties.and_then(|node| node.child(name));
            let is_covered = setting("w:vMerge")
                .or_else(|| setting("w:hMerge"))
                .is_some_and(|merge| merge.attr("w:val").is_none_or(|value| value == "continue"));
            let is_ground = setting("w:shd").is_some_and(is_shaded);
            let outer = self.is_shaded;
            self.is_shaded |= is_ground;
            let mut items = self.nested(cell);
            self.is_shaded = outer;
            if is_covered || setting("w:cellDel").is_some() {
                items.clear();
            }
            if items.iter().all(is_blank) {
                items.clear();
            }
            items.retain(|item| !is_blank(item) || is_a_line_of_code(item));
            cells.push(Content {
                items,
                across: number(setting("w:gridSpan")).max(1),
            });
        }
        if cells.iter().all(|cell| cell.items.is_empty()) {
            return Vec::new();
        }
        cells
    }
}

fn has_a_name_of_its_own(rows: &[Vec<Content>]) -> bool {
    rows.len() > 2 && rows[0].len() == 1 && filled(&rows[1]) > 1
}

/// Titles that stand alone in the cells of the first row name the columns or the whole table.
fn has_names_on_top(rows: &[Vec<Content>]) -> bool {
    let names_columns = rows.len() > 1 && filled(&rows[0]) > 1;
    (names_columns || has_a_name_of_its_own(rows))
        && !rows[0]
            .iter()
            .any(|cell| cell.items.len() > 1 && cell.holds_a_title())
}

fn only_sets_side_by_side(rows: &[Vec<Content>]) -> bool {
    rows.len() == 1 && rows[0].iter().any(|cell| cell.items.len() > 1)
}

fn is_blank(item: &Item) -> bool {
    matches!(item, Item::Paragraph(paragraph) if paragraph.text.is_blank())
}

fn is_a_line_of_code(item: &Item) -> bool {
    matches!(item, Item::Paragraph(paragraph) if paragraph.is_set_as_code)
}

fn filled(row: &[Content]) -> usize {
    row.iter().filter(|cell| !cell.items.is_empty()).count()
}

fn rows_of(table: Element<'_>) -> Vec<Element<'_>> {
    parts_of(table, "w:tr")
}

fn cells_of(row: Element<'_>) -> Vec<Element<'_>> {
    parts_of(row, "w:tc")
}

fn parts_of<'t>(node: Element<'t>, name: &str) -> Vec<Element<'t>> {
    let mut parts = Vec::new();
    let mut pending: Vec<Element<'t>> = node.children().collect();
    pending.reverse();
    while let Some(node) = pending.pop() {
        if node.is(name) {
            parts.push(node);
        } else if matches!(node.name(), "w:sdt" | "w:sdtContent" | "w:customXml") || is_kept(node) {
            let first = pending.len();
            pending.extend(node.children());
            pending[first..].reverse();
        }
    }
    parts
}
