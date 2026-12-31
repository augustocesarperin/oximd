use std::collections::HashMap;
use std::rc::Rc;

use crate::formats::office::number_formats::{Format, date_of_the_machine};
use crate::formats::office::xml::{Element, Tree};

#[derive(Clone)]
pub(super) struct Look {
    number: Rc<Numbers>,
    pub(super) is_bold: bool,
    pub(super) fill: Option<u32>,
    pub(super) is_white: bool,
    /// Set in the middle of this cell and of the blank ones behind it that say the same.
    pub(super) is_spread: bool,
}

enum Numbers {
    Machine { has_day: bool, has_time: bool },
    Format(Format),
}

impl Numbers {
    fn of(id: u32, codes: &HashMap<u32, &str>) -> Self {
        if let Some(code) = codes.get(&id) {
            return Self::Format(Format::new(code));
        }
        let machine = |has_day, has_time| Self::Machine { has_day, has_time };
        let code = match id {
            14 | 27..=31 | 36 | 50..=54 | 57 | 58 => return machine(true, false),
            22 => return machine(true, true),
            32..=35 | 55 | 56 => return machine(false, true),
            1 => "0",
            2 => "0.00",
            3 | 5 | 6 | 37 | 38 | 41 | 42 => "#,##0",
            4 | 7 | 8 | 39 | 40 | 43 | 44 => "#,##0.00",
            9 => "0%",
            10 => "0.00%",
            11 => "0.00E+00",
            12 => "# ?/?",
            13 => "# ??/??",
            15 => "d-mmm-yy",
            16 => "d-mmm",
            17 => "mmm-yy",
            18 => "h:mm AM/PM",
            19 => "h:mm:ss AM/PM",
            20 => "h:mm",
            21 => "h:mm:ss",
            45 => "mm:ss",
            46 => "[h]:mm:ss",
            47 => "mm:ss.0",
            48 => "##0.0E+0",
            _ => "General",
        };
        Self::Format(Format::new(code))
    }
}

impl Look {
    fn plain() -> Self {
        Self {
            number: Rc::new(Numbers::Format(Format::new("General"))),
            is_bold: false,
            fill: None,
            is_white: false,
            is_spread: false,
        }
    }

    pub(super) fn is_date(&self) -> bool {
        match &*self.number {
            Numbers::Machine { .. } => true,
            Numbers::Format(format) => format.is_date(),
        }
    }

    pub(super) fn number(&self, value: f64, starts_in_1904: bool) -> String {
        match &*self.number {
            Numbers::Machine { has_day, has_time } => {
                date_of_the_machine(value, starts_in_1904, *has_day, *has_time)
            }
            Numbers::Format(format) => format.number(value, starts_in_1904),
        }
    }

    pub(super) fn text<'t>(&self, text: &'t str) -> std::borrow::Cow<'t, str> {
        match &*self.number {
            Numbers::Machine { .. } => text.into(),
            Numbers::Format(format) => format.text(text),
        }
    }
}

pub(super) struct Styles {
    looks: Vec<Look>,
    plain: Look,
}

impl Default for Styles {
    fn default() -> Self {
        Self {
            looks: Vec::new(),
            plain: Look::plain(),
        }
    }
}

#[derive(Default)]
pub(super) struct Setting {
    pub(super) number: u32,
    pub(super) is_bold: bool,
    pub(super) is_white: bool,
    pub(super) fill: Option<u32>,
    pub(super) is_spread: bool,
}

impl Styles {
    pub(super) fn new(codes: &HashMap<u32, &str>, settings: impl Iterator<Item = Setting>) -> Self {
        let mut formats: HashMap<u32, Rc<Numbers>> = HashMap::new();
        let look = |setting: Setting| {
            let number = formats
                .entry(setting.number)
                .or_insert_with(|| Rc::new(Numbers::of(setting.number, codes)));
            Look {
                number: Rc::clone(number),
                is_bold: setting.is_bold,
                fill: setting.fill,
                is_white: setting.is_white,
                is_spread: setting.is_spread,
            }
        };
        Self {
            looks: settings.map(look).collect(),
            ..Self::default()
        }
    }

    pub(super) fn read(tree: &Tree) -> Self {
        let root = tree.root();
        let list = |name: &str| root.child(name).into_iter().flat_map(Element::children);
        let codes: HashMap<u32, &str> = list("x:numFmts")
            .filter_map(|node| Some((number(node, "numFmtId")?, node.attr("formatCode")?)))
            .collect();
        let fonts: Vec<(bool, bool)> = list("x:fonts")
            .map(|font| (is_bold(font), font.child("x:color").is_some_and(is_white)))
            .collect();
        let fills: Vec<bool> = list("x:fills").map(is_filled).collect();
        let setting = |node: Element<'_>| {
            let at = |name: &str| number(node, name).unwrap_or(0);
            let font = fonts.get(at("fontId") as usize);
            let (is_bold, is_white) = font.copied().unwrap_or_default();
            let fill = Some(at("fillId")).filter(|&fill| fills.get(fill as usize) == Some(&true));
            let alignment = node.child("x:alignment");
            Setting {
                number: at("numFmtId"),
                is_bold,
                is_white,
                fill,
                is_spread: alignment.and_then(|alignment| alignment.attr("horizontal"))
                    == Some("centerContinuous"),
            }
        };
        Self::new(&codes, list("x:cellXfs").map(setting))
    }

    pub(super) fn look(&self, style: u32) -> &Look {
        self.looks.get(style as usize).unwrap_or(&self.plain)
    }
}

fn number(node: Element<'_>, name: &str) -> Option<u32> {
    node.attr(name)?.parse().ok()
}

fn is_bold(font: Element<'_>) -> bool {
    font.child("x:b")
        .is_some_and(|bold| !matches!(bold.attr("val"), Some("0" | "false")))
}

fn is_white(color: Element<'_>) -> bool {
    names_white(|name| color.attr(name))
}

pub(super) fn names_white<T: AsRef<str>>(attr: impl Fn(&str) -> Option<T>) -> bool {
    let holds = |name: &str, is_so: fn(&str) -> bool| attr(name).map(|value| is_so(value.as_ref()));
    let is_white = holds("rgb", |rgb| rgb.to_ascii_uppercase().ends_with("FFFFFF"))
        .or_else(|| holds("theme", |theme| theme == "0"))
        .or_else(|| holds("indexed", |index| matches!(index, "1" | "9")));
    let is_darkened = holds("tint", |tint| tint.starts_with('-') && tint != "-0");
    is_white == Some(true) && is_darkened != Some(true)
}

fn is_filled(fill: Element<'_>) -> bool {
    if fill.child("x:gradientFill").is_some() {
        return true;
    }
    fill.child("x:patternFill").is_some_and(|pattern| {
        !matches!(pattern.attr("patternType"), None | Some("none" | "gray125"))
            && !pattern.child("x:fgColor").is_some_and(is_white)
    })
}
