mod bands;
mod features;
mod grid;
mod reader;

use oximd_core::Bbox;

pub use reader::{MAX_TEXTS, TableReader};

#[derive(Debug, Clone, PartialEq)]
pub struct PlacedText {
    pub bbox: Bbox,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rule {
    pub pos: f64,
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sheet {
    pub width: f64,
    pub height: f64,
    pub texts: Vec<PlacedText>,
    pub across: Vec<Rule>,
    pub down: Vec<Rule>,
}

pub type TextIndex = usize;

#[derive(Debug, Clone, PartialEq)]
pub struct SeenTable {
    pub bbox: Bbox,
    pub cells: Vec<Vec<Vec<TextIndex>>>,
    pub heading_rows: usize,
    pub certainty: f64,
}
