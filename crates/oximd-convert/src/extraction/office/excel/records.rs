use std::collections::{BTreeMap, HashMap};

use encoding_rs::Encoding;
use oximd_core::Error;
use oximd_markdown::Block;

use super::areas::Area;
use super::layout::Island;
use super::sheet::{Cell, Columns, Ink, Row, SharedText, Sheet, Value};
use super::styles::{Setting, Styles};
use super::{Book, put};
use crate::extraction::MarkupDocument;
use crate::extraction::assets::Assets;
use crate::extraction::office::PROTECTED;
use crate::extraction::office::art::{self, Record, Records as Drawings, Settings, Store};
use crate::extraction::office::bytes::{code_page, half, halves, word};
use crate::extraction::office::flow::{Item, Paragraph};
use crate::extraction::office::pictures::Pictures;
use crate::extraction::office::text::{Look, RichText, Script};

const FORMULA: u16 = 0x0006;
const EOF: u16 = 0x000A;
const NAME: u16 = 0x0018;
const DATE1904: u16 = 0x0022;
const FILEPASS: u16 = 0x002F;
const FONT: u16 = 0x0031;
const CONTINUE: u16 = 0x003C;
const CODEPAGE: u16 = 0x0042;
const OBJ: u16 = 0x005D;
const COLINFO: u16 = 0x007D;
const BOUNDSHEET: u16 = 0x0085;
const PALETTE: u16 = 0x0092;
const MULRK: u16 = 0x00BD;
const MULBLANK: u16 = 0x00BE;
const RSTRING: u16 = 0x00D6;
const XF: u16 = 0x00E0;
const MERGECELLS: u16 = 0x00E5;
const MSODRAWINGGROUP: u16 = 0x00EB;
const MSODRAWING: u16 = 0x00EC;
const SST: u16 = 0x00FC;
const LABELSST: u16 = 0x00FD;
const CONDFMT: u16 = 0x01B0;
const TXO: u16 = 0x01B6;
const HLINK: u16 = 0x01B8;
const BLANK: u16 = 0x0201;
const NUMBER: u16 = 0x0203;
const LABEL: u16 = 0x0204;
const BOOLERR: u16 = 0x0205;
const STRING: u16 = 0x0207;
const ROW: u16 = 0x0208;
const RK: u16 = 0x027E;
const FORMAT: u16 = 0x041E;
const BOF: u16 = 0x0809;
const SERIESTEXT: u16 = 0x100D;
const OBJECTLINK: u16 = 0x1027;

const UNICODE: u16 = 0x0600;
const BOLD: u16 = 600;

const DRAWING_GROUP: u16 = 0xF000;
const DRAWING: u16 = 0xF002;
const PLACE: u16 = 0xF010;
const OBJECT_OF_THE_SHEET: u16 = 0xF011;

struct Records<'b> {
    bytes: &'b [u8],
    at: usize,
}

impl<'b> Records<'b> {
    fn next(&mut self) -> Option<(u16, &'b [u8])> {
        let (kind, length) = (half(self.bytes, self.at)?, half(self.bytes, self.at + 2)?);
        let start = self.at + 4;
        self.at = start + usize::from(length);
        Some((kind, self.bytes.get(start..self.at)?))
    }

    /// A record with those that hold what found no room in it.
    fn whole(&mut self, first: &'b [u8]) -> Pieces<'b> {
        let mut later = Vec::new();
        while half(self.bytes, self.at) == Some(CONTINUE)
            && let Some((_, data)) = self.next()
        {
            later.push(data);
        }
        Pieces {
            now: first,
            later: later.into_iter(),
        }
    }
}

struct Pieces<'b> {
    now: &'b [u8],
    later: std::vec::IntoIter<&'b [u8]>,
}

impl<'b> Pieces<'b> {
    fn of(data: &'b [u8]) -> Self {
        Self {
            now: data,
            later: Vec::new().into_iter(),
        }
    }

    fn byte(&mut self) -> Option<u8> {
        while self.now.is_empty() {
            self.now = self.later.next()?;
        }
        let (&first, rest) = self.now.split_first()?;
        self.now = rest;
        Some(first)
    }

    fn half(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes([self.byte()?, self.byte()?]))
    }

    fn word(&mut self) -> Option<u32> {
        Some(u32::from(self.half()?) | u32::from(self.half()?) << 16)
    }

    fn skip(&mut self, mut count: usize) -> Option<()> {
        while count > self.now.len() {
            count -= self.now.len();
            self.now = self.later.next()?;
        }
        self.now = &self.now[count..];
        Some(())
    }

    /// Each piece says anew whether its letters take one byte or two.
    fn letters(&mut self, count: usize, mut are_wide: bool) -> Option<Vec<u16>> {
        let mut letters = Vec::new();
        while letters.len() < count {
            let width = 1 + usize::from(are_wide);
            let here = (count - letters.len()).min(self.now.len() / width);
            let (text, rest) = self.now.split_at(here * width);
            if are_wide {
                letters.extend(halves(text));
            } else {
                letters.extend(text.iter().map(|&letter| u16::from(letter)));
            }
            self.now = rest;
            if letters.len() < count {
                self.now = self.later.next()?;
                are_wide = self.byte()? & 1 != 0;
            }
        }
        Some(letters)
    }
}

/// How a workbook writes its texts: in Unicode since 1997, before that in a code page.
#[derive(Clone, Copy)]
struct Writing(Option<&'static Encoding>);

impl Writing {
    fn text(self, pieces: &mut Pieces<'_>, count: usize) -> Option<String> {
        let text = match self.0 {
            Some(page) => {
                let bytes = pieces.now.get(..count).unwrap_or(pieces.now);
                page.decode_without_bom_handling(bytes).0.into_owned()
            }
            None => {
                let are_wide = pieces.byte()? & 1 != 0;
                String::from_utf16_lossy(&pieces.letters(count, are_wide)?)
            }
        };
        Some(tidy(&text))
    }

    fn short(self, data: &[u8]) -> Option<String> {
        self.text(&mut Pieces::of(data.get(1..)?), usize::from(data[0]))
    }

    fn long(self, mut pieces: Pieces<'_>) -> Option<String> {
        let count = usize::from(pieces.half()?);
        self.text(&mut pieces, count)
    }
}

fn tidy(text: &str) -> String {
    let is_kept = |ch: &char| !ch.is_control() || matches!(ch, '\n' | '\t');
    text.chars().filter(is_kept).collect()
}

struct Tab {
    place: usize,
    is_hidden: bool,
    kind: u8,
    name: String,
}

#[derive(Default)]
struct Font {
    look: Look,
    color: u16,
}

struct Globals<'b> {
    writing: Writing,
    starts_in_1904: bool,
    tabs: Vec<Tab>,
    fonts: Vec<Font>,
    codes: HashMap<u32, String>,
    looks: Vec<&'b [u8]>,
    palette: Vec<[u8; 3]>,
    texts: Option<Pieces<'b>>,
    filtered: Vec<(usize, Area)>,
    pictures: Vec<&'b [u8]>,
}

pub(in crate::extraction::office) fn read_records(
    stream: &[u8],
    assets: &mut Assets,
) -> Result<MarkupDocument, Error> {
    let mut globals = Globals::read(stream)?;
    let mut book = Book {
        styles: globals.styles(),
        texts: globals.texts().into_iter().map(Into::into).collect(),
        starts_in_1904: globals.starts_in_1904,
        ..Book::default()
    };
    let pictures = globals.pictures.concat();
    let pictures = Drawings(&pictures)
        .find(|record| record.kind == DRAWING_GROUP)
        .map(Store::of);
    let mut reader = Reader {
        globals: &globals,
        store: pictures,
        pictures: Pictures::new(assets),
    };
    for (at, tab) in globals.tabs.iter().enumerate() {
        if tab.kind == Tab::MODULE {
            continue;
        }
        if tab.is_hidden {
            book.unseen.push(tab.name.clone());
            continue;
        }
        let Some(mut page) = reader.page(stream, tab) else {
            book.missing.push(format!("sheet {}", tab.name));
            continue;
        };
        if !page.is_whole {
            book.missing.push(format!("a part of sheet {}", tab.name));
        }
        let of_this = |(sheet, _): &&(usize, Area)| *sheet == at;
        let filtered = globals.filtered.iter().filter(of_this);
        page.sheet.filtered.extend(filtered.map(|(_, area)| *area));
        let drawn = reader.drawn(&page);
        let mut islands = book.cells(page.sheet, &[], &tab.name, at + 1);
        drawn
            .into_iter()
            .for_each(|island| put(&mut islands, island));
        book.write_sheet(&tab.name, at + 1, islands);
    }
    Ok(book.finished())
}

impl Tab {
    const SHEET: u8 = 0;
    const CHART: u8 = 2;
    const MODULE: u8 = 6;

    fn read(data: &[u8], writing: Writing) -> Option<Self> {
        Some(Self {
            place: word(data, 0)? as usize,
            is_hidden: data.get(4)? & 3 != 0,
            kind: *data.get(5)?,
            name: writing.short(&data[6..])?,
        })
    }
}

impl<'b> Globals<'b> {
    fn read(stream: &'b [u8]) -> Result<Self, Error> {
        const DAMAGED: &str = "The document is damaged: the workbook does not begin.";
        let mut records = Records {
            bytes: stream,
            at: 0,
        };
        let (_, first) = records
            .next()
            .filter(|(kind, _)| *kind == BOF)
            .ok_or(DAMAGED)?;
        let is_unicode = half(first, 0) == Some(UNICODE);
        let mut globals = Self {
            writing: Writing((!is_unicode).then_some(encoding_rs::WINDOWS_1252)),
            starts_in_1904: false,
            tabs: Vec::new(),
            fonts: Vec::new(),
            codes: HashMap::new(),
            looks: Vec::new(),
            palette: Vec::new(),
            texts: None,
            filtered: Vec::new(),
            pictures: Vec::new(),
        };
        while let Some((kind, data)) = records.next() {
            match kind {
                EOF => break,
                FILEPASS => return Err(PROTECTED.into()),
                CODEPAGE if !is_unicode => {
                    globals.writing = Writing(half(data, 0).map(code_page));
                }
                DATE1904 => globals.starts_in_1904 = half(data, 0) == Some(1),
                BOUNDSHEET => globals.tabs.extend(Tab::read(data, globals.writing)),
                FONT => globals.fonts.push(Font::read(data).unwrap_or_default()),
                FORMAT => globals.code(data),
                XF => globals.looks.push(data),
                PALETTE => {
                    let colors = data.get(2..).unwrap_or_default().as_chunks::<4>().0;
                    globals.palette = colors.iter().map(|&[r, g, b, _]| [r, g, b]).collect();
                }
                SST => globals.texts = Some(records.whole(data)),
                NAME if is_unicode => globals.filtered.extend(filtered_area(data)),
                MSODRAWINGGROUP => {
                    globals.pictures.push(data);
                    globals.pictures.extend(records.whole(&[]).later);
                }
                _ => {}
            }
        }
        Ok(globals)
    }

    fn code(&mut self, data: &[u8]) {
        let text = data.get(2..).and_then(|text| match self.writing.0 {
            Some(_) => self.writing.short(text),
            None => self.writing.long(Pieces::of(text)),
        });
        if let (Some(number), Some(text)) = (half(data, 0), text) {
            self.codes.insert(u32::from(number), text);
        }
    }

    /// The files never hold a font 4, and count on from 5.
    fn font(&self, number: u16) -> Option<&Font> {
        self.fonts.get(usize::from(number - u16::from(number > 4)))
    }

    fn is_white(&self, color: u16) -> bool {
        const FIRST_OF_THE_PALETTE: u16 = 8;
        const WHITE: [u16; 3] = [1, 9, 65];
        let own = color
            .checked_sub(FIRST_OF_THE_PALETTE)
            .and_then(|at| self.palette.get(usize::from(at)));
        own.map_or(WHITE.contains(&color), |color| *color == [0xFF; 3])
    }

    fn styles(&self) -> Styles {
        let codes = self
            .codes
            .iter()
            .map(|(number, code)| (*number, code.as_str()));
        let looks = self
            .looks
            .iter()
            .map(|look| self.setting(look).unwrap_or_default());
        Styles::new(&codes.collect(), looks)
    }

    fn setting(&self, look: &[u8]) -> Option<Setting> {
        const ACROSS: u16 = 6;
        const GRAY: u32 = 17;
        let font = self.font(half(look, 0)?);
        let (pattern, colors) = if self.writing.0.is_some() {
            let fill = word(look, 8)?;
            (fill >> 16 & 0x3F, fill & 0x3FFF)
        } else {
            (word(look, 14)? >> 26, u32::from(half(look, 18)?) & 0x3FFF)
        };
        let is_paper = matches!(pattern, 0 | GRAY) || self.is_white((colors & 0x7F) as u16);
        Some(Setting {
            number: u32::from(half(look, 2)?),
            is_bold: font.is_some_and(|font| font.look.bold),
            is_white: font.is_some_and(|font| self.is_white(font.color)),
            fill: (!is_paper).then_some(pattern << 16 | colors),
            is_spread: half(look, 6)? & 7 == ACROSS,
        })
    }

    fn texts(&mut self) -> Vec<SharedText> {
        let Some(mut pieces) = self.texts.take() else {
            return Vec::new();
        };
        let mut texts = Vec::new();
        if pieces.word().and_then(|_| pieces.word()).is_some() {
            while let Some(text) = self.shared_text(&mut pieces) {
                texts.push(text);
            }
        }
        texts
    }

    fn shared_text(&self, pieces: &mut Pieces<'_>) -> Option<SharedText> {
        let count = usize::from(pieces.half()?);
        let settings = pieces.byte()?;
        let runs = if settings & 8 != 0 { pieces.half()? } else { 0 };
        let more = if settings & 4 != 0 { pieces.word()? } else { 0 };
        let letters = pieces.letters(count, settings & 1 != 0)?;
        let mut cuts = Vec::new();
        for _ in 0..runs {
            cuts.push((usize::from(pieces.half()?), pieces.half()?));
        }
        pieces.skip(more as usize)?;

        let mut text = SharedText::default();
        for (part, font) in self.parts(&letters, &cuts) {
            let ink = match font {
                None => Ink::OfTheCell,
                Some(font) if self.is_white(font.color) => Ink::White,
                Some(_) => Ink::Other,
            };
            let look = Look {
                script: font.map_or(Script::None, |font| font.look.script),
                ..Look::default()
            };
            text.push(part, look, ink);
        }
        Some(text.finished())
    }

    fn parts(&self, letters: &[u16], cuts: &[(usize, u16)]) -> Vec<(String, Option<&Font>)> {
        let mut parts = Vec::new();
        let (mut from, mut font) = (0, None);
        for &(to, next) in cuts.iter().chain([&(letters.len(), 0)]) {
            let to = to.clamp(from, letters.len());
            if to > from {
                parts.push((tidy(&String::from_utf16_lossy(&letters[from..to])), font));
            }
            (from, font) = (to, self.font(next));
        }
        parts
    }
}

impl Font {
    fn read(data: &[u8]) -> Option<Self> {
        let settings = half(data, 2)?;
        Some(Self {
            look: Look {
                bold: half(data, 6)? >= BOLD,
                italic: settings & 2 != 0,
                strike: settings & 8 != 0,
                script: match half(data, 8)? {
                    1 => Script::Above,
                    2 => Script::Below,
                    _ => Script::None,
                },
                ..Look::default()
            },
            color: half(data, 4)?,
        })
    }
}

fn area(data: &[u8], at: usize) -> Option<Area> {
    const COLUMN: u32 = 0x3FFF;
    let side = |place: usize| Some(u32::from(half(data, at + 2 * place)?) + 1);
    let area = Area {
        top: side(0)?,
        bottom: side(1)?,
        left: side(2)? & COLUMN,
        right: side(3)? & COLUMN,
    };
    (area.top <= area.bottom && area.left <= area.right).then_some(area)
}

/// Excel remembers what a filter covers under a name of its own.
fn filtered_area(data: &[u8]) -> Option<(usize, Area)> {
    const BUILT_IN: u16 = 0x20;
    const FILTERED: u8 = 0x0D;
    const HEAD: usize = 14;
    const AREA_OF_A_SHEET: u8 = 0x3B;
    let is_it = half(data, 0)? & BUILT_IN != 0 && data.get(HEAD..=HEAD + 1)? == [0, FILTERED];
    let formula = data.get(HEAD + 2..)?;
    let is_area = formula.first()? & 0x1F | 0x20 == AREA_OF_A_SHEET;
    let sheet = usize::from(half(data, 8)?).checked_sub(1)?;
    (is_it && is_area).then_some((sheet, area(formula, 3)?))
}

struct Object {
    kind: u16,
    text: RichText,
}

impl Object {
    const CHART: u16 = 5;
    const PICTURE: u16 = 8;

    fn holds_text(&self) -> bool {
        matches!(self.kind, 1..=4 | 6 | 9 | 30)
    }
}

#[derive(Default)]
struct Page<'b> {
    sheet: Sheet,
    drawing: Vec<&'b [u8]>,
    objects: Vec<Object>,
    is_whole: bool,
}

struct Reader<'g, 'b> {
    globals: &'g Globals<'b>,
    store: Option<Store<'g>>,
    pictures: Pictures<'g>,
}

impl<'b> Reader<'_, 'b> {
    fn page(&mut self, stream: &'b [u8], tab: &Tab) -> Option<Page<'b>> {
        if !matches!(tab.kind, Tab::SHEET | Tab::CHART) {
            return None;
        }
        let mut records = Records {
            bytes: stream,
            at: tab.place,
        };
        records.next().filter(|(kind, _)| *kind == BOF)?;
        let writing = self.globals.writing;
        let mut page = Page::default();
        if tab.kind == Tab::CHART {
            page.objects.extend(chart(&mut records, writing));
            page.is_whole = true;
            return Some(page);
        }
        let mut rows: BTreeMap<u32, Row> = BTreeMap::new();
        let mut last_formula = None;
        while let Some((kind, data)) = records.next() {
            match kind {
                EOF => {
                    page.is_whole = true;
                    break;
                }
                BOF => {
                    let chart = chart(&mut records, writing);
                    if let (Some(chart), Some(object)) = (chart, page.objects.last_mut()) {
                        object.text = chart.text;
                    }
                }
                ROW => {
                    if let (Some(number), Some(&settings)) = (half(data, 0), data.get(12)) {
                        let row = row_of(&mut rows, number);
                        row.is_folded = settings & 7 != 0;
                        row.is_hidden = settings & 0x20 != 0;
                    }
                }
                MSODRAWING => {
                    page.drawing.push(data);
                    page.drawing.extend(records.whole(&[]).later);
                }
                OBJ => page.objects.push(Object {
                    kind: half(data, 4).unwrap_or_default(),
                    text: RichText::default(),
                }),
                TXO => {
                    let text = self.box_text(records.whole(data));
                    if let (Some(text), Some(object)) = (text, page.objects.last_mut()) {
                        object.text = text;
                    }
                }
                STRING => {
                    let text = writing.long(records.whole(data));
                    let cell = last_formula
                        .take()
                        .and_then(|row| rows.get_mut(&row)?.cells.last_mut());
                    if let (Some(text), Some(cell)) = (text, cell) {
                        cell.value = Value::Text(text);
                    }
                }
                _ => {
                    let mut cells = Cells {
                        writing,
                        data,
                        rows: &mut rows,
                    };
                    if cells.read(kind).is_some() {
                        last_formula = (kind == FORMULA).then(|| cells.row()).flatten();
                    } else {
                        setting(kind, data, &mut page.sheet);
                    }
                }
            }
        }
        page.sheet.rows = rows.into_values().collect();
        for row in &mut page.sheet.rows {
            row.cells.sort_by_key(|cell| cell.column);
        }
        Some(page)
    }

    fn box_text(&self, mut pieces: Pieces<'_>) -> Option<RichText> {
        const BYTES_OF_A_RUN: u16 = 8;
        let (count, runs) = (
            half(pieces.now, 10)?,
            half(pieces.now, 12)? / BYTES_OF_A_RUN,
        );
        pieces.now = &[];
        let letters = pieces.letters(usize::from(count), false)?;
        let mut cuts = Vec::new();
        for _ in 0..runs {
            if let (Some(place), Some(font), Some(_)) =
                (pieces.half(), pieces.half(), pieces.word())
            {
                cuts.push((usize::from(place), font));
            }
        }
        let mut text = RichText::default();
        for (part, font) in self.globals.parts(&letters, &cuts) {
            text.push_lines(&part, font.map_or(Look::default(), |font| font.look));
        }
        Some(text)
    }

    /// The drawing tells where the objects lie, and both lists have the same order.
    fn drawn(&mut self, page: &Page<'_>) -> Vec<Island> {
        let drawing = page.drawing.concat();
        let shapes = Drawings(&drawing)
            .find(|record| record.kind == DRAWING)
            .map(art::on_the_page);
        let mut objects = page.objects.iter();
        let mut islands = Vec::new();
        for shape in shapes.into_iter().flatten() {
            let mut items = Vec::new();
            let mut place = None;
            for shape in shape.shapes() {
                place = place.or_else(|| {
                    let place = shape.child(PLACE)?.data;
                    Some((
                        u32::from(half(place, 6)?) + 1,
                        u32::from(half(place, 2)?) + 1,
                    ))
                });
                if shape.child(OBJECT_OF_THE_SHEET).is_some()
                    && let Some(object) = objects.next()
                {
                    items.extend(self.object(object, Some(shape)));
                }
            }
            if !items.is_empty() {
                let (row, column) = place.unwrap_or((1, 1));
                islands.push(Island { row, column, items });
            }
        }
        for object in objects {
            let items = self.object(object, None);
            if !items.is_empty() {
                islands.push(Island {
                    row: u32::MAX,
                    column: 1,
                    items,
                });
            }
        }
        islands
    }

    fn object(&mut self, object: &Object, shape: Option<Record<'_>>) -> Vec<Item> {
        let settings = shape.map(Settings::of).unwrap_or_default();
        if settings.is_hidden() {
            return Vec::new();
        }
        let paragraph = |text: RichText| {
            Item::Paragraph(Paragraph {
                text,
                ..Paragraph::default()
            })
        };
        match object.kind {
            Object::CHART if !object.text.is_blank() => {
                let title = object.text.plain();
                vec![Item::Block(Block::Paragraph(format!("Chart: {title}")))]
            }
            Object::PICTURE => {
                let number = settings.value(art::PICTURE).unwrap_or_default();
                let picture = self
                    .store
                    .as_ref()
                    .and_then(|store| store.picture(number, &[]));
                let picture = picture.and_then(|picture| {
                    let about = settings.text(art::DESCRIPTION);
                    self.pictures.drawn(picture, number, &about)
                });
                picture
                    .map(|text| Item::Block(Block::Paragraph(text)))
                    .into_iter()
                    .collect()
            }
            _ if object.holds_text() => {
                let lines = object.text.lines().into_iter();
                lines
                    .filter(|line| !line.is_blank())
                    .map(paragraph)
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

/// A chart keeps its texts before what they are for; only its title is told.
fn chart(records: &mut Records<'_>, writing: Writing) -> Option<Object> {
    const TITLE: u16 = 1;
    let mut depth = 1;
    let mut last = None;
    let mut title = RichText::default();
    while let Some((kind, data)) = records.next() {
        match kind {
            BOF => depth += 1,
            EOF => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            SERIESTEXT => last = data.get(2..).and_then(|text| writing.short(text)),
            OBJECTLINK if half(data, 0) == Some(TITLE) => {
                let text = last.take().unwrap_or_default();
                title.push(&text.replace('\n', " "), Look::default(), None);
            }
            _ => {}
        }
    }
    (!title.is_blank()).then_some(Object {
        kind: Object::CHART,
        text: title,
    })
}

fn row_of(rows: &mut BTreeMap<u32, Row>, number: u16) -> &mut Row {
    let number = u32::from(number) + 1;
    rows.entry(number).or_insert_with(|| Row {
        number,
        ..Row::default()
    })
}

struct Cells<'r, 'b> {
    writing: Writing,
    data: &'b [u8],
    rows: &'r mut BTreeMap<u32, Row>,
}

impl Cells<'_, '_> {
    fn row(&self) -> Option<u32> {
        Some(u32::from(half(self.data, 0)?) + 1)
    }

    fn read(&mut self, kind: u16) -> Option<()> {
        const HEAD: usize = 6;
        let data = self.data;
        let column = half(data, 2);
        match kind {
            LABELSST => self.put(
                column?,
                half(data, 4)?,
                Value::Shared(word(data, HEAD)? as usize),
            ),
            LABEL | RSTRING => {
                let text = self.writing.long(Pieces::of(data.get(HEAD..)?))?;
                self.put(column?, half(data, 4)?, Value::Text(text))
            }
            NUMBER => self.put(column?, half(data, 4)?, Value::Number(number(data, HEAD)?)),
            RK => self.put(
                column?,
                half(data, 4)?,
                Value::Number(packed(word(data, HEAD)?)),
            ),
            BLANK => self.put(column?, half(data, 4)?, Value::Text(String::new())),
            BOOLERR => {
                let sign = sign(*data.get(HEAD)?, *data.get(HEAD + 1)? != 0);
                self.put(column?, half(data, 4)?, Value::Sign(sign.to_owned()))
            }
            MULRK => {
                let cells = data.get(4..data.len().checked_sub(2)?)?.as_chunks::<6>().0;
                for (at, cell) in cells.iter().enumerate() {
                    let value = Value::Number(packed(word(cell, 2)?));
                    self.put(column?.checked_add(at as u16)?, half(cell, 0)?, value)?;
                }
                Some(())
            }
            MULBLANK => {
                let styles = halves(data.get(4..data.len().checked_sub(2)?)?);
                for (at, style) in styles.enumerate() {
                    self.put(
                        column?.checked_add(at as u16)?,
                        style,
                        Value::Text(String::new()),
                    )?;
                }
                Some(())
            }
            FORMULA => {
                const SPECIAL: u16 = 0xFFFF;
                let value = if half(data, 12)? == SPECIAL {
                    match data[HEAD] {
                        1 => Value::Sign(sign(data[8], false).to_owned()),
                        2 => Value::Sign(sign(data[8], true).to_owned()),
                        _ => Value::Text(String::new()),
                    }
                } else {
                    Value::Number(number(data, HEAD)?)
                };
                self.put(column?, half(data, 4)?, value)?;
                let link = data.get(22..).and_then(|formula| self.linked(formula));
                let row = self.row()?;
                self.rows.get_mut(&row)?.cells.last_mut()?.link = link.map(Into::into);
                Some(())
            }
            _ => None,
        }
    }

    fn put(&mut self, column: u16, style: u16, value: Value) -> Option<()> {
        row_of(self.rows, half(self.data, 0)?).cells.push(Cell {
            column: u32::from(column) + 1,
            style: u32::from(style),
            value,
            link: None,
        });
        Some(())
    }

    /// The address in =HYPERLINK("https://…"; …), if it is written there and leads out.
    fn linked(&self, formula: &[u8]) -> Option<String> {
        const TEXT: u8 = 0x17;
        const HYPERLINK: [u8; 2] = 359_u16.to_le_bytes();
        let (TEXT, text) = (*formula.first()?, formula.get(1..)?) else {
            return None;
        };
        if !formula.ends_with(&HYPERLINK) {
            return None;
        }
        self.writing.short(text).filter(|link| leads_out(link))
    }
}

fn leads_out(link: &str) -> bool {
    link.contains("://") || link.starts_with("mailto:")
}

fn number(data: &[u8], at: usize) -> Option<f64> {
    let (low, high) = (word(data, at)?, word(data, at + 4)?);
    Some(f64::from_bits(u64::from(high) << 32 | u64::from(low)))
}

/// Four bytes hold the upper half of a number or a whole one, either of them times 100.
fn packed(value: u32) -> f64 {
    let number = if value & 2 != 0 {
        f64::from(value.cast_signed() >> 2)
    } else {
        f64::from_bits(u64::from(value & !3) << 32)
    };
    if value & 1 != 0 {
        number / 100.0
    } else {
        number
    }
}

fn sign(code: u8, is_error: bool) -> &'static str {
    match (is_error, code) {
        (false, 0) => "FALSE",
        (false, _) => "TRUE",
        (_, 0x00) => "#NULL!",
        (_, 0x07) => "#DIV/0!",
        (_, 0x0F) => "#VALUE!",
        (_, 0x17) => "#REF!",
        (_, 0x1D) => "#NAME?",
        (_, 0x24) => "#NUM!",
        (_, 0x2B) => "#GETTING_DATA",
        _ => "#N/A",
    }
}

fn setting(kind: u16, data: &[u8], sheet: &mut Sheet) {
    let areas = |count: usize, first: usize| {
        let count = half(data, count).unwrap_or_default();
        (0..usize::from(count)).map_while(move |at| area(data, first + 8 * at))
    };
    match kind {
        COLINFO => {
            let (Some(first), Some(last)) = (half(data, 0), half(data, 2)) else {
                return;
            };
            let settings = half(data, 8).unwrap_or_default();
            let is_hidden = settings & 1 != 0 || half(data, 4) == Some(0);
            let is_folded = settings >> 8 & 7 != 0;
            if is_hidden && !is_folded && first <= last {
                sheet.hidden_columns.push(Columns {
                    first: u32::from(first) + 1,
                    last: u32::from(last) + 1,
                });
            }
        }
        MERGECELLS => sheet.merged.extend(areas(0, 2)),
        CONDFMT => sheet.colored.extend(areas(12, 14)),
        HLINK => sheet.links.extend(area(data, 0).zip(link_target(data))),
        _ => {}
    }
}

fn link_target(data: &[u8]) -> Option<String> {
    const HEAD: usize = 8 + 16;
    const URL: [u8; 4] = [0xE0, 0xC9, 0xEA, 0x79];
    let settings = word(data, HEAD + 4)?;
    let has = |bit: u32| settings & bit != 0;
    let mut at = HEAD + 8;
    let skip_text = |at: &mut usize| -> Option<()> {
        *at = at.checked_add(4 + 2 * word(data, *at)? as usize)?;
        Some(())
    };
    let text = |at: usize, bytes: usize| -> Option<String> {
        let letters: Vec<u16> = halves(data.get(at..at.checked_add(bytes)?)?)
            .take_while(|&letter| letter != 0)
            .collect();
        Some(String::from_utf16_lossy(&letters))
    };
    if has(0x10) {
        skip_text(&mut at)?;
    }
    if has(0x80) {
        skip_text(&mut at)?;
    }
    if !has(0x1) {
        return None;
    }
    let target = if has(0x100) {
        let target = text(at + 4, 2 * word(data, at)? as usize)?;
        skip_text(&mut at)?;
        target
    } else {
        if data.get(at..at + 4)? != URL {
            return None;
        }
        let bytes = word(data, at + 16)? as usize;
        let target = text(at + 20, bytes)?;
        at = at.checked_add(20 + bytes)?;
        target
    };
    let place = has(0x8)
        .then(|| text(at + 4, 2 * word(data, at)? as usize))
        .flatten();
    let target = match place {
        Some(place) if !place.is_empty() && !target.contains('#') => format!("{target}#{place}"),
        _ => target,
    };
    Some(target).filter(|target| leads_out(target))
}

#[cfg(test)]
mod tests;
