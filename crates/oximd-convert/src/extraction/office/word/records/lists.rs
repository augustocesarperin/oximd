use oximd_core::Error;

use super::letters::{LIST_USES, LISTS, Streams, text_of};
use super::settings::{LetterLook, ParagraphLook, leaf};
use crate::extraction::office::bytes::{Numbers, half, halves, word};
use crate::extraction::office::xml::{Tree, Writer};

const LEVELS: usize = 9;
const NO_STYLE: u16 = 0xFFF;

struct Level<'b> {
    head: &'b [u8; 28],
    paragraph: &'b [u8],
    letters: &'b [u8],
    text: String,
}

impl<'b> Level<'b> {
    fn read(rest: &mut &'b [u8]) -> Option<Self> {
        let (head, after) = rest.split_first_chunk()?;
        let (paragraph, after) = after.split_at_checked(usize::from(head[25]))?;
        let (letters, after) = after.split_at_checked(usize::from(head[24]))?;
        let count = 2 * usize::from(half(after, 0)?);
        let (text, after) = after.get(2..)?.split_at_checked(count)?;
        *rest = after;
        Some(Self {
            head,
            paragraph,
            letters,
            text: pattern(text),
        })
    }

    fn start(&self) -> u32 {
        word(self.head, 0).unwrap_or(1)
    }

    fn write(&self, at: usize, style: Option<u16>, fonts: &[String], page: &mut Writer) {
        const IS_LEGAL: u8 = 4;
        const RESTARTS_LATE: u8 = 8;
        let (format, flags, restart) = (self.head[4], self.head[5], self.head[26]);
        page.open("w:lvl", &[("w:ilvl", &at)]);
        leaf(page, "w:start", &self.start());
        leaf(page, "w:numFmt", &format_name(format));
        leaf(page, "w:lvlText", &self.text);
        if let Some(style) = style {
            leaf(page, "w:pStyle", &style);
        }
        if flags & IS_LEGAL != 0 {
            leaf(page, "w:isLgl", &1);
        }
        if flags & RESTARTS_LATE != 0 {
            leaf(page, "w:lvlRestart", &restart);
        }
        let mut paragraph = ParagraphLook::default();
        paragraph.read(self.paragraph);
        page.open("w:pPr", &[]);
        paragraph.write_indent(page);
        page.close();
        let mut letters = LetterLook::default();
        letters.read(self.letters);
        letters.write(Default::default(), fonts, page);
        page.close();
    }
}

/// A sign below nine stands for the number of that level.
fn pattern(text: &[u8]) -> String {
    let levels = 0..LEVELS as u16;
    let units = halves(text).flat_map(|unit| {
        let digit = levels.contains(&unit).then(|| u16::from(b'1') + unit);
        let first = digit.map_or(unit, |_| u16::from(b'%'));
        [Some(first), digit].into_iter().flatten()
    });
    text_of(units)
}

fn format_name(number: u8) -> &'static str {
    match number {
        1 => "upperRoman",
        2 => "lowerRoman",
        3 => "upperLetter",
        4 => "lowerLetter",
        5 => "ordinal",
        9 => "chicago",
        10 => "ideographDigital",
        11 => "japaneseCounting",
        12 => "aiueo",
        18 => "decimalEnclosedCircle",
        20 => "aiueoFullWidth",
        22 => "decimalZero",
        23 => "bullet",
        24 => "ganada",
        28 => "decimalEnclosedCircleChinese",
        30 => "ideographTraditional",
        31 => "ideographZodiac",
        33 => "taiwaneseCounting",
        35 => "taiwaneseCountingThousand",
        37 => "chineseCounting",
        39 => "chineseCountingThousand",
        45 => "hebrew1",
        47 => "hebrew2",
        57 => "numberInDash",
        58 => "russianLower",
        59 => "russianUpper",
        255 => "none",
        _ => "decimal",
    }
}

pub(super) fn write(streams: &Streams<'_>, fonts: &[String]) -> Result<Tree, Error> {
    let mut page = Writer::default();
    page.open("w:numbering", &[]);
    let (heads, mut levels) = streams.part_and_rest(LISTS);
    for head in heads.get(2..).unwrap_or_default().as_chunks::<28>().0 {
        const IS_SIMPLE: u8 = 1;
        let count = if head[26] & IS_SIMPLE != 0 { 1 } else { LEVELS };
        let name = word(head, 0).unwrap_or_default();
        page.open("w:abstractNum", &[("w:abstractNumId", &name)]);
        for at in 0..count {
            let Some(level) = Level::read(&mut levels) else {
                break;
            };
            let style = half(head, 8 + 2 * at).filter(|&style| style != NO_STYLE);
            level.write(at, style, fonts, &mut page);
        }
        page.close();
    }
    write_uses(streams.part(LIST_USES), fonts, &mut page);
    page.close();
    page.finished()
}

fn write_uses(part: &[u8], fonts: &[String], page: &mut Writer) -> Option<()> {
    const HAS_A_START: u32 = 1 << 4;
    const HAS_A_LOOK: u32 = 1 << 5;
    let count = word(part, 0)? as usize;
    let uses = part.get(4..)?.as_chunks::<16>().0;
    let uses = &uses[..uses.len().min(count)];
    let mut rest = part.get(4 + 16 * uses.len()..)?;
    for (at, own) in uses.iter().enumerate() {
        page.open("w:num", &[("w:numId", &(at + 1))]);
        leaf(page, "w:abstractNumId", &word(own, 0)?);
        let mut numbers = Numbers(rest);
        numbers.skip(4);
        for _ in 0..own[12] {
            let (Some(mut start), Some(flags)) = (numbers.word(), numbers.word()) else {
                break;
            };
            let level = (flags & 0xF) as usize;
            let look = (flags & HAS_A_LOOK != 0).then(|| Level::read(&mut numbers.0));
            page.open("w:lvlOverride", &[("w:ilvl", &level)]);
            if let Some(look) = look.flatten() {
                look.write(level, None, fonts, page);
                start = look.start();
            }
            if flags & HAS_A_START != 0 {
                leaf(page, "w:startOverride", &start);
            }
            page.close();
        }
        rest = numbers.0;
        page.close();
    }
    Some(())
}
