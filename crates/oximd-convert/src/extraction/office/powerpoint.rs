use std::collections::HashMap;
use std::rc::Rc;

use oximd_markdown::Block;

use super::drawing::{TextStyle, read_body};
use super::equation::{Embedded, embedded};
use super::flow::{Item, Paragraph, blocks_of, blocks_of_boxes, cell_text, table_items};
use super::package::{Package, Relations, of_kind};
use super::pictures::Pictures;
use super::text::Breaks;
use super::titles::heads;
use super::xml::{Element, Tree};
use super::{Hidden, chart, diagram, formula_notice, hidden_notice};
use crate::extraction::MarkupDocument;
use crate::extraction::assets::Assets;
use crate::extraction::grid::Cell;

mod order;
mod places;
mod records;

use order::{Frame, reading_order};
use places::{Layout, Master, Role, Shift, frame_of};
pub(super) use records::unpacked;

const MAX_DEPTH: usize = 32;
const LARGEST_TITLE_LEVEL: usize = 3;
const EMU_OF_A_POINT: f64 = 12_700.0;
const LINE_HEIGHT: f64 = 1.2;
const LETTER_WIDTH: f64 = 0.5;
const INSET: f64 = 91_440.0;

struct Deck<'a> {
    package: &'a mut Package,
    pictures: Pictures<'a>,
    sheet: Option<Frame>,
    usual: TextStyle,
    layouts: HashMap<String, Rc<Layout>>,
    masters: HashMap<String, Rc<Master>>,
    hidden: Hidden,
    unread_formulas: usize,
}

struct Slide {
    relations: Relations,
    layout: Rc<Layout>,
    number: usize,
}

struct Piece {
    frame: Option<Frame>,
    items: Vec<Item>,
    role: Option<Role>,
}

impl Piece {
    fn is_title(&self) -> bool {
        self.role.as_ref().is_some_and(Role::is_title)
    }
}

struct Told {
    title: Option<String>,
    opens_a_part: bool,
    may_be_a_cover: bool,
    number: usize,
    blocks: Vec<Block>,
}

pub(super) fn read(
    package: &mut Package,
    main: &str,
    tree: &Tree,
    assets: &mut Assets,
) -> MarkupDocument {
    let root = tree.root();
    let relations = package.relations(main);
    let size = root.child("p:sldSz").and_then(|size| {
        Some(Frame {
            right: size.attr("cx")?.parse().ok()?,
            bottom: size.attr("cy")?.parse().ok()?,
            ..Frame::default()
        })
    });
    let mut deck = Deck {
        package,
        pictures: Pictures::new(assets),
        sheet: size,
        usual: TextStyle::read(root.child("p:defaultTextStyle")),
        layouts: HashMap::new(),
        masters: HashMap::new(),
        hidden: Hidden::default(),
        unread_formulas: 0,
    };
    let mut slides = Vec::new();
    let mut unseen = Vec::new();
    let mut missing = Vec::new();
    let list = root
        .child("p:sldIdLst")
        .into_iter()
        .flat_map(Element::children);
    for (at, slide) in list.enumerate() {
        let number = at + 1;
        let part = slide.attr("r:id").and_then(|id| relations.get(id));
        let tree = part.and_then(|part| Some((part, deck.package.tree(&part.target).ok()?)));
        match tree {
            None => missing.push(format!("slide {number}")),
            Some((_, tree)) if is_hidden(&tree) => unseen.push(number.to_string()),
            Some((part, tree)) => slides.push(deck.slide(&part.target, &tree, number)),
        }
    }
    MarkupDocument {
        pages: slides.iter().map(|slide| slide.number).collect(),
        chapters: with_titles(slides),
        hidden: deck.hidden.lines,
        missing_chapters: missing,
        notices: hidden_notice("Slide", &unseen)
            .into_iter()
            .chain(formula_notice(deck.unread_formulas))
            .collect(),
    }
}

fn is_hidden(slide: &Tree) -> bool {
    matches!(slide.root().attr("show"), Some("0" | "false"))
}

fn with_titles(slides: Vec<Told>) -> Vec<Vec<Block>> {
    let has_cover = slides
        .first()
        .is_some_and(|slide| slide.opens_a_part || slide.may_be_a_cover);
    let has_parts = slides.iter().skip(1).any(|slide| slide.opens_a_part);
    let mut is_in_a_part = false;
    let mut parts = Vec::new();
    for (at, slide) in slides.into_iter().enumerate() {
        let level = match (at, slide.opens_a_part) {
            (0, _) => 1,
            (_, true) => {
                is_in_a_part = true;
                1 + usize::from(has_cover)
            }
            _ => 1 + usize::from(has_cover) + usize::from(has_parts && is_in_a_part),
        };
        let mut blocks = Vec::new();
        match slide.title {
            Some(text) => blocks.push(Block::Heading {
                level: level.min(LARGEST_TITLE_LEVEL),
                text,
            }),
            None if at > 0 && !slide.blocks.is_empty() => blocks.push(Block::Rule),
            None => {}
        }
        blocks.extend(slide.blocks);
        parts.push(blocks);
    }
    parts
}

impl Deck<'_> {
    fn slide(&mut self, part: &str, tree: &Tree, number: usize) -> Told {
        let relations = self.package.relations(part);
        let layout = self.layout(of_kind(&relations, "slideLayout"));
        let notes = of_kind(&relations, "notesSlide").and_then(|part| self.notes(part));
        let slide = Slide {
            relations,
            layout,
            number,
        };
        let shapes = tree.root().down(&["p:cSld", "p:spTree"]);
        let mut pieces = Vec::new();
        if let Some(shapes) = shapes {
            self.pieces(shapes, &slide, Shift::NONE, &mut pieces, 0);
        }
        self.hidden.end_line(number);
        let mut opens_a_part = matches!(slide.layout.kind.as_str(), "title" | "secHead");
        let mut title = None;
        if let Some(at) = pieces.iter().position(Piece::is_title) {
            let piece = pieces.remove(at);
            opens_a_part |= piece.role.is_some_and(|role| role.opens_a_part());
            title = one_title(piece.items);
        }
        let mut pieces = in_order(pieces);
        title = title.or_else(|| take_title_set_by_hand(&mut pieces));
        let mut blocks = blocks_of_boxes(pieces.into_iter().map(|piece| piece.items).collect());
        let is_a_line_or_two = blocks
            .iter()
            .all(|block| matches!(block, Block::Paragraph(_)));
        blocks.extend(notes);
        Told {
            opens_a_part: opens_a_part && title.is_some(),
            may_be_a_cover: is_a_line_or_two && title.is_some(),
            title,
            number,
            blocks,
        }
    }

    fn layout(&mut self, part: Option<&str>) -> Rc<Layout> {
        let Some(part) = part else {
            return Rc::default();
        };
        if let Some(layout) = self.layouts.get(part) {
            return Rc::clone(layout);
        }
        let relations = self.package.relations(part);
        let master = match of_kind(&relations, "slideMaster") {
            Some(part) => self.master(part),
            None => Rc::default(),
        };
        let tree = self.package.tree(part);
        let layout = tree.map_or_else(|_| Layout::default(), |tree| Layout::read(&tree, master));
        let layout = Rc::new(layout);
        self.layouts.insert(part.to_owned(), Rc::clone(&layout));
        layout
    }

    fn master(&mut self, part: &str) -> Rc<Master> {
        if let Some(master) = self.masters.get(part) {
            return Rc::clone(master);
        }
        let tree = self.package.tree(part);
        let master = tree.map_or_else(
            |_| Master::default(),
            |tree| Master::read(&tree, &self.usual),
        );
        let master = Rc::new(master);
        self.masters.insert(part.to_owned(), Rc::clone(&master));
        master
    }

    fn notes(&mut self, part: &str) -> Option<Block> {
        let tree = self.package.tree(part).ok()?;
        let relations = self.package.relations(part);
        let shapes = tree.root().down(&["p:cSld", "p:spTree"])?;
        let is_the_text =
            |shape: &Element<'_>| Role::of(*shape).is_some_and(|role| role.kind == "body");
        let text = shapes.children().find(is_the_text)?.child("p:txBody")?;
        let body = read_body(text, &TextStyle::default(), &relations);
        let mut blocks = blocks_of(body.items);
        match blocks.first_mut()? {
            Block::Paragraph(text) => text.insert_str(0, "Notes: "),
            _ => blocks.insert(0, Block::Paragraph("Notes:".to_owned())),
        }
        Some(Block::Quote(blocks))
    }

    fn pieces(
        &mut self,
        container: Element<'_>,
        slide: &Slide,
        shift: Shift,
        out: &mut Vec<Piece>,
        depth: usize,
    ) {
        for shape in container.children() {
            let drawn = shape.children().find_map(|node| node.child("p:cNvPr"));
            let about = drawn
                .and_then(|node| node.attr("descr"))
                .unwrap_or_default();
            let frame = frame_of(shape, shift);
            let is_off = |frame: Frame| self.sheet.is_some_and(|sheet| frame.is_outside(&sheet));
            let is_unseen = drawn.and_then(|node| node.attr("hidden")) == Some("1")
                || depth == 0 && frame.is_some_and(is_off);
            match shape.name() {
                "p:sp" | "p:graphicFrame" | "p:grpSp" if is_unseen => {
                    for text in shape.descendants().filter(|node| node.is("a:t")) {
                        self.hidden.push(text.text());
                        self.hidden.push(" ");
                    }
                    self.hidden.end_line(slide.number);
                }
                "p:sp" => out.extend(self.text(shape, slide, frame)),
                "p:pic" => {
                    let picture = shape
                        .down(&["p:blipFill", "a:blip"])
                        .and_then(|blip| blip.attr("r:embed").or_else(|| blip.attr("r:link")))
                        .and_then(|id| slide.relations.get(id))
                        .and_then(|to| self.pictures.markdown(self.package, to, about));
                    out.extend(picture.map(|picture| Piece {
                        frame,
                        items: vec![Item::Block(Block::Paragraph(picture))],
                        role: None,
                    }));
                }
                "p:graphicFrame" => {
                    let items = self.graphic(shape, slide, about);
                    if !items.is_empty() {
                        out.push(Piece {
                            frame,
                            items,
                            role: None,
                        });
                    }
                }
                "p:grpSp" if depth < MAX_DEPTH => {
                    let mut inner = Vec::new();
                    self.pieces(shape, slide, shift.inside(shape), &mut inner, depth + 1);
                    if let Some(at) = inner.iter().position(Piece::is_title) {
                        out.push(inner.remove(at));
                    }
                    let items: Vec<Item> = in_order(inner)
                        .into_iter()
                        .flat_map(|piece| piece.items)
                        .collect();
                    if !items.is_empty() {
                        out.push(Piece {
                            frame,
                            items,
                            role: None,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    fn text(&mut self, shape: Element<'_>, slide: &Slide, frame: Option<Frame>) -> Option<Piece> {
        let role = Role::of(shape);
        if role.as_ref().is_some_and(Role::is_furniture) {
            return None;
        }
        let text = shape.child("p:txBody")?;
        let (inherited, style) = slide.layout.inherited(role.as_ref());
        let body = read_body(text, &style, &slide.relations);
        for line in body.hidden {
            self.hidden.push(&line);
            self.hidden.end_line(slide.number);
        }
        if body.items.is_empty() {
            return None;
        }
        let anchor = text.child("a:bodyPr").and_then(|node| node.attr("anchor"));
        let frame = frame.or(inherited);
        Some(Piece {
            frame: frame.map(|frame| around_the_text(frame, &body.items, anchor)),
            items: body.items,
            role,
        })
    }

    fn graphic(&mut self, shape: Element<'_>, slide: &Slide, about: &str) -> Vec<Item> {
        let mut items = Vec::new();
        let data = shape.down(&["a:graphic", "a:graphicData"]);
        for node in data.into_iter().flat_map(Element::children) {
            let part = |name: &str| slide.relations.get(node.attr(name)?);
            match node.name() {
                "a:tbl" => items.extend(self.table(node, slide)),
                "c:chart" | "cx:chart" => {
                    let tree = part("r:id").and_then(|to| self.package.tree(&to.target).ok());
                    let blocks = tree.map_or_else(Vec::new, |tree| chart::blocks(&tree));
                    items.extend(blocks.into_iter().map(Item::Block));
                }
                "dgm:relIds" => {
                    let tree = part("r:dm").and_then(|to| self.package.tree(&to.target).ok());
                    let blocks = tree.map_or_else(Vec::new, |tree| diagram::blocks(&tree));
                    items.extend(blocks.into_iter().map(Item::Block));
                }
                "p:oleObj" => match embedded(node, &slide.relations, self.package) {
                    Some(Embedded::Formula(tex)) => {
                        let mut paragraph = Paragraph::default();
                        paragraph.text.push_formula(&tex, true);
                        items.push(Item::Paragraph(paragraph));
                    }
                    found => {
                        self.unread_formulas += usize::from(found.is_some());
                        items.extend(self.picture(node, slide, about));
                    }
                },
                _ => items.extend(self.picture(node, slide, about)),
            }
        }
        items
    }

    fn picture(&mut self, node: Element<'_>, slide: &Slide, about: &str) -> Option<Item> {
        let blip = node.descendants().find(|node| node.is("a:blip"))?;
        let picture = slide.relations.get(blip.attr("r:embed")?)?;
        let picture = self.pictures.markdown(self.package, picture, about)?;
        Some(Item::Block(Block::Paragraph(picture)))
    }

    fn table(&mut self, table: Element<'_>, slide: &Slide) -> Vec<Item> {
        let style = TextStyle::default();
        let rows = table.all("a:tr").enumerate().map(|(at, row)| {
            let cell = |cell: Element<'_>| {
                let is_covered = ["hMerge", "vMerge"]
                    .iter()
                    .any(|name| matches!(cell.attr(name), Some("1" | "true")));
                let body = cell.child("a:txBody").filter(|_| !is_covered);
                let items = body.map(|body| read_body(body, &style, &slide.relations).items);
                Cell {
                    text: cell_text(items.unwrap_or_default(), at == 0),
                    across: 1,
                    down: 1,
                }
            };
            row.all("a:tc").map(cell).collect()
        });
        table_items(rows.collect())
    }
}

/// The part of a text box that its lines fill, for most boxes are far taller than their text.
fn around_the_text(frame: Frame, items: &[Item], anchor: Option<&str>) -> Frame {
    let room = (frame.width() - 2.0 * INSET).max(INSET);
    let height: f64 = items
        .iter()
        .map(|item| match item {
            Item::Paragraph(paragraph) => {
                let size = f64::from(paragraph.size) / 100.0 * EMU_OF_A_POINT;
                let text = paragraph.text.plain();
                let lines = text.split('\n').map(|line| {
                    let width = line.chars().count() as f64 * size * LETTER_WIDTH;
                    (width / room).ceil().max(1.0)
                });
                lines.sum::<f64>() * size * LINE_HEIGHT
            }
            Item::Block(_) => 0.0,
        })
        .sum();
    let spare = (frame.height() - height - INSET).max(0.0);
    let above = match anchor {
        Some("ctr") => spare / 2.0,
        Some("b") => spare,
        _ => 0.0,
    };
    Frame {
        top: frame.top + above,
        bottom: frame.bottom - (spare - above),
        ..frame
    }
}

fn in_order(pieces: Vec<Piece>) -> Vec<Piece> {
    let (placed, loose): (Vec<Piece>, Vec<Piece>) =
        pieces.into_iter().partition(|piece| piece.frame.is_some());
    let frames: Vec<Frame> = placed.iter().filter_map(|piece| piece.frame).collect();
    let mut placed: Vec<Option<Piece>> = placed.into_iter().map(Some).collect();
    let order = reading_order(&frames);
    let mut pieces: Vec<Piece> = order
        .into_iter()
        .filter_map(|at| placed[at].take())
        .collect();
    pieces.extend(loose);
    pieces
}

fn one_title(items: Vec<Item>) -> Option<String> {
    let texts = items.into_iter().filter_map(|item| match item {
        Item::Paragraph(paragraph) => Some(title_text(paragraph)),
        Item::Block(_) => None,
    });
    let title = texts.collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then_some(title)
}

fn title_text(paragraph: Paragraph) -> String {
    paragraph.text.without_marks().markdown(Breaks::Spaces)
}

/// The first line of a slide without a title is its title if it is set larger than all others.
fn take_title_set_by_hand(pieces: &mut [Piece]) -> Option<String> {
    let items = pieces.iter().flat_map(|piece| &piece.items);
    let sizes = items.filter_map(|item| match item {
        Item::Paragraph(paragraph) => Some(paragraph.size),
        Item::Block(_) => None,
    });
    let largest_below = sizes.skip(1).fold(0.0, f32::max);
    let is_text = |item: &Item| matches!(item, Item::Paragraph(_));
    let piece = pieces
        .iter_mut()
        .find(|piece| piece.items.iter().any(is_text))?;
    match piece.items.first()? {
        Item::Paragraph(first) if heads(first, largest_below) => {
            one_title(vec![piece.items.remove(0)])
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
