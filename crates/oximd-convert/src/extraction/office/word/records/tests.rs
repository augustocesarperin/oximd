use encoding_rs::WINDOWS_1252;

use super::*;
use crate::extraction::MarkupDocument;
use crate::extraction::office::art::tests::{holder, record, settings};
use crate::extraction::office::compound::tests::container;
use crate::extraction::office::equation::tests::{line, native, sign};
use crate::extraction::office::extract_office;
use crate::extraction::office::package::tests::OnDisk;

const TEXT: usize = 1024;
const PAGE: usize = 512;

const BOLD: u16 = 0x0835;
const ITALIC: u16 = 0x0836;
const STRUCK: u16 = 0x0837;
const HIDDEN: u16 = 0x083C;
const DELETED: u16 = 0x0800;
const IS_DATA: u16 = 0x0806;
const IS_AN_OBJECT: u16 = 0x080A;
const IS_A_SIGN: u16 = 0x0855;
const SCRIPT: u16 = 0x2A48;
const FONT: u16 = 0x4A4F;
const LETTER_OF_A_FONT: u16 = 0x6A09;
const STYLE_OF_LETTERS: u16 = 0x4A30;
const PLACE: u16 = 0x6A03;
const LEVEL: u16 = 0x260A;
const LIST: u16 = 0x460B;
const IS_IN_A_TABLE: u16 = 0x2416;
const ENDS_A_ROW: u16 = 0x2417;
const DEPTH: u16 = 0x6649;
const ENDS_AN_INNER_CELL: u16 = 0x244B;
const ENDS_AN_INNER_ROW: u16 = 0x244C;
const ROW: u16 = 0xD608;
const ROW_AMONG_THE_DATA: u16 = 0x646B;

const NOTES: usize = 1;
const BOXES: usize = 6;

fn set(code: u16, value: &[u8]) -> Vec<u8> {
    [&code.to_le_bytes(), value].concat()
}

fn on(code: u16) -> Vec<u8> {
    set(code, &[1])
}

fn halves_of(numbers: &[usize]) -> Vec<u8> {
    let numbers = numbers.iter().map(|&number| number as u16);
    numbers.flat_map(u16::to_le_bytes).collect()
}

fn words(numbers: &[usize]) -> Vec<u8> {
    let numbers = numbers.iter().map(|&number| number as u32);
    numbers.flat_map(u32::to_le_bytes).collect()
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn length_of(text: &str) -> usize {
    text.encode_utf16().count()
}

fn placed_records(places: &[usize], records: &[Vec<u8>]) -> Vec<u8> {
    [words(places), records.concat()].concat()
}

#[derive(Default)]
struct Run {
    letters: String,
    looks: Vec<u8>,
    is_narrow: bool,
    added: u16,
}

/// A document as the program stored it before 2007. Each look stands on a page of its own.
#[derive(Default)]
struct Old {
    runs: Vec<Run>,
    paragraphs: Vec<(usize, Vec<u8>)>,
    fields: Vec<(usize, Vec<u8>)>,
    lengths: [usize; 7],
    parts: Vec<(usize, Vec<u8>, Vec<u8>)>,
    settings_of_pieces: Vec<Vec<u8>>,
    data: Vec<u8>,
    objects: Vec<(String, Vec<u8>)>,
}

impl Old {
    fn length(&self) -> usize {
        self.runs.iter().map(|run| length_of(&run.letters)).sum()
    }

    fn run(&mut self, letters: &str, looks: &[Vec<u8>]) {
        self.runs.push(Run {
            letters: letters.to_owned(),
            looks: looks.concat(),
            ..Run::default()
        });
    }

    fn sign(&mut self, sign: char, looks: &[Vec<u8>]) -> usize {
        let at = self.length();
        self.run(&sign.to_string(), &[&[on(IS_A_SIGN)], looks].concat());
        at
    }

    fn end(&mut self, mark: char, style: usize, looks: &[Vec<u8>]) {
        self.run(&mark.to_string(), &[]);
        let look = [halves_of(&[style]), looks.concat()].concat();
        self.paragraphs.push((self.runs.len(), look));
    }

    fn p(&mut self, style: usize, text: &str, looks: &[Vec<u8>]) {
        self.run(text, &[]);
        self.end('\r', style, looks);
    }

    fn mark(&mut self, sign: char, kind: u8, looks: &[Vec<u8>]) {
        let at = self.sign(sign, looks);
        self.fields.push((at, vec![sign as u8, kind]));
    }

    fn field(&mut self, kind: u8, code: &str, result: &str) {
        self.mark('\u{13}', kind, &[]);
        self.run(code, &[]);
        self.mark('\u{14}', 0xFF, &[]);
        self.run(result, &[]);
        self.mark('\u{15}', 0x80, &[]);
    }

    fn cell(&mut self, text: &str) {
        self.run(text, &[]);
        self.end('\u{7}', 0, &[on(IS_IN_A_TABLE)]);
    }

    fn row(&mut self, row: Vec<u8>) {
        self.end('\u{7}', 0, &[on(IS_IN_A_TABLE), on(ENDS_A_ROW), row]);
    }

    /// The text comes first, then the notes and at last the boxes.
    fn close(&mut self, part: usize) {
        let before: usize = self.lengths.iter().sum();
        self.lengths[part] = self.length() - before;
    }

    fn part(&mut self, number: usize, part: Vec<u8>) {
        self.parts.push((number, part, Vec::new()));
    }

    fn block(&mut self, kind: usize, content: &[u8]) -> Vec<u8> {
        const HEAD: usize = 68;
        let place = self.data.len();
        let mut head = [words(&[HEAD + content.len()]), halves_of(&[HEAD, kind])].concat();
        head.resize(HEAD, 0);
        self.data.extend(head);
        self.data.extend(content);
        set(PLACE, &words(&[place]))
    }

    fn streams(&self) -> (Vec<u8>, Vec<u8>) {
        let mut stream = vec![0; TEXT];
        stream[..4].copy_from_slice(&halves_of(&[0xA5EC, 0xC1]));
        stream[10..12].copy_from_slice(&halves_of(&[0x200]));
        stream[0x4C..0x68].copy_from_slice(&words(&self.lengths));
        let mut places = Vec::new();
        for run in &self.runs {
            let start = stream.len();
            if run.is_narrow {
                stream.extend(WINDOWS_1252.encode(&run.letters).0.iter());
            } else {
                stream.extend(utf16(&run.letters));
            }
            places.push(start..stream.len());
        }
        let looks = self.runs.iter().map(|run| {
            let length = run.looks.len() as u8;
            [&[length], run.looks.as_slice()].concat()
        });
        let looks: Vec<_> = places.iter().cloned().zip(looks).collect();
        let letter_looks = pages_of(&mut stream, &looks);
        let mut first = 0;
        let looks = self.paragraphs.iter().map(|(end, look)| {
            let place = places[first].start..places[end - 1].end;
            first = *end;
            let halves = look.len().div_ceil(2) as u8;
            let head: &[u8] = if look.len() % 2 == 0 {
                &[0, halves]
            } else {
                &[halves]
            };
            (place, [head, look].concat())
        });
        let looks: Vec<_> = looks.collect();
        let paragraph_looks = pages_of(&mut stream, &looks);

        let end = [self.length()];
        let marks: Vec<usize> = self.fields.iter().map(|(at, _)| *at).chain(end).collect();
        let kinds: Vec<Vec<u8>> = self.fields.iter().map(|(_, kind)| kind.clone()).collect();
        let own = [
            (12, letter_looks, Vec::new()),
            (13, paragraph_looks, Vec::new()),
            (16, placed_records(&marks, &kinds), Vec::new()),
            (33, self.pieces(&places), Vec::new()),
        ];
        let mut table = vec![0; 4];
        for (number, part, rest) in self.parts.iter().chain(&own) {
            let head = 0x9A + 8 * number;
            stream[head..head + 8].copy_from_slice(&words(&[table.len(), part.len()]));
            table.extend(part);
            table.extend(rest);
        }
        (stream, table)
    }

    fn pieces(&self, places: &[Range<usize>]) -> Vec<u8> {
        let runs: Vec<(&Run, &Range<usize>)> = self.runs.iter().zip(places).collect();
        let is_alike = |a: &Run, b: &Run| a.is_narrow == b.is_narrow && a.added == b.added;
        let mut starts = vec![0];
        let mut records = Vec::new();
        for piece in runs.chunk_by(|(a, _), (b, _)| is_alike(a, b)) {
            let (run, place) = piece[0];
            let place = if run.is_narrow {
                (2 * place.start) | (1 << 30)
            } else {
                place.start
            };
            let added = run.added.to_le_bytes().to_vec();
            records.push([vec![0; 2], words(&[place]), added].concat());
            let length: usize = piece.iter().map(|(run, _)| length_of(&run.letters)).sum();
            starts.push(starts[starts.len() - 1] + length);
        }
        let list = placed_records(&starts, &records);
        let mut pieces = Vec::new();
        for settings in &self.settings_of_pieces {
            pieces.push(1);
            pieces.extend(halves_of(&[settings.len()]));
            pieces.extend(settings);
        }
        pieces.push(2);
        pieces.extend(words(&[list.len()]));
        pieces.extend(list);
        pieces
    }

    fn converted(&self) -> Result<MarkupDocument, Error> {
        let (stream, table) = self.streams();
        self.converted_with(&stream, &table)
    }

    fn converted_with(&self, stream: &[u8], table: &[u8]) -> Result<MarkupDocument, Error> {
        let mut streams = vec![
            ("WordDocument", stream),
            ("1Table", table),
            ("Data", &self.data),
        ];
        let objects = self.objects.iter();
        streams.extend(objects.map(|(path, bytes)| (path.as_str(), bytes.as_slice())));
        let file = OnDisk::new("old.doc", &container(&streams));
        extract_office(&file.path(), &file.beside("old.md"), true)
    }

    fn markdown(&self) -> String {
        self.converted().unwrap().markdown(false, false)
    }
}

fn pages_of(stream: &mut Vec<u8>, looks: &[(Range<usize>, Vec<u8>)]) -> Vec<u8> {
    const LOOK: usize = 128;
    let mut places = Vec::new();
    let mut pages = Vec::new();
    for (place, look) in looks {
        let mut page = vec![0; PAGE];
        page[..8].copy_from_slice(&words(&[place.start, place.end]));
        page[8] = (LOOK / 2) as u8;
        page[LOOK..LOOK + look.len()].copy_from_slice(look);
        page[PAGE - 1] = 1;
        stream.resize(stream.len().next_multiple_of(PAGE), 0);
        places.push(place.start);
        pages.push(stream.len() / PAGE);
        stream.extend(page);
    }
    places.extend(looks.last().map(|(place, _)| place.end));
    [words(&places), words(&pages)].concat()
}

const OF_PARAGRAPHS: usize = 1;
const OF_LETTERS: usize = 2;

fn style(number: usize, kind: usize, name: &str, base: usize, looks: &[Vec<u8>]) -> Vec<u8> {
    let looks = looks.concat();
    let mut own = halves_of(&[number, kind | base << 4, 0, 0, 0, length_of(name)]);
    own.extend(utf16(name));
    own.extend([0; 2]);
    if kind == OF_PARAGRAPHS {
        own.extend(halves_of(&[2, 0]));
    }
    own.extend(halves_of(&[looks.len()]));
    own.extend(&looks);
    own.resize(own.len().next_multiple_of(2), 0);
    [halves_of(&[own.len()]), own].concat()
}

fn styles() -> Vec<u8> {
    const NONE: usize = 0xFFF;
    let styles = [
        style(0, OF_PARAGRAPHS, "Standard", NONE, &[]),
        halves_of(&[0]),
        style(1, OF_PARAGRAPHS, "Titre 1", 0, &[on(BOLD)]),
        style(4094, OF_LETTERS, "Fett", NONE, &[on(BOLD)]),
    ];
    let head = halves_of(&[18, styles.len(), 10, 0, 0, 0, 0, 0, 0, 0]);
    [head, styles.concat()].concat()
}

fn fonts() -> Vec<u8> {
    let fonts = ["Times New Roman", "Courier New", "Symbol"].map(|name| {
        let mut font = vec![0; 40];
        font.extend(utf16(name));
        font.extend([0; 2]);
        font[0] = font.len() as u8 - 1;
        font
    });
    [halves_of(&[fonts.len(), 0]), fonts.concat()].concat()
}

fn row(edges: &[usize], cells: &[usize]) -> Vec<u8> {
    let mut row = vec![cells.len() as u8];
    row.extend(halves_of(edges));
    for flags in cells {
        row.extend(halves_of(&[*flags]));
        row.extend([0; 18]);
    }
    set(ROW, &[halves_of(&[row.len() + 1]), row].concat())
}

fn report() -> Old {
    const NUMBERED: u8 = 0;
    const LETTERED: u8 = 4;
    const BULLET: u8 = 23;
    const STARTS_ANEW: usize = 1 << 4;
    let level = |format: u8, text: &str| {
        let mut level = words(&[1]);
        level.push(format);
        level.resize(28, 0);
        level.extend(halves_of(&[length_of(text)]));
        level.extend(utf16(text));
        level
    };
    let list = |name: usize, is_simple: u8| {
        let styles = halves_of(&[0xFFF; 9]);
        [words(&[name, 0]), styles, vec![is_simple, 0]].concat()
    };
    let listed_as = |name: usize, changes: u8| {
        let mut own = words(&[name, 0, 0]);
        own.extend([changes, 0, 0, 0]);
        own
    };
    let mut old = Old::default();
    old.part(letters::STYLES, styles());
    old.part(letters::FONTS, fonts());
    let levels = [
        level(NUMBERED, "\0."),
        level(LETTERED, "\u{1})"),
        level(NUMBERED, "").repeat(7),
        level(BULLET, "•"),
    ];
    let lists = [halves_of(&[2]), list(7, 0), list(8, 1)].concat();
    old.parts.push((letters::LISTS, lists, levels.concat()));
    let uses = [
        words(&[3]),
        listed_as(7, 0),
        listed_as(8, 0),
        listed_as(7, 1),
        words(&[0, 0, 0, 5, STARTS_ANEW]),
    ];
    old.part(letters::LIST_USES, uses.concat());

    old.p(2, "Purpose", &[]);
    old.run("A ", &[]);
    let strong = set(STYLE_OF_LETTERS, &[3, 0]);
    let turned_around = set(BOLD, &[0x81]);
    old.run("strong", std::slice::from_ref(&strong));
    old.run(" but", &[strong, turned_around.clone()]);
    old.run(" not ", &[]);
    old.run("too bold", &[turned_around]);
    old.run(" and ", &[]);
    old.run("leaning", &[on(ITALIC)]);
    old.run(" word, ", &[]);
    old.run("gone", &[on(STRUCK)]);
    old.run(" secret", &[on(HIDDEN)]);
    old.run(" old", &[on(DELETED)]);
    old.run(": x", &[]);
    old.run("2", &[on(SCRIPT)]);
    old.run(" (at 100", &[]);
    old.run("(", &[set(LETTER_OF_A_FONT, &[2, 0, 0xB0, 0xF0])]);
    old.run("C)", &[]);
    old.end('\r', 0, &[]);
    old.field(Field::CONTENTS, " TM \\o ", "Purpose\t1");
    old.end('\r', 0, &[]);
    old.run("See ", &[]);
    let code = " LIENHYPERTEXTE \"https://a.org\" ";
    old.field(Field::LINK, code, "the site");
    let mark = old.sign('\u{2}', &[]);
    old.p(0, ".", &[]);
    let in_list = |number: u8| set(LIST, &[number, 0]);
    old.p(0, "one", &[in_list(1)]);
    old.p(0, "inner", &[in_list(1), on(LEVEL)]);
    old.p(0, "two", &[in_list(1)]);
    old.p(0, "point", &[in_list(2)]);
    old.p(0, "five", &[in_list(3)]);
    old.run("let x = 1;", &[set(FONT, &[1, 0])]);
    old.end('\r', 0, &[]);
    old.close(0);
    old.sign('\u{2}', &[]);
    old.p(0, " Seen in 2024.", &[]);
    old.close(NOTES);
    let [marks, texts] = NoteKind::Footnote.parts();
    let end = old.lengths[0];
    old.part(marks, placed_records(&[mark, end], &[halves_of(&[1])]));
    old.part(texts, words(&[0, old.lengths[NOTES]]));
    old
}

#[test]
fn titles_looks_lists_links_and_notes_are_read() {
    assert_eq!(
        report().markdown(),
        "# Purpose\n\n\
         A **strong** but not **too bold** and *leaning* word, ~~gone~~: x^2 (at 100°C)\n\n\
         See [the site](https://a.org)[^1].\n\
         1. one\n   - a) inner\n2. two\n\n- point\n\n5. five\n\n\
         ```\nlet x = 1;\n```\n\n\
         [^1]: Seen in 2024."
    );
}

fn tables() -> Old {
    const FIRST: usize = 3 << 5;
    const COVERED: usize = 1 << 5;
    let mut old = Old::default();
    let edges = [0, 1000, 2000, 3000];
    let covered = row(&edges, &[COVERED, 0, 0]);
    old.data = [&[0], halves_of(&[covered.len()]).as_slice(), &covered].concat();
    old.cell("Name");
    old.cell("Price");
    old.row(row(&[0, 2000, 3000], &[0, 0]));
    old.cell("Paper");
    old.cell("A4");
    old.cell("3");
    old.row(row(&edges, &[FIRST, 0, 0]));
    old.cell("");
    old.cell("A5");
    old.cell("4");
    old.row(set(ROW_AMONG_THE_DATA, &words(&[1])));
    old.p(0, "Between.", &[]);
    old.cell("Left");
    for texts in [["a", "b"], ["c", "d"]] {
        let inner = |ends: u16| vec![on(IS_IN_A_TABLE), set(DEPTH, &words(&[2])), on(ends)];
        for text in texts {
            old.p(0, text, &inner(ENDS_AN_INNER_CELL));
        }
        let own = row(&[0, 500, 1000], &[0, 0]);
        old.p(0, "", &[inner(ENDS_AN_INNER_ROW), vec![own]].concat());
    }
    old.cell("");
    old.row(row(&[0, 1000, 2000], &[0, 0]));
    old.close(0);
    old
}

#[test]
fn tables_keep_their_spans_merged_cells_and_inner_tables() {
    assert_eq!(
        tables().markdown(),
        "| Name | | Price |\n| --- | --- | --- |\n| Paper | A4 | 3 |\n| | A5 | 4 |\n\n\
         Between.\n\nLeft\n\n| a | b |\n| --- | --- |\n| c | d |"
    );
}

fn sheet() -> Old {
    const TICKED: usize = 1;
    const AS_AT_FIRST: usize = 25;
    const A_PICTURE: usize = 0x64;
    let form = |kind: usize, state: usize, items: &[&str]| {
        let mut form = vec![0xFF; 4];
        form.extend(halves_of(&[kind | state << 2, 0, 0, 0, 0, 1]));
        form.extend([0; 20]);
        form.extend(halves_of(&[0xFFFF, items.len(), 0]));
        for item in items {
            form.extend(halves_of(&[length_of(item)]));
            form.extend(utf16(item));
        }
        form
    };
    let mut old = Old::default();
    let ask = |old: &mut Old, kind: u8, form: Vec<u8>| {
        let place = old.block(0, &form);
        old.mark('\u{13}', kind, &[]);
        old.run(" FORM ", &[]);
        old.sign('\u{1}', &[on(IS_DATA), place]);
        old.mark('\u{15}', 0x80, &[]);
    };
    ask(&mut old, Field::TICK_BOX, form(1, TICKED, &[]));
    old.run(" yes ", &[]);
    ask(&mut old, Field::TICK_BOX, form(1, 0, &[]));
    old.run(" no, in ", &[]);
    let colors = form(2, AS_AT_FIRST, &["red", "green"]);
    ask(&mut old, Field::LIST_TO_CHOOSE_FROM, colors);
    ask(&mut old, Field::LIST_TO_CHOOSE_FROM, form(2, 0, &[]));
    old.end('\r', 0, &[]);

    old.run("Let ", &[]);
    old.mark('\u{13}', Field::EMBEDDED, &[]);
    old.run(" EMBED Equation.3 ", &[]);
    let object = set(PLACE, &words(&[7]));
    old.mark('\u{14}', 0xFF, &[on(IS_AN_OBJECT), object]);
    old.sign('\u{1}', &[]);
    old.mark('\u{15}', 0x80, &[]);
    old.p(0, " be.", &[]);
    let native = native(&line(&[sign(3, 'x')]));
    let path = "ObjectPool/_7/Equation Native".to_owned();
    old.objects.push((path, native));

    let about = holder(SHAPE, 0, &[settings(&[], &[(art::DESCRIPTION, "A cat")])]);
    let photo = record(0xF01E, 0x6E0, &[&[0; 17][..], b"photo"].concat());
    let place = old.block(A_PICTURE, &[about, photo].concat());
    old.sign('\u{1}', &[place]);
    old.end('\r', 0, &[]);

    let anchors = [old.sign('\u{8}', &[]), old.sign('\u{8}', &[])];
    old.p(0, "Beside the box.", &[]);
    old.close(0);
    old.p(0, "Boxed.", &[]);
    old.close(BOXES);
    let shape = |number: usize, look: Vec<u8>| {
        let atom = record(SHAPE_ATOM, 0, &words(&[number, 0]));
        holder(SHAPE, 0, &[atom, look])
    };
    let boxed = shape(1025, settings(&[(TEXT_BOX, 1 << 16)], &[]));
    let ornament = shape(1026, settings(&[], &[(ORNAMENTAL_TEXT, "SALE")]));
    let drawing = holder(0xF002, 0, &[holder(0xF003, 0, &[boxed, ornament])]);
    let drawings = [holder(0xF000, 0, &[]), vec![0], drawing].concat();
    old.part(letters::DRAWINGS, drawings);
    let places = [anchors[0], anchors[1], old.lengths[0]];
    let shapes = [1025, 1026].map(|number| {
        let mut shape = words(&[number]);
        shape.resize(26, 0);
        shape
    });
    old.part(letters::SHAPES, placed_records(&places, &shapes));
    let boxes = placed_records(&[0, old.lengths[BOXES]], &[vec![0; 22]]);
    old.part(letters::TEXT_BOXES, boxes);
    old
}

#[test]
fn boxes_pictures_formulas_and_forms_are_read_where_they_stand() {
    assert_eq!(
        sheet().markdown(),
        "☒ yes ☐ no, in green\n\nLet $x$ be.\n\n![A cat](old_assets/001_inline460.png)\n\n\
         Beside the box.\n\nBoxed.\n\nSALE"
    );
}

#[test]
fn a_file_saved_in_haste_adds_settings_to_its_pieces() {
    const BOLD_IN_SHORT: u16 = 0x55 << 1 | 1 << 8;
    const FIRST_SETTINGS: u16 = 1;
    let mut old = Old::default();
    old.settings_of_pieces.push(on(ITALIC));
    let mut add = |letters: &str, is_narrow: bool, added: u16| {
        old.runs.push(Run {
            letters: letters.to_owned(),
            is_narrow,
            added,
            ..Run::default()
        });
    };
    add("The “café” ", true, 0);
    add("opens", true, BOLD_IN_SHORT);
    add(" at Łódź ", false, 0);
    add("soon", false, FIRST_SETTINGS);
    add(".", false, 0);
    old.end('\r', 0, &[]);
    old.close(0);
    assert_eq!(old.markdown(), "The “café” **opens** at Łódź *soon*.");
}

#[test]
fn older_and_locked_files_say_what_to_do_and_damaged_ones_never_panic() {
    let old = report();
    let (stream, table) = old.streams();
    let said = |at: usize, value: u8| {
        let mut stream = stream.clone();
        stream[at] = value;
        let error = old.converted_with(&stream, &table).err().unwrap();
        error.to_string()
    };
    assert!(said(2, 0x68).contains("before 97"), "{}", said(2, 0x68));
    assert!(said(11, 3).contains("password"), "{}", said(11, 3));
    assert!(said(11, 0).contains("damaged"), "{}", said(11, 0));
    for old in [report(), tables(), sheet()] {
        let (stream, table) = old.streams();
        for at in 0..stream.len() + table.len() {
            let mut damaged = [stream.clone(), table.clone()];
            let byte = match at.checked_sub(stream.len()) {
                None => &mut damaged[0][at],
                Some(at) => &mut damaged[1][at],
            };
            if *byte == 0 {
                continue;
            }
            *byte ^= 0xFF;
            let _ = old.converted_with(&damaged[0], &damaged[1]);
        }
    }
}
