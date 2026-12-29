use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;

use super::*;
use crate::extraction::MarkupDocument;
use crate::extraction::office::art::tests::{holder, record, settings};
use crate::extraction::office::compound::tests::container;
use crate::extraction::office::equation::tests::{line, native, sign};
use crate::extraction::office::extract_office;
use crate::extraction::office::package::tests::OnDisk;

const TITLE: u32 = 0;
const BODY: u32 = 1;
const NOTES: u32 = 2;
const OTHER: u32 = 4;
const COVER_TITLE: u32 = 6;

const BOLD: u32 = 1;
const SIZE: u32 = 1 << 17;
const RAISED: u32 = 1 << 19;
const BULLET: u32 = 1;
const SIGN: u32 = 1 << 7;

fn words(numbers: &[u32]) -> Vec<u8> {
    numbers
        .iter()
        .flat_map(|number| number.to_le_bytes())
        .collect()
}

fn halves_of(numbers: &[u16]) -> Vec<u8> {
    numbers
        .iter()
        .flat_map(|number| number.to_le_bytes())
        .collect()
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// A text with one look for each part of it: how many letters, which mask, which values.
fn text(kind: u32, letters: &str, levels: &[(u32, u16)], looks: &[(u32, u32, &[u16])]) -> Vec<u8> {
    let mut data = Vec::new();
    for (count, level) in levels {
        data.extend(words(&[*count]));
        data.extend(halves_of(&[*level]));
        data.extend(words(&[0]));
    }
    for (count, mask, values) in looks {
        data.extend(words(&[*count, *mask]));
        data.extend(halves_of(values));
    }
    let parts = [
        record(0x0F9F, 0, &words(&[kind])),
        record(0x0FA0, 0, &utf16(letters)),
        record(0x0FA1, 0, &data),
    ];
    parts.concat()
}

fn plain(kind: u32, letters: &str) -> Vec<u8> {
    text(kind, letters, &[], &[])
}

fn place([left, top, right, bottom]: [u16; 4]) -> Vec<u8> {
    record(PLACE, 0, &halves_of(&[top, left, right, bottom]))
}

fn role_of(kind: u8) -> Vec<u8> {
    record(PLACEHOLDER, 0, &[0, 0, 0, 0, kind, 0, 0, 0])
}

fn shape(sides: [u16; 4], parts: &[Vec<u8>]) -> Vec<u8> {
    holder(SHAPE, 0, &[&[place(sides)], parts].concat())
}

fn boxed(sides: [u16; 4], own: &[Vec<u8>], text: Vec<u8>) -> Vec<u8> {
    let own = holder(OF_THE_PROGRAM, 0, own);
    shape(sides, &[own, holder(TEXT_BOX, 0, &[text])])
}

fn page(kind: u16, atom: &[u32], more: &[Vec<u8>], shapes: &[Vec<u8>]) -> Vec<u8> {
    let first = holder(SHAPE, 0, &[]);
    let group = holder(GROUP, 0, &[&[first], shapes].concat());
    let drawing = holder(DRAWING, 0, &[holder(ART, 0, &[group])]);
    let atom = record(SLIDE_ATOM, 0, &words(atom));
    holder(kind, 0, &[&[atom], more, &[drawing]].concat())
}

/// The atom of a slide: its layout, eight kinds of boxes, its master, its notes, its settings.
fn slide_atom(layout: u32, notes: u32) -> [u32; 6] {
    [layout, 0, 0, MASTER, notes, 0]
}

const MASTER: u32 = 70;

fn master() -> Vec<u8> {
    let level = |sign: char| {
        let paragraph = [words(&[BULLET | SIGN]), halves_of(&[1, sign as u16])];
        [paragraph.concat(), words(&[SIZE]), halves_of(&[20])].concat()
    };
    let body = [halves_of(&[2]), level('•'), level('–')].concat();
    let title = [halves_of(&[1]), words(&[0, BOLD]), halves_of(&[1])].concat();
    let looks = [record(0x0FA3, 0, &title), record(0x0FA3, 1, &body)];
    page(MAIN_MASTER, &[0; 6], &looks, &[])
}

fn listed_as(place: u32, name: u32) -> Vec<u8> {
    record(PERSIST_ATOM, 0, &words(&[place, 0, 0, name, 0]))
}

/// The document has the number 1, the master 2 and the other records those after them.
fn show(
    document: &[Vec<u8>],
    slides: &[Vec<u8>],
    notes: &[Vec<u8>],
    records: &[Vec<u8>],
) -> Vec<u8> {
    let size = record(DOCUMENT_ATOM, 0, &words(&[5760, 4320]));
    let lists = [
        holder(SLIDE_LIST, 1, &[listed_as(2, MASTER)]),
        holder(SLIDE_LIST, 0, slides),
        holder(SLIDE_LIST, 2, notes),
    ];
    let document = holder(DOCUMENT, 0, &[&[size], document, &lists].concat());
    let mut stream = Vec::new();
    let mut places = vec![1 | (records.len() as u32 + 2) << 20];
    for record in [&[document, master()], records].concat() {
        places.push(stream.len() as u32);
        stream.extend(record);
    }
    let list = stream.len() as u32;
    stream.extend(record(PLACES_ATOM, 0, &words(&places)));
    let edit = stream.len() as u32;
    stream.extend(record(EDIT_ATOM, 0, &words(&[0, 0, 0, list, 1, 0, 0])));
    let user = record(CURRENT_USER_ATOM, 0, &words(&[20, 0xE391_C05F, edit]));
    container(&[("PowerPoint Document", &stream), ("Current User", &user)])
}

fn converted(file: &[u8]) -> Result<MarkupDocument, Error> {
    let file = OnDisk::new("show.ppt", file);
    extract_office(&file.path(), &file.beside("show.md"), false)
}

#[test]
fn slides_keep_their_titles_levels_looks_links_and_notes() {
    let links = holder(
        OBJECT_LIST,
        0,
        &[holder(
            LINK,
            0,
            &[
                record(LINK_ATOM, 0, &words(&[9])),
                record(WORDS, 1, &utf16("https://a.org/")),
            ],
        )],
    );
    let cover = page(
        0x03EE,
        &slide_atom(0, 0),
        &[],
        &[
            boxed(
                [500, 1000, 5000, 1800],
                &[role_of(15)],
                record(OUTLINE_REFERENCE, 0, &words(&[0])),
            ),
            boxed(
                [500, 2000, 5000, 2800],
                &[role_of(16)],
                plain(5, "A course"),
            ),
            boxed(
                [100, 4000, 900, 4300],
                &[role_of(9)],
                plain(OTHER, "footer"),
            ),
        ],
    );
    let numbered = {
        let count = |scheme: u16| {
            let own = [words(&[0x300_0000]), halves_of(&[1, scheme, 1])].concat();
            [own, words(&[0, 0])].concat()
        };
        let none = words(&[0, 0, 0]);
        let data = [none, count(3)].concat();
        let data = record(EXTENSION_DATA, 0, &record(NUMBERED_ATOM, 0, &data));
        let own = [record(WORDS, 0, &utf16("___PPT9")), data];
        holder(EXTENSIONS, 0, &[holder(EXTENSION, 0, &own)])
    };
    let looks: &[(u32, u32, &[u16])] = &[
        (4, 0, &[]),
        (4, BOLD, &[1]),
        (1, RAISED, &[30]),
        (9, 0, &[]),
        (13, 0x400, &[0x400]),
    ];
    let link = [
        holder(
            0x0FF2,
            0,
            &[record(0x0FF3, 0, &[words(&[0, 9]), vec![0; 8]].concat())],
        ),
        record(0x0FDF, 0, &words(&[11, 15])),
    ];
    let body = text(
        BODY,
        "one bold2\rin\u{b}side\rfirst\rsecond",
        &[(10, 0), (8, 1), (13, 0)],
        looks,
    );
    let list = page(
        0x03EE,
        &slide_atom(1, 80),
        &[],
        &[
            boxed(
                [300, 1200, 5400, 3000],
                &[role_of(14), numbered],
                [body, link.concat()].concat(),
            ),
            boxed(
                [300, 200, 5400, 900],
                &[role_of(13)],
                text(TITLE, "The list", &[(9, 0)], &[(9, BOLD, &[1])]),
            ),
        ],
    );
    let hidden = [vec![0; 10], halves_of(&[4]), vec![0; 4]].concat();
    let hidden = page(
        0x03EE,
        &slide_atom(1, 0),
        &[record(SHOW_ATOM, 0, &hidden)],
        &[boxed([0, 0, 9, 9], &[role_of(13)], plain(TITLE, "Unseen"))],
    );
    let spoken = page(
        0x03F0,
        &[0; 6],
        &[],
        &[
            boxed([0, 0, 9, 9], &[role_of(11)], plain(OTHER, "picture")),
            boxed([0, 9, 9, 19], &[role_of(12)], plain(NOTES, "Speak slowly.")),
        ],
    );
    let slides = [
        listed_as(3, 101),
        plain(COVER_TITLE, "Old slides"),
        listed_as(4, 102),
        listed_as(5, 103),
    ];
    let notes = [listed_as(6, 80)];
    let file = show(&[links], &slides, &notes, &[cover, list, hidden, spoken]);
    assert_eq!(
        converted(&file).unwrap().markdown(false, true),
        "> Slide 3 is hidden and was left out.\n\n\
         <!-- page 1 -->\n\n# Old slides\n\nA course\n\n\
         <!-- page 2 -->\n\n## The list\n\n- one **bold**^2\n  - i[n](https://a.org/)\n    [si](https://a.org/)de\n\n1. first\n2. second\n\n\
         > Notes: Speak slowly."
    );
}

#[test]
fn tables_groups_formulas_and_ornamental_words_are_read() {
    let anchored = |sides: [u32; 4]| record(PLACE_IN_A_GROUP, 0, &words(&sides));
    let cell = |sides: [u32; 4], letters: &str| {
        holder(
            SHAPE,
            0,
            &[
                anchored(sides),
                holder(TEXT_BOX, 0, &[plain(OTHER, letters)]),
            ],
        )
    };
    let own = |sides: [u16; 4], inner: [u32; 4], more: Vec<u8>| {
        shape(sides, &[record(GROUP_SIDES, 0, &words(&inner)), more])
    };
    let table = holder(
        GROUP,
        0,
        &[
            own(
                [100, 2000, 2100, 2600],
                [100, 2000, 2100, 2600],
                settings(&[(TABLE, 1)], &[]),
            ),
            cell([1100, 2300, 2100, 2600], "30"),
            cell([100, 2000, 1100, 2300], "Name"),
            cell([100, 2300, 1100, 2600], "Ana"),
            cell([1100, 2000, 2100, 2300], "Age"),
        ],
    );
    let group = holder(
        GROUP,
        0,
        &[
            own([3000, 2000, 5000, 2400], [0, 0, 200, 40], Vec::new()),
            cell([100, 0, 200, 40], "right"),
            cell([0, 0, 90, 40], "left"),
        ],
    );
    let native = native(&line(&[sign(3, 'x')]));
    let object = container(&[("Equation Native", &native)]);
    let mut packed = ZlibEncoder::new(Vec::new(), Compression::fast());
    packed.write_all(&object).unwrap();
    let packed = [words(&[object.len() as u32]), packed.finish().unwrap()].concat();
    let listed = holder(
        OBJECT_LIST,
        0,
        &[holder(
            EMBEDDED,
            0,
            &[
                record(OBJECT_ATOM, 0, &words(&[1, 0, 7, 0, 4, 0])),
                record(WORDS, 2, &utf16("Equation.3")),
            ],
        )],
    );
    let formula = shape(
        [100, 3000, 900, 3300],
        &[holder(
            OF_THE_PROGRAM,
            0,
            &[record(OBJECT_REFERENCE, 0, &words(&[7]))],
        )],
    );
    let ornament = shape(
        [100, 200, 5000, 900],
        &[settings(&[], &[(ORNAMENTAL_TEXT, "Welcome")])],
    );
    let slide = page(
        0x03EE,
        &slide_atom(16, 0),
        &[],
        &[formula, group, table, ornament],
    );
    let file = show(
        &[listed],
        &[listed_as(3, 101)],
        &[],
        &[slide, record(STORAGE, 1, &packed)],
    );
    assert_eq!(
        converted(&file).unwrap().markdown(false, false),
        "Welcome\n\n| Name | Age |\n| --- | --- |\n| Ana | 30 |\n\n$$x$$\n\nleft\n\nright"
    );
}

#[test]
fn the_newest_form_of_a_slide_is_read_and_a_damaged_file_never_panics() {
    let slide = |letters: &str| {
        let title = boxed([0, 0, 900, 90], &[role_of(13)], plain(TITLE, letters));
        page(0x03EE, &slide_atom(1, 0), &[], &[title])
    };
    let file = show(&[], &[listed_as(3, 101)], &[], &[slide("Once")]);
    let opened = Container::open(&file).unwrap();
    let mut stream = opened.stream(&["PowerPoint Document"]).unwrap();
    let user = opened.stream(&["Current User"]).unwrap();
    let first_edit = word(&user, 16).unwrap();
    let place = stream.len() as u32;
    stream.extend(slide("Now"));
    let list = stream.len() as u32;
    stream.extend(record(PLACES_ATOM, 0, &words(&[3 | 1 << 20, place])));
    let edit = stream.len() as u32;
    let own = [0, 0, first_edit, list, 1, 0, 0];
    stream.extend(record(EDIT_ATOM, 0, &words(&own)));
    let read = |stream: &[u8], key: u32, edit: u32| {
        let user = record(CURRENT_USER_ATOM, 0, &words(&[20, key, edit]));
        let file = container(&[("PowerPoint Document", stream), ("Current User", &user)]);
        converted(&file).map(|document| document.markdown(false, false))
    };
    assert_eq!(read(&stream, 0, edit).unwrap(), "# Now");
    assert_eq!(read(&stream, 0, 7).unwrap(), "# Now");
    let user = record(CURRENT_USER_ATOM, 0, &words(&[20, 0, edit]));
    let for_95_as_well = container(&[
        ("PowerPoint Document", &[3, 0, 0, 0, 0xFF, 0xFF, 0, 0]),
        ("PP97_DUALSTORAGE/PowerPoint Document", &stream),
        ("PP97_DUALSTORAGE/Current User", &user),
    ]);
    let document = converted(&for_95_as_well).map(|document| document.markdown(false, false));
    assert_eq!(document.unwrap(), "# Now");
    let locked = read(&stream, 0xF3D1_C4DF, edit).unwrap_err();
    assert!(locked.to_string().contains("password"), "{locked}");
    for at in 0..stream.len() {
        let mut damaged = stream.clone();
        damaged[at] ^= 0xFF;
        let _ = read(&damaged, 0, edit);
    }
}
