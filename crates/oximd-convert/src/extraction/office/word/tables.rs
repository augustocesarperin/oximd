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

        let is_layout = rows.iter().all(|row| filled(row) < 2)
            || rows.iter().flatten().any(|cell| {
                cell.items.iter().any(|item| match item {
                    Item::Paragraph(paragraph) => paragraph.is_a_title(),
                    Item::Block(block) => {
                        matches!(block, Block::Table(_) | Block::Heading { .. })
                    }
                })
            });
        if is_layout {
            out.extend(rows.into_iter().flatten().flat_map(|cell| cell.items));
            return;
        }
        if rows.len() > 2 && rows[0].len() == 1 && filled(&rows[1]) > 1 {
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
            items.retain(
                |item| !matches!(item, Item::Paragraph(paragraph) if paragraph.text.is_blank()),
            );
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
