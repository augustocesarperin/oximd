use std::collections::{HashMap, HashSet};
use std::ops::{Range, RangeInclusive};
use std::rc::Rc;

use oximd_core::Error;

use crate::extraction::office::art::{self, Record, Records, Settings as ShapeSettings, Store};
use crate::extraction::office::bytes::{half, word};
use crate::extraction::office::compound::Container;
use crate::extraction::office::package::{Made, Relations, relate};
use crate::extraction::office::xml::Writer;
use crate::extraction::office::{CUT_OFF, OLDER, PROTECTED};

mod forms;
mod letters;
mod lists;
mod settings;
mod styles;

use letters::{Streams, Text, placed, text_of};
use settings::{LetterLook, Merged, ParagraphLook, RowLook, leaf};
use styles::Styles;

const MAIN: &str = "word/document.xml";
const MAX_DEPTH: usize = 16;
const MARKS_OF_A_FIELD: RangeInclusive<u16> = 0x13..=0x15;

/// This letter stands for the one that its look names with a font.
const SYMBOL: u16 = 0x28;

const TEXT_BOX: u16 = 0x0080;
const ORNAMENTAL_TEXT: u16 = 0x00C0;
const LOOK_OF_A_GROUP: u16 = 0x03BF;
const SHAPE: u16 = 0xF004;
const SHAPE_ATOM: u16 = 0xF00A;

/// How many letters each part of the text has. The parts follow one another.
struct Lengths {
    text: usize,
    footnotes: usize,
    headers: usize,
    comments: usize,
    endnotes: usize,
}

impl Lengths {
    fn read(head: &[u8]) -> Self {
        let length = |at: usize| word(head, at).unwrap_or_default() as usize;
        Self {
            text: length(0x4C),
            footnotes: length(0x50),
            headers: length(0x54),
            comments: length(0x5C),
            endnotes: length(0x60),
        }
    }

    fn start_of_the_endnotes(&self) -> usize {
        self.text + self.footnotes + self.headers + self.comments
    }

    fn start_of_the_text_boxes(&self) -> usize {
        self.start_of_the_endnotes() + self.endnotes
    }
}

/// The parts that the present format would hold for a document from before 2007.
pub(in crate::extraction::office) fn unpacked(
    container: &Container<'_>,
    letters: &[u8],
    keeps_pictures: bool,
) -> Result<(Made, &'static str), Error> {
    const SINCE_WORD_97: u16 = 0xA5EC;
    const WORD_97: u16 = 0xC1;
    const IS_LOCKED: u16 = 0x100;
    const HAS_SECOND_TABLE: u16 = 0x200;
    let head = |at: usize| half(letters, at).unwrap_or_default();
    if head(0) != SINCE_WORD_97 || head(2) < WORD_97 {
        return Err(OLDER.into());
    }
    if head(10) & IS_LOCKED != 0 {
        return Err(PROTECTED.into());
    }
    let table = if head(10) & HAS_SECOND_TABLE != 0 {
        "1Table"
    } else {
        "0Table"
    };
    let table = container.stream(&[table]).ok_or(CUT_OFF)?;
    let data = container.stream(&["Data"]).unwrap_or_default();
    let streams = Streams {
        letters,
        table: &table,
        data: &data,
    };
    let mut document = Document::read(container, streams, keeps_pictures).ok_or(CUT_OFF)?;
    document.write()?;
    Ok((document.made, MAIN))
}

struct Field {
    kind: Option<u8>,
    code: String,
    object: Option<u32>,
    shows_result: bool,
}

impl Field {
    const CONTENTS: u8 = 13;
    const EMBEDDED: u8 = 58;
    const TICK_BOX: u8 = 71;
    const LIST_TO_CHOOSE_FROM: u8 = 83;
    const LINK: u8 = 88;

    fn new(kind: Option<u8>) -> Self {
        Self {
            kind,
            code: String::new(),
            object: None,
            shows_result: false,
        }
    }

    /// The code as English versions of the program write it. Others name the fields in their way.
    fn usual_code(&self) -> String {
        let name = match self.kind {
            Some(Self::CONTENTS) => "TOC",
            Some(Self::LINK) => "HYPERLINK",
            _ => return self.code.clone(),
        };
        let rest = self.code.trim_start().split_once(char::is_whitespace);
        format!("{name} {}", rest.map_or("", |(_, rest)| rest))
    }

    fn program(&self) -> Option<&str> {
        let program = self.code.split_whitespace().nth(1)?;
        (self.kind == Some(Self::EMBEDDED)).then_some(program)
    }
}

struct Anchor {
    shape: u32,
    is_behind_the_text: bool,
}

struct Paragraph {
    letters: Range<usize>,
    mark: usize,
    look: ParagraphLook,
    row: RowLook,
}

impl Paragraph {
    fn ends_a_row(&self, depth: usize) -> bool {
        self.look.ends_a_row && self.look.depth() == depth
    }

    fn ends_a_cell(&self, depth: usize) -> bool {
        self.look.ends_a_cell && self.look.depth() == depth
    }
}

#[derive(Default)]
struct Part {
    page: Writer,
    relations: Relations,
}

struct Document<'a> {
    container: &'a Container<'a>,
    streams: Streams<'a>,
    text: Text<'a>,
    lengths: Lengths,
    styles: Styles<'a>,
    fonts: Vec<String>,
    ends_of_sections: HashSet<usize>,
    notes: HashMap<usize, (NoteKind, usize)>,
    anchors: HashMap<usize, Anchor>,
    shapes: HashMap<u32, Record<'a>>,
    store: Option<Store<'a>>,
    text_boxes: Vec<Option<Range<usize>>>,
    kinds_of_fields: HashMap<usize, u8>,
    marks_of_fields: HashSet<usize>,
    fields: Vec<Field>,
    made: Made,
    keeps_pictures: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NoteKind {
    Footnote,
    Endnote,
}

impl NoteKind {
    const ALL: [Self; 2] = [Self::Footnote, Self::Endnote];

    /// The numbers of the parts that tell where the marks and the texts of the notes stand.
    fn parts(self) -> [usize; 2] {
        match self {
            Self::Footnote => [2, 3],
            Self::Endnote => [46, 47],
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Footnote => "footnote",
            Self::Endnote => "endnote",
        }
    }
}

impl<'a> Document<'a> {
    fn read(
        container: &'a Container<'a>,
        streams: Streams<'a>,
        keeps_pictures: bool,
    ) -> Option<Self> {
        const IS_BEHIND_THE_TEXT: u16 = 1 << 14;
        const A_FIELD: usize = 2;
        const A_NOTE: usize = 2;
        const A_SHAPE: usize = 26;
        const A_TEXT_BOX: usize = 22;
        let text = Text::read(&streams)?;
        let lengths = Lengths::read(streams.letters);
        let mut notes = HashMap::new();
        for kind in NoteKind::ALL {
            let marks = placed(streams.part(kind.parts()[0]), A_NOTE);
            notes.extend(
                marks
                    .enumerate()
                    .map(|(at, (mark, _))| (mark.start, (kind, at))),
            );
        }
        let anchors = placed(streams.part(letters::SHAPES), A_SHAPE);
        let anchors = anchors.take_while(|(mark, _)| mark.start < lengths.text);
        let anchors = anchors.filter_map(|(mark, shape)| {
            let anchor = Anchor {
                shape: word(shape, 0)?,
                is_behind_the_text: half(shape, 20)? & IS_BEHIND_THE_TEXT != 0,
            };
            Some((mark.start, anchor))
        });
        let anchors = anchors.collect();
        let mut kinds_of_fields = HashMap::new();
        for (part, first) in [
            (16, 0),
            (18, lengths.text),
            (48, lengths.start_of_the_endnotes()),
            (57, lengths.start_of_the_text_boxes()),
        ] {
            let fields = placed(streams.part(part), A_FIELD);
            kinds_of_fields.extend(fields.map(|(mark, field)| (first + mark.start, field[1])));
        }
        let first = lengths.start_of_the_text_boxes();
        let text_boxes = placed(streams.part(letters::TEXT_BOXES), A_TEXT_BOX)
            .map(|(letters, _)| Some(first + letters.start..first + letters.end))
            .collect();
        let drawings = Records(streams.part(letters::DRAWINGS)).next();
        Some(Self {
            container,
            styles: Styles::read(streams.part(letters::STYLES)),
            fonts: letters::fonts(streams.part(letters::FONTS)),
            ends_of_sections: letters::ends_of_sections(streams.part(letters::SECTIONS)).collect(),
            shapes: shapes_of(streams.part(letters::DRAWINGS)),
            store: drawings.map(Store::of),
            text,
            lengths,
            notes,
            anchors,
            text_boxes,
            streams,
            kinds_of_fields,
            marks_of_fields: HashSet::new(),
            fields: Vec::new(),
            made: Made::default(),
            keeps_pictures,
        })
    }

    fn write(&mut self) -> Result<(), Error> {
        let mut main = Part::default();
        main.page.open("w:document", &[]);
        main.page.open("w:body", &[]);
        self.story(0..self.lengths.text, &mut main);
        main.page.close();
        main.page.close();
        for (kind, tree) in [
            ("styles", self.styles.write(&self.fonts)?),
            ("numbering", lists::write(&self.streams, &self.fonts)?),
        ] {
            let part = format!("word/{kind}.xml");
            relate(&mut main.relations, kind, &part, false);
            self.made.trees.insert(part, Rc::new(tree));
        }
        for kind in NoteKind::ALL {
            let name = format!("{}s", kind.name());
            let part = format!("word/{name}.xml");
            relate(&mut main.relations, &name, &part, false);
            let notes = self.write_notes(kind);
            self.finish(notes, part)?;
        }
        self.finish(main, MAIN.to_owned())
    }

    fn finish(&mut self, part: Part, name: String) -> Result<(), Error> {
        let page = Rc::new(part.page.finished()?);
        self.made.trees.insert(name.clone(), page);
        self.made.relations.insert(name, part.relations);
        Ok(())
    }

    fn write_notes(&mut self, kind: NoteKind) -> Part {
        let first = match kind {
            NoteKind::Footnote => self.lengths.text,
            NoteKind::Endnote => self.lengths.start_of_the_endnotes(),
        };
        let mut part = Part::default();
        part.page.open(&format!("w:{}s", kind.name()), &[]);
        let texts: Vec<Range<usize>> = placed(self.streams.part(kind.parts()[1]), 0)
            .map(|(letters, _)| first + letters.start..first + letters.end)
            .collect();
        for (id, letters) in texts.into_iter().enumerate() {
            part.page
                .open(&format!("w:{}", kind.name()), &[("w:id", &id)]);
            self.story(letters, &mut part);
            part.page.close();
        }
        part.page.close();
        part
    }

    fn story(&mut self, letters: Range<usize>, part: &mut Part) {
        let end = letters.end.min(self.text.letters.len());
        let letters = letters.start.min(end)..end;
        let marks = marks_of_whole_fields(&self.text.letters[letters.clone()]);
        let start = letters.start;
        let outer = (
            std::mem::replace(
                &mut self.marks_of_fields,
                marks.into_iter().map(|at| start + at).collect(),
            ),
            std::mem::take(&mut self.fields),
        );
        let paragraphs = self.paragraphs(letters);
        self.write_paragraphs(&paragraphs, 0, part);
        (self.marks_of_fields, self.fields) = outer;
    }

    fn paragraphs(&self, letters: Range<usize>) -> Vec<Paragraph> {
        const PARAGRAPH: u16 = 0x0D;
        const CELL: u16 = 0x07;
        const SECTION: u16 = 0x0C;
        let mut paragraphs = Vec::new();
        let mut start = letters.start;
        for at in letters.clone() {
            let sign = self.text.letters[at];
            let is_end = match sign {
                PARAGRAPH | CELL => true,
                SECTION => self.ends_of_sections.contains(&at),
                _ => false,
            };
            if !is_end && at + 1 < letters.end {
                continue;
            }
            let (mut look, row) = self.text.paragraph(at, &self.streams);
            look.ends_a_cell |= sign == CELL;
            paragraphs.push(Paragraph {
                letters: start..if is_end { at } else { at + 1 },
                mark: at,
                look,
                row,
            });
            start = at + 1;
        }
        paragraphs
    }

    fn write_paragraphs(&mut self, paragraphs: &[Paragraph], depth: usize, part: &mut Part) {
        let is_deeper = |paragraph: &Paragraph| paragraph.look.depth() > depth;
        for group in paragraphs.chunk_by(|a, b| is_deeper(a) == is_deeper(b)) {
            if is_deeper(&group[0]) && depth < MAX_DEPTH {
                self.table(group, depth + 1, part);
                continue;
            }
            for paragraph in group {
                self.paragraph(paragraph, part);
            }
        }
    }

    fn table(&mut self, paragraphs: &[Paragraph], depth: usize, part: &mut Part) {
        let rows: Vec<&[Paragraph]> = paragraphs
            .split_inclusive(|paragraph| paragraph.ends_a_row(depth))
            .collect();
        let looks = || rows.iter().filter_map(|row| Some(&row.last()?.row));
        let mut edges: Vec<i16> = looks().flat_map(|row| row.edges.iter().copied()).collect();
        edges.sort_unstable();
        edges.dedup();
        part.page.open("w:tbl", &[]);
        part.page.open("w:tblPr", &[]);
        if let Some(style) = looks().find_map(|row| row.style) {
            leaf(&mut part.page, "w:tblStyle", &style);
        }
        part.page.close();
        for row in rows {
            self.row(row, &edges, depth, part);
        }
        part.page.close();
    }

    fn row(&mut self, row: &[Paragraph], edges: &[i16], depth: usize, part: &mut Part) {
        let (look, row) = match row.split_last() {
            Some((last, cells)) if last.ends_a_row(depth) => (last.row.clone(), cells),
            _ => (RowLook::default(), row),
        };
        let place = |edge: Option<&i16>| edges.binary_search(edge?).ok();
        part.page.open("w:tr", &[]);
        if let Some(before @ 1..) = place(look.edges.first()) {
            part.page.open("w:trPr", &[]);
            leaf(&mut part.page, "w:gridBefore", &before);
            part.page.close();
        }
        let cells = row.split_inclusive(|paragraph| paragraph.ends_a_cell(depth));
        for (at, cell) in cells.enumerate() {
            let own = look.cells.get(at).copied().unwrap_or_default();
            let sides = place(look.edges.get(at)).zip(place(look.edges.get(at + 1)));
            let across = sides.map_or(1, |(left, right)| right.saturating_sub(left).max(1));
            part.page.open("w:tc", &[]);
            part.page.open("w:tcPr", &[]);
            leaf(&mut part.page, "w:gridSpan", &across);
            match own.down {
                Merged::No => {}
                Merged::First => leaf(&mut part.page, "w:vMerge", &"restart"),
                Merged::Covered => leaf(&mut part.page, "w:vMerge", &"continue"),
            }
            if own.is_shaded {
                leaf(&mut part.page, "w:shd", &"solid");
            }
            part.page.close();
            self.write_paragraphs(cell, depth, part);
            part.page.close();
        }
        part.page.close();
    }

    fn paragraph(&mut self, paragraph: &Paragraph, part: &mut Part) {
        part.page.open("w:p", &[]);
        part.page.open("w:pPr", &[]);
        leaf(&mut part.page, "w:pStyle", &paragraph.look.style);
        paragraph.look.write(&mut part.page);
        let mark = self.text.looks(paragraph.mark..paragraph.mark + 1);
        if mark.first().is_some_and(|(_, look)| look.is_deleted) {
            part.page.open("w:rPr", &[]);
            part.page.leaf("w:del", &[]);
            part.page.close();
        }
        part.page.close();
        for (letters, look) in self.text.looks(paragraph.letters.clone()) {
            self.run(letters, &look, paragraph.look.style, part);
        }
        part.page.close();
    }

    fn run(&mut self, letters: Range<usize>, look: &LetterLook, style: u16, part: &mut Part) {
        let mut styled = self.styles.switches(style, Default::default());
        if let Some(style) = look.style {
            styled = self.styles.switches(style, styled);
        }
        part.page.open("w:r", &[]);
        look.write(styled, &self.fonts, &mut part.page);
        let mut start = letters.start;
        for at in letters.clone() {
            let letter = self.text.letters[at];
            let is_a_symbol = letter == SYMBOL && look.symbol.is_some();
            if letter < u16::from(b' ') || look.is_special || is_a_symbol {
                self.write_text(start..at, look, part);
                self.sign(at, look, part);
                start = at + 1;
            }
        }
        self.write_text(start..letters.end, look, part);
        part.page.close();
    }

    fn write_text(&mut self, letters: Range<usize>, look: &LetterLook, part: &mut Part) {
        if letters.is_empty() || look.is_deleted {
            return;
        }
        let text = text_of(self.text.letters[letters].iter().copied());
        match self.fields.last_mut().filter(|field| !field.shows_result) {
            Some(field) => field.code.push_str(&text),
            None => write_words(&mut part.page, "w:t", &text),
        }
    }

    fn sign(&mut self, at: usize, look: &LetterLook, part: &mut Part) {
        let sign = self.text.letters[at];
        if MARKS_OF_A_FIELD.contains(&sign) {
            if self.marks_of_fields.contains(&at) {
                self.mark_of_a_field(at, look, part);
            }
            return;
        }
        if look.is_deleted {
            return;
        }
        let page = &mut part.page;
        match sign {
            0x09 => page.leaf("w:tab", &[]),
            0x0B => page.leaf("w:br", &[]),
            0x0C | 0x0E => page.leaf("w:br", &[("w:type", &"page")]),
            0x1E => write_words(page, "w:t", "-"),
            0x01 if !look.is_data => self.picture_in_the_text(look, part),
            0x02 => {
                if let Some((kind, id)) = self.notes.get(&at) {
                    page.leaf(&format!("w:{}Reference", kind.name()), &[("w:id", id)]);
                }
            }
            0x08 => self.drawing(at, part),
            SYMBOL => {
                if let Some((font, sign)) = look.symbol {
                    let font = self.fonts.get(usize::from(font));
                    let font = font.map_or("Symbol", String::as_str);
                    let sign = format!("{sign:04X}");
                    page.leaf("w:sym", &[("w:font", &font), ("w:char", &sign)]);
                }
            }
            _ => {}
        }
    }

    fn mark_of_a_field(&mut self, at: usize, look: &LetterLook, part: &mut Part) {
        const BEGIN: u16 = *MARKS_OF_A_FIELD.start();
        const MIDDLE: u16 = BEGIN + 1;
        let page = &mut part.page;
        let name = "w:fldCharType";
        match self.text.letters[at] {
            BEGIN => {
                let kind = self.kinds_of_fields.get(&at).copied();
                page.open("w:fldChar", &[(name, &"begin")]);
                if let Some(Field::TICK_BOX | Field::LIST_TO_CHOOSE_FROM) = kind {
                    page.open("w:ffData", &[]);
                    forms::write(self.form(at).unwrap_or_default(), page);
                    page.close();
                }
                page.close();
                self.fields.push(Field::new(kind));
            }
            MIDDLE => {
                if let Some(field) = self.fields.last_mut() {
                    write_words(page, "w:instrText", &field.usual_code());
                    field.shows_result = true;
                    field.object = look.place.filter(|_| look.is_an_object);
                }
                page.leaf("w:fldChar", &[(name, &"separate")]);
            }
            _ => {
                page.leaf("w:fldChar", &[(name, &"end")]);
                self.fields.pop();
            }
        }
    }

    /// A sign in the code of the field of a form tells where its settings stand among the data.
    fn form(&self, begin: usize) -> Option<&'a [u8]> {
        let code = &self.text.letters[begin + 1..];
        let length = code
            .iter()
            .position(|sign| MARKS_OF_A_FIELD.contains(sign))?;
        let data = begin + 1 + code[..length].iter().rposition(|&sign| sign == 0x01)?;
        let looks = self.text.looks(data..data + 1);
        let place = looks.first()?.1.place.filter(|_| looks[0].1.is_data)?;
        Some(self.streams.block_at(place)?.1)
    }

    fn picture_in_the_text(&mut self, look: &LetterLook, part: &mut Part) {
        const KIND: usize = 6;
        const NAMED: u16 = 0x66;
        const IS_A_RULE: u32 = 0x800;
        let content = || {
            let (head, content) = self.streams.block_at(look.place?)?;
            let name = usize::from(*content.first()?) + 1;
            content.get(if half(head, KIND)? == NAMED { name } else { 0 }..)
        };
        let records: Vec<Record<'a>> = Records(content().unwrap_or_default()).collect();
        let shape = records.iter().find(|record| record.kind == SHAPE);
        let settings = shape.map(|shape| ShapeSettings::of(*shape));
        let settings = settings.unwrap_or_default();
        let picture = records
            .iter()
            .find_map(|record| art::stored_picture(*record, &[]));
        let field = self.fields.last();
        let object = field.and_then(|field| Some((field.program()?.to_owned(), field.object?)));
        let object = object.filter(|(program, _)| program.starts_with("Equation"));
        let is_a_rule = settings
            .value(LOOK_OF_A_GROUP)
            .is_some_and(|look| look & IS_A_RULE != 0);
        if is_a_rule {
            part.page.open("w:pict", &[]);
            part.page.leaf("v:rect", &[("o:hr", &"t")]);
            part.page.close();
            return;
        }
        let picture = picture.and_then(|picture| {
            let name = format!("word/media/inline{}", look.place?);
            self.made.picture(&name, picture, self.keeps_pictures)
        });
        if picture.is_none() && object.is_none() {
            return;
        }
        let name = if object.is_some() {
            "w:object"
        } else {
            "w:pict"
        };
        part.page.open(name, &[]);
        if let Some(picture) = picture {
            write_picture(&picture, &settings, part);
        }
        if let Some((program, number)) = object {
            let id = self.object(number, part).unwrap_or_default();
            let about: [(&str, &dyn std::fmt::Display); 2] = [("ProgID", &program), ("r:id", &id)];
            part.page.leaf("o:OLEObject", &about);
        }
        part.page.close();
    }

    fn object(&mut self, number: u32, part: &mut Part) -> Option<String> {
        let name = format!("word/embeddings/object{number}.bin");
        if !self.made.files.contains_key(&name) {
            let storage = format!("_{number}");
            let path = ["ObjectPool", &storage, "Equation Native"];
            let native = self.container.stream(&path)?;
            self.made.files.insert(name.clone(), native);
        }
        Some(relate(&mut part.relations, "oleObject", &name, false))
    }

    fn drawing(&mut self, at: usize, part: &mut Part) {
        let Some(anchor) = self.anchors.get(&at) else {
            return;
        };
        let Some(shape) = self.shapes.get(&anchor.shape).copied() else {
            return;
        };
        let is_behind = u8::from(anchor.is_behind_the_text);
        part.page.open("w:pict", &[]);
        part.page.open("wp:anchor", &[("behindDoc", &is_behind)]);
        for shape in shape.shapes() {
            self.shape(shape, part);
        }
        part.page.close();
        part.page.close();
    }

    fn shape(&mut self, shape: Record<'a>, part: &mut Part) {
        let settings = ShapeSettings::of(shape);
        let number = settings.value(art::PICTURE).unwrap_or_default();
        let store = self.store.as_ref();
        let picture = store.and_then(|store| store.picture(number, self.streams.letters));
        let picture = picture.and_then(|picture| {
            let name = format!("word/media/picture{number}");
            self.made.picture(&name, picture, self.keeps_pictures)
        });
        if let Some(picture) = picture {
            write_picture(&picture, &settings, part);
        }
        let ornament = settings.text(ORNAMENTAL_TEXT);
        if !ornament.trim().is_empty() {
            part.page.leaf("v:textpath", &[("string", &ornament)]);
        }
        let text_box = settings.value(TEXT_BOX).unwrap_or_default();
        let (number, place_in_a_chain) = ((text_box >> 16) as usize, text_box & 0xFFFF);
        let text_box = number
            .checked_sub(1)
            .filter(|_| place_in_a_chain == 0)
            .and_then(|at| self.text_boxes.get_mut(at)?.take());
        if let Some(letters) = text_box {
            part.page.open("w:txbxContent", &[]);
            self.story(letters, part);
            part.page.close();
        }
    }
}

fn write_words(page: &mut Writer, name: &str, words: &str) {
    page.open(name, &[]);
    page.text(words);
    page.close();
}

fn write_picture(picture: &str, settings: &ShapeSettings<'_>, part: &mut Part) {
    let id = relate(&mut part.relations, "image", picture, false);
    let about = settings.text(art::DESCRIPTION);
    part.page.open("v:shape", &[("alt", &about)]);
    part.page.leaf("v:imagedata", &[("r:id", &id)]);
    part.page.close();
}

fn marks_of_whole_fields(letters: &[u16]) -> Vec<usize> {
    let mut whole = Vec::new();
    let mut open: Vec<Vec<usize>> = Vec::new();
    for (at, sign) in letters.iter().enumerate() {
        match sign {
            0x13 => open.push(vec![at]),
            0x14 => {
                if let Some(field) = open.last_mut().filter(|field| field.len() == 1) {
                    field.push(at);
                }
            }
            0x15 => {
                if let Some(field) = open.pop() {
                    whole.extend(field);
                    whole.push(at);
                }
            }
            _ => {}
        }
    }
    whole
}

fn shapes_of(drawings: &[u8]) -> HashMap<u32, Record<'_>> {
    const DRAWING: u16 = 0xF002;
    let mut shapes = HashMap::new();
    let mut records = Records(drawings);
    records.next();
    while let Some((_, drawing)) = records.0.split_first() {
        records = Records(drawing);
        let Some(drawing) = records.next().filter(|record| record.kind == DRAWING) else {
            break;
        };
        for shape in art::on_the_page(drawing) {
            let own = shape.shapes().first().copied();
            let atom = own.and_then(|own| own.child(SHAPE_ATOM));
            if let Some(number) = atom.and_then(|atom| word(atom.data, 0)) {
                shapes.insert(number, shape);
            }
        }
    }
    shapes
}

#[cfg(test)]
mod tests;
