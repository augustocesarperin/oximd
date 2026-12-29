use unicode_normalization::UnicodeNormalization;

use super::compound::Container;
use super::math;
use super::package::{Package, Relations};
use super::xml::{Element, Tree};

mod records;
mod shapes;

use records::{Look, Object};
use shapes::Shape;

const NAMESPACE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

pub(super) enum Embedded {
    Formula(String),
    Unread,
}

/// The formula in an object of MathType or of the equation editor that Office had before 2007.
pub(super) fn embedded(
    object: Element<'_>,
    relations: &Relations,
    package: &mut Package,
) -> Option<Embedded> {
    let program = object.attr("ProgID").or_else(|| object.attr("progId"))?;
    if !program.starts_with("Equation") {
        return None;
    }
    let part = object.attr("r:id").and_then(|id| relations.get(id));
    let bytes = part.and_then(|part| package.part(&part.target).ok()?);
    let tex = bytes.and_then(|bytes| tex(&bytes));
    Some(tex.map_or(Embedded::Unread, Embedded::Formula))
}

/// The formula is told in the markup of the present editor first, to be written alike.
fn tex(object: &[u8]) -> Option<String> {
    let native = match Container::open(object) {
        Some(object) => object.stream(&["Equation Native"])?,
        None => object.to_vec(),
    };
    let header = u16::from_le_bytes([*native.first()?, *native.get(1)?]);
    let objects = records::read(native.get(usize::from(header)..)?)?;
    let markup = format!("<m:oMath xmlns:m='{NAMESPACE}'>{}</m:oMath>", row(&objects));
    Some(math::tex(Tree::parse(markup.as_bytes()).ok()?.root()))
}

#[derive(Default)]
struct Piece {
    look: Option<Look>,
    text: String,
    markup: String,
    below: String,
    above: String,
}

impl Piece {
    /// Letters of a name and digits of a number belong together, letters of variables do not.
    fn takes(&self, next: char, look: Look) -> bool {
        let last = self.text.chars().next_back();
        let is_like = last.is_some_and(|last| {
            last.is_alphabetic() && next.is_alphabetic()
                || last.is_ascii_digit() && next.is_ascii_digit()
        });
        self.look == Some(look)
            && self.below.is_empty()
            && self.above.is_empty()
            && match look {
                Look::Text => true,
                Look::Upright | Look::Bold => is_like,
                Look::Slanted => false,
            }
    }

    fn markup(&self) -> String {
        let alone = match self.look {
            Some(look) => run(&self.text, look),
            None => self.markup.clone(),
        };
        let base = element("e", &alone);
        let (below, above) = (element("sub", &self.below), element("sup", &self.above));
        match (self.below.is_empty(), self.above.is_empty()) {
            (true, true) => alone,
            (false, true) => element("sSub", &(base + &below)),
            (true, false) => element("sSup", &(base + &above)),
            (false, false) => element("sSubSup", &(base + &below + &above)),
        }
    }
}

fn element(name: &str, inner: &str) -> String {
    format!("<m:{name}>{inner}</m:{name}>")
}

fn set(name: &str, settings: &[(&str, &str)], inner: &str) -> String {
    let settings: String = settings
        .iter()
        .map(|(name, value)| format!("<m:{name} m:val='{value}'/>"))
        .collect();
    format!("<m:{name}><m:{name}Pr>{settings}</m:{name}Pr>{inner}</m:{name}>")
}

fn run(text: &str, look: Look) -> String {
    let settings = match look {
        Look::Text => "<m:rPr><m:nor/></m:rPr>",
        Look::Upright => "<m:rPr><m:sty m:val='p'/></m:rPr>",
        Look::Bold => "<m:rPr><m:sty m:val='b'/></m:rPr>",
        Look::Slanted => "",
    };
    let text = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    element("r", &(settings.to_owned() + &element("t", &text)))
}

fn row(objects: &[Object]) -> String {
    let mut pieces: Vec<Piece> = Vec::new();
    for object in objects {
        match object {
            Object::Sign { ch, look, marks } if marks.is_empty() => {
                match pieces.last_mut().filter(|last| last.takes(*ch, *look)) {
                    Some(last) => last.text.push(*ch),
                    None => pieces.push(Piece {
                        look: Some(*look),
                        text: ch.to_string(),
                        ..Piece::default()
                    }),
                }
            }
            Object::Frame {
                shape: Shape::Scripts { come_first },
                parts,
            } => {
                let (below, above) = (slot(parts, 0), slot(parts, 1));
                let has_room = |piece: &&mut Piece| {
                    !come_first
                        && (piece.below.is_empty() || below.is_empty())
                        && (piece.above.is_empty() || above.is_empty())
                };
                match pieces.last_mut().filter(has_room) {
                    Some(piece) => {
                        piece.below.push_str(&below);
                        piece.above.push_str(&above);
                    }
                    None => pieces.push(Piece {
                        below,
                        above,
                        ..Piece::default()
                    }),
                }
            }
            object => pieces.push(Piece {
                markup: markup(object),
                ..Piece::default()
            }),
        }
    }
    pieces.iter().map(Piece::markup).collect()
}

fn slot(parts: &[Object], at: usize) -> String {
    let mut slots = parts
        .iter()
        .filter(|part| !matches!(part, Object::Sign { .. }));
    slots.nth(at).map_or_else(String::new, markup)
}

fn markup(object: &Object) -> String {
    match object {
        Object::Line(objects) => row(objects),
        Object::Pile(lines) => match lines.as_slice() {
            [line] => markup(line),
            lines => {
                let lines = lines.iter().map(|line| element("e", &markup(line)));
                element("eqArr", &lines.collect::<String>())
            }
        },
        Object::Matrix { columns, cells } => {
            let rows = cells.chunks((*columns).max(1)).map(|row| {
                let cells = row.iter().map(|cell| element("e", &markup(cell)));
                element("mr", &cells.collect::<String>())
            });
            element("m", &rows.collect::<String>())
        }
        Object::Sign { ch, look, marks } => marked(*ch, *look, marks),
        Object::Frame { shape, parts } => framed(*shape, parts),
    }
}

fn marked(ch: char, look: Look, marks: &[u8]) -> String {
    let mut text = ch.to_string();
    for mark in marks {
        match mark {
            5 => text.push('\''),
            6 => text.push_str("''"),
            18 => text.push_str("'''"),
            7 => text.insert(0, '‵'),
            10 => text = text.chars().chain(['\u{338}']).nfc().collect(),
            _ => {}
        }
    }
    marks.iter().fold(run(&text, look), |inner, mark| {
        let accent = |sign: &str| set("acc", &[("chr", sign)], &element("e", &inner));
        match mark {
            2 => accent("\u{307}"),
            3 => accent("\u{308}"),
            4 => accent("\u{20db}"),
            8 => accent("\u{303}"),
            9 => accent("\u{302}"),
            11 => accent("\u{20d7}"),
            12 => beside(&inner, "←", "top"),
            13 => beside(&inner, "↔", "top"),
            14 => beside(&inner, "⇀", "top"),
            15 => beside(&inner, "↼", "top"),
            17 => accent("\u{304}"),
            19 => beside(&inner, "⌢", "top"),
            20 => accent("\u{306}"),
            29 => set("bar", &[("pos", "bot")], &element("e", &inner)),
            30 => beside(&inner, "~", "bot"),
            31 => beside(&inner, "⌢", "bot"),
            32 => beside(&inner, "⌣", "bot"),
            33 => beside(&inner, "→", "bot"),
            34 => beside(&inner, "←", "bot"),
            35 => beside(&inner, "↔", "bot"),
            _ => inner,
        }
    })
}

fn beside(inner: &str, sign: &str, place: &str) -> String {
    set(
        "groupChr",
        &[("chr", sign), ("pos", place)],
        &element("e", inner),
    )
}

fn framed(shape: Shape, parts: &[Object]) -> String {
    let main = slot(parts, 0);
    let at_the_side = |name: &str, base: &str, script: &str| {
        element(name, &(element("e", base) + &element("lim", script)))
    };
    match shape {
        Shape::Fence(open, close) => set(
            "d",
            &[("begChr", open), ("endChr", close)],
            &element("e", &main),
        ),
        Shape::BraKet(open, close) => {
            let sides: String = [(open, 0), (close, 1)]
                .into_iter()
                .filter(|(sign, _)| !sign.is_empty())
                .map(|(_, at)| element("e", &slot(parts, at)))
                .collect();
            let or_bar = |sign: &'static str| if sign.is_empty() { "|" } else { sign };
            set(
                "d",
                &[("begChr", or_bar(open)), ("endChr", or_bar(close))],
                &sides,
            )
        }
        Shape::Root => element(
            "rad",
            &(element("deg", &slot(parts, 1)) + &element("e", &main)),
        ),
        Shape::Fraction { is_flat } => set(
            "f",
            &[("type", if is_flat { "lin" } else { "bar" })],
            &(element("num", &main) + &element("den", &slot(parts, 1))),
        ),
        Shape::Line {
            is_above,
            is_double,
        } => {
            let place = if is_above { "top" } else { "bot" };
            let bar = |inner: &str| set("bar", &[("pos", place)], &element("e", inner));
            if is_double {
                bar(&bar(&main))
            } else {
                bar(&main)
            }
        }
        Shape::Arrow { sign, above, below } => {
            let mut arrow = run(sign, Look::Slanted);
            for (name, at) in [("limUpp", above), ("limLow", below)] {
                if let Some(at) = at {
                    arrow = at_the_side(name, &arrow, &slot(parts, at));
                }
            }
            arrow
        }
        Shape::Operator(sign) => {
            let own = parts.iter().rev().find_map(|part| match part {
                Object::Sign { ch, .. } => Some(ch.to_string()),
                _ => None,
            });
            let sign = sign.map(str::to_owned).or(own).unwrap_or_default();
            let scripts = element("sub", &slot(parts, 1)) + &element("sup", &slot(parts, 2));
            set("nary", &[("chr", &sign)], &(scripts + &element("e", &main)))
        }
        Shape::Limits => {
            let (below, above) = (slot(parts, 1), slot(parts, 2));
            let mut base = main;
            for (name, limit) in [("limLow", below), ("limUpp", above)] {
                if !limit.is_empty() {
                    base = at_the_side(name, &base, &limit);
                }
            }
            base
        }
        Shape::Brace { is_above } => {
            let (sign, place, name) = if is_above {
                ("⏞", "top", "limUpp")
            } else {
                ("⏟", "bot", "limLow")
            };
            at_the_side(name, &beside(&main, sign, place), &slot(parts, 1))
        }
        Shape::Division => {
            let dividend = run(")", Look::Slanted) + &main;
            let dividend = set("bar", &[("pos", "top")], &element("e", &dividend));
            match slot(parts, 1) {
                quotient if quotient.is_empty() => dividend,
                quotient => at_the_side("limUpp", &dividend, &quotient),
            }
        }
        Shape::Over("→") => set("acc", &[("chr", "→")], &element("e", &main)),
        Shape::Over(sign) => beside(&main, sign, "top"),
        Shape::Under(sign) => beside(&main, sign, "bot"),
        Shape::Accent(sign) => set(
            "acc",
            &[("chr", sign.encode_utf8(&mut [0; 4]))],
            &element("e", &main),
        ),
        Shape::Boxed => element("borderBox", &element("e", &main)),
        Shape::Scripts { .. } | Shape::Plain => main,
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::compound::tests::container;
    use super::*;

    const NO_LINE: [u8; 1] = [0x11];

    /// A character of version 3 in one of the usual styles: 1 is text, 2 names, 3 variables.
    pub(in crate::extraction::office) fn sign(style: u8, ch: char) -> Vec<u8> {
        let [low, high] = (ch as u16).to_le_bytes();
        vec![2, 128 + style, low, high]
    }

    pub(in crate::extraction::office) fn line(parts: &[Vec<u8>]) -> Vec<u8> {
        [&[1], parts.concat().as_slice(), &[0]].concat()
    }

    pub(in crate::extraction::office) fn native(records: &[u8]) -> Vec<u8> {
        let mut native = vec![28, 0];
        native.resize(28, 0);
        native.extend([3, 1, 1, 3, 10, 10]);
        native.extend(records);
        native.push(0);
        native
    }

    fn frame(selector: u8, variation: u8, parts: &[Vec<u8>]) -> Vec<u8> {
        [
            &[3, selector, variation, 0],
            parts.concat().as_slice(),
            &[0],
        ]
        .concat()
    }

    fn letters(style: u8, text: &str) -> Vec<u8> {
        text.chars().flat_map(|ch| sign(style, ch)).collect()
    }

    fn object(native: &[u8]) -> Vec<u8> {
        container(&[("Equation Native", native)])
    }

    fn written(parts: &[Vec<u8>]) -> String {
        tex(&object(&native(&line(parts)))).unwrap()
    }

    #[test]
    fn scripts_hold_on_to_what_stands_before_them() {
        let index = |text: &str| line(&[letters(3, text)]);
        let both = [
            letters(3, "a"),
            frame(15, 1, &[index("kl"), NO_LINE.into()]),
            frame(15, 0, &[NO_LINE.into(), line(&[letters(2, "(p)")])]),
        ];
        assert_eq!(written(&both), "a_{kl}^{(p)}");
        let name = [
            letters(2, "max"),
            frame(15, 1, &[index("i"), NO_LINE.into()]),
            letters(3, "xy"),
            frame(15, 0, &[NO_LINE.into(), line(&[letters(8, "10")])]),
        ];
        assert_eq!(written(&name), "\\max_ixy^{10}");
        let first = [frame(44, 0, &[NO_LINE.into(), index("n")]), letters(3, "C")];
        assert_eq!(written(&first), "{}^nC");
    }

    #[test]
    fn templates_become_the_structures_of_a_formula() {
        let slot = |text: &str| line(&[letters(3, text)]);
        let sum = [slot("x"), slot("i"), slot("n"), sign(6, '∑')];
        assert_eq!(written(&[frame(29, 1, &sum)]), "∑_i^n x");
        assert_eq!(
            written(&[frame(14, 0, &[slot("a"), slot("b")])]),
            "\\frac{a}{b}"
        );
        assert_eq!(written(&[frame(41, 1, &[slot("a"), slot("b")])]), "a/b");
        assert_eq!(
            written(&[frame(13, 1, &[slot("a"), slot("3")])]),
            "\\sqrt[3]{a}"
        );
        assert_eq!(written(&[frame(6, 0, &[slot("a")])]), "⌊a⌋");
        let pile = [&[4, 1, 1], slot("a").as_slice(), &slot("b"), &[0]].concat();
        assert_eq!(
            written(&[frame(2, 1, &[pile])]),
            "\\begin{cases}a \\\\ b\\end{cases}"
        );
        let cells = ["a", "b", "c", "d"].map(slot).concat();
        let matrix = [&[5, 1, 2, 0, 2, 2, 0, 0], cells.as_slice(), &[0]].concat();
        assert_eq!(
            written(&[frame(1, 0, &[line(&[matrix])])]),
            "\\begin{pmatrix}a & b \\\\ c & d\\end{pmatrix}"
        );
    }

    #[test]
    fn marks_texts_and_spaces_are_kept() {
        let marked = |ch: char, mark: u8| {
            let mut sign = sign(3, ch);
            sign[0] |= 0x20;
            sign.extend([6, mark, 0, 0]);
            sign
        };
        let parts = [
            marked('x', 9),
            marked('P', 5),
            line(&[marked('=', 10), sign(3, 'z')]),
            letters(1, "if so"),
            sign(24, '\u{eb08}'),
            sign(24, '\u{eb05}'),
            sign(3, 'y'),
        ];
        assert_eq!(written(&parts), "\\hat{x}P'≠z\\text{if so} y");
        assert_eq!(written(&[]), "");
    }

    #[test]
    fn the_newer_version_defines_its_fonts_first() {
        let short = |style: u8, ch: char| vec![2, 0, 128 + style, ch as u8, 0];
        let mut native = vec![28, 0];
        native.resize(28, 0);
        native.extend(b"\x05\x01\x00\x06\x09DSMT4\0\0");
        native.extend(b"\x13WinAnsiCodePage\0\x11\x05Times New Roman\0");
        native.extend([18, 0, 1, 0x21, 0x2F, 1, 0x41, 0xF0, 2, 1, 0, 0]);
        native.extend([10, 1, 0]);
        native.extend(short(3, 'x'));
        native.extend([3, 0, 27, 0, 0, 1, 0]);
        native.extend(short(8, '1'));
        native.extend([0, 1, 1, 0]);
        native.extend([3, 0, 1, 3, 0, 1, 0]);
        native.extend(short(3, 'y'));
        native.extend([0, 0, 0, 0]);
        assert_eq!(tex(&object(&native)).as_deref(), Some("x_1(y)"));
    }

    #[test]
    fn a_damaged_formula_is_no_reason_to_stop() {
        let sum = [line(&[sign(3, 'x')]), NO_LINE.into(), sign(6, '∑')];
        let native = native(&line(&[frame(29, 1, &sum), frame(1, 0, &[])]));
        for at in 28..native.len() {
            for value in [0, 1, 4, 5, 0x55, 0xFF] {
                let mut damaged = native.clone();
                damaged[at] = value;
                let _ = tex(&object(&damaged));
                let _ = tex(&object(&damaged[..at]));
            }
        }
        let endless = [1].repeat(4_000);
        assert_eq!(tex(&object(&endless)), None);
    }
}
