use oximd_core::Error;

use super::letters::text_of;
use super::settings::{LetterLook, ParagraphLook, SWITCHES, Settings, Switch, leaf};
use crate::extraction::office::bytes::{half, halves};
use crate::extraction::office::xml::{Tree, Writer};

const MAX_INHERITED: usize = 32;
const NO_STYLE: u16 = 0xFFF;

struct Style<'b> {
    kind: &'static str,
    name: String,
    base: u16,
    paragraph: &'b [u8],
    letters: LetterLook,
    table: &'b [u8],
}

#[derive(Default)]
pub(super) struct Styles<'b> {
    styles: Vec<Option<Style<'b>>>,
    font: Option<u16>,
}

impl<'b> Styles<'b> {
    pub(super) fn read(part: &'b [u8]) -> Self {
        const FONT: usize = 14;
        let styles = || {
            let head = usize::from(half(part, 0)?);
            let count = usize::from(half(part, 2)?);
            let size = usize::from(half(part, 4)?);
            let mut rest = part.get(2 + head..)?;
            let mut styles = Vec::new();
            for _ in 0..count {
                let Some(length) = half(rest, 0).map(usize::from) else {
                    break;
                };
                let own = &rest[2..];
                styles.push(Style::read(&own[..own.len().min(length)], size));
                rest = own.get(length.next_multiple_of(2)..).unwrap_or_default();
            }
            Some(styles)
        };
        Self {
            styles: styles().unwrap_or_default(),
            font: half(part, FONT),
        }
    }

    fn get(&self, style: u16) -> Option<&Style<'b>> {
        self.styles.get(usize::from(style))?.as_ref()
    }

    /// What a style and those it is based on say about the switches, over what holds below them.
    pub(super) fn switches(&self, style: u16, below: [bool; SWITCHES]) -> [bool; SWITCHES] {
        let bases = std::iter::successors(self.get(style), |style| self.get(style.base));
        let bases: Vec<&Style<'_>> = bases.take(MAX_INHERITED).collect();
        bases.iter().rev().fold(below, |below, style| {
            std::array::from_fn(|at| Switch::over(style.letters.switches[at], below[at]))
        })
    }

    pub(super) fn write(&self, fonts: &[String]) -> Result<Tree, Error> {
        let mut page = Writer::default();
        page.open("w:styles", &[]);
        page.open("w:docDefaults", &[]);
        page.open("w:rPrDefault", &[]);
        LetterLook::in_the_font(self.font).write([false; SWITCHES], fonts, &mut page);
        page.close();
        page.close();
        for (id, style) in self.styles.iter().enumerate() {
            if let Some(style) = style {
                let below = self.switches(style.base, [false; SWITCHES]);
                style.write(id, below, fonts, &mut page);
            }
        }
        page.close();
        page.finished()
    }
}

impl<'b> Style<'b> {
    fn read(style: &'b [u8], size: usize) -> Option<Self> {
        let (number, kind) = (half(style, 0)? & 0xFFF, half(style, 2)?);
        let mut rest = style.get(size..)?;
        let count = usize::from(half(rest, 0)?);
        let name = text_of(halves(rest.get(2..)?).take(count));
        rest = rest.get(2 * (count + 2)..).unwrap_or_default();
        let mut next = || {
            let length = usize::from(half(rest, 0)?);
            let own = rest.get(2..)?.get(..length)?;
            rest = rest
                .get(2 + length.next_multiple_of(2)..)
                .unwrap_or_default();
            Some(own)
        };
        let mut parts = || next().unwrap_or_default();
        let (kind, base) = (kind & 0xF, kind >> 4);
        let (kind, table, paragraph, letters) = match kind {
            1 => ("paragraph", &[][..], parts(), parts()),
            2 => ("character", &[][..], &[][..], parts()),
            3 => ("table", parts(), parts(), parts()),
            _ => ("numbering", &[][..], parts(), &[][..]),
        };
        let mut look = LetterLook::default();
        look.read(letters);
        Some(Self {
            kind,
            name: name_of(number).unwrap_or(name),
            base,
            paragraph: paragraph.get(2..).unwrap_or_default(),
            letters: look,
            table,
        })
    }

    fn write(&self, id: usize, below: [bool; SWITCHES], fonts: &[String], page: &mut Writer) {
        const USUAL: usize = 0;
        page.open(
            "w:style",
            &[
                ("w:type", &self.kind),
                ("w:styleId", &id),
                ("w:default", &u8::from(id == USUAL)),
            ],
        );
        leaf(page, "w:name", &self.name);
        if self.base != NO_STYLE {
            leaf(page, "w:basedOn", &self.base);
        }
        let mut paragraph = ParagraphLook::default();
        paragraph.read(self.paragraph);
        page.open("w:pPr", &[]);
        paragraph.write(page);
        page.close();
        self.letters.write(below, fonts, page);
        if colors_cells(self.table) {
            leaf(page, "w:shd", &"solid");
        }
        page.close();
    }
}

/// Styles that the program brings along are named in the language of its user.
fn name_of(number: u16) -> Option<String> {
    Some(match number {
        1..=9 => format!("heading {number}"),
        19..=27 => format!("toc {}", number - 18),
        35 => "table of figures".to_owned(),
        62 => "title".to_owned(),
        180 => "quote".to_owned(),
        181 => "intense quote".to_owned(),
        266 => "toc heading".to_owned(),
        _ => return None,
    })
}

fn colors_cells(settings: &[u8]) -> bool {
    Settings(settings).any(|(code, _)| matches!(code, 0xD642 | 0xD660 | 0xD612))
}
