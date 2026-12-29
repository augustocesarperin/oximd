use std::collections::HashMap;
use std::rc::Rc;

use oximd_pdf::is_monospace_font_name;

use crate::extraction::office::flow::Role;
use crate::extraction::office::text::{Look, Script};
use crate::extraction::office::xml::{Element, Tree};

const MAX_INHERITED: usize = 32;
const BODY_TEXT_LEVEL: usize = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ink {
    Automatic,
    Color([u8; 3]),
}

#[derive(Clone, Debug, Default)]
pub(super) struct RunStyle {
    pub(super) bold: Option<bool>,
    pub(super) italic: Option<bool>,
    pub(super) strike: Option<bool>,
    pub(super) hidden: Option<bool>,
    pub(super) script: Option<Script>,
    pub(super) font: Option<Rc<str>>,
    pub(super) half_points: Option<f32>,
    pub(super) ink: Option<Ink>,
    pub(super) is_shaded: Option<bool>,
}

impl RunStyle {
    pub(super) fn read(properties: Option<Element<'_>>) -> Self {
        let mut style = Self::default();
        for node in properties.into_iter().flat_map(Element::children) {
            let value = node.attr("w:val");
            match node.name() {
                "w:b" => style.bold = Some(is_on(node)),
                "w:i" => style.italic = Some(is_on(node)),
                "w:strike" | "w:dstrike" => style.strike = Some(is_on(node)),
                "w:vanish" => style.hidden = Some(is_on(node)),
                "w:vertAlign" => {
                    style.script = Some(match value {
                        Some("superscript") => Script::Above,
                        Some("subscript") => Script::Below,
                        _ => Script::None,
                    });
                }
                "w:rFonts" => {
                    let named = node.attr("w:ascii").or_else(|| node.attr("w:hAnsi"));
                    let of_the_theme = node.attr("w:asciiTheme").map(|_| "");
                    if let Some(font) = of_the_theme.or(named) {
                        style.font = Some(Rc::from(font));
                    }
                }
                "w:sz" => style.half_points = value.and_then(|size| size.parse().ok()),
                "w:color" => style.ink = value.map(ink),
                "w:shd" => style.is_shaded = Some(is_shaded(node)),
                "w:highlight" => style.is_shaded = Some(value != Some("none")),
                _ => {}
            }
        }
        style
    }

    pub(super) fn over(mut self, base: &Self) -> Self {
        self.bold = self.bold.or(base.bold);
        self.italic = self.italic.or(base.italic);
        self.strike = self.strike.or(base.strike);
        self.hidden = self.hidden.or(base.hidden);
        self.script = self.script.or(base.script);
        self.font = self.font.or_else(|| base.font.clone());
        self.half_points = self.half_points.or(base.half_points);
        self.ink = self.ink.or(base.ink);
        self.is_shaded = self.is_shaded.or(base.is_shaded);
        self
    }

    pub(super) fn is_monospace(&self) -> bool {
        self.font.as_deref().is_some_and(is_monospace_font_name)
    }

    pub(super) fn look(&self) -> Look {
        Look {
            bold: self.bold == Some(true),
            italic: self.italic == Some(true),
            strike: self.strike == Some(true),
            code: self.is_monospace(),
            script: self.script.unwrap_or_default(),
        }
    }
}

pub(super) fn is_on(node: Element<'_>) -> bool {
    !matches!(node.attr("w:val"), Some("0" | "false" | "off" | "none"))
}

pub(super) fn is_shaded(shading: Element<'_>) -> bool {
    let has_pattern = !matches!(shading.attr("w:val"), None | Some("clear" | "nil"));
    let is_filled = shading.attr("w:themeFill").is_some()
        || shading
            .attr("w:fill")
            .is_some_and(|fill| !matches!(ink(fill), Ink::Automatic | Ink::Color([255, 255, 255])));
    has_pattern || is_filled
}

fn ink(value: &str) -> Ink {
    let channel = |at: usize| {
        value
            .get(at..at + 2)
            .and_then(|hex| u8::from_str_radix(hex, 16).ok())
    };
    match (value.len(), channel(0), channel(2), channel(4)) {
        (6, Some(red), Some(green), Some(blue)) => Ink::Color([red, green, blue]),
        _ => Ink::Automatic,
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct ListPlace {
    pub(super) list: Option<String>,
    pub(super) level: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct ParagraphStyle {
    pub(super) outline: Option<usize>,
    pub(super) list: ListPlace,
    pub(super) left: Option<i32>,
    /// Less than nothing if the first line begins further in than the others.
    pub(super) hanging: Option<i32>,
    pub(super) is_shaded: Option<bool>,
}

impl ParagraphStyle {
    pub(super) fn read(properties: Option<Element<'_>>) -> Self {
        let Some(properties) = properties else {
            return Self::default();
        };
        let number = |node: Option<Element<'_>>, name: &str| {
            node.and_then(|node| node.attr(name)?.parse::<i32>().ok())
        };
        let place = properties.child("w:numPr");
        let indent = properties.child("w:ind");
        Self {
            outline: number(properties.child("w:outlineLvl"), "w:val")
                .and_then(|level| usize::try_from(level).ok()),
            list: ListPlace {
                list: place
                    .and_then(|place| place.child("w:numId")?.attr("w:val"))
                    .map(str::to_owned),
                level: number(place.and_then(|place| place.child("w:ilvl")), "w:val")
                    .and_then(|level| usize::try_from(level).ok()),
            },
            left: number(indent, "w:left").or_else(|| number(indent, "w:start")),
            hanging: number(indent, "w:hanging")
                .or_else(|| Some(number(indent, "w:firstLine")?.saturating_neg())),
            is_shaded: properties.child("w:shd").map(is_shaded),
        }
    }

    pub(super) fn over(mut self, base: &Self) -> Self {
        self.outline = self.outline.or(base.outline);
        self.list.level = self.list.level.or(base.list.level);
        self.list.list = self.list.list.or_else(|| base.list.list.clone());
        self.left = self.left.or(base.left);
        self.hanging = self.hanging.or(base.hanging);
        self.is_shaded = self.is_shaded.or(base.is_shaded);
        self
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Style {
    pub(super) role: Role,
    pub(super) numbered_by: Option<String>,
    pub(super) paragraph: ParagraphStyle,
    pub(super) run: RunStyle,
    pub(super) is_shaded: bool,
}

#[derive(Default)]
struct Definition<'t> {
    name: String,
    base: Option<&'t str>,
    paragraph: ParagraphStyle,
    run: RunStyle,
    is_shaded: bool,
}

#[derive(Default)]
pub(super) struct Styles {
    known: HashMap<String, Style>,
    pub(super) usual: Style,
    pub(super) paper: RunStyle,
}

impl Styles {
    pub(super) fn read(tree: &Tree) -> Self {
        let root = tree.root();
        let defaults = root.child("w:docDefaults");
        let paper = RunStyle::read(defaults.and_then(|node| node.down(&["w:rPrDefault", "w:rPr"])));
        let paragraph =
            ParagraphStyle::read(defaults.and_then(|node| node.down(&["w:pPrDefault", "w:pPr"])));
        let mut usual = None;
        let mut definitions = HashMap::new();
        for node in root.all("w:style") {
            let Some(id) = node.attr("w:styleId") else {
                continue;
            };
            let kind = node.attr("w:type").unwrap_or("paragraph");
            let is_default = node
                .attr("w:default")
                .is_some_and(|on| on != "0" && on != "false");
            if kind == "paragraph" && is_default {
                usual = usual.or(Some(id));
            }
            let is_shaded = kind == "table"
                && node
                    .descendants()
                    .any(|node| node.is("w:shd") && is_shaded(node));
            let definition = Definition {
                name: node
                    .child("w:name")
                    .and_then(|name| name.attr("w:val"))
                    .unwrap_or(id)
                    .to_lowercase(),
                base: node.child("w:basedOn").and_then(|base| base.attr("w:val")),
                paragraph: ParagraphStyle::read(node.child("w:pPr")),
                run: RunStyle::read(node.child("w:rPr")),
                is_shaded,
            };
            definitions.insert(id, definition);
        }
        let known: HashMap<String, Style> = definitions
            .keys()
            .map(|id| (id.to_string(), resolved(id, &definitions)))
            .collect();
        let usual = usual.and_then(|id| known.get(id)).cloned();
        let mut usual = usual.unwrap_or_default();
        usual.paragraph = usual.paragraph.over(&paragraph);
        Self {
            known,
            usual,
            paper,
        }
    }

    pub(super) fn get(&self, id: Option<&str>) -> &Style {
        id.and_then(|id| self.known.get(id)).unwrap_or(&self.usual)
    }

    pub(super) fn named(&self, id: &str) -> Option<&Style> {
        self.known.get(id)
    }

    pub(super) fn writes_in_monospace(&self) -> bool {
        self.usual.run.clone().over(&self.paper).is_monospace()
    }
}

fn resolved(id: &str, definitions: &HashMap<&str, Definition<'_>>) -> Style {
    let mut style = Style::default();
    let mut role = None;
    let mut next = Some(id);
    for _ in 0..MAX_INHERITED {
        let Some(definition) = next.and_then(|id| definitions.get(id)) else {
            break;
        };
        if style.paragraph.list.list.is_none() && definition.paragraph.list.list.is_some() {
            style.numbered_by = next.map(str::to_owned);
        }
        style.paragraph = style.paragraph.over(&definition.paragraph);
        style.run = style.run.over(&definition.run);
        style.is_shaded |= definition.is_shaded;
        role = role.or_else(|| role_of(&definition.name));
        next = definition.base;
    }
    style.role = match (style.paragraph.outline, role) {
        (Some(level), Some(Role::Heading(_)) | None) if level < BODY_TEXT_LEVEL => {
            Role::Heading(level + 1)
        }
        (Some(_), Some(Role::Heading(_))) => Role::Text,
        (_, role) => role.unwrap_or_default(),
    };
    style
}

fn role_of(name: &str) -> Option<Role> {
    let level = |prefix: &str| name.strip_prefix(prefix)?.trim().parse::<usize>().ok();
    match name {
        "title" => Some(Role::Title),
        "quote" | "intense quote" => Some(Role::Quote),
        "table of figures" | "toc heading" => Some(Role::Contents),
        _ if level("toc ").is_some() => Some(Role::Contents),
        _ => level("heading ")
            .filter(|level| (1..=BODY_TEXT_LEVEL).contains(level))
            .map(Role::Heading),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styles(inner: &str) -> Styles {
        let source = format!(
            "<w:styles xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main'>{inner}</w:styles>"
        );
        Styles::read(&Tree::parse(source.as_bytes()).unwrap())
    }

    #[test]
    fn a_heading_is_told_by_its_level_or_its_name_in_any_language() {
        let styles = styles(
            "<w:style w:type='paragraph' w:default='1' w:styleId='Normal'><w:name w:val='Normal'/></w:style>
             <w:style w:type='paragraph' w:styleId='Ttulo2'><w:name w:val='heading 2'/><w:basedOn w:val='Normal'/></w:style>
             <w:style w:type='paragraph' w:styleId='Clause'><w:name w:val='Clause title'/><w:pPr><w:outlineLvl w:val='2'/></w:pPr></w:style>
             <w:style w:type='paragraph' w:styleId='Mine'><w:name w:val='Mine'/><w:basedOn w:val='Ttulo2'/></w:style>
             <w:style w:type='paragraph' w:styleId='Plain'><w:name w:val='Plain'/><w:basedOn w:val='Ttulo2'/><w:pPr><w:outlineLvl w:val='9'/></w:pPr></w:style>
             <w:style w:type='paragraph' w:styleId='Sumrio1'><w:name w:val='toc 1'/></w:style>
             <w:style w:type='paragraph' w:styleId='Ttulo'><w:name w:val='Title'/></w:style>",
        );
        let role = |id| styles.get(Some(id)).role;
        assert_eq!(role("Normal"), Role::Text);
        assert_eq!(role("Ttulo2"), Role::Heading(2));
        assert_eq!(role("Clause"), Role::Heading(3));
        assert_eq!(role("Mine"), Role::Heading(2));
        assert_eq!(role("Plain"), Role::Text);
        assert_eq!(role("Sumrio1"), Role::Contents);
        assert_eq!(role("Ttulo"), Role::Title);
        assert_eq!(role("nowhere"), Role::Text);
    }

    #[test]
    fn a_style_takes_what_it_does_not_say_from_its_base_and_a_circle_ends() {
        let styles = styles(
            "<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:asciiTheme='minorHAnsi'/></w:rPr></w:rPrDefault></w:docDefaults>
             <w:style w:type='paragraph' w:styleId='A'><w:name w:val='A'/><w:basedOn w:val='B'/>
               <w:rPr><w:b w:val='0'/><w:i/></w:rPr></w:style>
             <w:style w:type='paragraph' w:styleId='B'><w:name w:val='B'/><w:basedOn w:val='A'/>
               <w:pPr><w:numPr><w:ilvl w:val='1'/><w:numId w:val='4'/></w:numPr><w:ind w:left='720'/></w:pPr>
               <w:rPr><w:b/><w:rFonts w:ascii='Courier New'/><w:color w:val='FFFFFF'/></w:rPr></w:style>",
        );
        let style = styles.get(Some("A"));
        assert_eq!(style.run.bold, Some(false));
        assert_eq!(style.run.italic, Some(true));
        assert!(style.run.is_monospace());
        assert_eq!(style.run.ink, Some(Ink::Color([255, 255, 255])));
        assert_eq!(style.paragraph.left, Some(720));
        assert_eq!(style.paragraph.list.level, Some(1));
        assert_eq!(style.paragraph.list.list.as_deref(), Some("4"));
        assert!(!styles.writes_in_monospace());
    }
}
