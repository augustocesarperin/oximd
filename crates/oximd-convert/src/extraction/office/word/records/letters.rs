use std::borrow::Cow;
use std::ops::Range;

use super::settings::{LetterLook, ParagraphLook, RowLook, Settings, short_setting};
use crate::extraction::office::bytes::{code_page, half, halves, word};

pub(super) const STYLES: usize = 1;
pub(super) const SECTIONS: usize = 6;
const LETTER_LOOKS: usize = 12;
const PARAGRAPH_LOOKS: usize = 13;
pub(super) const FONTS: usize = 15;
const PIECES: usize = 33;
pub(super) const SHAPES: usize = 40;
pub(super) const DRAWINGS: usize = 50;
pub(super) const TEXT_BOXES: usize = 56;
pub(super) const LISTS: usize = 73;
pub(super) const LIST_USES: usize = 74;

/// The streams of a document. The head of the first tells where each part stands in the second.
pub(super) struct Streams<'b> {
    pub(super) letters: &'b [u8],
    pub(super) table: &'b [u8],
    pub(super) data: &'b [u8],
}

impl<'b> Streams<'b> {
    pub(super) fn part(&self, number: usize) -> &'b [u8] {
        self.part_and_rest(number).0
    }

    pub(super) fn part_and_rest(&self, number: usize) -> (&'b [u8], &'b [u8]) {
        const PARTS: usize = 0x9A;
        let at = PARTS + 8 * number;
        let place = word(self.letters, at).zip(word(self.letters, at + 4));
        let part = place.and_then(|(start, length)| {
            let part = self.table.get(start as usize..)?;
            part.split_at_checked(length as usize)
        });
        part.unwrap_or_default()
    }

    /// Settings that are too long for their place stand among the data, behind their length.
    fn settings_at(&self, place: &[u8]) -> Option<&'b [u8]> {
        let place = word(place, 0)? as usize;
        let length = usize::from(half(self.data, place)?);
        self.data.get(place + 2..)?.get(..length)
    }

    pub(super) fn block_at(&self, place: u32) -> Option<(&'b [u8], &'b [u8])> {
        let own = self.data.get(place as usize..)?;
        let own = &own[..own.len().min(word(own, 0)? as usize)];
        own.split_at_checked(usize::from(half(own, 4)?))
    }
}

pub(super) fn placed(part: &[u8], size: usize) -> impl Iterator<Item = (Range<usize>, &[u8])> {
    let count = part.len().saturating_sub(4) / (4 + size);
    let (places, records) = part.split_at(part.len().min(4 * (count + 1)));
    (0..count).map_while(move |at| {
        let start = word(places, 4 * at)? as usize;
        let end = word(places, 4 * (at + 1))? as usize;
        Some((
            start..end.max(start),
            records.get(size * at..)?.get(..size)?,
        ))
    })
}

struct Piece<'b> {
    letters: Range<usize>,
    place: usize,
    size_of_a_letter: usize,
    settings: Cow<'b, [u8]>,
}

impl Piece<'_> {
    fn place_of(&self, letter: usize) -> usize {
        self.place + (letter - self.letters.start) * self.size_of_a_letter
    }
}

struct Look<'b> {
    places: Range<usize>,
    settings: &'b [u8],
}

struct Looks<'b>(Vec<Look<'b>>);

impl<'b> Looks<'b> {
    /// The looks stand on pages of the first stream, sorted by the place of their text there.
    fn read(streams: &Streams<'b>, part: usize, find: fn(&'b [u8], usize) -> &'b [u8]) -> Self {
        const PAGE: usize = 512;
        const NUMBER: u32 = 0x3F_FFFF;
        let most = streams.letters.len() / PAGE;
        let pages = placed(streams.part(part), 4).take(most);
        let pages = pages.filter_map(|(_, number)| {
            let number = (word(number, 0)? & NUMBER) as usize;
            streams.letters.get(number * PAGE..)?.get(..PAGE)
        });
        let looks = pages.flat_map(|page| {
            let count = usize::from(page[PAGE - 1]);
            (0..count).map_while(move |at| {
                let (start, end) = (word(page, 4 * at)?, word(page, 4 * (at + 1))?);
                Some(Look {
                    places: start as usize..end as usize,
                    settings: find(page, at),
                })
            })
        });
        let mut looks: Vec<Look<'b>> = looks.collect();
        looks.sort_by_key(|look| look.places.start);
        Self(looks)
    }

    fn at(&self, place: usize) -> Option<&Look<'b>> {
        let after = self.0.partition_point(|look| look.places.start <= place);
        let look = self.0.get(after.checked_sub(1)?)?;
        look.places.contains(&place).then_some(look)
    }
}

fn letter_settings(page: &[u8], at: usize) -> &[u8] {
    let settings = || {
        let places = 4 * (usize::from(*page.last()?) + 1);
        let start = 2 * usize::from(*page.get(places + at)?);
        let length = usize::from(*page.get(start).filter(|_| start != 0)?);
        page.get(start + 1..)?.get(..length)
    };
    settings().unwrap_or_default()
}

fn paragraph_settings(page: &[u8], at: usize) -> &[u8] {
    const RECORD: usize = 13;
    let settings = || {
        let places = 4 * (usize::from(*page.last()?) + 1);
        let start = 2 * usize::from(*page.get(places + RECORD * at)?);
        match usize::from(*page.get(start)?) {
            0 => page
                .get(start + 2..)?
                .get(..2 * usize::from(page[start + 1])),
            halves => page.get(start + 1..)?.get(..2 * halves - 1),
        }
    };
    settings().unwrap_or_default()
}

/// All letters of a document: its text, then the notes, the headers and the text boxes.
pub(super) struct Text<'b> {
    pub(super) letters: Vec<u16>,
    pieces: Vec<Piece<'b>>,
    letter_looks: Looks<'b>,
    paragraph_looks: Looks<'b>,
}

impl<'b> Text<'b> {
    pub(super) fn read(streams: &Streams<'b>) -> Option<Self> {
        const IS_NARROW: u32 = 1 << 30;
        let (list, settings) = pieces_and_settings(streams.part(PIECES))?;
        let mut letters = Vec::new();
        let mut pieces = Vec::new();
        for (range, piece) in placed(list, 8) {
            let place = word(piece, 2)?;
            let is_narrow = place & IS_NARROW != 0;
            let place = (place & (IS_NARROW - 1)) as usize;
            let (place, size) = if is_narrow {
                (place / 2, 1)
            } else {
                (place, 2)
            };
            let text = streams.letters.get(place..)?;
            let text = &text[..text.len().min(range.len().saturating_mul(size))];
            let start = letters.len();
            if is_narrow {
                let (text, _) = code_page(1252).decode_without_bom_handling(text);
                letters.extend(text.encode_utf16());
            } else {
                letters.extend(halves(text));
            }
            pieces.push(Piece {
                letters: start..letters.len(),
                place,
                size_of_a_letter: size,
                settings: settings_of_a_piece(half(piece, 6)?, &settings),
            });
            if letters.len() > streams.letters.len() {
                return None;
            }
        }
        Some(Self {
            letters,
            pieces,
            letter_looks: Looks::read(streams, LETTER_LOOKS, letter_settings),
            paragraph_looks: Looks::read(streams, PARAGRAPH_LOOKS, paragraph_settings),
        })
    }

    fn piece_of(&self, letter: usize) -> Option<&Piece<'b>> {
        let at = self
            .pieces
            .partition_point(|piece| piece.letters.end <= letter);
        self.pieces.get(at)
    }

    /// The mark at the end of a paragraph carries its look, and at the end of a row that of the row.
    pub(super) fn paragraph(&self, mark: usize, streams: &Streams<'b>) -> (ParagraphLook, RowLook) {
        const PARAGRAPH_AMONG_THE_DATA: u16 = 0x6646;
        const ROW_AMONG_THE_DATA: u16 = 0x646B;
        let mut looks = (ParagraphLook::default(), RowLook::default());
        let Some(piece) = self.piece_of(mark) else {
            return looks;
        };
        let look = self.paragraph_looks.at(piece.place_of(mark));
        let own = look.map(|look| look.settings).unwrap_or_default();
        looks.0.style = half(own, 0).unwrap_or_default();
        let own = own.get(2..).unwrap_or_default();
        let elsewhere = Settings(own)
            .find(|(code, _)| matches!(*code, PARAGRAPH_AMONG_THE_DATA | ROW_AMONG_THE_DATA))
            .and_then(|(_, place)| streams.settings_at(place))
            .unwrap_or_default();
        for settings in [elsewhere, own, &piece.settings] {
            looks.0.read(settings);
            looks.1.read(settings);
        }
        looks
    }

    pub(super) fn looks(&self, letters: Range<usize>) -> Vec<(Range<usize>, LetterLook)> {
        let mut looks: Vec<(Range<usize>, LetterLook)> = Vec::new();
        let mut at = letters.start;
        while at < letters.end
            && let Some(piece) = self.piece_of(at)
        {
            let place = piece.place_of(at);
            let (settings, end) = match self.letter_looks.at(place) {
                Some(look) => (look.settings, look.places.end),
                None => (&[][..], place + piece.size_of_a_letter),
            };
            let count = (end - place).div_ceil(piece.size_of_a_letter);
            let end = (at + count).min(piece.letters.end).min(letters.end);
            let mut look = LetterLook::default();
            look.read(settings);
            look.read(&piece.settings);
            match looks.last_mut() {
                Some((range, last)) if *last == look => range.end = end,
                _ => looks.push((at..end, look)),
            }
            at = end;
        }
        looks
    }
}

/// Before the list of the pieces stand the settings that some of them name by their place.
fn pieces_and_settings(mut part: &[u8]) -> Option<(&[u8], Vec<&[u8]>)> {
    const SETTINGS: u8 = 1;
    const PIECES: u8 = 2;
    let mut settings = Vec::new();
    loop {
        let (&kind, rest) = part.split_first()?;
        match kind {
            SETTINGS => {
                let length = usize::from(half(rest, 0)?);
                let (own, rest) = rest.get(2..)?.split_at_checked(length)?;
                settings.push(own);
                part = rest;
            }
            PIECES => {
                let length = word(rest, 0)? as usize;
                let list = rest.get(4..)?;
                return Some((&list[..list.len().min(length)], settings));
            }
            _ => return None,
        }
    }
}

fn settings_of_a_piece<'b>(number: u16, settings: &[&'b [u8]]) -> Cow<'b, [u8]> {
    if number & 1 != 0 {
        let own = settings.get(usize::from(number >> 1));
        return Cow::Borrowed(own.copied().unwrap_or_default());
    }
    short_setting(number).map_or(Cow::Borrowed(&[]), |own| Cow::Owned(own.to_vec()))
}

pub(super) fn fonts(part: &[u8]) -> Vec<String> {
    const NAME: usize = 39;
    let mut names = Vec::new();
    let mut rest = part.get(4..).unwrap_or_default();
    while let Some((&length, after)) = rest.split_first() {
        let (font, after) = after.split_at(after.len().min(usize::from(length)));
        let name = halves(font.get(NAME..).unwrap_or_default()).take_while(|&unit| unit != 0);
        names.push(String::from_utf16_lossy(&name.collect::<Vec<u16>>()));
        rest = after;
    }
    names
}

pub(super) fn ends_of_sections(part: &[u8]) -> impl Iterator<Item = usize> {
    const SIZE: usize = 12;
    placed(part, SIZE).filter_map(|(letters, _)| letters.end.checked_sub(1))
}

pub(super) fn text_of(units: impl Iterator<Item = u16>) -> String {
    char::decode_utf16(units)
        .map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}
