use std::borrow::Cow;

use oximd_core::Error;
use quick_xml::events::{BytesEnd, BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use super::xml::{damaged, sign_of};

/// The tags and the texts of a part in their order, for a part too large to be held as a tree.
pub(super) struct Stream<'s> {
    reader: Reader<&'s [u8]>,
}

pub(super) enum Step<'s> {
    Open(BytesStart<'s>),
    Close(BytesEnd<'s>),
    Text(Cow<'s, str>),
}

impl<'s> Stream<'s> {
    pub(super) fn of(source: &'s str) -> Self {
        let mut reader = Reader::from_str(source);
        reader.config_mut().expand_empty_elements = true;
        Self { reader }
    }

    pub(super) fn next(&mut self) -> Result<Option<Step<'s>>, Error> {
        loop {
            return Ok(Some(match self.reader.read_event().map_err(damaged)? {
                Event::Start(start) => Step::Open(start),
                Event::End(end) => Step::Close(end),
                Event::Text(text) => Step::Text(text.decode().map_err(damaged)?),
                Event::CData(text) => Step::Text(text.decode().map_err(damaged)?),
                Event::GeneralRef(reference) => match sign_of(&reference) {
                    Some(sign) => Step::Text(sign.to_string().into()),
                    None => continue,
                },
                Event::Eof => return Ok(None),
                _ => continue,
            }));
        }
    }
}

pub(super) fn attr<'a>(start: &'a BytesStart<'_>, name: &str) -> Option<Cow<'a, str>> {
    let mut attributes = start.attributes();
    let mut attributes = attributes.with_checks(false).flatten();
    let found = attributes.find(|found| found.key.local_name().as_ref() == name.as_bytes())?;
    found.normalized_value(XmlVersion::Implicit1_0).ok()
}
