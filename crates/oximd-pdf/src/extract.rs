use std::panic::{self, AssertUnwindSafe};

use lopdf::content::Operation;
use lopdf::{Document, Object, ObjectId};
use rayon::prelude::*;
use unicode_normalization::char::compose;

use oximd_core::{
    PageSignals, PlacedImage, SCRIPT_MAX_SIZE_RATIO, is_bullet_glyph, trim_closing_marks,
};

use crate::bidi::{in_reading_order, reads_right_to_left};
use crate::content_stream;
use crate::outline::{PdfOutlineEntry, extract_outline_from_document};
use crate::ruled_tables::{self, Bbox, PathCollector, TextPiece};
use crate::structure::{TagRole, TaggedContent, TaggedElement, mcid_reading_order};
use crate::unicode::{FontMaps, decode_pdf_text_string, page_resources, resolve_dict};

mod page_edges;
mod read_page;
pub use page_edges::{PAGE_EDGE_ROLE, mark_page_edges, page_body_size, reads_as_a_sentence};
pub use read_page::{ReadPage, ReadText, TextTurn, lay_out_read_page};

const SMALL_CAPS_MIN_RATIO: f64 = 1.15;
const SMALL_CAPS_MIN_LETTERS: usize = 4;
const PARALLEL_EXTRACT_MIN_PAGES: usize = 24;
const MAX_FORM_DEPTH: usize = 8;
const MAX_FORM_OPERATIONS: usize = 2_000_000;
const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
const INVISIBLE_RENDER_MODE: i32 = 3;
const LETTER_PAGE_AREA: f64 = 612.0 * 792.0;
const MIN_NATIVE_TEXT_CHARS: usize = 40;
const GARBLED_TEXT_RATIO: f64 = 0.20;
const SCANNED_IMAGE_COVERAGE: f64 = 0.3;
const MIN_OUTLINED_TEXT_CURVES: usize = 3000;
const WORD_GAP_EM: f64 = 0.2;
const MIN_COLUMN_JUMP_EM: f64 = 2.0;
const MIN_WORD_GAP_EM: f64 = 0.08;
const TRACKED_WORD_GAP_EM: f64 = 0.12;
const MIN_LETTER_GAPS: usize = 3;
const MAX_PLACED_IMAGES: usize = 256;
const ACCENT_MAX_RISE_EM: f64 = 0.5;

pub struct ExtractedPage {
    pub blocks: Vec<oximd_core::StructuredBlockRecord>,
    pub signals: PageSignals,
}

impl ExtractedPage {
    fn failed(error: String) -> Self {
        Self {
            blocks: Vec::new(),
            signals: PageSignals {
                extraction_error: Some(error),
                ..PageSignals::default()
            },
        }
    }
}

fn isolated<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    panic::catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|payload| {
        Err(format!(
            "page extraction panicked: {}",
            panic_reason(&*payload)
        ))
    })
}

fn panic_reason(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|reason| reason.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_default()
}

pub fn extract_document_bundle(
    input_pdf: &str,
    pdf_password: Option<&str>,
    limit: usize,
) -> Result<Vec<Vec<oximd_core::StructuredBlockRecord>>, oximd_core::Error> {
    Ok(extract_document(input_pdf, pdf_password, limit)?
        .pages
        .into_iter()
        .map(|page| page.blocks)
        .collect())
}

pub struct ExtractedDocument {
    pub pages: Vec<ExtractedPage>,
    pub outline: Vec<PdfOutlineEntry>,
    pub struct_tree_used: bool,
}

pub fn extract_document(
    input_pdf: &str,
    pdf_password: Option<&str>,
    limit: usize,
) -> Result<ExtractedDocument, oximd_core::Error> {
    let doc = crate::open_document(input_pdf, pdf_password)?;
    let page_ids: Vec<ObjectId> = doc.get_pages().into_values().take(limit).collect();
    let mcid_order = mcid_reading_order(&doc);
    let extract = |page_id: &ObjectId| {
        let order = mcid_order.as_ref().and_then(|order| order.get(page_id));
        isolated(|| extract_page(&doc, *page_id, order)).unwrap_or_else(ExtractedPage::failed)
    };
    let pages = if page_ids.len() < PARALLEL_EXTRACT_MIN_PAGES {
        page_ids.iter().map(extract).collect()
    } else {
        page_ids.par_iter().map(extract).collect()
    };
    Ok(ExtractedDocument {
        pages,
        outline: isolated(|| Ok(extract_outline_from_document(&doc))).unwrap_or_default(),
        struct_tree_used: mcid_order.is_some(),
    })
}

pub fn probe_page_signals(
    input_pdf: &str,
    pdf_password: Option<&str>,
    pages_to_check: usize,
) -> Result<Vec<PageExtractSignals>, oximd_core::Error> {
    let doc = crate::open_document(input_pdf, pdf_password)?;
    let page_ids: Vec<ObjectId> = doc.get_pages().into_values().collect();
    Ok(sample_page_indexes(page_ids.len(), pages_to_check.max(1))
        .into_iter()
        .filter_map(|index| isolated(|| measure_page_signals(&doc, page_ids[index])).ok())
        .collect())
}

pub(crate) fn sample_page_indexes(page_count: usize, samples: usize) -> Vec<usize> {
    let samples = samples.min(page_count);
    (0..samples).map(|i| i * page_count / samples).collect()
}

pub fn sample_needs_ocr(signals: &[PageExtractSignals]) -> bool {
    let needing = signals
        .iter()
        .filter(|page| page.likely_needs_ocr())
        .count();
    signals.is_empty() || needing * 2 > signals.len()
}

#[derive(Debug, Clone)]
pub struct PageExtractSignals {
    pub text_op_count: usize,
    pub image_op_count: usize,
    pub inline_images: usize,
    pub image_coverage: f64,
    pub invisible_show_count: usize,
    pub show_count: usize,
    pub text_chars: usize,
    pub replacement_chars: usize,
    pub curve_count: usize,
}

impl PageExtractSignals {
    pub fn text_op_density(&self) -> f64 {
        let denom = (self.text_op_count + self.image_op_count).max(1) as f64;
        self.text_op_count as f64 / denom
    }

    pub fn invisible_text_ratio(&self) -> f64 {
        if self.show_count == 0 {
            return 0.0;
        }
        self.invisible_show_count as f64 / self.show_count as f64
    }

    pub fn replacement_char_ratio(&self) -> f64 {
        if self.text_chars == 0 {
            return 0.0;
        }
        self.replacement_chars as f64 / self.text_chars as f64
    }

    pub fn likely_needs_ocr(&self) -> bool {
        let little_text = self.text_chars < MIN_NATIVE_TEXT_CHARS;
        self.replacement_char_ratio() >= GARBLED_TEXT_RATIO
            || little_text
                && (self.image_coverage >= SCANNED_IMAGE_COVERAGE
                    || self.curve_count >= MIN_OUTLINED_TEXT_CURVES)
    }
}

fn extract_page(
    doc: &Document,
    page_id: ObjectId,
    mcid_order: Option<&std::collections::BTreeMap<u32, TaggedContent>>,
) -> Result<ExtractedPage, String> {
    let (mut interpreter, _) = interpret_page(doc, page_id, IDENTITY)?;
    let mut page_rect = page_box(doc, page_id);
    if let Some((turn, turned_rect)) = page_rect
        .zip(sideways_direction(&interpreter.spans))
        .map(|(rect, direction)| level_page(rect, direction))
    {
        (interpreter, _) = interpret_page(doc, page_id, turn)?;
        page_rect = Some(turned_rect);
    }
    if let Some([x0, y0, x1, y1]) = page_rect {
        let (left, right) = (x0.min(x1), x0.max(x1));
        let (bottom, top) = (y0.min(y1), y0.max(y1));
        interpreter.spans.retain(|span| {
            span_end(span) > left && span.x < right && span.y + span.size > bottom && span.y < top
        });
    }
    let page_top = page_rect.map_or_else(
        || highest_span_top(&interpreter.spans),
        |[_, y0, _, y1]| y0.max(y1),
    );
    let images = PageSignals {
        images: interpreter
            .placed_images
            .iter()
            .map(|image| screen_down_image(image, page_top))
            .collect(),
        ..image_signals(&interpreter, doc, page_id)
    };
    drop_overprinted_spans(&mut interpreter.spans);
    join_drop_caps(&mut interpreter.spans);
    unflag_prose_set_in_math_fonts(&mut interpreter.spans);
    let bullets = drawn_bullets(&interpreter.spans, &interpreter.paths);
    interpreter.spans.extend(bullets);
    let page_area = page_rect.map(|[x0, y0, x1, y1]| {
        (
            x0.min(x1),
            page_top - y0.max(y1),
            x0.max(x1),
            page_top - y0.min(y1),
        )
    });
    let (mut blocks, table_error) = blocks_with_tables(
        &interpreter.spans,
        mcid_order,
        &interpreter.paths,
        page_top,
        page_area,
    );
    if let Some(sheet) = page_area {
        mark_page_edges(&mut blocks, sheet);
    }
    Ok(ExtractedPage {
        blocks,
        signals: PageSignals {
            table_error,
            sheet: page_area,
            ..images
        },
    })
}

fn blocks_with_tables(
    spans: &[TextSpanOut],
    mcid_order: Option<&std::collections::BTreeMap<u32, TaggedContent>>,
    paths: &PathCollector,
    page_top: f64,
    page_area: Option<Bbox>,
) -> (Vec<oximd_core::StructuredBlockRecord>, Option<String>) {
    let blocks = spans_to_blocks(spans, mcid_order, page_top);
    let pieces: Vec<TextPiece> = spans
        .iter()
        .map(|span| TextPiece {
            bbox: screen_down_bbox(span, page_top),
            text: &span.text,
            size: span.size,
            monospace: span.monospace,
        })
        .collect();
    let detected = panic::catch_unwind(AssertUnwindSafe(|| {
        ruled_tables::detect(paths, page_top, page_area, &pieces)
    }));
    match detected {
        Ok(tables) => (crate::tables::apply_tables_to_page(&blocks, &tables), None),
        Err(payload) => (blocks, Some(panic_reason(&*payload))),
    }
}

fn image_signals(interpreter: &Interpreter<'_>, doc: &Document, page_id: ObjectId) -> PageSignals {
    PageSignals {
        image_count: interpreter.images_drawn,
        image_coverage: (interpreter.image_area / page_area(doc, page_id)).min(1.0),
        ..PageSignals::default()
    }
}

fn screen_down_image(image: &PlacedImage, page_top: f64) -> PlacedImage {
    let (x0, y0, x1, y1) = image.bbox;
    PlacedImage {
        bbox: (x0, page_top - y1, x1, page_top - y0),
        ..*image
    }
}

const MAX_PAGE_TREE_DEPTH: usize = 32;

fn page_box(doc: &Document, page_id: ObjectId) -> Option<[f64; 4]> {
    [b"CropBox".as_slice(), b"MediaBox".as_slice()]
        .into_iter()
        .find_map(|key| inherited_page_rect(doc, page_id, key))
}

#[derive(Clone, Copy, PartialEq)]
enum SidewaysText {
    RunsUp,
    RunsDown,
}

fn sideways_direction(spans: &[TextSpanOut]) -> Option<SidewaysText> {
    let chars = |direction: Option<SidewaysText>| -> usize {
        spans
            .iter()
            .filter(|span| span.sideways == direction)
            .map(visible_chars)
            .sum()
    };
    let up = chars(Some(SidewaysText::RunsUp));
    let down = chars(Some(SidewaysText::RunsDown));
    let direction = if up >= down {
        SidewaysText::RunsUp
    } else {
        SidewaysText::RunsDown
    };
    (up + down > chars(None)).then_some(direction)
}

fn level_page([x0, y0, x1, y1]: [f64; 4], text: SidewaysText) -> ([f64; 6], [f64; 4]) {
    let (left, right) = (x0.min(x1), x0.max(x1));
    let (bottom, top) = (y0.min(y1), y0.max(y1));
    let turn = match text {
        SidewaysText::RunsUp => [0.0, -1.0, 1.0, 0.0, -bottom, right],
        SidewaysText::RunsDown => [0.0, 1.0, -1.0, 0.0, top, -left],
    };
    (turn, [0.0, 0.0, top - bottom, right - left])
}

fn inherited_page_rect(doc: &Document, page_id: ObjectId, key: &[u8]) -> Option<[f64; 4]> {
    let mut node = doc.get_dictionary(page_id).ok()?;
    for _ in 0..MAX_PAGE_TREE_DEPTH {
        if let Some(rect) = node
            .get(key)
            .ok()
            .and_then(|value| doc.dereference(value).ok())
            .and_then(|(_, value)| rect_from_object(value))
        {
            return Some(rect);
        }
        let parent = node.get(b"Parent").ok()?.as_reference().ok()?;
        node = doc.get_dictionary(parent).ok()?;
    }
    None
}

fn rect_from_object(value: &Object) -> Option<[f64; 4]> {
    let values = value.as_array().ok()?;
    if values.len() != 4 {
        return None;
    }
    let mut rect = [0.0; 4];
    for (slot, value) in rect.iter_mut().zip(values) {
        *slot = as_f64(value).ok().filter(|number| number.is_finite())?;
    }
    Some(rect)
}

fn highest_span_top(spans: &[TextSpanOut]) -> f64 {
    spans
        .iter()
        .map(|span| span.y + span.size)
        .filter(|top| top.is_finite())
        .fold(0.0, f64::max)
}

pub(crate) fn measure_page_signals(
    doc: &Document,
    page_id: ObjectId,
) -> Result<PageExtractSignals, String> {
    let (interpreter, inline_images) = interpret_page(doc, page_id, IDENTITY)?;
    let images = image_signals(&interpreter, doc, page_id);
    let (text_chars, replacement_chars) = interpreter
        .spans
        .iter()
        .flat_map(|span| span.text.chars())
        .filter(|ch| !ch.is_whitespace())
        .fold((0, 0), |(chars, bad), ch| {
            (chars + 1, bad + usize::from(ch == '\u{FFFD}'))
        });
    Ok(PageExtractSignals {
        text_op_count: interpreter.spans.len(),
        image_op_count: images.image_count,
        inline_images,
        image_coverage: images.image_coverage,
        invisible_show_count: interpreter.invisible_shows,
        show_count: interpreter.shows,
        text_chars,
        replacement_chars,
        curve_count: interpreter.curves,
    })
}

fn interpret_page(
    doc: &Document,
    page_id: ObjectId,
    ctm: [f64; 6],
) -> Result<(Interpreter<'_>, usize), String> {
    let content_data = crate::stream::page_content(doc, page_id);
    let page = content_stream::decode(&content_data)?;
    let mut interpreter = Interpreter::new(doc, page_id);
    interpreter.ctm = ctm;
    for op in &page.operations {
        let _ = interpreter.handle(op);
    }
    Ok((interpreter, page.inline_images))
}

fn page_area(doc: &Document, page_id: ObjectId) -> f64 {
    [b"CropBox".as_slice(), b"MediaBox".as_slice()]
        .into_iter()
        .find_map(|key| inherited_page_rect(doc, page_id, key))
        .map(|[x0, y0, x1, y1]| ((x1 - x0) * (y1 - y0)).abs())
        .filter(|area| *area > 1.0)
        .unwrap_or(LETTER_PAGE_AREA)
}

const MIN_LEADER_GLYPHS: usize = 3;

pub(crate) fn clean_glyph_text(glyphs: &mut [(u32, String)]) {
    for (_, text) in glyphs.iter_mut() {
        if !text.is_empty() && text.chars().all(is_stray_control) {
            text.clear();
        }
        if text.contains('\u{2011}') {
            *text = text.replace('\u{2011}', "-");
        }
    }
    let mut start = 0;
    while start < glyphs.len() {
        let code = glyphs[start].0;
        let run = glyphs[start..]
            .iter()
            .take_while(|(other, text)| *other == code && text == "\u{FFFD}")
            .count();
        if run >= MIN_LEADER_GLYPHS {
            glyphs[start..start + run]
                .iter_mut()
                .for_each(|(_, text)| text.clear());
        }
        start += run.max(1);
    }
}

pub(crate) fn without_textless_marks(text: &str) -> String {
    let chars: Vec<char> = text.chars().filter(|&ch| !is_stray_control(ch)).collect();
    chars
        .chunk_by(|a, b| a == b)
        .filter(|run| !(run[0] == '\u{FFFD}' && run.len() >= MIN_LEADER_GLYPHS))
        .flatten()
        .collect()
}

fn is_stray_control(ch: char) -> bool {
    ch.is_ascii_control() && !ch.is_ascii_whitespace()
}

#[derive(Default)]
struct GlyphLayout {
    text: String,
    advance: f64,
    first_ink_end: Option<f64>,
    last_ink_start: f64,
    ink_end: f64,
}

struct DrawnGlyph {
    ch: char,
    start_x: f64,
    end_x: f64,
    y: f64,
    size: f64,
    math: bool,
}

impl DrawnGlyph {
    fn as_accent_of(&self, letter: &DrawnGlyph) -> Option<String> {
        let mark = combining_mark(self.ch)?;
        let center = (self.start_x + self.end_x) / 2.0;
        let on_the_letter = (letter.start_x..letter.end_x).contains(&center)
            && (self.y - letter.y).abs() <= self.size * ACCENT_MAX_RISE_EM;
        (on_the_letter && letter.ch.is_alphabetic() && !letter.math)
            .then(|| accented(letter.ch, mark))
    }
}

fn combining_mark(accent: char) -> Option<char> {
    Some(match accent {
        '`' => '\u{300}',
        '\u{b4}' => '\u{301}',
        '^' | '\u{2c6}' => '\u{302}',
        '~' | '\u{2dc}' => '\u{303}',
        '\u{af}' => '\u{304}',
        '\u{2d8}' => '\u{306}',
        '\u{2d9}' => '\u{307}',
        '\u{a8}' => '\u{308}',
        '\u{2da}' => '\u{30a}',
        '\u{2dd}' => '\u{30b}',
        '\u{2c7}' => '\u{30c}',
        '\u{b8}' => '\u{327}',
        '\u{2db}' => '\u{328}',
        _ => return None,
    })
}

fn accented(letter: char, mark: char) -> String {
    let dotted = match letter {
        '\u{131}' => 'i',
        '\u{237}' => 'j',
        other => other,
    };
    compose(dotted, mark).map_or_else(|| format!("{letter}{mark}"), String::from)
}

#[derive(Clone)]
struct TextSpanOut {
    text: String,
    x: f64,
    y: f64,
    end_x: f64,
    sideways: Option<SidewaysText>,
    size: f64,
    bold: bool,
    italic: bool,
    monospace: bool,
    math: bool,
    invisible: bool,
    mcid: Option<u32>,
    seq: usize,
}

struct Interpreter<'a> {
    doc: &'a Document,
    resources: Option<&'a lopdf::Dictionary>,
    fonts: FontMaps,
    font_name: Option<String>,
    in_text: bool,
    text_matrix: [f64; 6],
    line_matrix: [f64; 6],
    font_size: f64,
    char_spacing: f64,
    word_spacing: f64,
    horizontal_scaling: f64,
    leading: f64,
    render_mode: i32,
    rise: f64,
    spans: Vec<TextSpanOut>,
    graphics_stack: Vec<GraphicsState>,
    ctm: [f64; 6],
    marked_content: Vec<MarkedContent>,
    last_glyph: Option<DrawnGlyph>,
    span_seq: usize,
    form_depth: usize,
    active_forms: Vec<lopdf::ObjectId>,
    form_operations: usize,
    paths: PathCollector,
    images_drawn: usize,
    image_area: f64,
    curves: usize,
    placed_images: Vec<PlacedImage>,
    shows: usize,
    invisible_shows: usize,
}

struct GraphicsState {
    ctm: [f64; 6],
    font_name: Option<String>,
    font_size: f64,
    char_spacing: f64,
    word_spacing: f64,
    horizontal_scaling: f64,
    leading: f64,
    render_mode: i32,
    rise: f64,
}

#[derive(Default)]
struct MarkedContent {
    actual_text: Option<String>,
    consumed: bool,
    mcid: Option<u32>,
}

impl<'a> Interpreter<'a> {
    fn new(doc: &'a Document, page_id: ObjectId) -> Self {
        Self {
            doc,
            resources: page_resources(doc, page_id),
            fonts: FontMaps::from_page(doc, page_id),
            font_name: None,
            in_text: false,
            text_matrix: IDENTITY,
            line_matrix: IDENTITY,
            font_size: 12.0,
            char_spacing: 0.0,
            word_spacing: 0.0,
            horizontal_scaling: 100.0,
            leading: 0.0,
            render_mode: 0,
            rise: 0.0,
            spans: Vec::new(),
            graphics_stack: Vec::new(),
            ctm: IDENTITY,
            marked_content: Vec::new(),
            last_glyph: None,
            span_seq: 0,
            form_depth: 0,
            active_forms: Vec::new(),
            form_operations: 0,
            paths: PathCollector::default(),
            images_drawn: 0,
            image_area: 0.0,
            curves: 0,
            placed_images: Vec::new(),
            shows: 0,
            invisible_shows: 0,
        }
    }

    fn save_graphics_state(&self) -> GraphicsState {
        GraphicsState {
            ctm: self.ctm,
            font_name: self.font_name.clone(),
            font_size: self.font_size,
            char_spacing: self.char_spacing,
            word_spacing: self.word_spacing,
            horizontal_scaling: self.horizontal_scaling,
            leading: self.leading,
            render_mode: self.render_mode,
            rise: self.rise,
        }
    }

    fn restore_graphics_state(&mut self, state: GraphicsState) {
        self.ctm = state.ctm;
        self.font_name = state.font_name;
        self.font_size = state.font_size;
        self.char_spacing = state.char_spacing;
        self.word_spacing = state.word_spacing;
        self.horizontal_scaling = state.horizontal_scaling;
        self.leading = state.leading;
        self.render_mode = state.render_mode;
        self.rise = state.rise;
    }

    fn current_mcid(&self) -> Option<u32> {
        if self.form_depth != 0 {
            return None;
        }
        self.marked_content
            .iter()
            .rev()
            .find_map(|scope| scope.mcid)
    }

    fn handle(&mut self, op: &Operation) -> Result<(), String> {
        match op.operator.as_str() {
            "q" => self.graphics_stack.push(self.save_graphics_state()),
            "Q" => {
                if let Some(m) = self.graphics_stack.pop() {
                    self.restore_graphics_state(m);
                }
            }
            "cm" => {
                if let Some(m) = matrix_from_operands(&op.operands) {
                    self.ctm = multiply_matrix(self.ctm, m);
                }
            }
            "Do" => self.handle_do(&op.operands)?,
            "EI" => self.record_image(),
            "BT" => {
                self.in_text = true;
                self.text_matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
                self.line_matrix = self.text_matrix;
            }
            "ET" => {
                self.in_text = false;
            }
            "Tf" => {
                if op.operands.len() >= 2 {
                    if let Object::Name(name) = &op.operands[0] {
                        self.font_name = Some(String::from_utf8_lossy(name).into_owned());
                    }
                    if let Ok(size) = as_f64(&op.operands[1]) {
                        self.font_size = size.abs().max(0.1);
                    }
                }
            }
            "Tr" => {
                if let Some(v) = op.operands.first().and_then(|o| as_f64(o).ok()) {
                    self.render_mode = v as i32;
                }
            }
            "Tc" => {
                if let Some(v) = op.operands.first().and_then(|o| as_f64(o).ok()) {
                    self.char_spacing = v;
                }
            }
            "Tw" => {
                if let Some(v) = op.operands.first().and_then(|o| as_f64(o).ok()) {
                    self.word_spacing = v;
                }
            }
            "Tz" => {
                if let Some(v) = op.operands.first().and_then(|o| as_f64(o).ok()) {
                    self.horizontal_scaling = v;
                }
            }
            "TL" => {
                if let Some(v) = op.operands.first().and_then(|o| as_f64(o).ok()) {
                    self.leading = v;
                }
            }
            "Ts" => {
                if let Some(v) = op.operands.first().and_then(|o| as_f64(o).ok()) {
                    self.rise = v;
                }
            }
            "Tm" => {
                if let Some(m) = matrix_from_operands(&op.operands) {
                    self.text_matrix = m;
                    self.line_matrix = m;
                }
            }
            "Td" => {
                if op.operands.len() >= 2 {
                    let tx = as_f64(&op.operands[0]).unwrap_or(0.0);
                    let ty = as_f64(&op.operands[1]).unwrap_or(0.0);
                    self.text_matrix =
                        multiply_matrix(self.line_matrix, [1.0, 0.0, 0.0, 1.0, tx, ty]);
                    self.line_matrix = self.text_matrix;
                }
            }
            "TD" => {
                if op.operands.len() >= 2 {
                    let tx = as_f64(&op.operands[0]).unwrap_or(0.0);
                    let ty = as_f64(&op.operands[1]).unwrap_or(0.0);
                    self.leading = -ty;
                    self.text_matrix =
                        multiply_matrix(self.line_matrix, [1.0, 0.0, 0.0, 1.0, tx, ty]);
                    self.line_matrix = self.text_matrix;
                }
            }
            "T*" => {
                self.text_matrix =
                    multiply_matrix(self.line_matrix, [1.0, 0.0, 0.0, 1.0, 0.0, -self.leading]);
                self.line_matrix = self.text_matrix;
            }
            "Tj" | "'" | "\"" => {
                if op.operator == "\"" && op.operands.len() >= 3 {
                    self.word_spacing = as_f64(&op.operands[0])?;
                    self.char_spacing = as_f64(&op.operands[1])?;
                }
                if op.operator == "'" || op.operator == "\"" {
                    self.text_matrix =
                        multiply_matrix(self.line_matrix, [1.0, 0.0, 0.0, 1.0, 0.0, -self.leading]);
                    self.line_matrix = self.text_matrix;
                }
                if let Some(obj) = op.operands.last() {
                    self.show_text(obj)?;
                }
            }
            "TJ" => {
                if let Some(Object::Array(items)) = op.operands.first() {
                    for item in items {
                        match item {
                            Object::String(_, _) => self.show_text(item)?,
                            Object::Integer(offset) => self.apply_tj_offset(*offset as f64),
                            Object::Real(offset) => self.apply_tj_offset(*offset),
                            _ => {}
                        }
                    }
                }
            }
            "BDC" | "BMC" => {
                self.capture_marked_content(&op.operands);
            }
            "m" | "l" | "c" | "v" | "y" | "re" | "h" => self.build_path(op),
            "S" => self.paths.stroke(),
            "B" | "B*" => {
                self.paths.take_dot();
                self.paths.stroke();
            }
            "s" => {
                self.paths.close();
                self.paths.stroke();
            }
            "b" | "b*" => {
                self.paths.close();
                self.paths.take_dot();
                self.paths.stroke();
            }
            "f" | "F" | "f*" => self.paths.fill(),
            "n" => self.paths.discard(),
            "EMC" => {
                self.marked_content.pop();
            }
            _ => {}
        }
        Ok(())
    }

    fn build_path(&mut self, op: &Operation) {
        let numbers: Vec<f64> = op.operands.iter().filter_map(|o| as_f64(o).ok()).collect();
        let at = |index: usize| -> Option<(f64, f64)> {
            Some(transform_point(
                self.ctm,
                *numbers.get(index)?,
                *numbers.get(index + 1)?,
            ))
        };
        match op.operator.as_str() {
            "m" => at(0).into_iter().for_each(|p| self.paths.move_to(p)),
            "l" => at(0).into_iter().for_each(|p| self.paths.line_to(p)),
            "c" => {
                self.curves += 1;
                at(4).into_iter().for_each(|p| self.paths.curve_to(p));
            }
            "v" | "y" => {
                self.curves += 1;
                at(2).into_iter().for_each(|p| self.paths.curve_to(p));
            }
            "h" => self.paths.close(),
            "re" if numbers.len() >= 4 => {
                let (x, y, w, h) = (numbers[0], numbers[1], numbers[2], numbers[3]);
                let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
                    .map(|(px, py)| transform_point(self.ctm, px, py));
                self.paths.rectangle(corners);
            }
            _ => {}
        }
    }

    fn text_is_slanted(&self) -> bool {
        let [a, b, c, d, ..] = multiply_matrix(self.ctm, self.text_matrix);
        let axes = a.hypot(b) * c.hypot(d);
        axes > 0.0 && (a * c + b * d).abs() / axes >= SLANT_MIN_COSINE
    }

    fn rendered_font_size(&self) -> f64 {
        let rendering = multiply_matrix(self.ctm, self.text_matrix);
        let size = (self.font_size * rendering[2].hypot(rendering[3])).abs();
        if size.is_finite() && size > 0.0 {
            size
        } else {
            self.font_size.abs()
        }
    }

    fn apply_tj_offset(&mut self, offset: f64) {
        let adj = -offset / 1000.0 * self.font_size * (self.horizontal_scaling / 100.0);
        self.text_matrix = multiply_matrix(self.text_matrix, [1.0, 0.0, 0.0, 1.0, adj, 0.0]);
    }

    fn capture_marked_content(&mut self, operands: &[Object]) {
        let mut scope = MarkedContent::default();
        for op in operands {
            if let Object::Dictionary(dict) = op {
                if let Ok(Object::Integer(mcid)) = dict.get(b"MCID") {
                    scope.mcid = u32::try_from(*mcid).ok();
                }
                if let Ok(Object::String(bytes, _)) = dict.get(b"ActualText") {
                    let text = decode_pdf_text_string(self.doc, bytes);
                    scope.actual_text = Some(
                        without_textless_marks(&text)
                            .chars()
                            .map(|ch| {
                                if ch.is_whitespace() && !ch.is_control() {
                                    ' '
                                } else {
                                    ch
                                }
                            })
                            .collect(),
                    );
                }
            }
        }
        self.marked_content.push(scope);
    }

    fn show_text(&mut self, obj: &Object) -> Result<(), String> {
        if !self.in_text {
            return Ok(());
        }
        let Object::String(raw, _) = obj else {
            return Ok(());
        };
        self.shows += 1;
        if self.draws_invisibly() {
            self.invisible_shows += 1;
        }
        let font = self.font_name.clone().unwrap_or_default();
        let mut glyphs = self.fonts.glyphs(&font, raw);
        clean_glyph_text(&mut glyphs);
        let draws_symbols = self.fonts.draws_symbols(&font);
        let actual_text = self
            .marked_content
            .iter_mut()
            .rev()
            .find(|scope| scope.actual_text.is_some())
            .filter(|scope| {
                !(draws_symbols
                    && scope
                        .actual_text
                        .as_deref()
                        .is_some_and(is_private_use_only))
            })
            .map(|scope| {
                if std::mem::replace(&mut scope.consumed, true) {
                    String::new()
                } else {
                    scope.actual_text.clone().unwrap_or_default()
                }
            });
        if actual_text.is_some() || self.sets_monospace(&font) {
            self.show_glyphs(&font, &glyphs, actual_text);
            return Ok(());
        }
        let mut rest = glyphs.as_slice();
        while let Some((cell, blank)) = self.column_jump(&font, rest) {
            self.show_glyphs(&font, &rest[..cell], None);
            let jump = self.lay_out_glyphs(&font, &rest[cell..cell + blank]);
            self.text_matrix = translate_x(self.text_matrix, jump.advance);
            rest = &rest[cell + blank..];
        }
        self.show_glyphs(&font, rest, None);
        Ok(())
    }

    fn column_jump(&self, font: &str, glyphs: &[(u32, String)]) -> Option<(usize, usize)> {
        let min_blank = self.font_size.abs() * MIN_COLUMN_JUMP_EM;
        let mut ink_end = 0;
        let mut blank = 0.0;
        for (index, (code, glyph)) in glyphs.iter().enumerate() {
            if !glyph.chars().all(char::is_whitespace) {
                if ink_end > 0 && blank >= min_blank {
                    return Some((ink_end, index - ink_end));
                }
                ink_end = index + 1;
                blank = self.char_spacing;
            } else {
                let width = self.fonts.advance_units(font, *code) / 1000.0 * self.font_size;
                blank += width + self.glyph_spacing(font, *code);
            }
        }
        None
    }

    fn glyph_spacing(&self, font: &str, code: u32) -> f64 {
        if code == 32 && self.fonts.applies_word_spacing(font) {
            self.char_spacing + self.word_spacing
        } else {
            self.char_spacing
        }
    }

    fn show_glyphs(&mut self, font: &str, glyphs: &[(u32, String)], actual_text: Option<String>) {
        let (tx, ty) = transform_point(self.text_matrix, 0.0, self.rise);
        let (mut x, y) = transform_point(self.ctm, tx, ty);
        let size = self.rendered_font_size();
        let layout = self.lay_out_glyphs(font, glyphs);
        let start_matrix = self.text_matrix;
        self.text_matrix = translate_x(start_matrix, layout.advance);
        let mut text = actual_text.unwrap_or(layout.text);
        if text.is_empty() {
            return;
        }
        let at_offset = |offset: f64| {
            let (tx, ty) = transform_point(translate_x(start_matrix, offset), 0.0, self.rise);
            transform_point(self.ctm, tx, ty)
        };
        let (end_x, end_y) = at_offset(layout.ink_end);
        let first_end_x = at_offset(layout.first_ink_end.unwrap_or(layout.ink_end)).0;
        let last_start_x = at_offset(layout.last_ink_start).0;
        let style = self.fonts.style(font);
        let drawn = |ch: Option<char>, start_x: f64, end_x: f64| {
            ch.map(|ch| DrawnGlyph {
                ch,
                start_x,
                end_x,
                y,
                size,
                math: style.math,
            })
        };
        if let Some(first) = drawn(text.chars().next(), x, first_end_x) {
            if self.join_accent(first, &mut text) {
                x = first_end_x;
            }
        }
        if text.is_empty() {
            return;
        }
        self.last_glyph = drawn(text.chars().next_back(), last_start_x, end_x);
        let seq = self.span_seq;
        self.span_seq += 1;
        self.spans.push(TextSpanOut {
            text,
            x,
            y,
            end_x,
            sideways: ((end_y - y).abs() > (end_x - x).abs()).then_some(if end_y > y {
                SidewaysText::RunsUp
            } else {
                SidewaysText::RunsDown
            }),
            size,
            bold: style.bold,
            italic: style.italic || self.text_is_slanted(),
            monospace: self.sets_monospace(font),
            math: style.math,
            invisible: self.draws_invisibly(),
            mcid: self.current_mcid(),
            seq,
        });
    }

    fn draws_invisibly(&self) -> bool {
        self.render_mode == INVISIBLE_RENDER_MODE
    }

    fn sets_monospace(&self, font: &str) -> bool {
        !self.draws_invisibly() && self.fonts.style(font).monospace
    }

    fn join_accent(&mut self, first: DrawnGlyph, text: &mut String) -> bool {
        let (Some(previous), Some(before)) = (self.last_glyph.take(), self.spans.last_mut()) else {
            return false;
        };
        if let Some(letter) = previous.as_accent_of(&first) {
            before.text.pop();
            before.end_x = previous.start_x;
            if before.text.is_empty() {
                self.spans.pop();
            }
            text.replace_range(..first.ch.len_utf8(), &letter);
            return false;
        }
        let Some(letter) = first.as_accent_of(&previous) else {
            return false;
        };
        before.text.pop();
        before.text.push_str(&letter);
        text.remove(0);
        self.last_glyph = letter
            .chars()
            .next_back()
            .map(|ch| DrawnGlyph { ch, ..previous });
        true
    }

    fn lay_out_glyphs(&self, font: &str, glyphs: &[(u32, String)]) -> GlyphLayout {
        let scale = self.horizontal_scaling / 100.0;
        let em = self.font_size.abs();
        let spaces_are_columns = self.sets_monospace(font);
        let mut layout = GlyphLayout::default();
        let mut gap_after_previous = false;
        for (code, glyph) in glyphs {
            let width = self.fonts.advance_units(font, *code) / 1000.0 * self.font_size;
            let spacing = self.glyph_spacing(font, *code);
            if glyph == " " {
                if width + spacing > MIN_WORD_GAP_EM * em
                    && (spaces_are_columns || !layout.text.ends_with(' '))
                {
                    layout.text.push(' ');
                }
                gap_after_previous = false;
            } else if !glyph.is_empty() && glyph.chars().all(char::is_whitespace) {
                if !layout.text.ends_with(' ') {
                    layout.text.push(' ');
                }
                gap_after_previous = false;
            } else {
                if gap_after_previous && !layout.text.is_empty() && !layout.text.ends_with(' ') {
                    layout.text.push(' ');
                }
                layout.text.push_str(glyph);
                gap_after_previous = self.char_spacing >= WORD_GAP_EM * em;
            }
            if !glyph.is_empty() {
                layout.last_ink_start = layout.advance;
                layout.ink_end = layout.advance + width * scale;
                layout.first_ink_end.get_or_insert(layout.ink_end);
            }
            layout.advance += (width + spacing) * scale;
        }
        layout
    }

    fn record_image(&mut self) {
        self.images_drawn += 1;
        self.image_area += (self.ctm[0] * self.ctm[3] - self.ctm[1] * self.ctm[2]).abs();
    }

    fn place_image(&mut self, object: ObjectId) {
        if self.placed_images.len() >= MAX_PLACED_IMAGES {
            return;
        }
        let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]
            .map(|(x, y)| transform_point(self.ctm, x, y));
        let bbox = corners.iter().fold(
            (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
            |(x0, y0, x1, y1), &(x, y)| (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
        );
        if [bbox.0, bbox.1, bbox.2, bbox.3]
            .iter()
            .all(|value| value.is_finite())
        {
            self.placed_images.push(PlacedImage { object, bbox });
        }
    }

    fn handle_do(&mut self, operands: &[Object]) -> Result<(), String> {
        if self.form_depth >= MAX_FORM_DEPTH {
            return Ok(());
        }
        let Some(Object::Name(name)) = operands.first() else {
            return Ok(());
        };
        let Some((id, stream)) = self.xobject(name) else {
            return Ok(());
        };
        if id.is_some_and(|id| self.active_forms.contains(&id)) {
            return Ok(());
        }
        match stream.dict.get(b"Subtype") {
            Ok(Object::Name(n)) if n == b"Form" => {}
            Ok(Object::Name(n)) if n == b"Image" => {
                self.record_image();
                if let Some(id) = id {
                    self.place_image(id);
                }
                return Ok(());
            }
            _ => return Ok(()),
        }
        let data = crate::stream::decoded_stream_bytes(stream);
        let form = content_stream::decode(&data)?;
        let form_resources = stream
            .dict
            .get(b"Resources")
            .ok()
            .and_then(|o| resolve_dict(self.doc, o));
        let page_resources = self.resources;
        let page_fonts = form_resources
            .filter(|resources| resources.has(b"Font"))
            .map(|resources| {
                std::mem::replace(
                    &mut self.fonts,
                    FontMaps::from_resources(self.doc, resources),
                )
            });
        self.resources = form_resources.or(page_resources);
        self.form_depth += 1;
        self.active_forms.extend(id);
        let marked = self.marked_content.len();
        let depth = self.graphics_stack.len();
        self.graphics_stack.push(self.save_graphics_state());
        if let Some(matrix) = stream
            .dict
            .get(b"Matrix")
            .ok()
            .and_then(|m| m.as_array().ok())
            .and_then(|m| matrix_from_operands(m))
        {
            self.ctm = multiply_matrix(self.ctm, matrix);
        }
        for op in &form.operations {
            if self.form_operations >= MAX_FORM_OPERATIONS {
                break;
            }
            self.form_operations += 1;
            let _ = self.handle(op);
        }
        self.marked_content.truncate(marked);
        self.graphics_stack.truncate(depth + 1);
        if let Some(state) = self.graphics_stack.pop() {
            self.restore_graphics_state(state);
        }
        self.form_depth -= 1;
        if id.is_some() {
            self.active_forms.pop();
        }
        self.resources = page_resources;
        if let Some(fonts) = page_fonts {
            self.fonts = fonts;
        }
        Ok(())
    }

    fn xobject(&self, name: &[u8]) -> Option<(Option<lopdf::ObjectId>, &'a lopdf::Stream)> {
        let xobjects = resolve_dict(self.doc, self.resources?.get(b"XObject").ok()?)?;
        match xobjects.get(name).ok()? {
            Object::Reference(id) => {
                Some((Some(*id), self.doc.get_object(*id).ok()?.as_stream().ok()?))
            }
            Object::Stream(stream) => Some((None, stream)),
            _ => None,
        }
    }
}

fn drop_overprinted_spans(spans: &mut Vec<TextSpanOut>) {
    let keep: Vec<bool> = {
        let mut cells: std::collections::HashMap<(&str, i64, i64), Vec<usize>> =
            std::collections::HashMap::new();
        spans
            .iter()
            .enumerate()
            .map(|(index, span)| {
                let text = span.text.trim();
                let reach = span.size * OVERPRINT_TOLERANCE_EM;
                if text.is_empty() || reach.is_nan() || reach <= 0.0 {
                    return true;
                }
                let (cell_x, cell_y) = (
                    (span.x / reach).floor() as i64,
                    (span.y / reach).floor() as i64,
                );
                let overprints = |other: &TextSpanOut| {
                    other.sideways == span.sideways
                        && (other.size - span.size).abs() <= span.size * OVERPRINT_SIZE_TOLERANCE
                        && (other.x - span.x).abs() <= reach
                        && (other.y - span.y).abs() <= reach
                };
                let repeated = (-1..=1).any(|dx| {
                    (-1..=1).any(|dy| {
                        cells
                            .get(&(text, cell_x + dx, cell_y + dy))
                            .is_some_and(|indices| {
                                indices.iter().any(|&other| overprints(&spans[other]))
                            })
                    })
                });
                if !repeated {
                    cells.entry((text, cell_x, cell_y)).or_default().push(index);
                }
                !repeated
            })
            .collect()
    };
    let mut flags = keep.into_iter();
    spans.retain(|_| flags.next().unwrap_or(true));
}

fn join_drop_caps(spans: &mut Vec<TextSpanOut>) {
    let Some(body) = body_size(spans) else {
        return;
    };
    let letters: Vec<usize> = (0..spans.len())
        .filter(|&index| {
            let span = &spans[index];
            span.sideways.is_none()
                && span.size > body * DISPLAY_GLYPH_MIN_RATIO
                && is_opening_letter(&span.text)
        })
        .take(MAX_DROP_CAPS)
        .collect();
    for letter in letters {
        let beside = lines_beside_drop_cap(spans, letter, body);
        let [first, others @ ..] = beside.as_slice() else {
            continue;
        };
        let left = spans[letter].x;
        let others_start = others
            .iter()
            .map(|&line| spans[line].x)
            .fold(f64::INFINITY, f64::min);
        let text = std::mem::take(&mut spans[letter].text);
        let opening = &mut spans[*first];
        let is_a_word = opening.x - others_start >= opening.size * WORD_GAP_EM;
        let space = if is_a_word { " " } else { "" };
        opening.text = format!("{}{space}{}", text.trim(), opening.text);
        for line in beside {
            spans[line].x = left;
        }
    }
    spans.retain(|span| !span.text.is_empty());
}

fn is_opening_letter(text: &str) -> bool {
    let mut chars = text
        .trim()
        .trim_start_matches([
            '"', '\'', '\u{201c}', '\u{2018}', '\u{ab}', '\u{bf}', '\u{a1}',
        ])
        .chars();
    chars.next().is_some_and(char::is_alphabetic) && chars.next().is_none()
}

fn lines_beside_drop_cap(spans: &[TextSpanOut], letter: usize, body: f64) -> Vec<usize> {
    let cap = &spans[letter];
    let edge = span_end(cap);
    let mut touching: Vec<usize> = (0..spans.len())
        .filter(|&index| {
            let line = &spans[index];
            let gap = (line.x - edge) / line.size;
            line.sideways.is_none()
                && visible_chars(line) > 0
                && line.size >= body * DROP_CAP_LINE_MIN_BODY
                && cap.size > line.size * DISPLAY_GLYPH_MIN_RATIO
                && line.y >= cap.y - line.size * SAME_BASELINE_EM
                && line.y <= cap.y + cap.size
                && (-SCRIPT_MAX_GAP_EM..=DROP_CAP_MAX_GAP_EM).contains(&gap)
        })
        .collect();
    touching.sort_by(|&a, &b| compare_f64_asc(spans[a].x, spans[b].x));
    let mut lines: Vec<usize> = Vec::new();
    for index in touching {
        let line = &spans[index];
        let starts_a_line = lines
            .iter()
            .all(|&other| (spans[other].y - line.y).abs() > line.size * SAME_BASELINE_EM);
        if starts_a_line {
            lines.push(index);
        }
    }
    lines.sort_by(|&a, &b| compare_f64_desc(spans[a].y, spans[b].y));
    let [first, second, ..] = lines.as_slice() else {
        return Vec::new();
    };
    let (first, size) = (&spans[*first], spans[*second].size);
    let top = |span: &TextSpanOut| span.y + span.size * CAP_HEIGHT_EM;
    let level = (top(cap) - top(first)).abs() <= size * DROP_CAP_TOP_TOLERANCE_EM;
    let raised = top(cap) > top(first)
        && lines
            .iter()
            .any(|&line| (spans[line].y - cap.y).abs() <= size * SAME_BASELINE_EM);
    let goes_on_below = spans.iter().any(|below| {
        (below.size - size).abs() <= size * DROP_CAP_SIZE_TOLERANCE
            && (0.5..=DROP_CAP_MAX_PITCH_EM).contains(&((cap.y - below.y) / size))
            && (cap.x - size..=first.x + size).contains(&below.x)
    });
    if (level || raised) && goes_on_below {
        lines
    } else {
        Vec::new()
    }
}

const MAX_DROP_CAPS: usize = 256;
const DROP_CAP_LINE_MIN_BODY: f64 = 0.7;
const DROP_CAP_MAX_GAP_EM: f64 = 1.0;
const DROP_CAP_TOP_TOLERANCE_EM: f64 = 0.6;
const DROP_CAP_MAX_PITCH_EM: f64 = 3.0;
const DROP_CAP_SIZE_TOLERANCE: f64 = 0.15;
const CAP_HEIGHT_EM: f64 = 0.7;

const OVERPRINT_TOLERANCE_EM: f64 = 0.2;
const OVERPRINT_SIZE_TOLERANCE: f64 = 0.05;

fn drawn_bullets(spans: &[TextSpanOut], paths: &PathCollector) -> Vec<TextSpanOut> {
    let dots = paths.bullet_candidates();
    if dots.is_empty() {
        return Vec::new();
    }
    let Some(body) = body_size(spans) else {
        return Vec::new();
    };
    let mut by_baseline: Vec<&TextSpanOut> =
        spans.iter().filter(|span| span.y.is_finite()).collect();
    by_baseline.sort_by(|a, b| compare_f64_asc(a.y, b.y));
    let tallest = spans.iter().map(|span| span.size).fold(0.0, f64::max);
    let items: Vec<(Bbox, &TextSpanOut)> = dots
        .iter()
        .filter_map(|&dot| Some((dot, bulleted_item(&by_baseline, tallest, dot, body)?)))
        .filter(|&(dot, _)| !paths.crosses(dot))
        .collect();
    let mut bulleted = std::collections::HashSet::new();
    items
        .iter()
        .filter(|((x0, y0, ..), item)| {
            items.iter().any(|((other_x0, other_y0, ..), _)| {
                (other_x0 - x0).abs() <= item.size * BULLET_COLUMN_TOLERANCE_EM
                    && (other_y0 - y0).abs() >= item.size
            })
        })
        .filter(|(_, item)| bulleted.insert(item.seq))
        .map(|&((x0, _, x1, _), item)| TextSpanOut {
            text: "\u{2022}".to_string(),
            x: x0,
            end_x: x1,
            bold: false,
            italic: false,
            monospace: false,
            math: false,
            ..item.clone()
        })
        .collect()
}

fn bulleted_item<'a>(
    by_baseline: &[&'a TextSpanOut],
    tallest: f64,
    (x0, y0, x1, y1): Bbox,
    body: f64,
) -> Option<&'a TextSpanOut> {
    let middle = (y0 + y1) / 2.0;
    let item = *baseline_window(by_baseline, middle - tallest * BULLET_CENTER_MAX_EM, middle)
        .iter()
        .filter(|span| {
            let diameter = (x1 - x0).max(y1 - y0) / span.size;
            let height = (middle - span.y) / span.size;
            span.sideways.is_none()
                && span.x >= x1
                && span.x - x1 <= span.size * BULLET_GAP_MAX_EM
                && (BULLET_CENTER_MIN_EM..=BULLET_CENTER_MAX_EM).contains(&height)
                && (BULLET_MIN_EM..=BULLET_MAX_EM).contains(&diameter)
        })
        .min_by(|a, b| compare_f64_asc(a.x, b.x).then(a.seq.cmp(&b.seq)))?;
    let tolerance = item.size * SAME_BASELINE_EM;
    let line = baseline_window(by_baseline, item.y - tolerance, item.y + tolerance);
    let mut after: Vec<&TextSpanOut> = line
        .iter()
        .copied()
        .filter(|span| span.x >= item.x)
        .collect();
    after.sort_by(|a, b| compare_f64_asc(a.x, b.x).then(a.seq.cmp(&b.seq)));
    let mut end = item.x;
    let letters: usize = after
        .into_iter()
        .take_while(|span| {
            let joined = span.x - end <= item.size * BULLET_GAP_MAX_EM;
            end = end.max(span_end(span));
            joined
        })
        .map(|span| span.text.chars().filter(|ch| ch.is_alphabetic()).count())
        .sum();
    let text_before = line
        .iter()
        .any(|span| span.x < x0 && span_end(span) > x0 - item.size * BULLET_GAP_MAX_EM);
    (item.size >= body * BULLET_ITEM_MIN_BODY && letters >= BULLET_ITEM_MIN_LETTERS && !text_before)
        .then_some(item)
}

fn baseline_window<'s, 'a>(
    by_baseline: &'s [&'a TextSpanOut],
    low: f64,
    high: f64,
) -> &'s [&'a TextSpanOut] {
    let start = by_baseline.partition_point(|span| span.y < low);
    let end = by_baseline.partition_point(|span| span.y <= high);
    &by_baseline[start..end.max(start)]
}

fn body_size(spans: &[TextSpanOut]) -> Option<f64> {
    let mut sized: Vec<(f64, usize)> = spans
        .iter()
        .map(|span| (span.size, visible_chars(span)))
        .filter(|&(_, chars)| chars > 0)
        .collect();
    sized.sort_by(|a, b| compare_f64_asc(a.0, b.0));
    let half = sized.iter().map(|&(_, chars)| chars).sum::<usize>() / 2;
    let mut seen = 0;
    sized.into_iter().find_map(|(size, chars)| {
        seen += chars;
        (seen > half).then_some(size)
    })
}

const BULLET_GAP_MAX_EM: f64 = 3.0;
const BULLET_CENTER_MIN_EM: f64 = 0.1;
const BULLET_CENTER_MAX_EM: f64 = 0.55;
const BULLET_MIN_EM: f64 = 0.15;
const BULLET_MAX_EM: f64 = 0.6;
const BULLET_COLUMN_TOLERANCE_EM: f64 = 0.1;
const BULLET_ITEM_MIN_BODY: f64 = 0.9;
const BULLET_ITEM_MIN_LETTERS: usize = 6;

fn unflag_prose_set_in_math_fonts(spans: &mut [TextSpanOut]) {
    for run in math_runs(spans) {
        if !reads_as_prose(&run.words) {
            continue;
        }
        for index in run.spans {
            let span = &mut spans[index];
            if span
                .text
                .chars()
                .all(|ch| ch.is_alphabetic() || ch.is_whitespace() || ch.is_ascii_punctuation())
            {
                span.math = false;
            }
        }
    }
}

struct MathRun {
    spans: Vec<usize>,
    words: Vec<String>,
}

fn math_runs(spans: &[TextSpanOut]) -> Vec<MathRun> {
    let mut runs: Vec<(Vec<usize>, String)> = Vec::new();
    let mut previous: Option<&TextSpanOut> = None;
    for (index, span) in spans.iter().enumerate() {
        if !span.math {
            if span.text.chars().any(char::is_alphanumeric) {
                previous = None;
            }
            continue;
        }
        let touches = previous.is_some_and(|before| {
            (span.y - before.y).abs() <= before.size * SAME_BASELINE_EM
                && (span.x - span_end(before)).abs() <= before.size * WORD_GAP_MAX_EM
        });
        if previous.is_none() {
            runs.push((Vec::new(), String::new()));
        }
        let (members, text) = runs.last_mut().expect("a run was opened");
        if !touches {
            text.push(' ');
        }
        text.push_str(&span.text);
        members.push(index);
        previous = Some(span);
    }
    runs.into_iter()
        .map(|(spans, text)| MathRun {
            spans,
            words: text
                .split(|ch: char| !ch.is_alphabetic())
                .filter(|word| !word.is_empty())
                .map(str::to_lowercase)
                .collect(),
        })
        .collect()
}

fn reads_as_prose(words: &[String]) -> bool {
    let long_words = words
        .iter()
        .filter(|word| word.chars().count() >= PROSE_WORD_MIN_LETTERS)
        .count();
    let joining = words
        .iter()
        .filter(|word| JOINING_WORDS.contains(&word.as_str()))
        .count();
    long_words >= PROSE_MIN_WORDS || (words.len() >= PROSE_MIN_WORDS && joining * 5 >= words.len())
}

const PROSE_WORD_MIN_LETTERS: usize = 3;
const PROSE_MIN_WORDS: usize = 5;
const WORD_GAP_MAX_EM: f64 = 0.15;
const JOINING_WORDS: [&str; 40] = [
    "the", "and", "of", "to", "in", "is", "for", "that", "with", "as", "on", "are", "be", "by",
    "this", "an", "or", "it", "from", "at", "which", "we", "they", "their", "can", "not", "de",
    "que", "do", "da", "em", "um", "uma", "para", "com", "os", "no", "na", "se", "por",
];

fn text_band(spans: &[TextSpanOut]) -> Option<(f64, f64)> {
    let chars = |sideways: bool| -> usize {
        spans
            .iter()
            .filter(|span| span.sideways.is_some() == sideways)
            .map(visible_chars)
            .sum()
    };
    if chars(false) <= chars(true) {
        return None;
    }
    Some(
        spans
            .iter()
            .filter(|span| span.sideways.is_none())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(left, right), span| {
                (left.min(span.x), right.max(span_end(span)))
            }),
    )
}

fn spans_to_blocks(
    spans: &[TextSpanOut],
    mcid_order: Option<&std::collections::BTreeMap<u32, TaggedContent>>,
    page_top: f64,
) -> Vec<oximd_core::StructuredBlockRecord> {
    if spans.is_empty() {
        return Vec::new();
    }
    let band = text_band(spans);
    let in_margin = |span: &TextSpanOut| {
        band.is_some_and(|(left, right)| {
            span.sideways.is_some()
                && (span.x + span.size * 0.5 <= left || span.x - span.size * 0.5 >= right)
        })
    };
    let mut ordered: Vec<&TextSpanOut> = spans.iter().filter(|span| !in_margin(span)).collect();
    ordered.sort_by(|a, b| {
        if let Some(order) = mcid_order {
            let ao = a.mcid.and_then(|m| order.get(&m)).map(|tag| tag.position);
            let bo = b.mcid.and_then(|m| order.get(&m)).map(|tag| tag.position);
            match (ao, bo) {
                (Some(ai), Some(bi)) if ai != bi => return ai.cmp(&bi),
                (Some(_), None) => return std::cmp::Ordering::Less,
                (None, Some(_)) => return std::cmp::Ordering::Greater,
                _ => {}
            }
        }
        let y = compare_f64_desc(a.y, b.y);
        if y != std::cmp::Ordering::Equal {
            return y;
        }
        let x = compare_f64_asc(a.x, b.x);
        if x != std::cmp::Ordering::Equal {
            return x;
        }
        a.seq.cmp(&b.seq)
    });
    let mut lines: Vec<(f64, Vec<&TextSpanOut>)> = Vec::new();
    let mut staggered: Vec<Option<f64>> = Vec::new();
    let mut ornaments: Vec<&TextSpanOut> = Vec::new();
    let body = body_size(spans).unwrap_or(0.0);
    for span in ordered {
        if let (Some((y, bucket)), Some(side_y)) = (lines.last_mut(), staggered.last_mut()) {
            let row_size = bucket.iter().map(|other| other.size).fold(0.0, f64::max);
            let display_glyph = is_display_glyph(span, row_size.max(body));
            if display_glyph
                && (span.y - *y).abs() <= span.size * SAME_BASELINE_EM
                && overlaps_row(span, bucket, *y)
            {
                ornaments.push(span);
                continue;
            }
            let tolerance = if display_glyph {
                row_size * DISPLAY_GLYPH_BASELINE_EM
            } else {
                span.size * SAME_BASELINE_EM
            };
            let on_baseline = |base: f64| (span.y - base).abs() <= tolerance;
            let joins_side_row =
                side_y.is_some_and(|side| on_baseline(side) && !overlaps_row(span, bucket, *y));
            if on_baseline(*y) || joins_side_row {
                bucket.push(span);
                continue;
            }
            if side_y.is_none() && !display_glyph && beside_row(span, *y, bucket) {
                *side_y = Some(span.y);
                bucket.push(span);
                continue;
            }
        }
        lines.push((span.y, vec![span]));
        staggered.push(None);
    }
    attach_script_marks(&mut lines, &mut staggered);
    for (_, line_spans) in &mut lines {
        line_spans.sort_by(|a, b| {
            let x = compare_f64_asc(a.x, b.x);
            if x != std::cmp::Ordering::Equal {
                return x;
            }
            a.seq.cmp(&b.seq)
        });
    }
    let side_titles = take_side_titles(&mut lines, &mut staggered, body);

    let mut builder = BlockBuilder {
        page_top,
        prose_pitch_em: typical_prose_pitch_em(&lines),
        tags: mcid_order,
        ..BlockBuilder::default()
    };
    push_flow(&mut builder, &lines, &staggered, PAGE_COLUMNS, 0);
    builder.flush();
    for title in &side_titles {
        for (y, title_spans) in title {
            builder.push_line(*y, title_spans);
        }
        builder.flush();
    }
    let flow_blocks = builder.blocks.len();
    for span in spans.iter().filter(|span| in_margin(span)).chain(ornaments) {
        builder.push_line(span.y, &[span]);
        builder.flush();
    }
    let mut blocks = builder.finish();
    for block in &mut blocks[flow_blocks..] {
        block.semantic_role = Some("furniture".to_string());
    }
    blocks
}

fn push_flow(
    builder: &mut BlockBuilder,
    lines: &[(f64, Vec<&TextSpanOut>)],
    staggered: &[Option<f64>],
    rules: ColumnRules,
    depth: usize,
) {
    let mut runs = if depth <= MAX_NESTED_COLUMN_DEPTH {
        column_runs(lines, staggered, rules)
    } else {
        Vec::new()
    };
    if rules.inside_index {
        runs.retain(|run| run.index);
    }
    let mut runs = runs.into_iter().peekable();
    let mut entry = String::new();
    let mut index = 0;
    while index < lines.len() {
        if let Some(run) = runs.next_if(|run| run.start == index) {
            builder.flush();
            entry.clear();
            let outer = std::mem::replace(&mut builder.index_entries, run.index);
            let inner_rules = if run.index {
                INDEX_COLUMNS
            } else {
                NESTED_COLUMNS
            };
            for left in [true, false] {
                let side: Vec<(f64, Vec<&TextSpanOut>)> = lines[run.start..run.end]
                    .iter()
                    .zip(&run.splits)
                    .map(|((y, line_spans), &split)| {
                        let part = if left {
                            &line_spans[..split]
                        } else {
                            &line_spans[split..]
                        };
                        (baseline_of(part, *y), part.to_vec())
                    })
                    .filter(|(_, part)| !part.is_empty())
                    .collect();
                push_flow(
                    builder,
                    &side,
                    &vec![None; side.len()],
                    inner_rules,
                    depth + 1,
                );
                builder.flush();
            }
            builder.index_entries = outer;
            index = run.end;
            continue;
        }
        let (y, line_spans) = &lines[index];
        match staggered[index] {
            Some(side_y) => {
                let (upper, lower): (Vec<&TextSpanOut>, Vec<&TextSpanOut>) = line_spans
                    .iter()
                    .copied()
                    .partition(|span| (span.y - y).abs() <= (span.y - side_y).abs());
                builder.push_line(*y, &upper);
                builder.push_line(side_y, &lower);
            }
            None => builder.push_line(*y, line_spans),
        }
        if builder.index_entries {
            entry.push(' ');
            entry.push_str(&side_text(line_spans));
            if ends_with_page_reference(&entry) && !entry.trim_end().ends_with(',') {
                builder.flush();
                entry.clear();
            }
        }
        index += 1;
    }
}

#[derive(Clone, Copy)]
struct ColumnRules {
    inside_index: bool,
    min_gutter_em: f64,
}

const PAGE_COLUMNS: ColumnRules = ColumnRules {
    inside_index: false,
    min_gutter_em: GUTTER_MIN_EM,
};
const NESTED_COLUMNS: ColumnRules = ColumnRules {
    inside_index: false,
    min_gutter_em: NESTED_GUTTER_MIN_EM,
};
const INDEX_COLUMNS: ColumnRules = ColumnRules {
    inside_index: true,
    min_gutter_em: GUTTER_MIN_EM,
};
const GUTTER_MIN_EM: f64 = 0.4;
const NESTED_GUTTER_MIN_EM: f64 = 1.0;
const MAX_NESTED_COLUMN_DEPTH: usize = 2;
const INDEX_REFERENCED_SHARE: (usize, usize) = (3, 5);
const INSIDE_INDEX_REFERENCED_SHARE: (usize, usize) = (1, 2);
const SAME_BASELINE_EM: f64 = 0.35;
const STAGGERED_ROW_EM: f64 = 0.7;
const SCRIPT_MARK_MAX_CHARS: usize = 4;
const SUPERSCRIPT_MAX_RISE_EM: f64 = 0.6;
const SUBSCRIPT_MAX_DROP_EM: f64 = 0.4;
const SCRIPT_MAX_GAP_EM: f64 = 0.3;
const STAGGERED_GUTTER_EM: f64 = 1.0;
const COLUMN_MARGIN_TOLERANCE_EM: f64 = 0.25;
const COLUMN_MIN_WORDS: usize = 3;
const NARROW_COLUMN_MIN_WORDS: usize = 2;
const EM_PER_WORD: f64 = 2.6;
const COLUMN_MIN_SPLIT_LINES: usize = 3;
const COLUMN_MIN_PROSE_LINES: usize = 2;
const COLUMN_MAX_LINE_GAP_EM: f64 = 4.0;
const COLUMN_FILL_TOLERANCE_EM: f64 = 0.5;
const MAX_PAGE_REFERENCE_DIGITS: usize = 4;
const INDEX_ENTRY_INDENT_EM: f64 = 0.5;
const PARAGRAPH_PITCH_EM: f64 = 1.5;
const MARGIN_MAX_SHARE: f64 = 0.3;
const MARGIN_MAX_SIZE_RATIO: f64 = 0.9;

type Row<'s> = (f64, Vec<&'s TextSpanOut>);

fn take_side_titles<'s>(
    lines: &mut Vec<Row<'s>>,
    staggered: &mut Vec<Option<f64>>,
    body: f64,
) -> Vec<Vec<Row<'s>>> {
    let mut found: Vec<(usize, Vec<Row<'s>>)> = Vec::new();
    for at in 0..lines.len() {
        let Some((split, title_first)) = title_apart(&lines[at].1, body) else {
            continue;
        };
        let (left, right) = lines[at].1.split_at(split);
        if !clear_beneath(lines, at, if title_first { left } else { right }) {
            continue;
        }
        let (y, line_spans) = &mut lines[at];
        let right = line_spans.split_off(split);
        let title = if title_first {
            std::mem::replace(line_spans, right)
        } else {
            right
        };
        let on_its_own_baseline = |side_y: f64| {
            line_spans
                .iter()
                .all(|span| (span.y - *y).abs() <= (span.y - side_y).abs())
        };
        if staggered[at].is_some_and(on_its_own_baseline) {
            staggered[at] = None;
        }
        found.push((at, vec![(baseline_of(&title, *y), title)]));
    }
    for (at, title) in &mut found {
        let mut above = *at;
        while above > 0 && continues_title(&lines[above - 1], staggered[above - 1], &title[0]) {
            above -= 1;
            title.insert(0, std::mem::take(&mut lines[above]));
        }
        let mut below = *at;
        while below + 1 < lines.len()
            && continues_title(
                &lines[below + 1],
                staggered[below + 1],
                &title[title.len() - 1],
            )
        {
            below += 1;
            title.push(std::mem::take(&mut lines[below]));
        }
    }
    let mut titles: Vec<Vec<Row<'s>>> = Vec::new();
    for (_, title) in found {
        match titles.last_mut() {
            Some(last) if continues_title(&title[0], None, &last[last.len() - 1]) => {
                last.extend(title);
            }
            _ => titles.push(title),
        }
    }
    let kept: Vec<bool> = lines.iter().map(|(_, spans)| !spans.is_empty()).collect();
    let mut keep = kept.iter().copied();
    lines.retain(|_| keep.next().unwrap_or(true));
    let mut keep = kept.iter().copied();
    staggered.retain(|_| keep.next().unwrap_or(true));
    titles
}

fn x_extent(spans: &[&TextSpanOut]) -> (f64, f64) {
    spans
        .iter()
        .fold((f64::MAX, f64::MIN), |(left, right), span| {
            (left.min(span.x), right.max(span_end(span)))
        })
}

fn clear_beneath(lines: &[Row], at: usize, title: &[&TextSpanOut]) -> bool {
    let size = title.iter().map(|span| span.size).fold(0.0, f64::max);
    let (left, right) = x_extent(title);
    let base = baseline_of(title, lines[at].0);
    lines
        .iter()
        .filter(|(y, _)| base > *y && base - y <= size * TITLE_CLEAR_BENEATH_EM)
        .flat_map(|(_, spans)| spans)
        .all(|span| {
            span.size >= size * (1.0 - TITLE_SIZE_TOLERANCE)
                || span_end(span) <= left
                || span.x >= right
        })
}

fn continues_title(row: &Row, staggered: Option<f64>, title: &Row) -> bool {
    let (y, spans) = row;
    let size = title.1.iter().map(|span| span.size).fold(0.0, f64::max);
    let ((left, right), (title_left, title_right)) = (x_extent(spans), x_extent(&title.1));
    !spans.is_empty()
        && staggered.is_none()
        && spans
            .iter()
            .all(|span| (span.size - size).abs() <= size * TITLE_SIZE_TOLERANCE)
        && left < title_right
        && title_left < right
        && (y - title.0).abs() <= size * TITLE_LINE_PITCH_EM
}

const TITLE_SIZE_TOLERANCE: f64 = 0.05;
const TITLE_LINE_PITCH_EM: f64 = 1.6;
const TITLE_CLEAR_BENEATH_EM: f64 = 3.0;

fn title_apart(line: &[&TextSpanOut], body: f64) -> Option<(usize, bool)> {
    if line.iter().any(|span| span.invisible) {
        return None;
    }
    let largest = |part: &[&TextSpanOut]| part.iter().map(|span| span.size).fold(0.0, f64::max);
    (1..line.len()).find_map(|split| {
        let (left, right) = line.split_at(split);
        let reach = left
            .iter()
            .map(|span| span_end(span))
            .fold(f64::MIN, f64::max);
        let (left_size, right_size) = (largest(left), largest(right));
        let (large, small) = (left_size.max(right_size), left_size.min(right_size));
        let (title, text) = if left_size > right_size {
            (left, right)
        } else {
            (right, left)
        };
        let letters = |part: &[&TextSpanOut]| {
            part.iter()
                .flat_map(|span| span.text.chars())
                .filter(|ch| ch.is_alphabetic())
                .count()
        };
        let unbroken = title
            .windows(2)
            .all(|pair| pair[1].x - span_end(pair[0]) < large * TITLE_APART_GAP_EM);
        (small > 0.0
            && unbroken
            && letters(title) >= MIN_TITLE_LETTERS
            && letters(text) >= MIN_TEXT_LETTERS
            && large >= body * TITLE_MIN_BODY_RATIO
            && large >= small * TITLE_APART_SIZE_RATIO
            && right[0].x - reach >= large * TITLE_APART_GAP_EM)
            .then_some((split, left_size > right_size))
    })
}

const TITLE_APART_SIZE_RATIO: f64 = 2.0;
const TITLE_MIN_BODY_RATIO: f64 = 1.5;
const MIN_TITLE_LETTERS: usize = 2;
const MIN_TEXT_LETTERS: usize = 12;
const TITLE_APART_GAP_EM: f64 = 1.0;

fn baseline_of(part: &[&TextSpanOut], y: f64) -> f64 {
    part.iter().map(|span| span.y).reduce(f64::max).unwrap_or(y)
}

fn column_runs(
    lines: &[(f64, Vec<&TextSpanOut>)],
    staggered: &[Option<f64>],
    rules: ColumnRules,
) -> Vec<ColumnRun> {
    let mut runs: Vec<ColumnRun> = Vec::new();
    let mut index = 0;
    let mut next_run: Option<(usize, Option<ColumnRun>)> = None;
    while index < lines.len() {
        let here = match next_run.take() {
            Some((at, run)) if at == index => run,
            _ => detect_column_run(lines, staggered, index, rules),
        };
        let run = here.or_else(|| {
            let below = detect_column_run(lines, staggered, index + 1, rules);
            let joined = below
                .as_ref()
                .and_then(|run| run.with_line_above(&lines[index].1));
            if joined.is_none() {
                next_run = Some((index + 1, below));
            }
            joined
        });
        match run {
            Some(run) => {
                index = run.end;
                runs.push(run);
            }
            None => index += 1,
        }
    }
    for at in 0..runs.len() {
        let floor = at.checked_sub(1).map_or(0, |before| runs[before].end);
        let ceiling = runs.get(at + 1).map_or(lines.len(), |after| after.start);
        let run = &mut runs[at];
        while run.start > floor {
            let line = run.start - 1;
            let Some(split) = run.split_beside(lines, staggered, line, run.start) else {
                break;
            };
            run.start = line;
            run.splits.insert(0, split);
        }
        while run.end < ceiling {
            let Some(split) = run.split_beside(lines, staggered, run.end, run.end - 1) else {
                break;
            };
            run.end += 1;
            run.splits.push(split);
        }
    }
    runs
}

struct ColumnRun {
    start: usize,
    end: usize,
    splits: Vec<usize>,
    gutter: f64,
    index: bool,
}

impl ColumnRun {
    fn crosses_gutter(&self, spans: &[&TextSpanOut]) -> bool {
        spans
            .iter()
            .any(|span| span.x < self.gutter && span_end(span) > self.gutter)
    }

    fn split_beside(
        &self,
        lines: &[(f64, Vec<&TextSpanOut>)],
        staggered: &[Option<f64>],
        line: usize,
        neighbour: usize,
    ) -> Option<usize> {
        let (y, spans) = &lines[line];
        let size = dominant_line_style(spans).size;
        let near = |other: usize| (lines[other].0 - y).abs() <= size * PARAGRAPH_PITCH_EM;
        let outer = if line < neighbour {
            line.checked_sub(1)
        } else {
            Some(line + 1).filter(|&below| below < lines.len())
        };
        let continues_a_wide_line =
            outer.is_some_and(|outer| near(outer) && self.crosses_gutter(&lines[outer].1));
        if staggered[line].is_some()
            || spans.iter().all(|span| span.text.trim().is_empty())
            || (lines[neighbour].0 - y).abs() > size * COLUMN_MAX_LINE_GAP_EM
            || self.crosses_gutter(spans)
            || continues_a_wide_line
        {
            return None;
        }
        let split = spans.partition_point(|span| span.x < self.gutter);
        let left_end = spans[..split]
            .iter()
            .map(|span| span_end(span))
            .fold(f64::NEG_INFINITY, f64::max);
        let gap_clear = spans
            .get(split)
            .is_none_or(|right| split == 0 || right.x - left_end >= size * GUTTER_MIN_EM);
        gap_clear.then_some(split)
    }

    fn with_line_above(&self, spans: &[&TextSpanOut]) -> Option<Self> {
        let split = spans.partition_point(|span| span.x < self.gutter);
        let clean = split > 0
            && split < spans.len()
            && spans[..split]
                .iter()
                .all(|span| span_end(span) <= self.gutter);
        clean.then(|| Self {
            start: self.start - 1,
            end: self.end,
            splits: std::iter::once(split)
                .chain(self.splits.iter().copied())
                .collect(),
            gutter: self.gutter,
            index: self.index,
        })
    }
}

#[derive(Clone, Copy)]
struct Band {
    left: f64,
    right: f64,
}

impl Band {
    fn width(self) -> f64 {
        self.right - self.left
    }

    fn center(self) -> f64 {
        (self.left + self.right) * 0.5
    }
}

fn attach_script_marks(
    lines: &mut Vec<(f64, Vec<&TextSpanOut>)>,
    staggered: &mut Vec<Option<f64>>,
) {
    for (line, side) in lines.iter_mut().zip(staggered.iter_mut()) {
        settle_staggered_marks(line, side);
    }
    let mut index = 0;
    while index < lines.len() {
        for host in [index + 1, index.wrapping_sub(1)] {
            if host < lines.len() {
                move_script_marks(lines, index, host);
            }
        }
        if lines[index].1.is_empty() {
            lines.remove(index);
            staggered.remove(index);
        } else {
            index += 1;
        }
    }
}

fn settle_staggered_marks(line: &mut (f64, Vec<&TextSpanOut>), side: &mut Option<f64>) {
    let Some(side_y) = *side else {
        return;
    };
    let (row_y, spans) = std::mem::take(line);
    let (first, second): (Vec<_>, Vec<_>) = spans
        .into_iter()
        .partition(|span| (span.y - row_y).abs() <= (span.y - side_y).abs());
    let mut rows = [(row_y, first), (side_y, second)];
    move_script_marks(&mut rows, 0, 1);
    move_script_marks(&mut rows, 1, 0);
    let [(row_y, first), (side_y, second)] = rows;
    *line = match (first.is_empty(), second.is_empty()) {
        (true, false) => {
            *side = None;
            (side_y, second)
        }
        (false, true) => {
            *side = None;
            (row_y, first)
        }
        _ => (row_y, first.into_iter().chain(second).collect()),
    };
}

fn move_script_marks(lines: &mut [(f64, Vec<&TextSpanOut>)], index: usize, host: usize) {
    let mut spans = std::mem::take(&mut lines[index].1);
    spans.sort_by(|a, b| compare_f64_asc(a.x, b.x));
    let (host_y, host_spans) = &lines[host];
    let size = dominant_line_style(host_spans).size;
    let rise = (lines[index].0 - host_y) / size;
    let mut kept = Vec::with_capacity(spans.len());
    let mut moved = Vec::new();
    for mark in touching_runs(spans) {
        if is_script_mark_of(&mark, host_spans, size, rise) {
            moved.extend(mark);
        } else {
            kept.extend(mark);
        }
    }
    lines[host].1.extend(moved);
    lines[index].1 = kept;
}

fn touching_runs(spans: Vec<&TextSpanOut>) -> Vec<Vec<&TextSpanOut>> {
    let mut runs: Vec<Vec<&TextSpanOut>> = Vec::new();
    for span in spans {
        match runs.last_mut() {
            Some(run)
                if run.last().is_some_and(|previous| {
                    span.x - span_end(previous) <= previous.size * SCRIPT_MAX_GAP_EM
                }) =>
            {
                run.push(span)
            }
            _ => runs.push(vec![span]),
        }
    }
    runs
}

fn is_script_mark_of(marks: &[&TextSpanOut], host: &[&TextSpanOut], size: f64, rise: f64) -> bool {
    let mark_chars: usize = marks.iter().map(|span| visible_chars(span)).sum();
    let (mark_left, _) = side_extent(marks);
    (1..=SCRIPT_MARK_MAX_CHARS).contains(&mark_chars)
        && marks
            .iter()
            .all(|span| span.sideways.is_none() && span.size <= size * SCRIPT_MAX_SIZE_RATIO)
        && (-SUBSCRIPT_MAX_DROP_EM..=SUPERSCRIPT_MAX_RISE_EM).contains(&rise)
        && host
            .iter()
            .any(|span| (mark_left - span_end(span)).abs() <= size * SCRIPT_MAX_GAP_EM)
}

fn is_display_glyph(span: &TextSpanOut, text_size: f64) -> bool {
    let glyphs = span.text.trim();
    !span.invisible
        && text_size > 0.0
        && span.size > text_size * DISPLAY_GLYPH_MIN_RATIO
        && (1..=DISPLAY_GLYPH_MAX_CHARS).contains(&glyphs.chars().count())
        && glyphs.chars().all(char::is_alphanumeric)
}

const DISPLAY_GLYPH_MIN_RATIO: f64 = 2.0;
const DISPLAY_GLYPH_MAX_CHARS: usize = 4;
const DISPLAY_GLYPH_BASELINE_EM: f64 = 1.0;

fn beside_row(span: &TextSpanOut, row_y: f64, row: &[&TextSpanOut]) -> bool {
    let gutter = span.size * STAGGERED_GUTTER_EM;
    (span.y - row_y).abs() <= span.size * STAGGERED_ROW_EM
        && row
            .iter()
            .all(|other| span.x - span_end(other) >= gutter || other.x - span_end(span) >= gutter)
}

fn overlaps_row(span: &TextSpanOut, row: &[&TextSpanOut], row_y: f64) -> bool {
    let slack = span.size * ROW_OVERLAP_SLACK_EM;
    row.iter()
        .filter(|other| (other.y - row_y).abs() <= other.size * SAME_BASELINE_EM)
        .any(|other| span.x + slack < span_end(other) && other.x + slack < span_end(span))
}

const ROW_OVERLAP_SLACK_EM: f64 = 0.1;

fn detect_column_run(
    lines: &[(f64, Vec<&TextSpanOut>)],
    staggered: &[Option<f64>],
    start: usize,
    rules: ColumnRules,
) -> Option<ColumnRun> {
    let spans = &lines.get(start)?.1;
    let size = dominant_line_style(spans).size;
    let offset = staggered.get(start).is_some_and(Option::is_some);
    gaps_between_spans(spans, size * rules.min_gutter_em).find_map(|(split, band)| {
        let (left, right) = spans.split_at(split);
        let index_only = if is_prose_split(spans, split, size, offset) {
            false
        } else if ends_with_page_reference(&side_text(left))
            && ends_with_page_reference(&side_text(right))
        {
            true
        } else {
            return None;
        };
        grow_column_run(lines, staggered, start, band, size, index_only, rules)
    })
}

fn gaps_between_spans<'a>(
    spans: &'a [&TextSpanOut],
    min_gap: f64,
) -> impl Iterator<Item = (usize, Band)> + 'a {
    let mut reach = spans
        .first()
        .map_or(f64::NEG_INFINITY, |span| span_end(span));
    spans
        .iter()
        .enumerate()
        .skip(1)
        .filter_map(move |(index, span)| {
            let band = Band {
                left: reach,
                right: span.x,
            };
            reach = reach.max(span_end(span));
            (band.width() >= min_gap).then_some((index, band))
        })
}

fn is_prose_split(spans: &[&TextSpanOut], split: usize, size: f64, offset: bool) -> bool {
    let (left, right) = spans.split_at(split);
    let all_monospace = |side: &[&TextSpanOut]| side.iter().all(|span| span.monospace);
    let fills = |side: &[&TextSpanOut]| {
        let (x0, x1) = side_extent(side);
        word_count(side, size) >= prose_words_for(x1 - x0, size, offset)
    };
    fills(left) && fills(right) && !(all_monospace(left) && all_monospace(right))
}

fn prose_words_for(measure: f64, size: f64, offset: bool) -> usize {
    if !offset {
        return COLUMN_MIN_WORDS;
    }
    ((measure / size / EM_PER_WORD / 2.0) as usize).clamp(NARROW_COLUMN_MIN_WORDS, COLUMN_MIN_WORDS)
}

fn grow_column_run(
    lines: &[(f64, Vec<&TextSpanOut>)],
    staggered: &[Option<f64>],
    start: usize,
    mut band: Band,
    size: f64,
    index_only: bool,
    rules: ColumnRules,
) -> Option<ColumnRun> {
    let (mut x_min, mut x_max) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut parts: Vec<(&[&TextSpanOut], &[&TextSpanOut])> = Vec::new();
    let mut prev_y = lines[start].0;
    for (y, spans) in &lines[start..] {
        if !parts.is_empty()
            && (spans.iter().all(|span| span.text.trim().is_empty())
                || (prev_y - y).abs() > size * COLUMN_MAX_LINE_GAP_EM)
        {
            break;
        }
        let (left, right) = spans.split_at(spans.partition_point(|span| span.x < band.center()));
        let narrowed = Band {
            left: left
                .iter()
                .map(|span| span_end(span))
                .fold(band.left, f64::max),
            right: right
                .first()
                .map_or(band.right, |span| span.x.min(band.right)),
        };
        if narrowed.width() < size * rules.min_gutter_em {
            break;
        }
        band = narrowed;
        let (x0, x1) = side_extent(spans);
        x_min = x_min.min(x0);
        x_max = x_max.max(x1);
        parts.push((left, right));
        prev_y = *y;
    }

    let both_sides = || {
        parts
            .iter()
            .filter(|(left, right)| !left.is_empty() && !right.is_empty())
    };
    let right_margins: Vec<f64> = both_sides().map(|(_, right)| right[0].x).collect();
    let offset_rows = staggered[start..start + parts.len()]
        .iter()
        .filter(|row| row.is_some())
        .count();
    let offset = offset_rows * 2 >= parts.len();
    let left_words = prose_words_for(band.left - x_min, size, offset);
    let right_words = prose_words_for(x_max - band.right, size, offset);
    let prose_lines = both_sides()
        .filter(|(left, right)| {
            word_count(left, size) >= left_words && word_count(right, size) >= right_words
        })
        .count();
    let left_lines: Vec<&[&TextSpanOut]> = parts
        .iter()
        .map(|(left, _)| *left)
        .filter(|left| !left.is_empty())
        .collect();
    let right_lines: Vec<&[&TextSpanOut]> = parts
        .iter()
        .map(|(_, right)| *right)
        .filter(|right| !right.is_empty())
        .collect();
    let width = x_max - x_min;
    let looks_like_columns =
        largest_aligned_group(&right_margins, size * COLUMN_MARGIN_TOLERANCE_EM)
            >= COLUMN_MIN_SPLIT_LINES
            && prose_lines >= COLUMN_MIN_PROSE_LINES
            && prose_lines * 2 >= both_sides().count()
            && width > 0.0
            && (0.3..=0.7).contains(&((band.center() - x_min) / width))
            && band.left - x_min >= width * 0.25
            && x_max - band.right >= width * 0.25
            && reads_as_running_text(&left_lines, band.left, size)
            && reads_as_running_text(&right_lines, x_max, size);
    let notes_in_a_margin =
        sets_notes_in_a_margin(&left_lines, &right_lines, band, x_min, x_max, size);
    let index_columns = width > 0.0
        && band.left - x_min >= width * 0.25
        && x_max - band.right >= width * 0.25
        && reads_as_index(&left_lines, size, rules.inside_index)
        && reads_as_index(&right_lines, size, rules.inside_index);
    let accepted = if index_only {
        index_columns
    } else {
        looks_like_columns || notes_in_a_margin || index_columns
    };
    accepted.then(|| ColumnRun {
        index: index_columns && !looks_like_columns && !notes_in_a_margin,
        start,
        end: start + parts.len(),
        splits: parts.iter().map(|(left, _)| left.len()).collect(),
        gutter: band.center(),
    })
}

fn sets_notes_in_a_margin(
    left_lines: &[&[&TextSpanOut]],
    right_lines: &[&[&TextSpanOut]],
    band: Band,
    x_min: f64,
    x_max: f64,
    size: f64,
) -> bool {
    let width = x_max - x_min;
    let (notes, text, notes_right) = if band.left - x_min <= width * MARGIN_MAX_SHARE {
        (left_lines, right_lines, band.left)
    } else if x_max - band.right <= width * MARGIN_MAX_SHARE {
        (right_lines, left_lines, x_max)
    } else {
        return false;
    };
    let note_size = dominant_size(notes);
    let right_starts: Vec<f64> = right_lines.iter().map(|spans| spans[0].x).collect();
    width > 0.0
        && text.len() >= COLUMN_MIN_SPLIT_LINES
        && note_size > 0.0
        && note_size <= dominant_size(text) * MARGIN_MAX_SIZE_RATIO
        && largest_aligned_group(&right_starts, size * COLUMN_MARGIN_TOLERANCE_EM)
            >= COLUMN_MIN_SPLIT_LINES
        && reads_as_running_text(notes, notes_right, note_size)
}

fn dominant_size(lines: &[&[&TextSpanOut]]) -> f64 {
    let mut sizes: Vec<(f64, usize)> = Vec::new();
    for span in lines.iter().flat_map(|spans| spans.iter()) {
        let chars = visible_chars(span);
        match sizes
            .iter_mut()
            .find(|(size, _)| (*size - span.size).abs() < 0.05)
        {
            Some((_, count)) => *count += chars,
            None => sizes.push((span.size, chars)),
        }
    }
    sizes
        .into_iter()
        .max_by_key(|&(_, count)| count)
        .map_or(0.0, |(size, _)| size)
}

fn reads_as_running_text(lines: &[&[&TextSpanOut]], column_right: f64, size: f64) -> bool {
    let text_of = |spans: &[&TextSpanOut]| -> String {
        spans.iter().map(|span| span.text.as_str()).collect()
    };
    let opens_lowercase = |spans: &[&TextSpanOut]| {
        text_of(spans)
            .chars()
            .find(|ch| ch.is_alphabetic())
            .is_some_and(char::is_lowercase)
    };
    let flowing = lines
        .iter()
        .enumerate()
        .filter(|(index, spans)| {
            side_extent(spans).1 >= column_right - size * COLUMN_FILL_TOLERANCE_EM
                || ends_sentence(&text_of(spans))
                || lines
                    .get(index + 1)
                    .is_some_and(|next| opens_lowercase(next))
        })
        .count();
    lines.len() >= COLUMN_MIN_SPLIT_LINES && flowing * 5 >= lines.len() * 3
}

fn side_text(spans: &[&TextSpanOut]) -> String {
    let word_gaps = WordGaps::new(
        dominant_line_style(spans).size,
        spans.windows(2).map(|pair| pair[1].x - span_end(pair[0])),
    );
    let mut text = String::new();
    for (at, span) in spans.iter().enumerate() {
        if at > 0 && word_gaps.separates(span.x - span_end(spans[at - 1]), &text, &span.text) {
            text.push(' ');
        }
        text.push_str(&span.text);
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn ends_with_page_reference(text: &str) -> bool {
    let Some(last) = text.split_whitespace().next_back() else {
        return false;
    };
    let reference = last.trim_end_matches([',', '.', ';']);
    let parts: Vec<&str> = reference.split(['-', '\u{2013}']).collect();
    parts.len() <= 2
        && parts.iter().all(|part| {
            (1..=MAX_PAGE_REFERENCE_DIGITS).contains(&part.len())
                && part.chars().all(|ch| ch.is_ascii_digit())
        })
        && text.chars().any(char::is_alphabetic)
}

fn reads_as_index(lines: &[&[&TextSpanOut]], size: f64, inside_index: bool) -> bool {
    if lines.len() < COLUMN_MIN_SPLIT_LINES {
        return false;
    }
    let texts: Vec<String> = lines.iter().map(|spans| side_text(spans)).collect();
    let referenced = texts
        .iter()
        .filter(|text| ends_with_page_reference(text))
        .count();
    let multi_digit = texts
        .iter()
        .filter(|text| ends_with_page_reference(text))
        .filter(|text| {
            text.trim_end_matches([',', '.', ';'])
                .rsplit(|ch: char| !ch.is_ascii_digit())
                .next()
                .is_some_and(|digits| digits.len() >= 2)
        })
        .count();
    let after_comma = texts
        .iter()
        .filter(|text| {
            text.rsplit_once(", ")
                .is_some_and(|(_, tail)| tail.starts_with(|ch: char| ch.is_ascii_digit()))
        })
        .count();
    let margin = lines
        .iter()
        .map(|spans| side_extent(spans).0)
        .fold(f64::INFINITY, f64::min);
    let entries: Vec<String> = lines
        .iter()
        .zip(&texts)
        .filter(|(spans, _)| side_extent(spans).0 <= margin + size * INDEX_ENTRY_INDENT_EM)
        .filter_map(|(_, text)| {
            text.split(|ch: char| !ch.is_alphanumeric())
                .find(|word| word.chars().any(char::is_alphabetic))
                .map(str::to_lowercase)
        })
        .collect();
    let pairs = entries.len().saturating_sub(1);
    let ascending = entries.windows(2).filter(|pair| pair[0] <= pair[1]).count();
    let (share, of) = if inside_index {
        INSIDE_INDEX_REFERENCED_SHARE
    } else {
        INDEX_REFERENCED_SHARE
    };
    referenced * of >= lines.len() * share
        && multi_digit * 2 >= referenced
        && after_comma * 3 >= lines.len()
        && pairs >= 2
        && ascending * 10 >= pairs * 7
}

fn largest_aligned_group(positions: &[f64], tolerance: f64) -> usize {
    positions
        .iter()
        .map(|anchor| {
            positions
                .iter()
                .filter(|x| (*x - anchor).abs() <= tolerance)
                .count()
        })
        .max()
        .unwrap_or(0)
}

fn word_count(spans: &[&TextSpanOut], size: f64) -> usize {
    let mut text = String::new();
    let mut reach: Option<f64> = None;
    for span in spans {
        if reach.is_some_and(|reach| span.x - reach >= size * 0.2) {
            text.push(' ');
        }
        text.push_str(&span.text);
        reach = Some(reach.map_or(span_end(span), |reach| reach.max(span_end(span))));
    }
    text.split_whitespace()
        .filter(|word| word.chars().filter(|ch| ch.is_alphabetic()).count() >= 2)
        .count()
}

fn span_end(span: &TextSpanOut) -> f64 {
    span.end_x.max(span.x)
}

fn side_extent(spans: &[&TextSpanOut]) -> (f64, f64) {
    spans
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(x0, x1), span| {
            (x0.min(span.x), x1.max(span_end(span)))
        })
}

#[derive(Clone)]
struct BuiltLine {
    record: oximd_core::StructuredLineRecord,
    size: f64,
    bbox: (f64, f64, f64, f64),
    monospace: bool,
    element: Option<TaggedElement>,
}

#[derive(Default)]
struct BlockBuilder<'a> {
    tags: Option<&'a std::collections::BTreeMap<u32, TaggedContent>>,
    blocks: Vec<oximd_core::StructuredBlockRecord>,
    lines: Vec<BuiltLine>,
    prev_y: Option<f64>,
    prev_style: Option<LineStyle>,
    page_top: f64,
    prose_pitch_em: Option<f64>,
    code_pitch: Option<f64>,
    index_entries: bool,
}

fn screen_down_bbox(span: &TextSpanOut, page_top: f64) -> (f64, f64, f64, f64) {
    (
        span.x,
        page_top - (span.y + span.size),
        span.end_x,
        page_top - span.y,
    )
}

fn union_bbox(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> (f64, f64, f64, f64) {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

impl BlockBuilder<'_> {
    fn line_element(&self, line_spans: &[&TextSpanOut]) -> Option<TaggedElement> {
        let tags = self.tags?;
        let mut weights: Vec<(TaggedElement, usize)> = Vec::new();
        for span in line_spans {
            let Some(element) = span.mcid.and_then(|m| tags.get(&m)).and_then(|t| t.element) else {
                continue;
            };
            let chars = span.text.chars().filter(|c| !c.is_whitespace()).count();
            match weights.iter_mut().find(|(e, _)| *e == element) {
                Some((_, weight)) => *weight += chars,
                None => weights.push((element, chars)),
            }
        }
        weights
            .into_iter()
            .max_by_key(|(_, weight)| *weight)
            .map(|(element, _)| element)
    }

    fn awaits_page_numbers(&self) -> bool {
        self.index_entries
            && self
                .lines
                .last()
                .is_some_and(|line| line.record.text.trim_end().ends_with(','))
    }

    fn push_line(&mut self, y: f64, line_spans: &[&TextSpanOut]) {
        if line_spans.is_empty() {
            return;
        }
        if line_spans.iter().all(|span| span.text.trim().is_empty()) {
            self.flush();
            return;
        }
        let style = dominant_line_style(line_spans);
        let element = self.line_element(line_spans);
        let element_changed = self
            .lines
            .last()
            .is_some_and(|line| match (line.element, element) {
                (Some(previous), Some(current)) => {
                    previous != current
                        && !(previous.role == TagRole::TableCell
                            && current.role == TagRole::TableCell)
                }
                _ => false,
            });
        let opens_item = line_spans
            .iter()
            .find(|span| !span.text.trim().is_empty())
            .is_some_and(|span| span.text.trim_start().starts_with(is_bullet_glyph));
        if element_changed || opens_item {
            self.flush();
        }
        if let Some(prev) = self.prev_y {
            let gap = (prev - y).abs();
            let run_in_continues = self
                .lines
                .last()
                .is_some_and(|line| continues_run_in(&line.record, line_spans));
            let style_changed = self.prev_style.is_some_and(|previous| {
                let both_code = previous.monospace && style.monospace;
                (previous.size - style.size).abs() > previous.size.min(style.size) * 0.15
                    || (previous.bold != style.bold && !both_code && !run_in_continues)
                    || previous.monospace != style.monospace
                    || previous.small_caps != style.small_caps
            });
            let paragraph_gap = !style.monospace
                && self
                    .prose_pitch_em
                    .is_some_and(|pitch| gap / style.size > pitch * PARAGRAPH_GAP_RATIO)
                && self
                    .lines
                    .last()
                    .is_some_and(|line| ends_sentence(&line.record.text));
            let same_listing = style.monospace && !style_changed;
            if same_listing && gap <= style.size * 1.8 {
                self.code_pitch = Some(gap);
            }
            match self.blank_lines_within_listing(gap, style.size) {
                Some(blank) if same_listing => self.push_blank_lines(blank, style.size),
                _ if gap > style.size * 1.8
                    || ((style_changed || paragraph_gap) && !self.awaits_page_numbers()) =>
                {
                    self.flush()
                }
                _ => {}
            }
        }
        self.prev_y = Some(y);
        self.prev_style = Some(style);
        let size = style.size;
        let word_gaps = WordGaps::new(
            size,
            line_spans
                .windows(2)
                .map(|pair| pair[1].x - span_end(pair[0])),
        );
        let mut text = String::new();
        let mut spans: Vec<oximd_core::StructuredSpanRecord> = Vec::new();
        let mut bbox: Option<(f64, f64, f64, f64)> = None;
        let mut last_end: Option<f64> = None;
        for span in line_spans {
            if let Some(end) = last_end {
                if word_gaps.separates(span.x - end, &text, &span.text) {
                    text.push(' ');
                    if let Some(previous) = spans.last_mut() {
                        previous.text.push(' ');
                    }
                }
            }
            text.push_str(&span.text);
            last_end = Some(span_end(span));
            let span_bbox = screen_down_bbox(span, self.page_top);
            bbox = Some(bbox.map_or(span_bbox, |line| union_bbox(line, span_bbox)));
            spans.push(oximd_core::StructuredSpanRecord {
                text: span.text.clone(),
                size: span.size,
                bold: span.bold,
                italic: span.italic,
                is_monospace: span.monospace,
                is_math: span.math,
                bbox: Some(span_bbox),
            });
        }
        let Some(bbox) = bbox else {
            return;
        };
        if reads_right_to_left(&text) {
            let visual: Vec<(char, usize)> = spans
                .iter()
                .enumerate()
                .flat_map(|(index, span)| span.text.chars().map(move |ch| (ch, index)))
                .collect();
            let logical = in_reading_order(&visual);
            text = logical.iter().map(|&(ch, _)| ch).collect();
            spans = logical
                .chunk_by(|a, b| a.1 == b.1)
                .map(|run| oximd_core::StructuredSpanRecord {
                    text: run.iter().map(|&(ch, _)| ch).collect(),
                    ..spans[run[0].1].clone()
                })
                .collect();
        }
        if text.contains(KASHIDA) {
            text.retain(|ch| ch != KASHIDA);
            for span in &mut spans {
                span.text.retain(|ch| ch != KASHIDA);
            }
            spans.retain(|span| !span.text.is_empty());
        }
        self.lines.push(BuiltLine {
            record: oximd_core::StructuredLineRecord {
                text,
                spans,
                ..Default::default()
            },
            size,
            bbox,
            monospace: style.monospace,
            element,
        });
    }

    fn blank_lines_within_listing(&self, gap: f64, size: f64) -> Option<usize> {
        if gap <= size * 1.8 {
            return None;
        }
        let pitch = self.code_pitch.unwrap_or(size * DEFAULT_CODE_PITCH_EM);
        let steps = (gap / pitch).round();
        let whole = (gap - steps * pitch).abs() <= pitch * LISTING_PITCH_TOLERANCE;
        let blank = (steps as usize).checked_sub(1)?;
        (whole && (1..=MAX_LISTING_BLANK_LINES).contains(&blank)).then_some(blank)
    }

    fn push_blank_lines(&mut self, count: usize, size: f64) {
        let Some(last) = self.lines.last() else {
            return;
        };
        let (x, _, _, bottom) = last.bbox;
        let element = last.element;
        let blank = BuiltLine {
            record: oximd_core::StructuredLineRecord {
                ..Default::default()
            },
            size,
            bbox: (x, bottom, x, bottom),
            monospace: true,
            element,
        };
        self.lines.extend(std::iter::repeat_n(blank, count));
    }

    fn flush(&mut self) {
        let starts = if self.index_entries {
            Vec::new()
        } else {
            paragraph_starts(&self.lines)
        };
        let line_count = self.lines.len();
        let mut lines = std::mem::take(&mut self.lines).into_iter();
        let mut taken = 0;
        for end in starts.into_iter().chain(std::iter::once(line_count)) {
            let paragraph: Vec<BuiltLine> = lines.by_ref().take(end - taken).collect();
            taken = end;
            self.push_block(paragraph);
        }
        self.prev_y = None;
        self.prev_style = None;
        self.code_pitch = None;
    }

    fn push_block(&mut self, lines: Vec<BuiltLine>) {
        let Some(bbox) = lines.iter().map(|line| line.bbox).reduce(union_bbox) else {
            return;
        };
        let raw_lines: Vec<String> = lines.iter().map(|line| line.record.text.clone()).collect();
        let semantic_role = lines
            .first()
            .and_then(|line| line.element)
            .filter(|element| lines.iter().all(|line| line.element == Some(*element)))
            .map(|element| element.role.semantic_role());
        let block = oximd_core::StructuredBlockRecord {
            text: raw_lines.join("\n"),
            line_sizes: lines.iter().map(|line| line.size).collect(),
            raw_lines,
            lines: lines.into_iter().map(|line| line.record).collect(),
            bbox: Some(bbox),
            semantic_role,
            ..Default::default()
        };
        self.blocks.push(block);
    }

    fn finish(mut self) -> Vec<oximd_core::StructuredBlockRecord> {
        self.flush();
        for (index, block) in self.blocks.iter_mut().enumerate() {
            block.index = index;
        }
        self.blocks
    }
}

const SLANT_MIN_COSINE: f64 = 0.15;
const KASHIDA: char = '\u{0640}';
const PARAGRAPH_GAP_RATIO: f64 = 1.25;
const DEFAULT_CODE_PITCH_EM: f64 = 1.2;
const LISTING_PITCH_TOLERANCE: f64 = 0.3;
const MAX_LISTING_BLANK_LINES: usize = 2;
const MIN_PITCH_SAMPLES: usize = 4;

fn typical_prose_pitch_em(lines: &[(f64, Vec<&TextSpanOut>)]) -> Option<f64> {
    let mut pitches: Vec<f64> = lines
        .windows(2)
        .filter_map(|pair| {
            let (above_y, above) = &pair[0];
            let (y, spans) = &pair[1];
            let above = dominant_line_style(above);
            let line = dominant_line_style(spans);
            let same_size = (above.size - line.size).abs() <= line.size * 0.15;
            let pitch = (above_y - y).abs() / line.size.max(1.0);
            let prose = !above.monospace && !line.monospace;
            (prose && same_size && (0.8..=3.0).contains(&pitch)).then_some(pitch)
        })
        .collect();
    if pitches.len() < MIN_PITCH_SAMPLES {
        return None;
    }
    let middle = pitches.len() / 2;
    let (_, median, _) = pitches.select_nth_unstable_by(middle, |a, b| compare_f64_asc(*a, *b));
    Some(*median)
}

fn continues_run_in(previous: &oximd_core::StructuredLineRecord, line: &[&TextSpanOut]) -> bool {
    let visible = |text: &str| !text.trim().is_empty();
    let tail = previous.spans.iter().rev().find(|span| visible(&span.text));
    let head = line.iter().find(|span| visible(&span.text));
    let opens_with_a_word = |text: &str| {
        text.split_whitespace().next().is_some_and(|word| {
            word.starts_with(char::is_lowercase)
                && word.chars().filter(|ch| ch.is_alphabetic()).count() >= 2
                && !word.ends_with(['.', ')', ':'])
        })
    };
    match (tail, head) {
        (Some(tail), Some(head)) => {
            tail.bold
                && head.bold
                && !ends_sentence(&previous.text)
                && previous.text.split_whitespace().count() >= RUN_IN_MIN_WORDS
                && opens_with_a_word(&head.text)
        }
        _ => false,
    }
}

const RUN_IN_MIN_WORDS: usize = 4;

fn ends_sentence(text: &str) -> bool {
    trim_closing_marks(text).ends_with(['.', '!', '?', ':'])
}

const PARAGRAPH_INDENT_MIN_EM: f64 = 0.8;
const PARAGRAPH_INDENT_MAX_EM: f64 = 4.0;
const MARGIN_TOLERANCE_EM: f64 = 0.3;
const PARAGRAPH_END_SHORT_EM: f64 = 1.0;

fn paragraph_starts(lines: &[BuiltLine]) -> Vec<usize> {
    if lines.len() < 2 || lines.iter().any(|line| line.monospace) {
        return Vec::new();
    }
    let left = lines
        .iter()
        .map(|line| line.bbox.0)
        .fold(f64::INFINITY, f64::min);
    let right = lines
        .iter()
        .map(|line| line.bbox.2)
        .fold(f64::NEG_INFINITY, f64::max);
    let indent = |line: &BuiltLine| (line.bbox.0 - left) / line.size.max(1.0);
    let at_margin = |line: &BuiltLine| indent(line) < MARGIN_TOLERANCE_EM;
    let ends_a_paragraph = |line: &BuiltLine| {
        right - line.bbox.2 >= line.size * PARAGRAPH_END_SHORT_EM
            && ends_sentence(&line.record.text)
    };
    let lines_at_margin = lines.iter().filter(|line| at_margin(line)).count();
    (1..lines.len())
        .filter(|&index| {
            let line = &lines[index];
            let previous = &lines[index - 1];
            let next_returns = lines.get(index + 1).map_or(lines_at_margin >= 2, at_margin);
            (PARAGRAPH_INDENT_MIN_EM..=PARAGRAPH_INDENT_MAX_EM).contains(&indent(line))
                && (at_margin(previous) && next_returns || ends_a_paragraph(previous))
                && !starts_with_list_marker(&previous.record.text)
        })
        .collect()
}

fn starts_with_list_marker(text: &str) -> bool {
    let text = text.trim_start();
    if text.starts_with(|ch| is_bullet_glyph(ch) || matches!(ch, '\u{2013}' | '-' | '*')) {
        return true;
    }
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    (1..=3).contains(&digits) && text[digits..].starts_with(['.', ')'])
}

pub(crate) struct WordGaps {
    size: f64,
    letter_gap: Option<f64>,
}

impl WordGaps {
    pub(crate) fn new(size: f64, gaps: impl IntoIterator<Item = f64>) -> Self {
        let mut tight: Vec<f64> = gaps
            .into_iter()
            .filter(|gap| gap.abs() < size * MIN_WORD_GAP_EM)
            .collect();
        tight.sort_by(f64::total_cmp);
        let letter_gap = (tight.len() >= MIN_LETTER_GAPS).then(|| tight[tight.len() / 2]);
        Self { size, letter_gap }
    }

    pub(crate) fn separates(&self, gap: f64, left: &str, right: &str) -> bool {
        if left.ends_with([' ', '-']) || right.starts_with([' ', '-']) {
            return false;
        }
        gap > self.size * MIN_WORD_GAP_EM
            && (gap >= self.size * WORD_GAP_EM
                || self
                    .letter_gap
                    .is_some_and(|letters| gap - letters >= self.size * TRACKED_WORD_GAP_EM))
    }
}

fn visible_chars(span: &TextSpanOut) -> usize {
    span.text.chars().filter(|ch| !ch.is_whitespace()).count()
}

#[derive(Clone, Copy)]
struct LineStyle {
    size: f64,
    bold: bool,
    monospace: bool,
    small_caps: bool,
}

fn dominant_line_style(spans: &[&TextSpanOut]) -> LineStyle {
    let Some(main) = spans.iter().copied().max_by_key(|span| visible_chars(span)) else {
        return LineStyle {
            size: 12.0,
            bold: false,
            monospace: false,
            small_caps: false,
        };
    };
    let full = spans
        .iter()
        .filter(|span| visible_chars(span) > 0)
        .map(|span| span.size)
        .fold(main.size, f64::max);
    let letters: Vec<char> = spans
        .iter()
        .flat_map(|span| span.text.chars())
        .filter(|ch| ch.is_alphabetic())
        .collect();
    LineStyle {
        size: main.size,
        bold: main.bold,
        monospace: main.monospace,
        small_caps: full > main.size * SMALL_CAPS_MIN_RATIO
            && letters.len() >= SMALL_CAPS_MIN_LETTERS
            && letters.iter().all(|ch| ch.is_uppercase()),
    }
}

fn compare_f64_asc(a: f64, b: f64) -> std::cmp::Ordering {
    a.partial_cmp(&b).unwrap_or_else(|| a.total_cmp(&b))
}

fn compare_f64_desc(a: f64, b: f64) -> std::cmp::Ordering {
    compare_f64_asc(b, a)
}

fn as_f64(obj: &Object) -> Result<f64, String> {
    match obj {
        Object::Integer(v) => Ok(*v as f64),
        Object::Real(v) => Ok(*v),
        _ => Err("not a number".to_string()),
    }
}

fn matrix_from_operands(operands: &[Object]) -> Option<[f64; 6]> {
    if operands.len() < 6 {
        return None;
    }
    Some([
        as_f64(&operands[0]).ok()?,
        as_f64(&operands[1]).ok()?,
        as_f64(&operands[2]).ok()?,
        as_f64(&operands[3]).ok()?,
        as_f64(&operands[4]).ok()?,
        as_f64(&operands[5]).ok()?,
    ])
}

fn multiply_matrix(a: [f64; 6], b: [f64; 6]) -> [f64; 6] {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

fn translate_x(matrix: [f64; 6], dx: f64) -> [f64; 6] {
    multiply_matrix(matrix, [1.0, 0.0, 0.0, 1.0, dx, 0.0])
}

fn transform_point(ctm: [f64; 6], x: f64, y: f64) -> (f64, f64) {
    (
        ctm[0] * x + ctm[2] * y + ctm[4],
        ctm[1] * x + ctm[3] * y + ctm[5],
    )
}

fn is_private_use_only(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|ch| ('\u{E000}'..='\u{F8FF}').contains(&ch))
}
