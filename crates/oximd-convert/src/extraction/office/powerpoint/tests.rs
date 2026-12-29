use super::super::extract_office;
use super::super::package::tests::{OnDisk, package};
use crate::extraction::MarkupDocument;

const KINDS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NAMES: &str = "xmlns:p='http://schemas.openxmlformats.org/presentationml/2006/main'
    xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main'
    xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships'";

fn relations(list: &[(&str, &str, &str)]) -> String {
    let one = |(id, kind, target): &(&str, &str, &str)| {
        format!("<Relationship Id='{id}' Type='{KINDS}/{kind}' Target='{target}'/>")
    };
    format!(
        "<Relationships xmlns='http://schemas.openxmlformats.org/package/2006/relationships'>{}</Relationships>",
        list.iter().map(one).collect::<String>()
    )
}

fn sheet(kind: &str, attributes: &str, shapes: &str, more: &str) -> String {
    format!(
        "<p:{kind} {NAMES} {attributes}><p:cSld><p:spTree>{shapes}</p:spTree></p:cSld>{more}</p:{kind}>"
    )
}

struct Shape<'a> {
    role: &'a str,
    place: Option<[i64; 4]>,
    size: u32,
    lines: &'a [&'a str],
}

const LOOSE: Shape<'_> = Shape {
    role: "",
    place: None,
    size: 1800,
    lines: &[],
};

impl Shape<'_> {
    fn xml(&self) -> String {
        let place = self.place.map_or_else(String::new, |[x, y, cx, cy]| {
            let unit = 100_000;
            format!(
                "<a:xfrm><a:off x='{}' y='{}'/><a:ext cx='{}' cy='{}'/></a:xfrm>",
                x * unit,
                y * unit,
                cx * unit,
                cy * unit
            )
        });
        let role = match self.role {
            "" => String::new(),
            role => format!("<p:ph type='{role}'/>"),
        };
        let line = |line: &&str| {
            let size = self.size;
            format!("<a:p><a:r><a:rPr sz='{size}'/><a:t>{line}</a:t></a:r></a:p>")
        };
        format!(
            "<p:sp><p:nvSpPr><p:cNvPr id='2' name='S'/><p:cNvSpPr/><p:nvPr>{role}</p:nvPr></p:nvSpPr>
             <p:spPr>{place}</p:spPr><p:txBody><a:bodyPr/>{}</p:txBody></p:sp>",
            self.lines.iter().map(line).collect::<String>()
        )
    }
}

struct Slide {
    layout: &'static str,
    is_shown: bool,
    shapes: String,
    notes: &'static str,
}

fn deck(slides: &[Slide]) -> MarkupDocument {
    let numbers = 1..=slides.len();
    let ids: String = numbers
        .clone()
        .map(|at| format!("<p:sldId id='{}' r:id='s{at}'/>", 255 + at))
        .collect();
    let main = format!(
        "<p:presentation {NAMES}><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx='9000000' cy='6000000'/></p:presentation>"
    );
    let targets: Vec<(String, String)> = numbers
        .map(|at| (format!("s{at}"), format!("slides/slide{at}.xml")))
        .collect();
    let targets: Vec<(&str, &str, &str)> = targets
        .iter()
        .map(|(id, target)| (id.as_str(), "slide", target.as_str()))
        .collect();
    let master = sheet(
        "sldMaster",
        "",
        "",
        "<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr b='1' sz='4400'/></a:lvl1pPr></p:titleStyle>
         <p:bodyStyle><a:lvl1pPr><a:buChar char='•'/></a:lvl1pPr></p:bodyStyle></p:txStyles>",
    );
    let mut parts = vec![
        ("ppt/presentation.xml".to_owned(), main),
        (
            "ppt/_rels/presentation.xml.rels".to_owned(),
            relations(&targets),
        ),
        ("ppt/slideMasters/m.xml".to_owned(), master),
    ];
    for kind in ["title", "secHead", "obj"] {
        parts.push((
            format!("ppt/slideLayouts/{kind}.xml"),
            sheet("sldLayout", &format!("type='{kind}'"), "", ""),
        ));
        parts.push((
            format!("ppt/slideLayouts/_rels/{kind}.xml.rels"),
            relations(&[("m", "slideMaster", "../slideMasters/m.xml")]),
        ));
    }
    for (at, slide) in slides.iter().enumerate() {
        let number = at + 1;
        let show = if slide.is_shown { "" } else { "show='0'" };
        parts.push((
            format!("ppt/slides/slide{number}.xml"),
            sheet("sld", show, &slide.shapes, ""),
        ));
        let layout = format!("../slideLayouts/{}.xml", slide.layout);
        let notes = format!("../notesSlides/n{number}.xml");
        parts.push((
            format!("ppt/slides/_rels/slide{number}.xml.rels"),
            relations(&[("l", "slideLayout", &layout), ("n", "notesSlide", &notes)]),
        ));
        if !slide.notes.is_empty() {
            let shape = Shape {
                role: "body",
                lines: &[slide.notes],
                ..LOOSE
            };
            parts.push((
                format!("ppt/notesSlides/n{number}.xml"),
                sheet("notes", "", &shape.xml(), ""),
            ));
        }
    }
    let parts: Vec<(&str, &str)> = parts
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    let file = OnDisk::new("deck.pptx", &package(&parts));
    extract_office(&file.path(), &file.beside("deck.md"), false).unwrap()
}

fn titled(layout: &'static str, title: &str, lines: &[&str]) -> Slide {
    let title = Shape {
        role: "title",
        lines: &[title],
        ..LOOSE
    };
    let body = Shape {
        role: "body",
        lines,
        ..LOOSE
    };
    Slide {
        layout,
        is_shown: true,
        shapes: body.xml() + &title.xml(),
        notes: "",
    }
}

#[test]
fn a_deck_opens_with_its_title_and_its_parts_hold_their_slides() {
    let mut last = titled("obj", "Thanks", &["Bye"]);
    last.notes = "Ask for questions.";
    let document = deck(&[
        titled("title", "The plan", &[]),
        titled("obj", "Agenda", &["one", "two"]),
        titled("secHead", "Part one", &[]),
        last,
    ]);
    assert_eq!(
        document.markdown(false, false),
        "# The plan\n\n## Agenda\n\n- one\n- two\n\n## Part one\n\n### Thanks\n\n- Bye\n\n> Notes: Ask for questions."
    );
    assert_eq!(document.pages, [1, 2, 3, 4]);
}

#[test]
fn hidden_slides_and_what_stands_outside_the_slide_are_left_out_and_told() {
    let mut unseen = titled("obj", "Backup", &["numbers"]);
    unseen.is_shown = false;
    let off = Shape {
        place: Some([95, 0, 20, 5]),
        lines: &["Outside of the slide nobody reads this"],
        ..LOOSE
    };
    let mut seen = titled("obj", "Shown", &["text"]);
    seen.shapes += &off.xml();
    let document = deck(&[unseen, seen]);
    assert_eq!(
        document.markdown(false, true),
        "> Slide 1 is hidden and was left out.\n\n> Text that a reader cannot see was left out.\n\n<!-- page 2 -->\n\n# Shown\n\n- text"
    );
    assert_eq!(document.hidden[0].page, 2);
}

#[test]
fn a_slide_without_a_title_takes_its_largest_line_or_is_parted_by_a_rule() {
    let shape = |place: [i64; 4], size: u32, lines: &[&str]| {
        let place = Some(place);
        Shape {
            place,
            size,
            lines,
            ..LOOSE
        }
        .xml()
    };
    let slide = |shapes: String| Slide {
        layout: "obj",
        is_shown: true,
        shapes,
        notes: "",
    };
    let document = deck(&[
        slide(
            shape([50, 15, 30, 30], 1800, &["Right side."])
                + &shape([5, 15, 30, 30], 1800, &["Left side."])
                + &shape([5, 2, 80, 8], 3200, &["Two sides"]),
        ),
        slide(shape(
            [5, 5, 80, 10],
            1800,
            &["Only a sentence stands here."],
        )),
    ]);
    assert_eq!(
        document.markdown(false, false),
        "# Two sides\n\nLeft side.\n\nRight side.\n\n---\n\nOnly a sentence stands here."
    );
}

#[test]
fn a_listing_ends_with_its_text_box() {
    let listing = |x: i64, lines: &[&str]| {
        let line = |line: &&str| {
            format!(
                "<a:p><a:r><a:rPr sz='1800'><a:latin typeface='Consolas'/></a:rPr><a:t>{line}</a:t></a:r></a:p>"
            )
        };
        format!(
            "<p:sp><p:spPr><a:xfrm><a:off x='{x}' y='900000'/><a:ext cx='3000000' cy='900000'/></a:xfrm></p:spPr>
             <p:txBody><a:bodyPr/>{}</p:txBody></p:sp>",
            lines.iter().map(line).collect::<String>()
        )
    };
    let document = deck(&[Slide {
        layout: "obj",
        is_shown: true,
        shapes: listing(4_000_000, &["b = 2;", "c = 3;"])
            + &listing(100_000, &["{", "}"])
            + &listing(8_000_000, &["next"]),
        notes: "",
    }]);
    assert_eq!(
        document.markdown(false, false),
        "```\n{\n}\n```\n\n```\nb = 2;\nc = 3;\n```\n\n`next`"
    );
}

#[test]
fn a_table_of_a_slide_keeps_its_cells() {
    let cell = |settings: &str, text: &str| {
        format!(
            "<a:tc {settings}><a:txBody><a:p><a:r><a:t>{text}</a:t></a:r></a:p></a:txBody></a:tc>"
        )
    };
    let table = format!(
        "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id='4' name='T'/></p:nvGraphicFramePr>
         <p:xfrm><a:off x='0' y='0'/><a:ext cx='10' cy='10'/></p:xfrm><a:graphic><a:graphicData><a:tbl>
         <a:tr>{}{}</a:tr><a:tr>{}{}</a:tr><a:tr>{}{}</a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>",
        cell("", "Name"),
        cell("", "Age"),
        cell("rowSpan='2'", "Ana"),
        cell("", "30"),
        cell("vMerge='1'", ""),
        cell("", "31")
    );
    let document = deck(&[Slide {
        layout: "obj",
        is_shown: true,
        shapes: table,
        notes: "",
    }]);
    assert_eq!(
        document.markdown(false, false),
        "| Name | Age |\n| --- | --- |\n| Ana | 30 |\n| | 31 |"
    );
}
