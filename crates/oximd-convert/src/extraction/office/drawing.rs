use std::rc::Rc;

use oximd_pdf::{is_monospace_font_name, symbol_font_char};

use super::counting::written;
use super::flow::{Item, Label, LabelKind, Paragraph};
use super::math;
use super::package::Relations;
use super::text::{Breaks, Look, RichText, Script};
use super::xml::Element;

const LEVELS: usize = 9;
const LEVEL_NAMES: [&str; LEVELS] = [
    "a:lvl1pPr",
    "a:lvl2pPr",
    "a:lvl3pPr",
    "a:lvl4pPr",
    "a:lvl5pPr",
    "a:lvl6pPr",
    "a:lvl7pPr",
    "a:lvl8pPr",
    "a:lvl9pPr",
];
const USUAL_SIZE: f32 = 1800.0;
const POINT: f32 = 100.0;
const EMU_OF_A_TWIP: i32 = 635;
const SMALLEST_READABLE: f32 = 1.5 * POINT;

pub(super) fn words_of(body: Element<'_>) -> String {
    let mut words = RichText::default();
    for node in body.descendants() {
        match node.name() {
            "a:t" => words.push(node.text(), Look::default(), None),
            "a:p" | "a:br" => words.push(" ", Look::default(), None),
            _ => {}
        }
    }
    words.markdown(Breaks::Spaces)
}

#[derive(Clone, Debug, PartialEq)]
enum Bullet {
    None,
    Sign(String),
    Count { format: String, start: u64 },
}

#[derive(Clone, Debug, Default)]
struct Level {
    bullet: Option<Bullet>,
    bullet_font: Option<String>,
    is_bold: Option<bool>,
    size: Option<f32>,
    font: Option<String>,
    left: Option<i32>,
    indent: Option<i32>,
}

impl Level {
    fn read(properties: Element<'_>) -> Self {
        let place = |name: &str| properties.attr(name)?.parse().ok();
        let mut level = Self {
            left: place("marL"),
            indent: place("indent"),
            ..Self::default()
        };
        for node in properties.children() {
            match node.name() {
                "a:buNone" => level.bullet = Some(Bullet::None),
                "a:buBlip" => level.bullet = Some(Bullet::Sign("•".to_owned())),
                "a:buChar" => {
                    let sign = node.attr("char").unwrap_or("•");
                    level.bullet = Some(Bullet::Sign(sign.to_owned()));
                }
                "a:buAutoNum" => {
                    let start = node.attr("startAt").and_then(|start| start.parse().ok());
                    level.bullet = Some(Bullet::Count {
                        format: node.attr("type").unwrap_or("arabicPeriod").to_owned(),
                        start: start.unwrap_or(1),
                    });
                }
                "a:buFont" => level.bullet_font = node.attr("typeface").map(str::to_owned),
                "a:defRPr" => {
                    level.is_bold = node.attr("b").map(is_on);
                    level.size = node.attr("sz").and_then(|size| size.parse().ok());
                    level.font = node
                        .child("a:latin")
                        .and_then(|font| font.attr("typeface"))
                        .map(str::to_owned);
                }
                _ => {}
            }
        }
        level
    }

    fn over(self, base: &Self) -> Self {
        Self {
            bullet: self.bullet.or_else(|| base.bullet.clone()),
            bullet_font: self.bullet_font.or_else(|| base.bullet_font.clone()),
            is_bold: self.is_bold.or(base.is_bold),
            size: self.size.or(base.size),
            font: self.font.or_else(|| base.font.clone()),
            left: self.left.or(base.left),
            indent: self.indent.or(base.indent),
        }
    }

    fn start_of(&self, text: &RichText, has_label: bool) -> i32 {
        let is_set_in = has_label || text.plain().starts_with('\t');
        let indent = self.indent.filter(|_| !is_set_in).unwrap_or(0);
        self.left.unwrap_or(0).saturating_add(indent) / EMU_OF_A_TWIP
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct TextStyle {
    levels: [Level; LEVELS],
}

impl TextStyle {
    pub(super) fn read(list: Option<Element<'_>>) -> Self {
        let level = |name: &str| {
            let properties = list.and_then(|list| list.child(name));
            properties.map_or_else(Level::default, Level::read)
        };
        Self {
            levels: LEVEL_NAMES.map(level),
        }
    }

    pub(super) fn over(self, base: &Self) -> Self {
        let mut bases = base.levels.iter();
        Self {
            levels: self.levels.map(|level| {
                bases
                    .next()
                    .map_or_else(Level::default, |base| level.over(base))
            }),
        }
    }
}

fn is_on(value: &str) -> bool {
    !matches!(value, "0" | "false" | "off")
}

#[derive(Default)]
struct Counts {
    kinds: [Option<(String, u64)>; LEVELS],
}

impl Counts {
    fn next(&mut self, at: usize, format: &str, start: u64) -> u64 {
        self.kinds[at + 1..].fill(None);
        let count = match &self.kinds[at] {
            Some((known, count)) if known == format => count.saturating_add(1),
            _ => start,
        };
        self.kinds[at] = Some((format.to_owned(), count));
        count
    }

    fn stop(&mut self, at: usize) {
        self.kinds[at..].fill(None);
    }
}

pub(super) struct Body {
    pub(super) items: Vec<Item>,
    pub(super) hidden: Vec<String>,
}

pub(super) fn read_body(body: Element<'_>, style: &TextStyle, relations: &Relations) -> Body {
    let style = TextStyle::read(body.child("a:lstStyle")).over(style);
    let mut counts = Counts::default();
    let mut read = Body {
        items: Vec::new(),
        hidden: Vec::new(),
    };
    for node in body.all("a:p") {
        let properties = node.child("a:pPr");
        let at = properties
            .and_then(|node| node.attr("lvl")?.parse::<usize>().ok())
            .unwrap_or(0)
            .min(LEVELS - 1);
        let level = properties.map_or_else(Level::default, Level::read);
        let level = level.over(&style.levels[at]);
        let mut runs = Runs {
            level: &level,
            relations,
            text: RichText::default(),
            hidden: String::new(),
            has_light_letters: false,
            smallest: None,
        };
        for child in node.children() {
            runs.read(child);
        }
        let hidden = runs.hidden.split_whitespace().collect::<Vec<_>>().join(" ");
        if !hidden.is_empty() {
            read.hidden.push(hidden);
        }
        let mut paragraph = Paragraph {
            level: at,
            is_bold: !runs.has_light_letters,
            size: runs.smallest.unwrap_or(0.0),
            text: runs.text,
            ..Paragraph::default()
        };
        if paragraph.text.is_blank() {
            continue;
        }
        paragraph.label = match &level.bullet {
            None | Some(Bullet::None) => {
                counts.stop(at);
                None
            }
            Some(Bullet::Sign(sign)) => {
                counts.stop(at);
                Some(bullet(sign, level.bullet_font.as_deref()))
            }
            Some(Bullet::Count { format, start }) => {
                Some(numbered(format, counts.next(at, format, *start)))
            }
        };
        paragraph.left = level.start_of(&paragraph.text, paragraph.label.is_some());
        read.items.push(Item::Paragraph(paragraph));
    }
    read
}

/// An empty box is only a bullet of another shape here, for nobody ticks a slide.
fn bullet(sign: &str, font: Option<&str>) -> Label {
    const EMPTY_BOXES: &str = "☐□❏❐❑❒◻🞎🞏";
    let first = sign.chars().next();
    let known = first
        .zip(font)
        .and_then(|(sign, font)| symbol_font_char(font, u32::from(sign)));
    let sign = known.or(first).filter(|sign| !EMPTY_BOXES.contains(*sign));
    Label {
        kind: LabelKind::Bullet,
        text: sign.map_or_else(String::new, String::from),
    }
}

fn numbered(format: &str, count: u64) -> Label {
    let (numbers, signs) = match format.find(|ch: char| ch.is_ascii_uppercase()) {
        Some(_) => {
            let endings = ["ParenBoth", "ParenR", "Period", "Plain", "Minus"];
            endings
                .into_iter()
                .find_map(|ending| Some((format.strip_suffix(ending)?, ending)))
                .unwrap_or((format, "Period"))
        }
        None => (format, "Period"),
    };
    let number = match numbers {
        "alphaLc" => written(count, "lowerLetter", ""),
        "alphaUc" => written(count, "upperLetter", ""),
        "romanLc" => written(count, "lowerRoman", ""),
        "romanUc" => written(count, "upperRoman", ""),
        _ => count.to_string(),
    };
    let is_plain_number = !matches!(numbers, "alphaLc" | "alphaUc" | "romanLc" | "romanUc");
    let kind = if is_plain_number && signs != "ParenBoth" {
        LabelKind::Number(count)
    } else {
        LabelKind::Letter
    };
    let text = match signs {
        "ParenBoth" => format!("({number})"),
        "ParenR" => format!("{number})"),
        "Plain" => number,
        _ => format!("{number}."),
    };
    Label { kind, text }
}

struct Runs<'a> {
    level: &'a Level,
    relations: &'a Relations,
    text: RichText,
    hidden: String,
    has_light_letters: bool,
    smallest: Option<f32>,
}

impl Runs<'_> {
    fn read(&mut self, node: Element<'_>) {
        match node.name() {
            "a:r" | "a:fld" => self.run(node),
            "a:br" => self.text.break_line(),
            "a14:m" => {
                for formula in node.descendants().filter(|node| node.is("m:oMath")) {
                    self.text.push_formula(&math::tex(formula), false);
                }
            }
            _ => {}
        }
    }

    fn run(&mut self, node: Element<'_>) {
        let text = node.child("a:t").map_or("", Element::text);
        let properties = node.child("a:rPr");
        let attr = |name: &str| properties.and_then(|node| node.attr(name));
        let size = attr("sz")
            .and_then(|size| size.parse().ok())
            .or(self.level.size);
        let size = size.unwrap_or(USUAL_SIZE);
        if size <= SMALLEST_READABLE {
            self.hidden.push_str(text);
            return;
        }
        let is_set_in_bold = self.level.is_bold == Some(true);
        let is_bold = attr("b").map_or(is_set_in_bold, is_on);
        if text.contains(char::is_alphanumeric) {
            self.has_light_letters |= !is_bold;
            self.smallest = Some(self.smallest.map_or(size, |smallest| smallest.min(size)));
        }
        let font = properties
            .and_then(|node| node.child("a:latin")?.attr("typeface"))
            .or(self.level.font.as_deref())
            .unwrap_or_default();
        let raised =
            attr("baseline").and_then(|raised| raised.trim_end_matches('%').parse::<f32>().ok());
        let look = Look {
            bold: is_bold && !is_set_in_bold,
            italic: attr("i").is_some_and(is_on),
            strike: attr("strike").is_some_and(|kind| kind != "noStrike"),
            code: is_monospace_font_name(font),
            script: match raised {
                Some(raised) if raised > 0.0 => Script::Above,
                Some(raised) if raised < 0.0 => Script::Below,
                _ => Script::None,
            },
        };
        let link = properties
            .and_then(|node| node.child("a:hlinkClick")?.attr("r:id"))
            .and_then(|id| self.relations.get(id))
            .filter(|relation| relation.is_external)
            .map(|relation| Rc::from(relation.target.as_str()));
        let symbols = properties.and_then(|node| node.child("a:sym")?.attr("typeface"));
        let mut lines = text.split(['\u{b}', '\n']);
        if let Some(first) = lines.next() {
            self.write(first, look, link.as_ref(), symbols.unwrap_or(font));
        }
        for line in lines {
            self.text.break_line();
            self.write(line, look, link.as_ref(), symbols.unwrap_or(font));
        }
    }

    fn write(&mut self, text: &str, look: Look, link: Option<&Rc<str>>, font: &str) {
        let is_a_sign = |ch: char| ('\u{f020}'..='\u{f0ff}').contains(&ch);
        if !text.contains(is_a_sign) {
            self.text.push(text, look, link);
            return;
        }
        let sign = |ch: char| {
            let known = symbol_font_char(font, u32::from(ch));
            known.or_else(|| symbol_font_char("Wingdings", u32::from(ch)))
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
        self.text.push(&text, look, link);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extraction::office::flow::blocks_of;
    use crate::extraction::office::xml::Tree;
    use oximd_markdown::render_blocks;

    fn body(inner: &str, inherited: &str) -> String {
        let source = format!(
            "<p:txBody xmlns:p='http://schemas.openxmlformats.org/presentationml/2006/main'
                xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main'>
             <a:lstStyle>{inherited}</a:lstStyle>{inner}</p:txBody>"
        );
        let tree = Tree::parse(source.as_bytes()).unwrap();
        let body = read_body(tree.root(), &TextStyle::default(), &Relations::new());
        render_blocks(&blocks_of(body.items))
    }

    fn p(properties: &str, text: &str) -> String {
        format!("<a:p>{properties}<a:r><a:t>{text}</a:t></a:r></a:p>")
    }

    #[test]
    fn bullets_come_from_the_level_or_from_the_paragraph_itself() {
        let inherited = "<a:lvl1pPr><a:buChar char='•'/></a:lvl1pPr><a:lvl2pPr><a:buChar char='–'/></a:lvl2pPr>";
        let text = [
            p("<a:pPr><a:buNone/></a:pPr>", "Today"),
            p("", "one"),
            p("<a:pPr lvl='1'/>", "inner"),
            p("", "two"),
        ];
        assert_eq!(
            body(&text.concat(), inherited),
            "Today\n- one\n  - inner\n- two"
        );
        assert_eq!(body(&p("", "Alone"), ""), "Alone");
    }

    #[test]
    fn a_line_without_a_bullet_goes_on_in_the_item_if_it_is_set_in_as_deep() {
        let inherited =
            "<a:lvl1pPr marL='342900' indent='-342900'><a:buChar char='•'/></a:lvl1pPr>";
        let none = "<a:pPr><a:buNone/></a:pPr>";
        let text = [
            p("", "one"),
            p(none, "&#9;goes on"),
            p("", "two"),
            p(none, "outside"),
        ];
        assert_eq!(
            body(&text.concat(), inherited),
            "- one\n\n  goes on\n\n- two\n\noutside"
        );
    }

    #[test]
    fn numbers_are_counted_level_by_level() {
        let count = |kind: &str, level: usize, text: &str| {
            p(
                &format!("<a:pPr lvl='{level}'><a:buAutoNum type='{kind}'/></a:pPr>"),
                text,
            )
        };
        let text = [
            count("arabicPeriod", 0, "first"),
            count("alphaLcParenR", 1, "inner"),
            count("alphaLcParenR", 1, "other"),
            count("arabicPeriod", 0, "second"),
            count("alphaLcParenR", 1, "again"),
        ];
        assert_eq!(
            body(&text.concat(), ""),
            "1. first\n   - a) inner\n   - b) other\n2. second\n   - a) again"
        );
        assert_eq!(numbered("romanUcPeriod", 4).text, "IV.");
        assert_eq!(numbered("arabicParenBoth", 4).text, "(4)");
        assert_eq!(numbered("circleNumDbPlain", 4).text, "4");
    }

    #[test]
    fn marks_breaks_and_scripts_are_kept() {
        let text = "<a:p><a:r><a:t>a </a:t></a:r><a:r><a:rPr b='1'/><a:t>bold</a:t></a:r>
            <a:r><a:rPr baseline='30000'/><a:t>2</a:t></a:r><a:br/><a:r><a:rPr sz='100'/><a:t>secret</a:t></a:r>
            <a:r><a:t>next</a:t></a:r></a:p>";
        assert_eq!(body(text, ""), "a **bold**^2\nnext");
    }
}
