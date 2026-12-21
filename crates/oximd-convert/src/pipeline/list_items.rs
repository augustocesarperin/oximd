//! Tells the items of a list by the items beside them.
//!
//! A number opens a title as well as an item, and a dash a line of dialogue. Where the next text at
//! the same left edge opens the same way and no other text stands there in between, both are items,
//! and so is what opens further in under an item with a sign or a number of its own.

use oximd_core::{StructuredBlockRecord, is_item_sign, is_list_marker_glyph};

use super::line_shapes::{item_number, text_line, without_an_icon};
use super::paragraphs::is_open_to_change;

pub(super) const LIST_ROLE: &str = "list";

pub(super) fn is_an_item(block: &StructuredBlockRecord) -> bool {
    block.semantic_role.as_deref() == Some(LIST_ROLE)
}

const SAME_EDGE_EM: f64 = 0.6;
const LONGEST_INDENT_EM: f64 = 8.0;
const DASH: char = '\u{2013}';
const UNSURE_SIGNS: [char; 3] = ['-', '*', DASH];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Opening {
    Sign(char),
    Number(u32, char),
}

impl Opening {
    fn of(text: &str) -> Option<Self> {
        let mut chars = text.chars();
        let first = chars.next()?;
        let stands_apart = chars.next().is_none_or(char::is_whitespace);
        if stands_apart && (is_item_sign(first) || UNSURE_SIGNS.contains(&first)) {
            return Some(Self::Sign(first));
        }
        let (number, closing) = item_number(text)?;
        (text.starts_with(|ch: char| ch.is_ascii_digit()) && matches!(closing, '.' | ')'))
            .then_some(Self::Number(number, closing))
    }

    fn is_that_of_an_item(self) -> bool {
        matches!(self, Self::Sign(sign) if is_list_marker_glyph(sign))
    }

    fn comes_right_before(self, next: Self) -> bool {
        match (self, next) {
            (Self::Sign(sign), Self::Sign(next)) => sign == next,
            (Self::Number(number, closing), Self::Number(next, next_closing)) => {
                closing == next_closing && number.checked_add(1) == Some(next)
            }
            _ => false,
        }
    }
}

struct Start {
    edge: f64,
    top: f64,
    size: f64,
    opening: Option<Opening>,
    is_indented: bool,
}

impl Start {
    fn of(block: &StructuredBlockRecord) -> Option<Self> {
        let (left, top, ..) = block.bbox?;
        let mut lines = block.lines.iter().filter_map(|line| {
            let placed = text_line(line)?;
            let edge = if placed.right_to_left {
                -placed.words.last()?.right
            } else {
                placed.words.first()?.left
            };
            Some((edge, placed.sizes.first().copied()?))
        });
        let Some((edge, size)) = lines.next().filter(|_| is_open_to_change(block)) else {
            return Some(Self {
                edge: left,
                top,
                size: 1.0,
                opening: None,
                is_indented: false,
            });
        };
        let is_indented = lines
            .next()
            .is_some_and(|(second, _)| second < edge - SAME_EDGE_EM * size);
        Some(Self {
            edge,
            top,
            size,
            opening: Opening::of(without_an_icon(&block.lines[0]).1).filter(|_| !is_indented),
            is_indented,
        })
    }

    fn is_level_with(&self, edge: f64) -> bool {
        (self.edge - edge).abs() <= SAME_EDGE_EM * self.size
    }
}

#[derive(Default, Clone, Copy)]
struct Place {
    after: Option<usize>,
    under: Option<usize>,
}

struct Level {
    edge: f64,
    block: usize,
    opening: Opening,
}

pub(super) fn mark_items(page: &mut [StructuredBlockRecord]) {
    let starts: Vec<Option<Start>> = page.iter().map(Start::of).collect();
    let places = places_on_the_page(&starts);
    let opens_an_item = |start: &Option<Start>| {
        let opening = start.as_ref().and_then(|start| start.opening);
        opening.is_some_and(Opening::is_that_of_an_item)
    };
    let mut is_item: Vec<bool> = starts.iter().map(opens_an_item).collect();
    for (block, place) in places.iter().enumerate() {
        if let Some(above) = place.after {
            is_item[above] = true;
            is_item[block] = true;
        }
    }
    for (block, place) in places.iter().enumerate() {
        is_item[block] |= place.under.is_some_and(|above| is_item[above]);
    }
    for (block, _) in page.iter_mut().zip(is_item).filter(|(_, is_item)| *is_item) {
        block.semantic_role = Some(LIST_ROLE.to_owned());
    }
}

fn places_on_the_page(starts: &[Option<Start>]) -> Vec<Place> {
    let indents: Vec<f64> = starts
        .iter()
        .flatten()
        .filter(|start| start.is_indented)
        .map(|start| start.edge)
        .collect();
    let mut places = vec![Place::default(); starts.len()];
    let mut levels: Vec<Level> = Vec::new();
    let mut top_above = f64::NEG_INFINITY;
    for (block, start) in starts.iter().enumerate() {
        let Some(start) = start else {
            continue;
        };
        let opens_as_paragraphs_do = indents.iter().any(|&indent| start.is_level_with(indent));
        let opening = start
            .opening
            .filter(|&opening| !opens_as_paragraphs_do || opening != Opening::Sign(DASH));
        let is_in_another_column = start.top < top_above;
        if is_in_another_column || opens_as_paragraphs_do && opening.is_none() {
            levels.clear();
        }
        top_above = start.top;
        levels.retain(|level| level.edge < start.edge || start.is_level_with(level.edge));
        let level = levels.pop_if(|level| start.is_level_with(level.edge));
        let Some(opening) = opening else {
            continue;
        };
        places[block] = Place {
            after: level
                .filter(|level| level.opening.comes_right_before(opening))
                .map(|level| level.block),
            under: levels
                .last()
                .filter(|level| start.edge - level.edge <= LONGEST_INDENT_EM * start.size)
                .map(|level| level.block),
        };
        levels.push(Level {
            edge: start.edge,
            block,
            opening,
        });
    }
    places
}
