use serde::{Deserialize, Serialize};

use crate::{Bbox, BlockRole, LeftOutReason, NoTitle, bbox_union};

pub type StructuredPageRecord = Vec<StructuredBlockRecord>;

pub type StructuredDocumentRecord = Vec<StructuredPageRecord>;

pub fn number_blocks(page: &mut [StructuredBlockRecord]) {
    for (index, block) in page.iter_mut().enumerate() {
        block.index = index;
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StructuredSpanRecord {
    pub text: String,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub is_monospace: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_math: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<Bbox>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tex: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MathKind {
    Inline,
    Display,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StructuredLineRecord {
    pub text: String,
    pub spans: Vec<StructuredSpanRecord>,
    pub math_kind: Option<MathKind>,
    pub math_tex: Option<String>,
}

impl StructuredLineRecord {
    pub fn plain(text: &str, size: f64) -> Self {
        Self {
            text: text.to_string(),
            spans: vec![StructuredSpanRecord {
                text: text.to_string(),
                size,
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    pub fn open_with(&mut self, mark: &str) {
        self.text = format!("{mark}{}", self.text.trim_start());
        let Some(first) = self.spans.first_mut() else {
            return;
        };
        if first.tex.is_some() {
            let mark = StructuredSpanRecord {
                text: mark.to_string(),
                is_math: false,
                tex: None,
                ..first.clone()
            };
            self.spans.insert(0, mark);
        } else {
            first.text = format!("{mark}{}", first.text.trim_start());
        }
    }

    pub fn bbox(&self) -> Option<Bbox> {
        self.spans
            .iter()
            .filter_map(|span| span.bbox)
            .reduce(bbox_union)
    }

    pub fn has_exact_positioned_text(&self) -> bool {
        !self.spans.is_empty()
            && self.spans.iter().all(|span| span.bbox.is_some())
            && self
                .spans
                .iter()
                .map(|span| span.text.as_str())
                .collect::<String>()
                .trim()
                == self.text.trim()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableType {
    Ruled,
    RuleBounded,
    Headed,
    Aligned,
    Learned,
    Spatial,
    Gap,
    Markdown,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StructuredBlockRecord {
    pub index: usize,
    pub text: String,
    pub raw_lines: Vec<String>,
    pub line_sizes: Vec<f64>,
    pub lines: Vec<StructuredLineRecord>,
    pub bbox: Option<Bbox>,
    pub table_grid: Option<Vec<Vec<String>>>,
    pub table_type: Option<TableType>,
    pub table_score: f64,
    pub role: Option<BlockRole>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_out: Option<LeftOutReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_title: Option<NoTitle>,
}

impl StructuredBlockRecord {
    pub fn largest_size(&self) -> f64 {
        let sizes = self.line_sizes.iter().copied();
        sizes.filter(|size| size.is_finite()).fold(0.0, f64::max)
    }

    pub fn bold_share(&self) -> f64 {
        let (mut bold, mut all) = (0usize, 0usize);
        for span in self.lines.iter().flat_map(|line| &line.spans) {
            let letters = span.text.chars().filter(|ch| ch.is_alphabetic()).count();
            all += letters;
            bold += if span.bold { letters } else { 0 };
        }
        bold as f64 / all.max(1) as f64
    }

    pub fn of_plain_lines(lines: Vec<String>, size: f64) -> Self {
        Self {
            text: lines.join("\n"),
            line_sizes: vec![size; lines.len()],
            lines: lines
                .iter()
                .map(|line| StructuredLineRecord::plain(line, size))
                .collect(),
            raw_lines: lines,
            ..Default::default()
        }
    }

    pub fn leave_out(&mut self, reason: LeftOutReason) {
        self.role = Some(BlockRole::Furniture);
        self.left_out = Some(reason);
    }

    pub fn split_off_lines(&mut self, at: usize) -> Self {
        let mut tail = Self {
            index: self.index,
            raw_lines: self.raw_lines.split_off(at),
            line_sizes: self.line_sizes.split_off(at.min(self.line_sizes.len())),
            lines: self.lines.split_off(at.min(self.lines.len())),
            bbox: self.bbox,
            role: self.role.take(),
            left_out: self.left_out.take(),
            no_title: self.no_title,
            ..Default::default()
        };
        for part in [&mut *self, &mut tail] {
            part.text = part.raw_lines.join("\n");
            part.bbox = part
                .lines
                .iter()
                .flat_map(|line| &line.spans)
                .filter_map(|span| span.bbox)
                .reduce(bbox_union)
                .or(part.bbox);
        }
        tail
    }

    pub fn take_line(&mut self, at: usize) -> String {
        self.lines.remove(at);
        self.line_sizes.remove(at);
        let taken = self.raw_lines.remove(at);
        self.text = self.raw_lines.join("\n");
        taken
    }

    pub fn lines_in_step(&self) -> bool {
        if self.table_grid.is_some() {
            return true;
        }
        !self.lines.iter().any(|line| line.text.contains('\n'))
            && (self.lines.len() != self.raw_lines.len()
                || (self.text == self.raw_lines.join("\n")
                    && self
                        .raw_lines
                        .iter()
                        .zip(&self.lines)
                        .all(|(raw, line)| raw.trim() == line.text.trim())))
    }
}
