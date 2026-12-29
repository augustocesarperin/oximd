use oximd_markdown::Block;

use super::areas::Area;
use super::layout::Island;
use super::sheet::{Sheet, shared_texts};
use super::styles::Styles;
use super::{Book, Table, put};
use crate::extraction::MarkupDocument;
use crate::extraction::assets::Assets;
use crate::extraction::charset::decode_markup;
use crate::extraction::office::chart;
use crate::extraction::office::drawing::{TextStyle, read_body};
use crate::extraction::office::flow::Item;
use crate::extraction::office::package::{Package, Relations, of_kind};
use crate::extraction::office::pictures::Pictures;
use crate::extraction::office::xml::{Element, Tree};

const MAX_DEPTH: usize = 32;

struct Parts<'a> {
    package: &'a mut Package,
    pictures: Pictures<'a>,
    book: Book,
}

pub(in crate::extraction::office) fn read(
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
    let mut parts = Parts {
        package,
        pictures: Pictures::new(assets),
        book: Book {
            styles: styles.map_or_else(Styles::default, |tree| Styles::read(&tree)),
            starts_in_1904,
            ..Book::default()
        },
    };
    if let Some(part) = of_kind(&relations, "sharedStrings") {
        parts.read_texts(part);
    }
    let sheets = root
        .child("x:sheets")
        .into_iter()
        .flat_map(Element::children);
    for (at, sheet) in sheets.enumerate() {
        let name = sheet.attr("name").unwrap_or_default();
        let part = sheet.attr("r:id").and_then(|id| relations.get(id));
        if matches!(sheet.attr("state"), Some("hidden" | "veryHidden")) {
            parts.book.unseen.push(name.to_owned());
            continue;
        }
        let islands = part
            .filter(|part| matches!(part.kind.as_str(), "worksheet" | "chartsheet"))
            .and_then(|part| parts.sheet(&part.target, name, at + 1));
        match islands {
            Some(islands) => parts.book.write_sheet(name, at + 1, islands),
            None => parts.book.missing.push(format!("sheet {name}")),
        }
    }
    parts.book.finished()
}

impl Parts<'_> {
    fn read_texts(&mut self, part: &str) {
        let bytes = self.package.part(part).ok().flatten().unwrap_or_default();
        match shared_texts(&decode_markup(&bytes)) {
            Ok(texts) => self.book.texts = texts.into_iter().map(Into::into).collect(),
            Err(_) => self.book.missing.push("the texts of the cells".to_owned()),
        }
    }

    fn sheet(&mut self, part: &str, name: &str, page: usize) -> Option<Vec<Island>> {
        let relations = self.package.relations(part);
        let bytes = self.package.part(part).ok()??;
        let (mut sheet, end) = Sheet::read(&decode_markup(&bytes));
        drop(bytes);
        if end.is_err() {
            self.book.missing.push(format!("a part of sheet {name}"));
        }
        let drawings = std::mem::take(&mut sheet.drawings);
        let tables = self.tables(&mut sheet, &relations);
        sheet.links = std::mem::take(&mut sheet.links)
            .into_iter()
            .filter_map(|(area, id)| {
                let link = relations.get(&id).filter(|link| link.is_external)?;
                Some((area, link.target.clone()))
            })
            .collect();
        let mut islands = self.book.cells(sheet, &tables, name, page);
        for id in drawings {
            if let Some(drawing) = relations.get(&id) {
                for drawn in self.drawing(&drawing.target, page) {
                    put(&mut islands, drawn);
                }
            }
        }
        Some(islands)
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
                            self.book.hidden.push(&line);
                            self.book.hidden.end_line(page);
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
