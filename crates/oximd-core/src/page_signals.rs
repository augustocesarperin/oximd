use serde::{Deserialize, Serialize};

use crate::Bbox;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct PlacedImage {
    pub object: (u32, u16),
    pub bbox: Bbox,
    pub upright: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PageSignals {
    pub image_count: usize,
    pub image_coverage: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<PlacedImage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_error: Option<String>,
    #[serde(skip)]
    pub sheet: Option<Bbox>,
    #[serde(skip)]
    pub turn: u32,
    #[serde(skip)]
    pub internal_links: Vec<Bbox>,
    #[serde(skip)]
    pub text_from_ocr: bool,
    #[serde(skip)]
    pub ocr_listing: bool,
    #[serde(skip)]
    pub text_behind_a_picture: bool,
    #[serde(skip)]
    pub unread_text: bool,
    #[serde(skip)]
    pub unmapped_runs: Vec<(Bbox, (u32, u16))>,
    #[serde(skip)]
    pub vector_forms: Vec<Bbox>,
    #[serde(skip)]
    pub node_diagrams: Vec<Bbox>,
    #[serde(skip)]
    pub node_frames: Vec<Bbox>,
    #[serde(skip)]
    pub composite_figures: Vec<Bbox>,
    #[serde(skip)]
    pub marks: Vec<Mark>,
    #[serde(skip)]
    pub hidden_text: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    pub bbox: Bbox,
    pub kind: MarkKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    Straight,
    Oblique,
    Picture,
}
