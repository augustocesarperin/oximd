use std::panic::{self, AssertUnwindSafe};

use lopdf::content::Operation;
use lopdf::{Document, Object, ObjectId};
use rayon::prelude::*;
use unicode_normalization::char::compose;

use oximd_core::{
    PageSignals, PlacedImage, SCRIPT_MAX_SIZE_RATIO, is_bullet_glyph, trim_closing_marks,
    weighted_median,
};

use crate::bidi::{in_reading_order, reads_right_to_left};
use crate::content_stream;
use crate::outline::{PdfOutlineEntry, extract_outline_from_document};
use crate::ruled_tables::{self, Bbox, PathCollector, TextPiece};
use crate::structure::{PageTags, TagRole, TaggedElement, document_tags};
use crate::unicode::{FontCache, FontMaps, decode_pdf_text_string, page_resources, resolve_dict};

mod blocks;
mod code_font;
mod flow;
mod fractions;
mod gutters;
mod index_entries;
mod interpreter;
mod limits;
mod numbered_listings;
mod page_edges;
mod plots;
mod read_page;
mod rows;
mod span_repairs;
mod turned;
mod wrapped_links;

pub(crate) use blocks::WordGaps;
#[cfg(test)]
pub(crate) use interpreter::{clean_glyph_text, without_textless_marks};
pub use page_edges::{PAGE_EDGE_ROLE, mark_page_edges, page_body_size, reads_as_a_sentence};
pub use read_page::{ReadPage, ReadText, TextTurn, lay_out_read_page};

use blocks::*;
use flow::*;
use gutters::{COLUMN_MARGIN_TOLERANCE_EM, DrawnLines, PageLayout, Region};
use index_entries::*;
use interpreter::*;
use rows::*;
use span_repairs::*;
use turned::*;

const PARALLEL_EXTRACT_MIN_PAGES: usize = 24;
const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
const LETTER_PAGE_AREA: f64 = 612.0 * 792.0;
const MIN_NATIVE_TEXT_CHARS: usize = 40;
const GARBLED_TEXT_RATIO: f64 = 0.20;
const SCANNED_IMAGE_COVERAGE: f64 = 0.3;
const MIN_OUTLINED_TEXT_CURVES: usize = 3000;
const WORD_GAP_EM: f64 = 0.2;
const MIN_WORD_GAP_EM: f64 = 0.08;
const MIN_DRAWN_SPACE_SHARE: f64 = 0.3;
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

#[cfg(test)]
pub(crate) fn extract_document_bundle(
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
    let tags = document_tags(&doc);
    let read_pages = |font_cache: &FontCache| -> Vec<ExtractedPage> {
        let extract = |page_id: &ObjectId| {
            let page_tags = tags.as_ref().and_then(|tags| tags.get(page_id));
            isolated(|| extract_page(&doc, *page_id, page_tags, font_cache))
                .unwrap_or_else(ExtractedPage::failed)
        };
        if page_ids.len() < PARALLEL_EXTRACT_MIN_PAGES {
            page_ids.iter().map(extract).collect()
        } else {
            page_ids.par_iter().map(extract).collect()
        }
    };
    let mut pages = read_pages(&FontCache::default());
    if code_font::shows_code_in_no_code_font(&pages) {
        if let Some(family) = learn_code_family(&doc, &page_ids) {
            pages = read_pages(&FontCache::with_code_family(family));
            code_font::set_titles_apart(&mut pages);
        }
    }
    Ok(ExtractedDocument {
        pages,
        outline: isolated(|| Ok(extract_outline_from_document(&doc))).unwrap_or_default(),
        struct_tree_used: tags.is_some(),
    })
}

fn learn_code_family(doc: &Document, page_ids: &[ObjectId]) -> Option<u64> {
    let font_cache = FontCache::default();
    let families = page_ids
        .par_iter()
        .filter_map(|page_id| {
            isolated(|| {
                let (interpreter, _) = interpret_page(doc, *page_id, IDENTITY, &font_cache)?;
                Ok(code_font::font_use(&interpreter.spans))
            })
            .ok()
        })
        .reduce(code_font::FontUse::default, code_font::add_font_use);
    code_font::code_family(&families)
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
    tags: Option<&PageTags>,
    font_cache: &FontCache,
) -> Result<ExtractedPage, String> {
    let (mut interpreter, _) = interpret_page(doc, page_id, IDENTITY, font_cache)?;
    let mut page_rect = page_box(doc, page_id);
    if let Some((turn, turned_rect)) = page_rect
        .zip(sideways_direction(&interpreter.spans))
        .map(|(rect, direction)| level_page(rect, direction))
    {
        (interpreter, _) = interpret_page(doc, page_id, turn, font_cache)?;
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
    let screen_down = |(x0, y0, x1, y1): Bbox| (x0, page_top - y1, x1, page_top - y0);
    let node_diagrams: Vec<_> = interpreter
        .paths
        .node_diagrams()
        .into_iter()
        .map(screen_down)
        .collect();
    let images = PageSignals {
        vector_forms: interpreter
            .vector_forms
            .iter()
            .copied()
            .map(screen_down)
            .collect(),
        node_frames: if node_diagrams.is_empty() {
            Vec::new()
        } else {
            interpreter
                .paths
                .node_frames()
                .iter()
                .copied()
                .map(screen_down)
                .collect()
        },
        node_diagrams,
        images: interpreter
            .placed_images
            .iter()
            .map(|image| screen_down_image(image, page_top))
            .collect(),
        ..image_signals(&interpreter, doc, page_id)
    };
    let plots = plots::detach(&mut interpreter.spans, interpreter.plots, page_top);
    drop_overprinted_spans(&mut interpreter.spans);
    join_drop_caps(&mut interpreter.spans);
    unflag_prose_set_in_math_fonts(&mut interpreter.spans);
    fractions::join(&mut interpreter.spans, &interpreter.paths);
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
    let (urls, internal_links) = wrapped_links::targets(doc, page_id, page_top);
    let (mut blocks, table_error) = blocks_with_tables(
        &mut interpreter.spans,
        tags,
        &interpreter.paths,
        page_top,
        page_area,
        &urls,
    );
    plots::insert(&mut blocks, plots);
    if let Some(sheet) = page_area {
        mark_page_edges(&mut blocks, sheet);
    }
    Ok(ExtractedPage {
        blocks,
        signals: PageSignals {
            table_error,
            internal_links,
            sheet: page_area,
            unmapped_runs: interpreter
                .spans
                .iter()
                .filter_map(|s| {
                    let font = s.unmapped_subset?;
                    let n = s.text.len();
                    ((1..=16).contains(&n)
                        && !s.invisible
                        && s.sideways.is_none()
                        && s.text.bytes().all(|b| b.is_ascii_alphabetic())
                        && (s.end_x - s.x - s.size * n as f64).abs() < 0.02 * s.size)
                        .then(|| (screen_down_bbox(s, page_top), font))
                })
                .collect(),
            ..images
        },
    })
}

fn blocks_with_tables(
    spans: &mut [TextSpanOut],
    tags: Option<&PageTags>,
    paths: &PathCollector,
    page_top: f64,
    page_area: Option<Bbox>,
    link_targets: &[&str],
) -> (Vec<oximd_core::StructuredBlockRecord>, Option<String>) {
    let blocks = spans_to_blocks(spans, tags, paths, page_top, link_targets);
    let pieces: Vec<TextPiece> = spans
        .iter()
        .map(|span| TextPiece {
            bbox: screen_down_bbox(span, page_top),
            text: &span.text,
            size: span.size,
            monospace: span.monospace,
            math: span.math,
            sideways: span.sideways,
        })
        .collect();
    let detected = panic::catch_unwind(AssertUnwindSafe(|| {
        ruled_tables::detect(paths, page_top, page_area, &pieces)
    }));
    match detected {
        Ok(tables) if tables.is_empty() => (blocks, None),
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
pub(crate) enum SidewaysText {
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
    let font_cache = FontCache::default();
    let (interpreter, inline_images) = interpret_page(doc, page_id, IDENTITY, &font_cache)?;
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

fn interpret_page<'a>(
    doc: &'a Document,
    page_id: ObjectId,
    ctm: [f64; 6],
    font_cache: &'a FontCache,
) -> Result<(Interpreter<'a>, usize), String> {
    let content_data = crate::stream::page_content(doc, page_id);
    let page = content_stream::decode(&content_data.bytes)?;
    let mut interpreter = Interpreter::new(doc, page_id, font_cache);
    interpreter.ctm = ctm;
    for op in &page.operations {
        let _ = interpreter.handle(op);
    }
    if content_data.filter_failed
        && interpreter.spans.is_empty()
        && interpreter.images_drawn == 0
        && page.inline_images == 0
    {
        return Err("could not decode the PDF page content stream".into());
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

#[derive(Clone)]
struct TextSpanOut {
    text: String,
    x: f64,
    ink_x: f64,
    ink_end_x: f64,
    leading_space: f64,
    y: f64,
    level: f64,
    end_x: f64,
    end_y: f64,
    sideways: Option<SidewaysText>,
    callout: bool,
    size: f64,
    bold: bool,
    italic: bool,
    monospace: bool,
    math: bool,
    family: u64,
    unmapped_subset: Option<lopdf::ObjectId>,
    invisible: bool,
    mcid: Option<u32>,
    seq: usize,
}

fn body_size<'a>(spans: impl IntoIterator<Item = &'a TextSpanOut>) -> Option<f64> {
    weighted_median(
        spans
            .into_iter()
            .map(|span| (span.size, visible_chars(span))),
    )
}

const SAME_BASELINE_EM: f64 = 0.35;
const SCRIPT_MAX_GAP_EM: f64 = 0.3;
const DISPLAY_GLYPH_MIN_RATIO: f64 = 2.0;
fn span_end(span: &TextSpanOut) -> f64 {
    span.end_x.max(span.x)
}

fn ink_end(span: &TextSpanOut) -> f64 {
    span.ink_end_x.max(span.ink_x)
}

fn visible_chars(span: &TextSpanOut) -> usize {
    count_visible(&span.text)
}

fn count_visible(text: &str) -> usize {
    if text.is_ascii() {
        return text
            .bytes()
            .filter(|byte| !matches!(byte, b'\t'..=b'\r' | b' '))
            .count();
    }
    text.chars().filter(|ch| !ch.is_whitespace()).count()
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

#[cfg(test)]
mod tests {
    use super::count_visible;

    fn generated_texts(alphabet: &[char], count: usize, max_len: u64) -> Vec<String> {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        (0..count)
            .map(|_| {
                let len = next() % (max_len + 1);
                (0..len)
                    .map(|_| alphabet[(next() % alphabet.len() as u64) as usize])
                    .collect()
            })
            .collect()
    }

    #[test]
    fn counting_ascii_by_bytes_agrees_with_counting_chars() {
        let alphabet = [
            ' ', 'a', '.', '\t', '\n', '\r', '\u{0B}', '\u{0C}', '\u{1C}', '\u{1F}', '\u{7F}',
            '\u{85}', '\u{A0}', 'é', '\u{2003}',
        ];
        for text in generated_texts(&alphabet, 20_000, 16) {
            let by_chars = text.chars().filter(|ch| !ch.is_whitespace()).count();
            assert_eq!(count_visible(&text), by_chars, "{text:?}");
        }
    }
}
