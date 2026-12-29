use std::collections::HashMap;
use std::rc::Rc;

use oximd_core::is_contents_title;
use oximd_markdown::Block;
use oximd_pdf::symbol_font_char;

use super::drawing::{TextStyle, read_body};
use super::equation::{Embedded, embedded};
use super::flow::{Item, Label, Paragraph, Role, blocks_of, blocks_with_titles, one_line};
use super::listing::gather_code_blocks;
use super::package::{Package, Relations, of_kind};
use super::pictures::Pictures;
use super::text::{Look, RichText};
use super::xml::{Element, Tree};
use super::{Hidden, chart, diagram, formula_notice, math};
use crate::extraction::MarkupDocument;
use crate::extraction::assets::Assets;

mod fields;
mod numbering;
mod records;
mod styles;
mod tables;

use fields::Field;
use numbering::Numbering;
pub(super) use records::unpacked;
use styles::{Ink, ListPlace, ParagraphStyle, RunStyle, Styles, is_on};

const MAX_DEPTH: usize = 64;
const SMALLEST_READABLE: f32 = 1.5;
const DARKEST_PAPER: u8 = 250;
const USUAL_HALF_POINTS: f32 = 20.0;

struct Notes {
    tree: Rc<Tree>,
    relations: Rc<Relations>,
}

struct Reader<'a> {
    package: &'a mut Package,
    pictures: Pictures<'a>,
    styles: Rc<Styles>,
    numbering: Numbering,
    relations: Rc<Relations>,
    notes: [Option<Rc<Notes>>; 2],
    labels: HashMap<(usize, String), usize>,
    cited: Vec<Block>,
    fields: Vec<Field>,
    carried: RichText,
    hidden: Hidden,
    unread_formulas: usize,
    sets_code_in_monospace: bool,
    may_hide_white_text: bool,
    is_shaded: bool,
    has_met_contents: bool,
    nested: usize,
}

#[derive(Clone)]
struct Around {
    run: RunStyle,
    link: Option<Rc<str>>,
    is_shaded: bool,
    is_heading: bool,
}

#[derive(Default)]
struct Read {
    text: RichText,
    after: Vec<Item>,
    has_light_letters: bool,
    smallest: Option<f32>,
}

pub(super) fn read(
    package: &mut Package,
    main: &str,
    tree: &Tree,
    assets: &mut Assets,
) -> MarkupDocument {
    let relations = package.relations(main);
    let mut part = |kind: &str| package.tree(of_kind(&relations, kind)?).ok();
    let styles = part("styles").map_or_else(Styles::default, |tree| Styles::read(&tree));
    let numbering =
        part("numbering").map_or_else(Numbering::default, |tree| Numbering::read(&tree));
    let notes = ["footnotes", "endnotes"].map(|kind| {
        let part = of_kind(&relations, kind)?;
        Some(Rc::new(Notes {
            tree: package.tree(part).ok()?,
            relations: Rc::new(package.relations(part)),
        }))
    });
    let root = tree.root();
    let mut reader = Reader {
        package,
        pictures: Pictures::new(assets),
        sets_code_in_monospace: !styles.writes_in_monospace(),
        may_hide_white_text: !root.descendants().any(is_a_ground),
        styles: Rc::new(styles),
        numbering,
        relations: Rc::new(relations),
        notes,
        labels: HashMap::new(),
        cited: Vec::new(),
        fields: Vec::new(),
        carried: RichText::default(),
        hidden: Hidden::default(),
        unread_formulas: 0,
        is_shaded: false,
        has_met_contents: false,
        nested: 0,
    };
    let mut items = Vec::new();
    for body in root.all("w:body") {
        reader.items(body, &mut items);
    }
    keep_what_only_looks_like_contents(&mut items);
    gather_code_blocks(&mut items);
    MarkupDocument {
        chapters: vec![blocks_with_titles(items)],
        hidden: reader.hidden.lines,
        notices: formula_notice(reader.unread_formulas).into_iter().collect(),
        ..MarkupDocument::default()
    }
}

/// White text may stand on a picture or a coloured page, and a file does not tell where.
fn is_a_ground(node: Element<'_>) -> bool {
    node.is("w:background") || node.is("wp:anchor") && node.attr("behindDoc") == Some("1")
}

fn is_kept(node: Element<'_>) -> bool {
    matches!(node.name(), "w:ins" | "w:moveTo")
}

impl Reader<'_> {
    fn nested(&mut self, container: Element<'_>) -> Vec<Item> {
        let mut items = Vec::new();
        if self.nested < MAX_DEPTH {
            self.nested += 1;
            let carried = std::mem::take(&mut self.carried);
            self.items(container, &mut items);
            keep_what_only_looks_like_contents(&mut items);
            gather_code_blocks(&mut items);
            self.carried = carried;
            self.nested -= 1;
        }
        items
    }

    fn items(&mut self, container: Element<'_>, out: &mut Vec<Item>) {
        let mut pending: Vec<Element<'_>> = container.children().collect();
        pending.reverse();
        while let Some(node) = pending.pop() {
            match node.name() {
                "w:p" => self.paragraph(node, out),
                "w:tbl" => self.table(node, out),
                "w:sdt" if is_a_contents_box(node) => drop_contents_title(out),
                "w:sdt" | "w:sdtContent" | "w:customXml" | "w:ins" | "w:moveTo" => {
                    let first = pending.len();
                    pending.extend(node.children());
                    pending[first..].reverse();
                }
                _ => {}
            }
            if self.nested == 0 {
                out.extend(self.cited.drain(..).map(Item::Block));
            }
        }
    }

    fn paragraph(&mut self, node: Element<'_>, out: &mut Vec<Item>) {
        let styles = Rc::clone(&self.styles);
        let properties = node.child("w:pPr");
        let id = properties.and_then(|node| node.child("w:pStyle")?.attr("w:val"));
        let style = styles.get(id);
        let own = ParagraphStyle::read(properties);
        let role = match own.outline {
            Some(level @ 0..=8) => Role::Heading(level + 1),
            Some(_) => Role::Text,
            None => style.role,
        };
        let own = own.over(&style.paragraph);
        let label = self.label(&own.list, style.numbered_by.as_deref());
        let (label, level) = label.map_or((None, 0), |(label, level)| (Some(label), level));
        let left = own.left.or_else(|| {
            let list = own.list.list.as_deref()?;
            self.numbering.left_of(list, level)
        });
        let around = Around {
            run: style.run.clone().over(&styles.paper),
            link: None,
            is_shaded: self.is_shaded || own.is_shaded == Some(true),
            is_heading: matches!(role, Role::Title | Role::Heading(_)),
        };
        let mut read = Read {
            text: std::mem::take(&mut self.carried),
            ..Read::default()
        };
        self.runs(node, &around, &mut read, 0);
        self.hidden.end_line(1);

        let is_drop_cap = properties
            .and_then(|node| node.child("w:framePr")?.attr("w:dropCap"))
            .is_some_and(|kind| kind != "none");
        let has_lost_its_mark = properties
            .and_then(|node| node.down(&["w:rPr", "w:del"]))
            .is_some();
        let mark = RunStyle::read(properties.and_then(|node| node.child("w:rPr")));
        let is_an_entry = role == Role::Contents && ends_with_a_page(&read.text.plain());
        if std::mem::take(&mut self.has_met_contents) || is_an_entry {
            drop_contents_title(out);
        }
        if self.nested == 0 && role == Role::Text && label.is_none() {
            read.text.set_apart_lone_formula();
        }
        if is_drop_cap || has_lost_its_mark {
            self.carried = read.text;
        } else if !is_an_entry {
            out.push(Item::Paragraph(Paragraph {
                role,
                style: id.map(str::to_owned),
                label,
                level,
                left: left.unwrap_or(0),
                hanging: own.hanging.unwrap_or(0),
                is_set_as_code: self.sets_code_in_monospace
                    && mark.over(&around.run).is_monospace(),
                is_bold: !read.has_light_letters,
                size: read.smallest.unwrap_or_default(),
                text: read.text,
            }));
        }
        out.extend(read.after);
    }

    fn label(&mut self, place: &ListPlace, style: Option<&str>) -> Option<(Label, usize)> {
        let list = place.list.as_deref().filter(|list| *list != "0")?;
        let level = place
            .level
            .or_else(|| self.numbering.level_of_style(list, style?))
            .unwrap_or(0);
        Some((self.numbering.next(list, level)?, level))
    }

    fn runs(&mut self, node: Element<'_>, around: &Around, read: &mut Read, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for child in node.children() {
            match child.name() {
                "w:r" => self.run(child, around, read),
                "w:hyperlink" => {
                    let link = self.link_of(child).or_else(|| around.link.clone());
                    let around = Around {
                        link,
                        ..around.clone()
                    };
                    self.runs(child, &around, read, depth + 1);
                }
                "w:fldSimple" => {
                    let field = Field::simple(child.attr("w:instr").unwrap_or_default());
                    self.has_met_contents |= field.is_contents;
                    self.fields.push(field);
                    self.runs(child, around, read, depth + 1);
                    self.fields.pop();
                }
                "w:sdt" | "w:sdtContent" | "w:smartTag" | "w:customXml" | "w:bdo" | "w:dir"
                | "w:ins" | "w:moveTo" => self.runs(child, around, read, depth + 1),
                "m:oMath" => self.formula(child, false, read),
                "m:oMathPara" => {
                    for formula in child.all("m:oMath") {
                        self.formula(formula, true, read);
                    }
                }
                _ => {}
            }
        }
    }

    fn link_of(&self, node: Element<'_>) -> Option<Rc<str>> {
        let relation = self.relations.get(node.attr("r:id")?)?;
        let target = relation.target.as_str();
        let target = match node.attr("w:anchor") {
            Some(anchor) if !target.contains('#') => format!("{target}#{anchor}"),
            _ => target.to_owned(),
        };
        relation.is_external.then(|| Rc::from(target))
    }

    fn formula(&mut self, node: Element<'_>, is_alone: bool, read: &mut Read) {
        if !self.is_silent() {
            read.text.push_formula(&math::tex(node), is_alone);
        }
    }

    fn run(&mut self, node: Element<'_>, around: &Around, read: &mut Read) {
        let styles = Rc::clone(&self.styles);
        let properties = node.child("w:rPr");
        let named = properties
            .and_then(|node| node.child("w:rStyle")?.attr("w:val"))
            .and_then(|id| styles.named(id));
        let mut style = RunStyle::read(properties);
        if let Some(named) = named {
            style = style.over(&named.run);
        }
        let style = style.over(&around.run);
        for child in node.children() {
            match child.name() {
                "w:t" => self.write(child.text(), &style, around, read),
                "w:tab" | "w:ptab" => self.write("\t", &style, around, read),
                "w:noBreakHyphen" => self.write("-", &style, around, read),
                "w:br" | "w:cr" => {
                    let is_a_line = matches!(child.attr("w:type"), None | Some("textWrapping"));
                    if is_a_line && !self.is_silent() {
                        read.text.break_line();
                    }
                }
                "w:sym" => {
                    let code = child
                        .attr("w:char")
                        .and_then(|code| u32::from_str_radix(code, 16).ok());
                    let font = child.attr("w:font").unwrap_or("Symbol");
                    if let Some(sign) = code.and_then(|code| {
                        let is_drawn_by_its_font =
                            |ch: &char| ('\u{e000}'..='\u{f8ff}').contains(ch);
                        symbol_font_char(font, code)
                            .or_else(|| char::from_u32(code).filter(|ch| !is_drawn_by_its_font(ch)))
                    }) {
                        self.write(sign.encode_utf8(&mut [0; 4]), &style, around, read);
                    }
                }
                "w:fldChar" => self.field(child, around, read),
                "w:instrText" => {
                    if let Some(field) = self.fields.last_mut() {
                        field.add_code(child.text());
                    }
                }
                "w:footnoteReference" => self.cite(0, child, read),
                "w:endnoteReference" => self.cite(1, child, read),
                "w:object" if !self.is_silent() && self.object(child, read) => {}
                "w:drawing" | "w:pict" | "w:object" if !self.is_silent() => {
                    self.draw(child, "", around, read, 0);
                }
                "w:ruby" => {
                    for part in ["w:rubyBase", "w:rt"] {
                        let runs = child
                            .child(part)
                            .into_iter()
                            .flat_map(|node| node.all("w:r"));
                        let text: String = runs
                            .flat_map(|run| run.all("w:t"))
                            .map(Element::text)
                            .collect();
                        let is_reading = part == "w:rt" && !text.is_empty();
                        let text = if is_reading {
                            format!("({text})")
                        } else {
                            text
                        };
                        self.write(&text, &style, around, read);
                    }
                }
                _ => {}
            }
        }
    }

    fn write(&mut self, text: &str, style: &RunStyle, around: &Around, read: &mut Read) {
        if self.is_silent() || text.is_empty() {
            return;
        }
        if self.is_unseen(style, around) {
            self.hidden.push(text);
            return;
        }
        if text.contains(char::is_alphanumeric) {
            let size = style.half_points.unwrap_or(USUAL_HALF_POINTS);
            read.has_light_letters |= style.bold != Some(true);
            read.smallest = Some(read.smallest.map_or(size, |smallest| smallest.min(size)));
        }
        let mut look = style.look();
        look.bold &= around.run.bold != Some(true);
        look.italic &= around.run.italic != Some(true);
        look.code &= self.sets_code_in_monospace;
        let link = self
            .fields
            .iter()
            .rev()
            .find_map(|field| field.link.as_ref())
            .or(around.link.as_ref())
            .filter(|_| !around.is_heading);
        let link = link.cloned();
        let font = style.font.as_deref().unwrap_or_default();
        let is_a_sign = |ch: char| ('\u{f020}'..='\u{f0ff}').contains(&ch);
        if text.contains(is_a_sign) {
            let sign = |ch: char| {
                let known = symbol_font_char(font, u32::from(ch));
                known.or_else(|| symbol_font_char("Symbol", u32::from(ch)))
            };
            let text: String = text
                .chars()
                .map(|ch| {
                    if is_a_sign(ch) {
                        sign(ch).unwrap_or(ch)
                    } else {
                        ch
                    }
                })
                .collect();
            read.text.push(&text, look, link.as_ref());
        } else {
            read.text.push(text, look, link.as_ref());
        }
    }

    fn is_unseen(&self, style: &RunStyle, around: &Around) -> bool {
        let is_white = matches!(style.ink, Some(Ink::Color(ink)) if ink.iter().all(|&part| part >= DARKEST_PAPER));
        let has_a_ground = around.is_shaded || style.is_shaded == Some(true);
        style.hidden == Some(true)
            || style
                .half_points
                .is_some_and(|size| size / 2.0 <= SMALLEST_READABLE)
            || is_white && !has_a_ground && self.may_hide_white_text
    }

    fn is_silent(&self) -> bool {
        self.fields.iter().any(Field::is_silent)
    }

    fn field(&mut self, node: Element<'_>, around: &Around, read: &mut Read) {
        match node.attr("w:fldCharType") {
            Some("begin") => {
                if let Some(answer) = node.child("w:ffData").and_then(answer_of) {
                    self.write(answer, &around.run, around, read);
                }
                self.fields.push(Field::default());
            }
            Some("separate") => {
                if let Some(field) = self.fields.last_mut() {
                    field.show_result();
                    self.has_met_contents |= field.is_contents;
                }
            }
            Some("end") => {
                self.fields.pop();
            }
            _ => {}
        }
    }

    fn cite(&mut self, kind: usize, node: Element<'_>, read: &mut Read) {
        let Some(id) = node.attr("w:id").filter(|_| !self.is_silent()) else {
            return;
        };
        let key = (kind, id.to_owned());
        let label = match self.labels.get(&key) {
            Some(&label) => label,
            None => {
                let Some(text) = self.note(kind, id) else {
                    return;
                };
                let label = self.labels.len() + 1;
                self.labels.insert(key, label);
                self.cited.push(Block::Note { label, text });
                label
            }
        };
        let mark = format!("[^{label}]");
        read.text.push_atom(mark, Look::default(), None);
    }

    fn note(&mut self, kind: usize, id: &str) -> Option<String> {
        let notes = self.notes[kind].clone()?;
        let note = notes
            .tree
            .root()
            .children()
            .find(|note| note.attr("w:id") == Some(id))?;
        let relations = std::mem::replace(&mut self.relations, Rc::clone(&notes.relations));
        let fields = std::mem::take(&mut self.fields);
        let items = self.nested(note);
        self.relations = relations;
        self.fields = fields;
        Some(one_line(&blocks_of(items), " ")).filter(|text| !text.is_empty())
    }

    fn object(&mut self, node: Element<'_>, read: &mut Read) -> bool {
        let relations = Rc::clone(&self.relations);
        let object = node.child("o:OLEObject");
        match object.and_then(|object| embedded(object, &relations, self.package)) {
            Some(Embedded::Formula(tex)) => {
                read.text.push_formula(&tex, false);
                true
            }
            Some(Embedded::Unread) => {
                self.unread_formulas += 1;
                false
            }
            None => false,
        }
    }

    fn draw(
        &mut self,
        node: Element<'_>,
        about: &str,
        around: &Around,
        read: &mut Read,
        depth: usize,
    ) {
        if depth > MAX_DEPTH {
            return;
        }
        let relations = Rc::clone(&self.relations);
        let target = |id: Option<&str>| relations.get(id?);
        for child in node.children() {
            let about = child
                .child("wp:docPr")
                .or_else(|| child.down(&["pic:nvPicPr", "pic:cNvPr"]))
                .and_then(|node| node.attr("descr"))
                .or_else(|| child.attr("alt"))
                .filter(|text| !text.trim().is_empty())
                .unwrap_or(about);
            match child.name() {
                "w:txbxContent" => {
                    let outer = std::mem::replace(&mut self.is_shaded, true);
                    read.after.extend(self.nested(child));
                    self.is_shaded = outer;
                }
                "a:txBody" => {
                    let body = read_body(child, &TextStyle::default(), &relations);
                    read.after.extend(body.items);
                    for line in body.hidden {
                        self.hidden.push(&line);
                        self.hidden.end_line(1);
                    }
                }
                "a:blip" | "v:imagedata" => {
                    let id = child.attr("r:embed").or_else(|| child.attr("r:id"));
                    let relation = target(id.or_else(|| child.attr("r:link")));
                    let picture =
                        relation.and_then(|to| self.pictures.markdown(self.package, to, about));
                    if let Some(picture) = picture {
                        if around.is_heading {
                            read.after.push(Item::Block(Block::Paragraph(picture)));
                        } else {
                            read.text
                                .push_atom(picture, Look::default(), around.link.as_ref());
                        }
                    }
                }
                "c:chart" | "cx:chart" => {
                    if let Some(tree) =
                        target(child.attr("r:id")).and_then(|to| self.package.tree(&to.target).ok())
                    {
                        read.after
                            .extend(chart::blocks(&tree).into_iter().map(Item::Block));
                    }
                }
                "dgm:relIds" => {
                    if let Some(tree) =
                        target(child.attr("r:dm")).and_then(|to| self.package.tree(&to.target).ok())
                    {
                        read.after
                            .extend(diagram::blocks(&tree).into_iter().map(Item::Block));
                    }
                }
                "v:textpath" => {
                    let mut text = RichText::default();
                    text.push(
                        child.attr("string").unwrap_or_default(),
                        Look::default(),
                        None,
                    );
                    read.after.push(Item::Paragraph(Paragraph {
                        text,
                        ..Paragraph::default()
                    }));
                }
                "v:rect" if child.attr("o:hr").is_some_and(|on| on != "f") => {
                    read.after.push(Item::Block(Block::Rule));
                }
                _ => self.draw(child, about, around, read, depth + 1),
            }
        }
    }
}

fn is_a_contents_box(node: Element<'_>) -> bool {
    node.down(&["w:sdtPr", "w:docPartObj", "w:docPartGallery"])
        .and_then(|gallery| gallery.attr("w:val"))
        == Some("Table of Contents")
}

fn drop_contents_title(out: &mut Vec<Item>) {
    let written = out
        .iter()
        .rposition(|item| !matches!(item, Item::Paragraph(paragraph) if paragraph.text.is_blank()));
    if let Some(at) = written
        && let Item::Paragraph(paragraph) = &out[at]
        && (paragraph.role == Role::Contents || is_contents_title(paragraph.text.plain().trim()))
    {
        out.truncate(at);
    }
}

fn answer_of(form: Element<'_>) -> Option<&str> {
    if let Some(tick) = form.child("w:checkBox") {
        let state = tick.child("w:checked").or_else(|| tick.child("w:default"));
        return Some(if state.is_some_and(is_on) {
            "☒"
        } else {
            "☐"
        });
    }
    let list = form.child("w:ddList")?;
    let number = |name: &str| list.child(name)?.attr("w:val")?.parse().ok();
    let chosen = number("w:result").or_else(|| number("w:default"));
    let mut items = list.children().filter(|node| node.is("w:listEntry"));
    items.nth(chosen.unwrap_or_default())?.attr("w:val")
}

fn ends_with_a_page(entry: &str) -> bool {
    let entry = entry.trim_end();
    let before = entry.trim_end_matches(char::is_alphanumeric);
    let page = &entry[before.len()..];
    let is_roman = |ch: char| {
        matches!(
            ch,
            'i' | 'v' | 'x' | 'l' | 'c' | 'I' | 'V' | 'X' | 'L' | 'C'
        )
    };
    let is_a_number = page.chars().all(|ch| ch.is_ascii_digit()) || page.chars().all(is_roman);
    !page.is_empty() && is_a_number && before.ends_with(['\t', '.', '…'])
}

/// Some documents set their titles in the styles of the contents.
fn keep_what_only_looks_like_contents(items: &mut Vec<Item>) {
    items.retain_mut(|item| match item {
        Item::Paragraph(paragraph) if paragraph.role == Role::Contents => {
            paragraph.role = Role::Text;
            !is_contents_title(paragraph.text.plain().trim())
        }
        _ => true,
    });
}

#[cfg(test)]
mod tests;
