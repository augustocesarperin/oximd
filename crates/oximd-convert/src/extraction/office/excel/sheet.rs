use std::rc::Rc;

use oximd_core::Error;

use super::areas::{Area, corner};
use super::styles::names_white;
use crate::extraction::office::stream::{Step, Stream, attr};
use crate::extraction::office::text::{Look, RichText, Script};

pub(super) enum Value {
    Shared(usize),
    Text(String),
    Number(f64),
    Sign(String),
}

pub(super) struct Cell {
    pub(super) column: u32,
    pub(super) style: u32,
    pub(super) value: Value,
    pub(super) link: Option<Rc<str>>,
}

impl Cell {
    pub(super) fn is_blank(&self) -> bool {
        matches!(&self.value, Value::Text(text) if text.trim().is_empty())
    }
}

#[derive(Default)]
pub(super) struct Row {
    pub(super) number: u32,
    pub(super) is_hidden: bool,
    pub(super) is_folded: bool,
    pub(super) cells: Vec<Cell>,
}

pub(super) struct Columns {
    pub(super) first: u32,
    pub(super) last: u32,
}

#[derive(Default)]
pub(super) struct Sheet {
    pub(super) rows: Vec<Row>,
    pub(super) hidden_columns: Vec<Columns>,
    pub(super) merged: Vec<Area>,
    pub(super) filtered: Vec<Area>,
    pub(super) colored: Vec<Area>,
    pub(super) links: Vec<(Area, String)>,
    pub(super) tables: Vec<String>,
    pub(super) drawings: Vec<String>,
}

#[derive(Default)]
struct Draft {
    column: u32,
    style: u32,
    kind: String,
    text: String,
    formula: String,
    has_value: bool,
}

impl Draft {
    fn finished(self) -> Option<Cell> {
        let Self {
            column,
            style,
            kind,
            text,
            formula,
            has_value,
        } = self;
        let link = target_of(&formula).map(Rc::from);
        let is_an_empty_text = kind == "str" && has_value;
        let value = match kind.as_str() {
            _ if text.is_empty() && !formula.is_empty() && !is_an_empty_text => {
                Value::Sign(format!("={formula}"))
            }
            "s" => Value::Shared(text.trim().parse().ok()?),
            "str" | "inlineStr" => Value::Text(unescaped(&text)),
            "b" if text.trim() == "1" => Value::Sign("TRUE".to_owned()),
            "b" => Value::Sign("FALSE".to_owned()),
            "e" => Value::Sign(text),
            "d" => Value::Sign(tidy_date(&text)),
            _ => match text.trim().parse() {
                Ok(number) => Value::Number(number),
                Err(_) => Value::Text(text),
            },
        };
        Some(Cell {
            column,
            style,
            value,
            link,
        })
    }
}

fn target_of(formula: &str) -> Option<&str> {
    let rest = formula.trim_start().strip_prefix("HYPERLINK(")?;
    let (target, _) = rest.trim_start().strip_prefix('"')?.split_once('"')?;
    Some(target).filter(|target| target.contains("://") || target.starts_with("mailto:"))
}

fn tidy_date(text: &str) -> String {
    let text = text.trim().trim_end_matches('Z');
    let text = text.strip_suffix(".000").unwrap_or(text);
    let text = text.strip_suffix("T00:00:00").unwrap_or(text);
    text.replacen('T', " ", 1)
}

/// Excel writes the signs that XML forbids as _x000D_, and such a text itself as _x005F_x000D_.
pub(super) fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("_x") {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let sign = from
            .get(2..7)
            .and_then(|code| code.strip_suffix('_'))
            .and_then(|code| u32::from_str_radix(code, 16).ok())
            .and_then(char::from_u32);
        match sign {
            Some(sign) => {
                if !sign.is_control() || matches!(sign, '\n' | '\t') {
                    out.push(sign);
                }
                rest = &from[7..];
            }
            None => {
                out.push_str("_x");
                rest = &from[2..];
            }
        }
    }
    out.push_str(rest);
    out
}

impl Sheet {
    /// Reads as far as the part is whole; the error says that it is not.
    pub(super) fn read(source: &str) -> (Self, Result<(), Error>) {
        let mut sheet = Self::default();
        let end = sheet.go_through(source);
        (sheet, end)
    }

    fn go_through(&mut self, source: &str) -> Result<(), Error> {
        let mut stream = Stream::of(source);
        let mut cell: Option<Draft> = None;
        let mut written = Written::Nothing;
        while let Some(step) = stream.next()? {
            match step {
                Step::Open(start) => match (start.local_name().as_ref(), &mut cell) {
                    (b"row", _) => {
                        let number = attr(&start, "r").and_then(|number| number.parse().ok());
                        let next = self.rows.last().map_or(1, |row| row.number + 1);
                        self.rows.push(Row {
                            number: number.unwrap_or(next),
                            is_hidden: is_on(attr(&start, "hidden").as_deref()),
                            is_folded: is_grouped(attr(&start, "outlineLevel").as_deref()),
                            cells: Vec::new(),
                        });
                    }
                    (b"c", _) => {
                        let place = attr(&start, "r").and_then(|place| corner(&place)?.1);
                        let cells = self.rows.last().map(|row| &row.cells);
                        let last = cells.and_then(|cells| cells.last());
                        let next = last.map_or(1, |cell| cell.column + 1);
                        cell = Some(Draft {
                            column: place.unwrap_or(next),
                            style: attr(&start, "s")
                                .and_then(|style| style.parse().ok())
                                .unwrap_or(0),
                            kind: attr(&start, "t").unwrap_or_default().into_owned(),
                            ..Draft::default()
                        });
                    }
                    (b"v" | b"t", Some(cell)) if written != Written::Pronunciation => {
                        cell.has_value = true;
                        written = Written::Value;
                    }
                    (b"f", Some(_)) => written = Written::Formula,
                    (b"rPh", Some(_)) => written = Written::Pronunciation,
                    (name, None) => self.setting(name, &start),
                    _ => {}
                },
                Step::Close(end) => match end.local_name().as_ref() {
                    b"c" => {
                        let cell = cell.take().and_then(Draft::finished);
                        if let (Some(cell), Some(row)) = (cell, self.rows.last_mut()) {
                            row.cells.push(cell);
                        }
                        written = Written::Nothing;
                    }
                    b"v" | b"t" | b"f" if written != Written::Pronunciation => {
                        written = Written::Nothing;
                    }
                    b"rPh" => written = Written::Nothing,
                    _ => {}
                },
                Step::Text(text) => {
                    if let Some(cell) = &mut cell {
                        match written {
                            Written::Value => cell.text.push_str(&text),
                            Written::Formula => cell.formula.push_str(&text),
                            Written::Nothing | Written::Pronunciation => {}
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn setting(&mut self, name: &[u8], start: &quick_xml::events::BytesStart<'_>) {
        let area = |name: &str| attr(start, name).and_then(|area| Area::parse(&area));
        let number = |name: &str| attr(start, name).and_then(|number| number.parse::<f64>().ok());
        match name {
            b"col" => {
                let is_hidden =
                    is_on(attr(start, "hidden").as_deref()) || number("width") == Some(0.0);
                let is_folded = is_grouped(attr(start, "outlineLevel").as_deref());
                if let (true, false, Some(first), Some(last)) =
                    (is_hidden, is_folded, number("min"), number("max"))
                {
                    self.hidden_columns.push(Columns {
                        first: first as u32,
                        last: last as u32,
                    });
                }
            }
            b"mergeCell" => self.merged.extend(area("ref")),
            b"autoFilter" => self.filtered.extend(area("ref")),
            b"conditionalFormatting" => {
                let areas = attr(start, "sqref").unwrap_or_default();
                self.colored.extend(Area::list(&areas));
            }
            b"hyperlink" => {
                let link = attr(start, "id").map(|id| id.into_owned());
                self.links.extend(area("ref").zip(link));
            }
            b"tablePart" => self
                .tables
                .extend(attr(start, "id").map(|id| id.into_owned())),
            b"drawing" => self
                .drawings
                .extend(attr(start, "id").map(|id| id.into_owned())),
            _ => {}
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Written {
    Nothing,
    Value,
    Formula,
    Pronunciation,
}

fn is_on(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "true"))
}

fn is_grouped(level: Option<&str>) -> bool {
    level.is_some_and(|level| level != "0")
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Ink {
    #[default]
    OfTheCell,
    White,
    Other,
}

#[derive(Default)]
pub(super) struct SharedText {
    pub(super) whole: RichText,
    parts: Vec<(Ink, String, Look)>,
}

impl SharedText {
    pub(super) fn push(&mut self, text: String, look: Look, ink: Ink) {
        self.whole.push_lines(&text, look);
        self.parts.push((ink, text, look));
    }

    pub(super) fn finished(mut self) -> Self {
        if self.parts.iter().all(|(ink, ..)| *ink == Ink::OfTheCell) {
            self.parts = Vec::new();
        }
        self
    }

    pub(super) fn seen_and_hidden(&self, is_white_cell: bool) -> Option<(RichText, String)> {
        let mut seen = RichText::default();
        let mut hidden = String::new();
        for (ink, text, look) in &self.parts {
            if *ink == Ink::White || *ink == Ink::OfTheCell && is_white_cell {
                hidden.push_str(text);
            } else {
                seen.push_lines(text, *look);
            }
        }
        (!self.parts.is_empty()).then_some((seen, hidden))
    }
}

pub(super) fn shared_texts(source: &str) -> Result<Vec<SharedText>, Error> {
    let mut stream = Stream::of(source);
    let mut texts = Vec::new();
    let mut text = SharedText::default();
    let mut script = Script::None;
    let mut ink = Ink::default();
    let mut is_written = false;
    let mut is_reading = false;
    let mut piece = String::new();
    while let Some(step) = stream.next()? {
        match step {
            Step::Open(start) => match start.local_name().as_ref() {
                b"si" => text = SharedText::default(),
                b"r" => (script, ink) = Default::default(),
                b"rPh" => is_reading = true,
                b"color" if names_white(|name| attr(&start, name)) => ink = Ink::White,
                b"color" => ink = Ink::Other,
                b"vertAlign" => {
                    script = match attr(&start, "val").as_deref() {
                        Some("superscript") => Script::Above,
                        Some("subscript") => Script::Below,
                        _ => Script::None,
                    };
                }
                b"t" => is_written = !is_reading,
                _ => {}
            },
            Step::Close(end) => match end.local_name().as_ref() {
                b"si" => {
                    (script, ink) = Default::default();
                    texts.push(std::mem::take(&mut text).finished());
                }
                b"rPh" => is_reading = false,
                b"t" => {
                    is_written = false;
                    let look = Look {
                        script,
                        ..Look::default()
                    };
                    text.push(unescaped(&std::mem::take(&mut piece)), look, ink);
                }
                _ => {}
            },
            Step::Text(written) if is_written => piece.push_str(&written),
            Step::Text(_) => {}
        }
    }
    Ok(texts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_written_as_codes_are_read_back() {
        assert_eq!(unescaped("a_x000D_\nb_x0009_c"), "a\nb\tc");
        assert_eq!(unescaped("_x005F_x000D_ my_xls é_x"), "_x000D_ my_xls é_x");
    }

    #[test]
    fn the_address_of_a_link_formula_is_kept_if_it_leads_out() {
        assert_eq!(
            target_of("HYPERLINK(\"https://a.org/?q=1\", \"here\")"),
            Some("https://a.org/?q=1")
        );
        assert_eq!(target_of("HYPERLINK(\"#Sheet2!A1\")"), None);
        assert_eq!(target_of("SUM(A1:A2)"), None);
    }

    #[test]
    fn a_sheet_that_is_cut_off_keeps_the_rows_before_the_cut() {
        let source = "<worksheet><sheetData><row><c><v>1</v></c><c r='D1' t='b'><v>1</v></c></row>
            <row r='5'><c t='inlineStr'><is><t>a &amp; b</t><rPh><t>x</t></rPh></is></c></row><row><c><v>2</";
        let (sheet, end) = Sheet::read(source);
        assert!(end.is_err());
        let numbers: Vec<u32> = sheet.rows.iter().map(|row| row.number).collect();
        assert_eq!(numbers, [1, 5, 6]);
        assert_eq!(sheet.rows[0].cells[1].column, 4);
        let Value::Text(text) = &sheet.rows[1].cells[0].value else {
            panic!("no text")
        };
        assert_eq!(text, "a & b");
    }
}
