use std::fmt::Display;

use crate::extraction::office::bytes::{half, halves, word};
use crate::extraction::office::xml::Writer;

const NO_SHADING: u16 = 0xFFFF;
const LEAST_LEFT_LIST: u16 = 0xF801;

/// The settings of letters, paragraphs and rows. The code of each tells how long its value is.
pub(super) struct Settings<'b>(pub(super) &'b [u8]);

impl<'b> Iterator for Settings<'b> {
    type Item = (u16, &'b [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        const ROW: u16 = 0xD608;
        const TABS: u16 = 0xC615;
        const LONG_TABS: u8 = 255;
        let code = half(self.0, 0)?;
        let rest = &self.0[2..];
        let size = match code >> 13 {
            0 | 1 => 1,
            2 | 4 | 5 => 2,
            3 => 4,
            7 => 3,
            _ if code == ROW => usize::from(half(rest, 0)?) + 1,
            _ if code == TABS && *rest.first()? == LONG_TABS => {
                let dropped = 4 * usize::from(*rest.get(1)?);
                3 + dropped + 3 * usize::from(*rest.get(2 + dropped)?)
            }
            _ => usize::from(*rest.first()?) + 1,
        };
        let (value, rest) = rest.split_at_checked(size)?;
        self.0 = rest;
        Some((code, value))
    }
}

/// The settings that a piece of a file saved in haste adds to its text in a single short number.
pub(super) fn short_setting(number: u16) -> Option<[u8; 3]> {
    let code: u16 = match number >> 1 & 0x7F {
        0x0C => 0x260A,
        0x18 => 0x2416,
        0x19 => 0x2417,
        0x41 => 0x0800,
        0x42 => 0x0801,
        0x4D => 0x2A0C,
        0x53 => 0x2A33,
        0x55 => 0x0835,
        0x56 => 0x0836,
        0x57 => 0x0837,
        0x5C => 0x083C,
        0x62 => 0x2A42,
        0x68 => 0x2A48,
        0x73 => 0x2A53,
        0x75 => 0x0855,
        0x76 => 0x0856,
        0x78 => 0x2640,
        _ => return None,
    };
    let [low, high] = code.to_le_bytes();
    Some([low, high, (number >> 8) as u8])
}

/// Bold, italic and the like may be told as "as in the style" or "not as in the style".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Switch {
    On,
    Off,
    Opposite,
}

impl Switch {
    fn read(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Off),
            1 => Some(Self::On),
            0x81 => Some(Self::Opposite),
            _ => None,
        }
    }

    pub(super) fn over(this: Option<Self>, style: bool) -> bool {
        match this {
            Some(Self::On) => true,
            Some(Self::Off) => false,
            Some(Self::Opposite) => !style,
            None => style,
        }
    }
}

pub(super) const SWITCHES: usize = 4;
const SWITCH_NAMES: [&str; SWITCHES] = ["w:b", "w:i", "w:strike", "w:vanish"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct LetterLook {
    pub(super) style: Option<u16>,
    pub(super) switches: [Option<Switch>; SWITCHES],
    pub(super) font: Option<u16>,
    pub(super) symbol: Option<(u16, u16)>,
    pub(super) place: Option<u32>,
    pub(super) is_deleted: bool,
    pub(super) is_special: bool,
    pub(super) is_an_object: bool,
    pub(super) is_data: bool,
    half_points: Option<u16>,
    script: Option<u8>,
    ink: Option<[u8; 4]>,
    is_shaded: Option<bool>,
}

impl LetterLook {
    pub(super) fn in_the_font(font: Option<u16>) -> Self {
        Self {
            font,
            ..Self::default()
        }
    }

    pub(super) fn read(&mut self, settings: &[u8]) {
        for (code, value) in Settings(settings) {
            let number = || half(value, 0);
            let is_on = value.first().is_some_and(|&on| on != 0);
            let mut switch = |at: usize| self.switches[at] = Switch::read(value[0]);
            match code {
                0x0835 => switch(0),
                0x0836 => switch(1),
                0x0837 => switch(2),
                0x2A53 if is_on => switch(2),
                0x083C => switch(3),
                0x0800 => self.is_deleted = is_on,
                0x0806 => self.is_data = is_on,
                0x080A => self.is_an_object = is_on,
                0x0855 => self.is_special = is_on,
                0x2A0C => self.is_shaded = Some(is_on),
                0x2A33 => {
                    *self = Self {
                        is_deleted: self.is_deleted,
                        is_special: self.is_special,
                        ..Self::default()
                    };
                }
                0x2A42 => self.ink = Some(palette(value[0])),
                0x2A48 => self.script = value.first().copied(),
                0x4866 => self.is_shaded = number().map(is_old_shading),
                0x4A30 => self.style = number(),
                0x4A43 => self.half_points = number(),
                0x4A4F => self.font = number(),
                0x6870 => self.ink = value.try_into().ok(),
                0x6A03 => self.place = word(value, 0),
                0x6A09 => self.symbol = number().zip(half(value, 2)),
                0xCA71 => self.is_shaded = Some(is_shading(&value[1..])),
                _ => {}
            }
        }
    }

    /// `styled` tells what the styles say about the switches.
    pub(super) fn write(&self, styled: [bool; SWITCHES], fonts: &[String], page: &mut Writer) {
        page.open("w:rPr", &[]);
        if let Some(style) = self.style {
            leaf(page, "w:rStyle", &style);
        }
        for (at, name) in SWITCH_NAMES.into_iter().enumerate() {
            if self.switches[at].is_some() {
                let is_on = Switch::over(self.switches[at], styled[at]);
                leaf(page, name, &u8::from(is_on));
            }
        }
        if let Some(font) = self.font.and_then(|font| fonts.get(usize::from(font))) {
            page.leaf("w:rFonts", &[("w:ascii", font)]);
        }
        if let Some(size) = self.half_points {
            leaf(page, "w:sz", &size);
        }
        if let Some(script) = self.script {
            let names = ["baseline", "superscript", "subscript"];
            let name = names.get(usize::from(script)).unwrap_or(&names[0]);
            leaf(page, "w:vertAlign", name);
        }
        if let Some([red, green, blue, automatic]) = self.ink {
            if automatic == 0 {
                let ink = format!("{red:02X}{green:02X}{blue:02X}");
                leaf(page, "w:color", &ink);
            } else {
                leaf(page, "w:color", &"auto");
            }
        }
        write_shading(self.is_shaded, page);
        page.close();
    }
}

pub(super) fn leaf(page: &mut Writer, name: &str, value: &dyn Display) {
    page.leaf(name, &[("w:val", value)]);
}

fn write_shading(is_shaded: Option<bool>, page: &mut Writer) {
    if let Some(is_shaded) = is_shaded {
        leaf(page, "w:shd", if is_shaded { &"solid" } else { &"nil" });
    }
}

fn palette(number: u8) -> [u8; 4] {
    let color = match number {
        1 => 0x00_0000,
        2 => 0x00_00FF,
        3 => 0x00_FFFF,
        4 => 0x00_FF00,
        5 => 0xFF_00FF,
        6 => 0xFF_0000,
        7 => 0xFF_FF00,
        8 => 0xFF_FFFF,
        9 => 0x00_0080,
        10 => 0x00_8080,
        11 => 0x00_8000,
        12 => 0x80_0080,
        13 => 0x80_0000,
        14 => 0x80_8000,
        15 => 0x80_8080,
        16 => 0xC0_C0C0,
        _ => return [0, 0, 0, u8::MAX],
    };
    let [_, red, green, blue] = u32::to_be_bytes(color);
    [red, green, blue, 0]
}

/// Five bits of the ink, five of the ground and six of the pattern.
fn is_old_shading(shading: u16) -> bool {
    const WHITE: u16 = 8;
    let (ground, pattern) = (shading >> 5 & 0x1F, shading >> 10);
    shading != NO_SHADING && (pattern != 0 || !matches!(ground, 0 | WHITE))
}

fn is_shading(shading: &[u8]) -> bool {
    let (Some(ground), Some(pattern)) = (word(shading, 4), half(shading, 8)) else {
        return false;
    };
    let is_plain = ground >> 24 != 0 || ground & 0xFF_FFFF == 0xFF_FFFF;
    pattern != NO_SHADING && (pattern != 0 || !is_plain)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ParagraphLook {
    pub(super) style: u16,
    pub(super) list: Option<u16>,
    pub(super) level: Option<u8>,
    pub(super) ends_a_cell: bool,
    pub(super) ends_a_row: bool,
    is_in_a_table: bool,
    depth: Option<u32>,
    left: Option<i16>,
    first_line: Option<i16>,
    outline: Option<u8>,
    is_shaded: Option<bool>,
    is_drop_cap: bool,
}

impl ParagraphLook {
    pub(super) fn read(&mut self, settings: &[u8]) {
        for (code, value) in Settings(settings) {
            let number = || half(value, 0);
            let signed = || number().map(u16::cast_signed);
            let is_on = value.first().is_some_and(|&on| on != 0);
            match code {
                0x4600 => self.style = number().unwrap_or_default(),
                0x260A => self.level = value.first().copied(),
                0x460B => {
                    let list = number().filter(|&list| list < LEAST_LEFT_LIST);
                    self.list = Some(list.unwrap_or_default());
                }
                0x840F | 0x845E => self.left = signed(),
                0x8411 | 0x8460 => self.first_line = signed(),
                0x2416 => self.is_in_a_table = is_on,
                0x2417 => self.ends_a_row = is_on,
                0x244B => self.ends_a_cell = is_on,
                0x244C => self.ends_a_row = is_on,
                0x2640 => self.outline = value.first().copied(),
                0x6649 => self.depth = word(value, 0),
                0x442C => self.is_drop_cap = value[0] & 7 != 0,
                0x442D => self.is_shaded = number().map(is_old_shading),
                0xC64D => self.is_shaded = Some(is_shading(&value[1..])),
                _ => {}
            }
        }
    }

    pub(super) fn depth(&self) -> usize {
        let usual = u32::from(self.is_in_a_table);
        self.depth.unwrap_or(usual) as usize
    }

    pub(super) fn write(&self, page: &mut Writer) {
        if self.list.is_some() || self.level.is_some() {
            page.open("w:numPr", &[]);
            if let Some(level) = self.level {
                leaf(page, "w:ilvl", &level);
            }
            if let Some(list) = self.list {
                leaf(page, "w:numId", &list);
            }
            page.close();
        }
        self.write_indent(page);
        if let Some(outline) = self.outline {
            leaf(page, "w:outlineLvl", &outline);
        }
        if self.is_drop_cap {
            page.leaf("w:framePr", &[("w:dropCap", &"drop")]);
        }
        write_shading(self.is_shaded, page);
    }

    pub(super) fn write_indent(&self, page: &mut Writer) {
        let first = self.first_line.map(|first| {
            let name = if first < 0 {
                "w:hanging"
            } else {
                "w:firstLine"
            };
            (name, first.unsigned_abs())
        });
        match (&self.left, &first) {
            (Some(left), Some((name, first))) => {
                page.leaf("w:ind", &[("w:left", left), (name, first)]);
            }
            (Some(left), None) => page.leaf("w:ind", &[("w:left", left)]),
            (None, Some((name, first))) => page.leaf("w:ind", &[(name, first)]),
            (None, None) => {}
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Merged {
    #[default]
    No,
    First,
    Covered,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct CellLook {
    pub(super) down: Merged,
    pub(super) is_shaded: bool,
}

/// What stands at the end of a row about its cells. The edges are those of all of them.
#[derive(Clone, Debug, Default)]
pub(super) struct RowLook {
    pub(super) style: Option<u16>,
    pub(super) edges: Vec<i16>,
    pub(super) cells: Vec<CellLook>,
}

impl RowLook {
    pub(super) fn read(&mut self, settings: &[u8]) {
        const SHADED_CELLS: [(u16, usize); 3] = [(0xD612, 0), (0xD616, 22), (0xD60C, 44)];
        for (code, value) in Settings(settings) {
            match code {
                0x563A => self.style = half(value, 0),
                0xD608 => self.define(value.get(2..).unwrap_or_default()),
                0xD62B => {
                    if let [_, at, merged] = *value
                        && let Some(cell) = self.cells.get_mut(usize::from(at))
                    {
                        cell.down = merged_down(merged);
                    }
                }
                0xD609 => {
                    let shadings = halves(&value[1..]);
                    for (cell, shading) in self.cells.iter_mut().zip(shadings) {
                        cell.is_shaded |= is_old_shading(shading);
                    }
                }
                _ => {
                    let first = SHADED_CELLS.iter().find(|(known, _)| *known == code);
                    let cells = first.and_then(|&(_, first)| self.cells.get_mut(first..));
                    let shadings = value.get(1..).unwrap_or_default().as_chunks::<10>().0;
                    for (cell, shading) in cells.into_iter().flatten().zip(shadings) {
                        cell.is_shaded |= is_shading(shading);
                    }
                }
            }
        }
    }

    fn define(&mut self, row: &[u8]) {
        const SIZE_OF_A_CELL: usize = 20;
        let Some((&count, row)) = row.split_first() else {
            return;
        };
        let count = usize::from(count);
        let edges = (0..=count).map_while(|at| Some(half(row, 2 * at)?.cast_signed()));
        self.edges = edges.collect();
        let looks = row.get(2 * (count + 1)..).unwrap_or_default();
        let look = |at: usize| {
            let flags = half(looks, SIZE_OF_A_CELL * at).unwrap_or_default();
            CellLook {
                down: merged_down((flags >> 5 & 3) as u8),
                is_shaded: false,
            }
        };
        self.cells = (0..count).map(look).collect();
    }
}

fn merged_down(flags: u8) -> Merged {
    match flags {
        1 => Merged::Covered,
        3 => Merged::First,
        _ => Merged::No,
    }
}
