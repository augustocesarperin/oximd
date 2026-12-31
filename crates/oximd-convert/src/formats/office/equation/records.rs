use std::collections::HashMap;

use oximd_pdf::symbol_font_char;

use super::shapes::Shape;

const MAX_DEPTH: usize = 32;
const FIRST_WITH_LONG_CHARACTERS: u8 = 3;
const FIRST_WITH_DEFINITIONS: u8 = 5;
const NUDGED: u8 = 8;
const PRIVATE_CHARACTERS: std::ops::RangeInclusive<u32> = 0xE000..=0xF8FF;
const WIDE_SPACES: [u32; 2] = [0xEB04, 0xEB05];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    Text,
    Upright,
    Slanted,
    Bold,
}

#[derive(Debug, PartialEq)]
pub(super) enum Object {
    Line(Vec<Object>),
    Sign {
        ch: char,
        look: Look,
        marks: Vec<u8>,
    },
    Frame {
        shape: Shape,
        parts: Vec<Object>,
    },
    Pile(Vec<Object>),
    Matrix {
        columns: usize,
        cells: Vec<Object>,
    },
}

#[derive(Default)]
struct Face {
    font: String,
    is_bold: bool,
    is_slanted: bool,
}

/// The records of MTEF, the format of MathType and of the old equation editor of Office.
struct Records<'a> {
    bytes: &'a [u8],
    version: u8,
    fonts: Vec<String>,
    faces: HashMap<i32, Face>,
}

pub(super) fn read(bytes: &[u8]) -> Option<Vec<Object>> {
    let mut records = Records {
        bytes,
        version: *bytes.first()?,
        fonts: Vec::new(),
        faces: HashMap::new(),
    };
    records.skip(5)?;
    match records.version {
        2..FIRST_WITH_DEFINITIONS => {}
        FIRST_WITH_DEFINITIONS => {
            records.name()?;
            records.skip(1)?;
        }
        _ => return None,
    }
    records.list(0)
}

impl Records<'_> {
    fn byte(&mut self) -> Option<u8> {
        let (&first, rest) = self.bytes.split_first()?;
        self.bytes = rest;
        Some(first)
    }

    fn skip(&mut self, count: usize) -> Option<()> {
        self.bytes = self.bytes.get(count..)?;
        Some(())
    }

    fn half(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes([self.byte()?, self.byte()?]))
    }

    fn name(&mut self) -> Option<String> {
        let length = self.bytes.iter().position(|&byte| byte == 0)?;
        let name = String::from_utf8_lossy(&self.bytes[..length]).into_owned();
        self.skip(length + 1)?;
        Some(name)
    }

    fn unsigned(&mut self) -> Option<u16> {
        match self.byte()? {
            0xFF => self.half(),
            byte => Some(u16::from(byte)),
        }
    }

    fn face(&mut self) -> Option<i32> {
        match self.byte()? {
            0xFF if self.version >= FIRST_WITH_DEFINITIONS => {
                Some(i32::from(self.half()?) - 0x8000)
            }
            byte => Some(i32::from(byte) - 0x80),
        }
    }

    fn nudge(&mut self, options: u8) -> Option<()> {
        if options & NUDGED != 0 && self.half()? == 0x8080 {
            self.skip(4)?;
        }
        Some(())
    }

    fn ruler(&mut self) -> Option<()> {
        let stops = usize::from(self.byte()?);
        self.skip(3 * stops)
    }

    fn dimensions(&mut self) -> Option<()> {
        let mut left = self.byte()?;
        while left > 0 {
            let pair = self.byte()?;
            for nibble in [pair >> 4, pair & 0xF] {
                left -= u8::from(nibble == 0xF && left > 0);
            }
        }
        Some(())
    }

    fn list(&mut self, depth: usize) -> Option<Vec<Object>> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut objects = Vec::new();
        while let Some(tag) = self.byte() {
            let (kind, options) = match (self.version, tag) {
                (FIRST_WITH_DEFINITIONS, 1..=6 | 16 | 18) => (tag, self.byte()?),
                (FIRST_WITH_DEFINITIONS, _) => (tag, 0),
                _ => (tag & 0xF, tag >> 4),
            };
            match kind {
                0 => break,
                1 => {
                    self.nudge(options)?;
                    if options & 4 != 0 {
                        self.skip(2)?;
                    }
                    if options & 2 != 0 {
                        self.skip(1)?;
                        self.ruler()?;
                    }
                    let is_empty = options & 1 != 0;
                    let line = if is_empty {
                        Vec::new()
                    } else {
                        self.list(depth + 1)?
                    };
                    objects.push(Object::Line(line));
                }
                2 => {
                    self.nudge(options)?;
                    let sign = self.sign(options)?;
                    let has_marks = if self.version < FIRST_WITH_DEFINITIONS {
                        options & 2 != 0
                    } else {
                        options & 1 != 0
                    };
                    let marks = if has_marks { self.marks()? } else { Vec::new() };
                    if let Some((ch, look)) = sign {
                        objects.push(Object::Sign { ch, look, marks });
                    }
                }
                3 => {
                    self.nudge(options)?;
                    let selector = self.byte()?;
                    let mut variation = u16::from(self.byte()?);
                    if self.version >= FIRST_WITH_DEFINITIONS && variation & 0x80 != 0 {
                        variation = variation & 0x7F | u16::from(self.byte()?) << 8;
                    }
                    self.skip(1)?;
                    let shape = if self.version < FIRST_WITH_DEFINITIONS {
                        Shape::of_version_3(selector, variation)
                    } else {
                        Shape::of_version_5(selector, variation)
                    };
                    let parts = self.list(depth + 1)?;
                    objects.push(Object::Frame { shape, parts });
                }
                4 => {
                    self.nudge(options)?;
                    self.skip(2)?;
                    if options & 2 != 0 {
                        self.skip(1)?;
                        self.ruler()?;
                    }
                    objects.push(Object::Pile(self.list(depth + 1)?));
                }
                5 => {
                    self.nudge(options)?;
                    self.skip(3)?;
                    let (rows, columns) = (usize::from(self.byte()?), usize::from(self.byte()?));
                    let lines = |count: usize| (2 * (count + 1)).div_ceil(8);
                    self.skip(lines(rows) + lines(columns))?;
                    let cells = self.list(depth + 1)?;
                    objects.push(Object::Matrix { columns, cells });
                }
                7 => self.ruler()?,
                _ => self.setting(kind, options)?,
            }
        }
        Some(objects)
    }

    fn marks(&mut self) -> Option<Vec<u8>> {
        let mut marks = Vec::new();
        loop {
            let tag = self.byte()?;
            let (kind, options) = match self.version {
                FIRST_WITH_DEFINITIONS if tag == 6 => (tag, self.byte()?),
                FIRST_WITH_DEFINITIONS => (tag, 0),
                _ => (tag & 0xF, tag >> 4),
            };
            match kind {
                0 => return Some(marks),
                6 => {
                    self.nudge(options)?;
                    marks.push(self.byte()?);
                    if self.version < FIRST_WITH_DEFINITIONS {
                        self.skip(1)?;
                    }
                }
                _ => self.setting(kind, options)?,
            }
        }
    }

    fn setting(&mut self, kind: u8, options: u8) -> Option<()> {
        match kind {
            8 if self.version < FIRST_WITH_DEFINITIONS => {
                let (number, style) = (self.byte()?, self.byte()?);
                let face = Face {
                    font: self.name()?,
                    is_bold: style & 2 != 0,
                    is_slanted: style & 1 != 0,
                };
                self.faces.insert(-i32::from(number), face);
            }
            8 => {
                let (font, style) = (usize::from(self.unsigned()?), self.byte()?);
                let font = font.checked_sub(1).and_then(|at| self.fonts.get(at));
                let face = Face {
                    font: font.cloned().unwrap_or_default(),
                    is_bold: style & 1 != 0,
                    is_slanted: style & 2 != 0,
                };
                self.faces.insert(-(self.faces.len() as i32 + 1), face);
            }
            9 => match self.byte()? {
                101 => self.skip(2)?,
                100 => self.skip(3)?,
                _ => self.skip(1)?,
            },
            10..=14 => {}
            15 => {
                self.unsigned()?;
            }
            16 => {
                self.skip(if options & 1 != 0 { 8 } else { 6 })?;
                if options & 4 != 0 {
                    self.name()?;
                }
            }
            17 => {
                self.unsigned()?;
                let font = self.name()?;
                self.fonts.push(font);
            }
            18 => {
                self.dimensions()?;
                self.dimensions()?;
                for _ in 0..self.byte()? {
                    if self.unsigned()? != 0 {
                        self.skip(1)?;
                    }
                }
            }
            19 => {
                self.name()?;
            }
            100.. => {
                let length = self.unsigned()?;
                self.skip(usize::from(length))?;
            }
            _ => return None,
        }
        Some(())
    }

    fn sign(&mut self, options: u8) -> Option<Option<(char, Look)>> {
        let face = self.face()?;
        let has = |option: u8| options & option != 0;
        let (code, place) = match self.version {
            ..FIRST_WITH_LONG_CHARACTERS => (None, Some(u32::from(self.byte()?))),
            FIRST_WITH_LONG_CHARACTERS..FIRST_WITH_DEFINITIONS => {
                let code = u32::from(self.half()?);
                (Some(code), Some(code))
            }
            _ => {
                let code = match has(0x20) {
                    true => None,
                    false => Some(u32::from(self.half()?)),
                };
                let place = match (has(4), has(0x10)) {
                    (true, _) => Some(u32::from(self.byte()?)),
                    (_, true) => Some(u32::from(self.half()?)),
                    _ => None,
                };
                (code, place)
            }
        };
        let own = self.faces.get(&face);
        let font = match (own, face) {
            (Some(own), _) => own.font.as_str(),
            (None, 4..=6) if code.is_none() => "Symbol",
            _ => "",
        };
        let look = match (face, own) {
            (1 | 12, _) => Look::Text,
            (3 | 4, _) => Look::Slanted,
            (7, _) => Look::Bold,
            (_, Some(own)) if own.is_bold => Look::Bold,
            (_, Some(own)) if own.is_slanted => Look::Slanted,
            _ => Look::Upright,
        };
        let is_a_piece = matches!(face, 22 | 23);
        let drawn = || symbol_font_char(font, place?);
        let told = || match code.or(place)? {
            code if WIDE_SPACES.contains(&code) => Some(' '),
            code if PRIVATE_CHARACTERS.contains(&code) => None,
            code => char::from_u32(code).filter(|ch| !ch.is_control()),
        };
        let ch = if self.version < FIRST_WITH_DEFINITIONS {
            drawn().or_else(told)
        } else {
            told().or_else(drawn)
        };
        Some(ch.filter(|_| !is_a_piece).map(|ch| (ch, look)))
    }
}
