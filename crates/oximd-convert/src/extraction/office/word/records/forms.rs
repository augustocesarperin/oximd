use super::letters::text_of;
use super::settings::leaf;
use crate::extraction::office::bytes::{Numbers, halves};
use crate::extraction::office::xml::Writer;

const TICK_BOX: u16 = 1;
const LIST: u16 = 2;

pub(super) fn write(form: &[u8], page: &mut Writer) {
    let Some((kind, state, rest)) = state_of(form) else {
        return;
    };
    match kind {
        TICK_BOX => {
            page.open("w:checkBox", &[]);
            leaf(page, "w:checked", &u8::from(state != 0));
            page.close();
        }
        LIST => {
            page.open("w:ddList", &[]);
            if let Some(item) = item_of(rest, state) {
                leaf(page, "w:listEntry", &item);
            }
            page.close();
        }
        _ => {}
    }
}

fn state_of(form: &[u8]) -> Option<(u16, u16, Numbers<'_>)> {
    const AS_AT_FIRST: u16 = 25;
    let mut numbers = Numbers(form);
    numbers.skip(4)?;
    let settings = numbers.half()?;
    numbers.skip(4)?;
    next_text(&mut numbers)?;
    let at_first = numbers.half()?;
    let state = match settings >> 2 & 0x1F {
        AS_AT_FIRST => at_first,
        state => state,
    };
    Some((settings & 3, state, numbers))
}

/// Before the items of a list stand the texts of its help and of its macros.
fn item_of(mut rest: Numbers<'_>, number: u16) -> Option<String> {
    const OTHER_TEXTS: usize = 5;
    for _ in 0..OTHER_TEXTS {
        next_text(&mut rest)?;
    }
    rest.skip(2)?;
    if rest.half()? <= number {
        return None;
    }
    rest.skip(2)?;
    for _ in 0..number {
        let length = usize::from(rest.half()?);
        rest.skip(2 * length)?;
    }
    let length = usize::from(rest.half()?);
    Some(text_of(halves(rest.0.get(..2 * length)?)))
}

fn next_text(numbers: &mut Numbers<'_>) -> Option<()> {
    let length = usize::from(numbers.half()?);
    numbers.skip(2 * (length + 1))
}
