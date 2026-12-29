use std::collections::HashMap;
use std::io::Read;
use std::ops::Range;
use std::rc::Rc;

use flate2::read::ZlibDecoder;
use oximd_core::Error;

use crate::extraction::office::art::{self, Record, Records, Settings, Store};
use crate::extraction::office::bytes::{half, halves, word};
use crate::extraction::office::compound::Container;
use crate::extraction::office::package::{Made, Relations, relate};
use crate::extraction::office::xml::Writer;
use crate::extraction::office::{CUT_OFF, OLDER, PROTECTED};

mod texts;

use texts::{Fonts, Styles, Text, numbered_paragraphs, texts};

const DOCUMENT: u16 = 0x03E8;
const DOCUMENT_ATOM: u16 = 0x03E9;
const SLIDE_ATOM: u16 = 0x03EF;
const ENVIRONMENT: u16 = 0x03F2;
const PERSIST_ATOM: u16 = 0x03F3;
const MAIN_MASTER: u16 = 0x03F8;
const SHOW_ATOM: u16 = 0x03F9;
const OBJECT_LIST: u16 = 0x0409;
const DRAWING_GROUP: u16 = 0x040B;
const DRAWING: u16 = 0x040C;
const FURNITURE_ATOM: u16 = 0x0420;
const LISTS: u16 = 0x07D0;
const OBJECT_REFERENCE: u16 = 0x0BC1;
const PLACEHOLDER: u16 = 0x0BC3;
const OUTLINE_REFERENCE: u16 = 0x0F9E;
const NUMBERED_ATOM: u16 = 0x0FAC;
const NUMBERED_OUTLINE: u16 = 0x0FAE;
const NUMBERED_OUTLINE_HEAD: u16 = 0x0FAF;
const WORDS: u16 = 0x0FBA;
const OBJECT_ATOM: u16 = 0x0FC3;
const EMBEDDED: u16 = 0x0FCC;
const LINK_ATOM: u16 = 0x0FD3;
const LINK: u16 = 0x0FD7;
const SLIDE_LIST: u16 = 0x0FF0;
const EDIT_ATOM: u16 = 0x0FF5;
const CURRENT_USER_ATOM: u16 = 0x0FF6;
const STORAGE: u16 = 0x1011;
const EXTENSIONS: u16 = 0x1388;
const EXTENSION: u16 = 0x138A;
const EXTENSION_DATA: u16 = 0x138B;
const PLACES_ATOM: u16 = 0x1772;

const ART_GROUP: u16 = 0xF000;
const ART: u16 = 0xF002;
const GROUP: u16 = 0xF003;
const SHAPE: u16 = 0xF004;
const GROUP_SIDES: u16 = 0xF009;
const SHAPE_ATOM: u16 = 0xF00A;
const TEXT_BOX: u16 = 0xF00D;
const PLACE_IN_A_GROUP: u16 = 0xF00F;
const PLACE: u16 = 0xF010;
const OF_THE_PROGRAM: u16 = 0xF011;

const ANCHOR: u16 = 0x0087;
const ORNAMENTAL_TEXT: u16 = 0x00C0;
const TABLE: u16 = 0x039F;

const MAIN: &str = "ppt/presentation.xml";
const EMU_OF_A_UNIT: f64 = 914_400.0 / 576.0;
const MOST_UNPACKED: u64 = 64 << 20;
const MOST_CELLS: usize = 100_000;
const MAX_DEPTH: usize = 32;

/// The parts that the present format would hold for a presentation from before 2007.
pub(in crate::extraction::office) fn unpacked(
    container: &Container<'_>,
    presentation: &[u8],
    keeps_pictures: bool,
) -> Result<(Made, &'static str), Error> {
    if half(presentation, 2).is_some_and(|kind| kind < DOCUMENT) {
        return Err(OLDER.into());
    }
    let user = container.stream(&["Current User"]).unwrap_or_default();
    let places = Places::read(presentation, &user)?;
    let document = places.record(places.document).ok_or(CUT_OFF)?;
    if document.kind != DOCUMENT {
        return Err(CUT_OFF.into());
    }
    let pictures = container.stream(&["Pictures"]).unwrap_or_default();
    let store = document
        .child(DRAWING_GROUP)
        .and_then(|group| group.child(ART_GROUP));
    let environment = document.child(ENVIRONMENT);
    let mut show = Show {
        fonts: environment.map(Fonts::read).unwrap_or_default(),
        usual: environment.map(|own| Rc::new(Styles::usual(own))),
        masters: listed(document, 1),
        notes: listed(document, 2),
        numbered: numbered_outlines(document),
        objects: objects(document),
        store: store.map(Store::of),
        pictures: &pictures,
        styles: HashMap::new(),
        made: Made::default(),
        places: &places,
        keeps_pictures,
    };
    show.write(document)?;
    Ok((show.made, MAIN))
}

/// Where the newest form of each large record stands.
struct Places<'b> {
    presentation: &'b [u8],
    places: HashMap<u32, u32>,
    document: u32,
}

impl<'b> Places<'b> {
    fn read(presentation: &'b [u8], user: &[u8]) -> Result<Self, Error> {
        const LOCKED: u32 = 0xF3D1_C4DF;
        const KEY: usize = 28;
        let user = Records(user).find(|record| record.kind == CURRENT_USER_ATOM);
        if user.and_then(|user| word(user.data, 4)) == Some(LOCKED) {
            return Err(PROTECTED.into());
        }
        let edit_at = |place: u32| {
            let mut records = Records(presentation.get(place as usize..)?);
            records.next().filter(|record| record.kind == EDIT_ATOM)
        };
        let named = user.and_then(|user| edit_at(word(user.data, 8)?));
        let last = || Records(presentation).filter(|record| record.kind == EDIT_ATOM);
        let mut edit = named.or_else(|| last().last());
        if edit
            .and_then(|edit| word(edit.data, KEY))
            .is_some_and(|key| key != 0)
        {
            return Err(PROTECTED.into());
        }
        let document = edit.and_then(|edit| word(edit.data, 16)).ok_or(CUT_OFF)?;
        let mut places = HashMap::new();
        let mut before = u32::MAX;
        while let Some(now) = edit {
            let list = word(now.data, 12).and_then(|at| presentation.get(at as usize..));
            let list = list.and_then(|list| Records(list).next());
            if let Some(list) = list.filter(|list| list.kind == PLACES_ATOM) {
                add_places(list.data, &mut places);
            }
            let earlier = word(now.data, 8).filter(|&at| at != 0 && at < before);
            before = earlier.unwrap_or_default();
            edit = earlier.and_then(edit_at);
        }
        Ok(Self {
            presentation,
            places,
            document,
        })
    }

    fn record(&self, number: u32) -> Option<Record<'b>> {
        let place = *self.places.get(&number)? as usize;
        Records(self.presentation.get(place..)?).next()
    }
}

fn add_places(list: &[u8], places: &mut HashMap<u32, u32>) {
    const NUMBER: u32 = 0xF_FFFF;
    let mut at = 0;
    while let Some(head) = word(list, at) {
        at += 4;
        for number in head & NUMBER..(head & NUMBER) + (head >> 20) {
            let Some(place) = word(list, at) else {
                return;
            };
            places.entry(number).or_insert(place);
            at += 4;
        }
    }
}

struct Listed<'b> {
    place: u32,
    name: u32,
    texts: Vec<Text<'b>>,
}

fn listed<'b>(document: Record<'b>, kind: u16) -> Vec<Listed<'b>> {
    let is_it = |record: &Record<'_>| record.kind == SLIDE_LIST && record.instance == kind;
    let Some(list) = document.children().find(is_it) else {
        return Vec::new();
    };
    let records: Vec<Record<'b>> = list.children().collect();
    let first = |record: &Record<'_>| record.kind == PERSIST_ATOM;
    let slides = records.chunk_by(|_, next| !first(next));
    slides
        .filter_map(|records| {
            let (head, rest) = records.split_first().filter(|(head, _)| first(head))?;
            Some(Listed {
                place: word(head.data, 0)?,
                name: word(head.data, 12)?,
                texts: texts(rest.iter().copied()),
            })
        })
        .collect()
}

fn extensions<'b>(record: Record<'b>) -> impl Iterator<Item = Record<'b>> {
    record
        .children()
        .filter(|record| record.kind == EXTENSIONS)
        .flat_map(Record::children)
        .filter(|record| record.kind == EXTENSION)
        .filter_map(|record| record.child(EXTENSION_DATA))
        .flat_map(|record| Records(record.data))
}

type Numbered = HashMap<(u32, u32), Vec<texts::Count>>;

fn numbered_outlines(document: Record<'_>) -> Numbered {
    let mut numbered = Numbered::new();
    let Some(lists) = document.child(LISTS) else {
        return numbered;
    };
    for outline in extensions(lists).filter(|record| record.kind == NUMBERED_OUTLINE) {
        let mut text = None;
        for record in outline.children() {
            match record.kind {
                NUMBERED_OUTLINE_HEAD => text = word(record.data, 0).zip(word(record.data, 4)),
                NUMBERED_ATOM => {
                    if let Some(text) = text.take() {
                        let counts = numbered_paragraphs(record.data);
                        numbered.entry(text).or_insert(counts);
                    }
                }
                _ => {}
            }
        }
    }
    numbered
}

enum Object {
    Link(String),
    Embedded { program: String, place: u32 },
}

fn objects(document: Record<'_>) -> HashMap<u32, Object> {
    const TARGET: u16 = 1;
    const PROGRAM: u16 = 2;
    let object = |record: Record<'_>| {
        let words = |instance: u16| {
            let is_it = |inner: &Record<'_>| inner.kind == WORDS && inner.instance == instance;
            let units: Vec<u16> = halves(record.children().find(is_it)?.data).collect();
            Some(String::from_utf16_lossy(&units))
        };
        match record.kind {
            LINK => Some((
                word(record.child(LINK_ATOM)?.data, 0)?,
                Object::Link(words(TARGET)?),
            )),
            EMBEDDED => {
                let atom = record.child(OBJECT_ATOM)?;
                let object = Object::Embedded {
                    program: words(PROGRAM)?,
                    place: word(atom.data, 16)?,
                };
                Some((word(atom.data, 8)?, object))
            }
            _ => None,
        }
    };
    let list = document.child(OBJECT_LIST);
    let list = list.into_iter().flat_map(Record::children);
    list.filter_map(object).collect()
}

struct Show<'a, 'b> {
    places: &'a Places<'b>,
    fonts: Fonts,
    usual: Option<Rc<Styles>>,
    masters: Vec<Listed<'b>>,
    notes: Vec<Listed<'b>>,
    numbered: Numbered,
    objects: HashMap<u32, Object>,
    store: Option<Store<'b>>,
    pictures: &'a [u8],
    styles: HashMap<u32, Rc<Styles>>,
    made: Made,
    keeps_pictures: bool,
}

struct Sheet<'s, 'b> {
    page: Writer,
    relations: Relations,
    styles: Rc<Styles>,
    listed: Option<&'s Listed<'b>>,
}

impl Sheet<'_, '_> {
    fn relate(&mut self, kind: &str, target: &str, is_external: bool) -> String {
        relate(&mut self.relations, kind, target, is_external)
    }
}

struct Sides {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Sides {
    fn of(shape: Record<'_>) -> Option<Self> {
        let long = |data: &[u8], at: usize| Some(word(data, 4 * at)?.cast_signed());
        if let Some(place) = shape.child(PLACE_IN_A_GROUP) {
            return Self::from(|at| long(place.data, at), [0, 1, 2, 3]);
        }
        let place = shape.child(PLACE)?.data;
        let short = |at: usize| Some(i32::from(half(place, 2 * at)?.cast_signed()));
        if place.len() < 16 {
            return Self::from(short, [1, 0, 2, 3]);
        }
        Self::from(|at| long(place, at), [1, 0, 2, 3])
    }

    fn from(side: impl Fn(usize) -> Option<i32>, places: [usize; 4]) -> Option<Self> {
        let [left, top, right, bottom] = places.map(side);
        Some(Self {
            left: left?,
            top: top?,
            right: right?,
            bottom: bottom?,
        })
    }

    fn write(&self, page: &mut Writer, names: [&str; 2]) {
        let emu = |units: i32| f64::from(units) * EMU_OF_A_UNIT;
        let (width, height) = (
            f64::from(self.right) - f64::from(self.left),
            f64::from(self.bottom) - f64::from(self.top),
        );
        page.leaf(names[0], &[("x", &emu(self.left)), ("y", &emu(self.top))]);
        page.leaf(
            names[1],
            &[
                ("cx", &(width * EMU_OF_A_UNIT)),
                ("cy", &(height * EMU_OF_A_UNIT)),
            ],
        );
    }
}

impl<'b> Show<'_, 'b> {
    fn write(&mut self, document: Record<'b>) -> Result<(), Error> {
        let mut page = Writer::default();
        page.open("p:presentation", &[]);
        let size = document.child(DOCUMENT_ATOM).map(|atom| atom.data);
        let side = |at: usize| Some(f64::from(word(size?, at)?) * EMU_OF_A_UNIT);
        if let (Some(width), Some(height)) = (side(0), side(4)) {
            page.leaf("p:sldSz", &[("cx", &width), ("cy", &height)]);
        }
        page.open("p:sldIdLst", &[]);
        let mut relations = Relations::new();
        for (at, listed) in listed(document, 0).iter().enumerate() {
            let part = format!("ppt/slides/slide{}.xml", at + 1);
            let id = relate(&mut relations, "slide", &part, false);
            page.leaf("p:sldId", &[("r:id", &id)]);
            if let Some(slide) = self.places.record(listed.place) {
                self.slide(slide, listed, &part)?;
            }
        }
        self.made
            .trees
            .insert(MAIN.to_owned(), Rc::new(page.finished()?));
        self.made.relations.insert(MAIN.to_owned(), relations);
        Ok(())
    }

    fn slide(&mut self, slide: Record<'b>, listed: &Listed<'b>, part: &str) -> Result<(), Error> {
        const IS_HIDDEN: u16 = 4;
        const TITLE_SLIDE: u32 = 0;
        const TITLE_LAYOUT: &str = "ppt/slideLayouts/title.xml";
        let atom = slide
            .child(SLIDE_ATOM)
            .map(|atom| atom.data)
            .unwrap_or_default();
        let show = slide.child(SHOW_ATOM).and_then(|atom| half(atom.data, 10));
        let is_hidden = show.is_some_and(|settings| settings & IS_HIDDEN != 0);
        let mut sheet = Sheet {
            page: Writer::default(),
            relations: Relations::new(),
            styles: self.styles_of(word(atom, 12).unwrap_or_default(), 0),
            listed: Some(listed),
        };
        let shown = u8::from(!is_hidden);
        sheet.page.open("p:sld", &[("show", &shown)]);
        if word(atom, 0) == Some(TITLE_SLIDE) {
            sheet.relate("slideLayout", TITLE_LAYOUT, false);
            if !self.made.trees.contains_key(TITLE_LAYOUT) {
                let mut layout = Writer::default();
                layout.leaf("p:sldLayout", &[("type", &"title")]);
                let layout = Rc::new(layout.finished()?);
                self.made.trees.insert(TITLE_LAYOUT.to_owned(), layout);
            }
        }
        let notes = word(atom, 16).filter(|&notes| notes != 0);
        let notes = self.notes.iter().find(|listed| Some(listed.name) == notes);
        if let Some(notes) = notes.and_then(|listed| self.places.record(listed.place)) {
            let part = part.replace("slide", "note");
            sheet.relate("notesSlide", &part, false);
            self.notes_page(notes, part)?;
        }
        self.shapes(slide, &mut sheet);
        self.finish(sheet, part.to_owned())
    }

    fn notes_page(&mut self, notes: Record<'b>, part: String) -> Result<(), Error> {
        let mut sheet = Sheet {
            page: Writer::default(),
            relations: Relations::new(),
            styles: Rc::default(),
            listed: None,
        };
        sheet.page.open("p:notes", &[]);
        self.shapes(notes, &mut sheet);
        self.finish(sheet, part)
    }

    fn finish(&mut self, sheet: Sheet<'_, '_>, part: String) -> Result<(), Error> {
        let page = Rc::new(sheet.page.finished()?);
        self.made.trees.insert(part.clone(), page);
        self.made.relations.insert(part, sheet.relations);
        Ok(())
    }

    /// The master of the slides that open a part tells its looks only in its own boxes.
    fn styles_of(&mut self, master: u32, depth: usize) -> Rc<Styles> {
        if let Some(styles) = self.styles.get(&master) {
            return Rc::clone(styles);
        }
        let usual = self.usual.clone().unwrap_or_default();
        let listed = self.masters.iter().find(|listed| listed.name == master);
        let record = listed.and_then(|listed| self.places.record(listed.place));
        let styles = match record {
            Some(record) if record.kind == MAIN_MASTER => {
                Rc::new(Styles::of_a_master(record, &usual))
            }
            Some(record) if depth < MAX_DEPTH => {
                let atom = record.child(SLIDE_ATOM);
                let above = atom.and_then(|atom| word(atom.data, 12));
                self.styles_of(above.unwrap_or_default(), depth + 1)
            }
            _ => usual,
        };
        self.styles.insert(master, Rc::clone(&styles));
        styles
    }

    fn shapes(&mut self, slide: Record<'b>, sheet: &mut Sheet<'_, 'b>) {
        sheet.page.open("p:cSld", &[]);
        sheet.page.open("p:spTree", &[]);
        for shape in drawn_on(slide) {
            self.shape(shape, sheet, 0);
        }
        sheet.page.close();
        sheet.page.close();
    }

    fn shape(&mut self, shape: Record<'b>, sheet: &mut Sheet<'_, 'b>, depth: usize) {
        match shape.kind {
            GROUP if depth < MAX_DEPTH => self.group(shape, sheet, depth),
            SHAPE => self.single(shape, sheet),
            _ => {}
        }
    }

    fn group(&mut self, group: Record<'b>, sheet: &mut Sheet<'_, 'b>, depth: usize) {
        const IS_A_TABLE: u32 = 3;
        let mut inner = group.children();
        let Some(own) = inner.next() else {
            return;
        };
        let settings = Settings::of(own);
        let is_a_table = settings
            .value(TABLE)
            .is_some_and(|table| table & IS_A_TABLE != 0);
        if is_a_table && self.table(group, own, &settings, sheet).is_some() {
            return;
        }
        sheet.page.open("p:grpSp", &[]);
        about(&mut sheet.page, "p:nvGrpSpPr", &settings, None);
        sheet.page.open("p:grpSpPr", &[]);
        sheet.page.open("a:xfrm", &[]);
        if let Some(place) = Sides::of(own) {
            place.write(&mut sheet.page, ["a:off", "a:ext"]);
        }
        let sides = own.child(GROUP_SIDES).and_then(|sides| {
            let side = |at: usize| Some(word(sides.data, 4 * at)?.cast_signed());
            Sides::from(side, [0, 1, 2, 3])
        });
        if let Some(sides) = sides {
            sides.write(&mut sheet.page, ["a:chOff", "a:chExt"]);
        }
        sheet.page.close();
        sheet.page.close();
        for shape in inner {
            self.shape(shape, sheet, depth + 1);
        }
        sheet.page.close();
    }

    /// A table is a group of boxes: where they begin tells its rows and columns.
    fn table(
        &mut self,
        group: Record<'b>,
        own: Record<'b>,
        settings: &Settings<'_>,
        sheet: &mut Sheet<'_, 'b>,
    ) -> Option<()> {
        let boxes = group.children().skip(1).filter(|shape| shape.kind == SHAPE);
        let cells: Vec<(Sides, Record<'b>)> = boxes
            .filter_map(|shape| Some((Sides::of(shape)?, shape.child(TEXT_BOX)?)))
            .collect();
        let sorted = |side: fn(&Sides) -> i32| {
            let mut places: Vec<i32> = cells.iter().map(|(sides, _)| side(sides)).collect();
            places.sort_unstable();
            places.dedup();
            places
        };
        let (rows, columns) = (sorted(|sides| sides.top), sorted(|sides| sides.left));
        if cells.is_empty() || rows.len() * columns.len() > MOST_CELLS {
            return None;
        }
        let by_place: HashMap<(i32, i32), Record<'b>> = cells
            .iter()
            .map(|(sides, text)| ((sides.top, sides.left), *text))
            .collect();
        sheet.page.open("p:graphicFrame", &[]);
        about(&mut sheet.page, "p:nvGraphicFramePr", settings, None);
        write_place(&mut sheet.page, "p:xfrm", Sides::of(own));
        for name in ["a:graphic", "a:graphicData", "a:tbl"] {
            sheet.page.open(name, &[]);
        }
        for top in rows {
            sheet.page.open("a:tr", &[]);
            for &left in &columns {
                sheet.page.open("a:tc", &[]);
                if let Some(text) = by_place.get(&(top, left)) {
                    self.text_box(*text, None, "a:txBody", None, sheet);
                }
                sheet.page.close();
            }
            sheet.page.close();
        }
        for _ in 0..4 {
            sheet.page.close();
        }
        Some(())
    }

    fn single(&mut self, shape: Record<'b>, sheet: &mut Sheet<'_, 'b>) {
        const IS_DELETED: u32 = 8;
        const IS_BACKGROUND: u32 = 0x400;
        let atom = shape.child(SHAPE_ATOM).and_then(|atom| word(atom.data, 4));
        if atom.is_some_and(|flags| flags & (IS_DELETED | IS_BACKGROUND) != 0) {
            return;
        }
        let settings = Settings::of(shape);
        let own = shape.child(OF_THE_PROGRAM);
        let role = own.and_then(role);
        let object = own.and_then(|own| own.child(OBJECT_REFERENCE));
        let object = object.and_then(|object| self.objects.get(&word(object.data, 0)?));
        let picture = settings.value(art::PICTURE);
        if let Some(Object::Embedded { program, place }) = object
            && program.starts_with("Equation")
        {
            let (program, place) = (program.clone(), *place);
            sheet.page.open("p:graphicFrame", &[]);
            about(&mut sheet.page, "p:nvGraphicFramePr", &settings, None);
            write_place(&mut sheet.page, "p:xfrm", Sides::of(shape));
            sheet.page.open("a:graphic", &[]);
            sheet.page.open("a:graphicData", &[]);
            let id = self.object(place, sheet).unwrap_or_default();
            sheet
                .page
                .open("p:oleObj", &[("progId", &program), ("r:id", &id)]);
            self.picture(picture, sheet);
            for _ in 0..4 {
                sheet.page.close();
            }
            return;
        }
        if picture.is_some_and(|number| number != 0) {
            sheet.page.open("p:pic", &[]);
            about(&mut sheet.page, "p:nvPicPr", &settings, None);
            self.picture(picture, sheet);
            write_place(&mut sheet.page, "p:spPr", Sides::of(shape));
            sheet.page.close();
        }
        let ornament = settings.text(ORNAMENTAL_TEXT);
        let text = shape.child(TEXT_BOX);
        if text.is_none() && ornament.trim().is_empty() {
            return;
        }
        sheet.page.open("p:sp", &[]);
        about(&mut sheet.page, "p:nvSpPr", &settings, role);
        write_place(&mut sheet.page, "p:spPr", Sides::of(shape));
        match text {
            Some(text) => self.text_box(text, own, "p:txBody", settings.value(ANCHOR), sheet),
            None => {
                let text = Text::plain(&ornament);
                self.body(&text, &[], "p:txBody", None, sheet);
            }
        }
        sheet.page.close();
    }

    fn picture(&mut self, number: Option<u32>, sheet: &mut Sheet<'_, 'b>) {
        let picture = number.zip(self.store.as_ref()).and_then(|(number, store)| {
            let picture = store.picture(number, self.pictures)?;
            let name = format!("ppt/media/picture{number}");
            self.made.picture(&name, picture, self.keeps_pictures)
        });
        let Some(part) = picture else {
            return;
        };
        let id = sheet.relate("image", &part, false);
        sheet.page.open("p:blipFill", &[]);
        sheet.page.leaf("a:blip", &[("r:embed", &id)]);
        sheet.page.close();
    }

    fn object(&mut self, place: u32, sheet: &mut Sheet<'_, 'b>) -> Option<String> {
        const PACKED: u16 = 1;
        const SIZE: usize = 4;
        let part = format!("ppt/embeddings/object{place}.bin");
        if !self.made.files.contains_key(&part) {
            let record = self
                .places
                .record(place)
                .filter(|record| record.kind == STORAGE)?;
            let mut bytes = Vec::new();
            if record.instance == PACKED {
                let packed = ZlibDecoder::new(record.data.get(SIZE..)?);
                packed.take(MOST_UNPACKED).read_to_end(&mut bytes).ok()?;
            } else {
                bytes.extend(record.data);
            }
            self.made.files.insert(part.clone(), bytes);
        }
        Some(sheet.relate("oleObject", &part, false))
    }

    /// The text of a placeholder may stand in the list of the slides, and the box names its place.
    fn text_box(
        &mut self,
        text_box: Record<'b>,
        own: Option<Record<'b>>,
        name: &str,
        anchor: Option<u32>,
        sheet: &mut Sheet<'_, 'b>,
    ) {
        let outline = text_box.child(OUTLINE_REFERENCE);
        let outline = outline.and_then(|atom| word(atom.data, 0));
        let listed = sheet.listed.zip(outline);
        if let Some((listed, at)) = listed
            && let Some(text) = listed.texts.get(at as usize)
        {
            let numbered = self.numbered.get(&(listed.name, text.kind));
            let numbered = numbered.cloned().unwrap_or_default();
            self.body(text, &numbered, name, anchor, sheet);
            return;
        }
        let numbered = own.and_then(|own| {
            let mut records = extensions(own);
            records.find(|record| record.kind == NUMBERED_ATOM)
        });
        let numbered = numbered.map(|record| numbered_paragraphs(record.data));
        for text in texts(text_box.children()).iter().take(1) {
            self.body(
                text,
                numbered.as_deref().unwrap_or_default(),
                name,
                anchor,
                sheet,
            );
        }
    }

    fn body(
        &mut self,
        text: &Text<'b>,
        numbered: &[texts::Count],
        name: &str,
        anchor: Option<u32>,
        sheet: &mut Sheet<'_, 'b>,
    ) {
        sheet.page.open(name, &[]);
        let anchor = match anchor {
            Some(1 | 4) => "ctr",
            Some(2 | 5 | 7 | 9) => "b",
            _ => "t",
        };
        sheet.page.leaf("a:bodyPr", &[("anchor", &anchor)]);
        let styles = Rc::clone(&sheet.styles);
        let mut links = Vec::new();
        for (range, number) in &text.links {
            if let Some(Object::Link(target)) = self.objects.get(number) {
                links.push((range.clone(), sheet.relate("hyperlink", target, true)));
            }
        }
        links.sort_by_key(|(range, _): &(Range<usize>, String)| range.start);
        text.write(&styles, &self.fonts, numbered, &links, &mut sheet.page);
        sheet.page.close();
    }
}

fn drawn_on(slide: Record<'_>) -> impl Iterator<Item = Record<'_>> {
    let drawing = slide.child(DRAWING).and_then(|drawing| drawing.child(ART));
    drawing.into_iter().flat_map(art::on_the_page)
}

fn write_place(page: &mut Writer, name: &str, place: Option<Sides>) {
    page.open(name, &[]);
    let is_inner = name != "p:xfrm";
    if is_inner {
        page.open("a:xfrm", &[]);
    }
    if let Some(place) = place {
        place.write(page, ["a:off", "a:ext"]);
    }
    if is_inner {
        page.close();
    }
    page.close();
}

fn about(page: &mut Writer, name: &str, settings: &Settings<'_>, role: Option<&str>) {
    page.open(name, &[]);
    let hidden = u8::from(settings.is_hidden());
    let description = settings.text(art::DESCRIPTION);
    page.leaf("p:cNvPr", &[("hidden", &hidden), ("descr", &description)]);
    if let Some(role) = role {
        page.open("p:nvPr", &[]);
        page.leaf("p:ph", &[("type", &role)]);
        page.close();
    }
    page.close();
}

/// What a shape is for, by the number that the program gives to each kind of placeholder.
fn role(own: Record<'_>) -> Option<&'static str> {
    let atom = own.child(PLACEHOLDER);
    let kind = atom.and_then(|atom| atom.data.get(4)).copied();
    let furniture = || own.child(FURNITURE_ATOM)?.data.first().copied();
    Some(match kind.filter(|&kind| kind != 0).or_else(furniture)? {
        1 | 13 | 17 => "title",
        3 | 15 => "ctrTitle",
        4 | 16 => "subTitle",
        2 | 6 | 12 | 14 | 18 => "body",
        7 => "dt",
        8 => "sldNum",
        9 => "ftr",
        10 => "hdr",
        5 | 11 => "sldImg",
        _ => "obj",
    })
}

#[cfg(test)]
mod tests;
