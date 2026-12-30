use std::iter;
use std::panic::{self, AssertUnwindSafe};

use lopdf::content::Operation;
use lopdf::{Document, Object, ObjectId};
use rayon::prelude::*;
use unicode_normalization::char::compose;

use oximd_core::{
    Mark, MarkKind, PageSignals, PlacedImage, SCRIPT_MAX_SIZE_RATIO, TableType, bbox_intersection,
    bbox_union, is_bullet_glyph, is_list_marker_glyph, number_blocks, trim_closing_marks,
    weighted_median,
};

use crate::bidi::{in_reading_order, reads_right_to_left};
use crate::content_stream;
use crate::objects::{as_f64, dict_at, i64_at, inherited, name_at, numbers_at, resolve};
use crate::outline::{PdfOutlineEntry, extract_outline_from_document};
use crate::ruled_tables::{self, Bbox, PathCollector, TextPiece, curve_extent};
use crate::stream::decode_stream;
use crate::structure::{PageTags, TagRole, TaggedElement, document_tags};
use crate::tables::{NativeTable, apply_tables_to_page};
use crate::unicode::{FontCache, FontMaps, decode_pdf_text_string, page_resources};

mod blocks;
mod code_font;
mod flow;
mod formulas;
mod fractions;
mod gutters;
mod hidden_text;
mod index_entries;
mod interpreter;
mod limits;
mod numbered_listings;
mod page_edges;
mod plots;
mod read_page;
mod read_signs;
mod rows;
mod span_repairs;
mod turned;
mod wrapped_links;

pub(crate) use blocks::WordGaps;
#[cfg(test)]
pub(crate) use interpreter::{clean_glyph_text, without_textless_marks};
pub use page_edges::{mark_page_edges, page_body_size, reads_as_a_sentence};
pub use read_page::{ReadPage, ReadText, TextTurn, lay_out_read_page};
pub use read_signs::ReadSign;

use blocks::*;
use flow::*;
use formulas::FormulaGlyph;
use gutters::{COLUMN_MARGIN_TOLERANCE_EM, DrawnLines, PageLayout, Region};
use hidden_text::{Canvas, EVERYWHERE, Inks, Layers, Look, smallest_readable_size};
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
const WHOLE_PAGE_COVERAGE: f64 = 0.9;
const MIN_INVISIBLE_SHARE: f64 = 0.9;
const MIN_OUTLINED_TEXT_CURVES: usize = 3000;
const WORD_GAP_EM: f64 = 0.2;
const MIN_WORD_GAP_EM: f64 = 0.08;
const MIN_DRAWN_SPACE_SHARE: f64 = 0.3;

#[derive(Debug, PartialEq)]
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

#[derive(Debug, PartialEq)]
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
    if code_font::shows_code_in_no_code_font(&pages)
        && let Some(family) = learn_code_family(&doc, &page_ids)
    {
        pages = read_pages(&FontCache::with_code_family(family));
        code_font::set_titles_apart(&mut pages);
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
    let font_cache = FontCache::default();
    Ok(sample_page_indexes(page_ids.len(), pages_to_check.max(1))
        .into_iter()
        .filter_map(|index| {
            isolated(|| measure_page_signals(&doc, page_ids[index], &font_cache)).ok()
        })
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
    pub inline_images: usize,
    pub image_coverage: f64,
    pub text_chars: usize,
    pub replacement_chars: usize,
    pub curve_count: usize,
}

impl PageExtractSignals {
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
    let turn = page_rect.map_or(0, |_| {
        turn_that_levels_the_text(&interpreter.spans).unwrap_or_else(|| shown_turn(doc, page_id))
    });
    if let Some((matrix, turned_rect)) = page_rect.and_then(|rect| turned(rect, turn)) {
        (interpreter, _) = interpret_page(doc, page_id, matrix, font_cache)?;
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
        marks: interpreter
            .marks
            .iter()
            .map(|mark| Mark {
                bbox: screen_down(mark.bbox),
                ..*mark
            })
            .collect(),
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
    if !interpreter.formula_glyphs.is_empty() {
        formulas::read_formulas(
            &mut interpreter.spans,
            &interpreter.formula_glyphs,
            &formulas::Rules::drawn(&interpreter.paths, &interpreter.marks),
        );
    }
    settle_marks_between_digits(&mut interpreter.spans);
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
        None,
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
            turn,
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
            text_behind_a_picture: images.image_coverage >= WHOLE_PAGE_COVERAGE
                && mostly_invisible(&interpreter.spans),
            hidden_text: interpreter.hidden_text,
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
    code_pitch_em: Option<f64>,
) -> (Vec<oximd_core::StructuredBlockRecord>, Option<String>) {
    let (blocks, columns) =
        spans_to_blocks(spans, tags, paths, page_top, link_targets, code_pitch_em);
    let pieces: Vec<TextPiece> = spans
        .iter()
        .map(|span| piece_of(span, screen_down_bbox(span, page_top), &span.text))
        .collect();
    let detected = panic::catch_unwind(AssertUnwindSafe(|| {
        let tables = ruled_tables::detect(paths, page_top, page_area, &pieces);
        let Some(page) = page_area else {
            return tables;
        };
        let stretches: Vec<TextPiece> = spans
            .iter()
            .flat_map(|span| stretches_between_blanks(span, page_top))
            .collect();
        let mut tables =
            ruled_tables::with_learned_tables(tables, &stretches, paths, page_top, page, &columns);
        for table in &mut tables {
            cover_whole_strings(table, spans, page_top);
        }
        tables
    }));
    match detected {
        Ok(tables) if tables.is_empty() => (blocks, None),
        Ok(tables) => (apply_tables_to_page(&blocks, &tables), None),
        Err(payload) => (blocks, Some(panic_reason(&*payload))),
    }
}

fn piece_of<'s>(span: &TextSpanOut, bbox: Bbox, text: &'s str) -> TextPiece<'s> {
    TextPiece {
        bbox,
        text,
        size: span.size,
        monospace: span.monospace,
        math: span.math,
        sideways: span.sideways,
    }
}

fn stretches_between_blanks(span: &TextSpanOut, page_top: f64) -> Vec<TextPiece<'_>> {
    let (x0, top, x1, baseline) = screen_down_bbox(span, page_top);
    if span.sideways.is_some() || span.ink_x >= span.ink_end_x {
        return vec![piece_of(span, (x0, top, x1, baseline), &span.text)];
    }
    let blanks = span
        .blanks
        .iter()
        .filter(|blank| span.text.is_char_boundary(blank.next_byte));
    let starts = blanks.clone().map(|blank| (blank.next_byte, blank.to));
    let ends = blanks.map(|blank| (blank.next_byte, blank.from));
    iter::once((0, span.ink_x))
        .chain(starts)
        .zip(ends.chain(iter::once((span.text.len(), span.ink_end_x))))
        .map(|((start, x0), (end, x1))| {
            piece_of(span, (x0, top, x1, baseline), &span.text[start..end])
        })
        .collect()
}

fn ink_box(span: &TextSpanOut, page_top: f64) -> Bbox {
    let (_, top, _, baseline) = screen_down_bbox(span, page_top);
    (span.ink_x, top, span.ink_end_x, baseline)
}

fn cover_whole_strings(table: &mut NativeTable, spans: &[TextSpanOut], page_top: f64) {
    let (Some(area), TableType::Learned) = (table.bbox, table.table_type) else {
        return;
    };
    let ends_inside = |span: &&TextSpanOut| bbox_union(area, ink_box(span, page_top)) == area;
    table.bbox = spans
        .iter()
        .filter(ends_inside)
        .map(|span| screen_down_bbox(span, page_top))
        .chain([area])
        .reduce(bbox_union);
}

fn mostly_invisible(spans: &[TextSpanOut]) -> bool {
    let letters = |invisible: bool| -> usize {
        let of_kind = spans.iter().filter(|span| span.invisible == invisible);
        of_kind.map(|span| span.text.trim().chars().count()).sum()
    };
    let (unseen, seen) = (letters(true), letters(false));
    unseen > 0 && unseen as f64 >= MIN_INVISIBLE_SHARE * (unseen + seen) as f64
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

fn page_box(doc: &Document, page_id: ObjectId) -> Option<[f64; 4]> {
    let inherited_box = |key: &[u8]| inherited(doc, page_id, |node| numbers_at(doc, node, key));
    inherited_box(b"CropBox").or_else(|| inherited_box(b"MediaBox"))
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SidewaysText {
    RunsUp,
    RunsDown,
}

fn turn_that_levels_the_text(spans: &[TextSpanOut]) -> Option<u32> {
    let chars = |direction: Option<SidewaysText>| -> usize {
        spans
            .iter()
            .filter(|span| span.sideways == direction)
            .map(visible_chars)
            .sum()
    };
    let level = chars(None);
    let up = chars(Some(SidewaysText::RunsUp));
    let down = chars(Some(SidewaysText::RunsDown));
    if up + down > level {
        Some(if up >= down { 90 } else { 270 })
    } else {
        (level >= MIN_NATIVE_TEXT_CHARS).then_some(0)
    }
}

fn shown_turn(doc: &Document, page_id: ObjectId) -> u32 {
    inherited(doc, page_id, |node| i64_at(doc, node, b"Rotate"))
        .map_or(0, |degrees| degrees.rem_euclid(360) as u32)
}

fn turned([x0, y0, x1, y1]: [f64; 4], turn: u32) -> Option<([f64; 6], [f64; 4])> {
    let (left, right) = (x0.min(x1), x0.max(x1));
    let (bottom, top) = (y0.min(y1), y0.max(y1));
    let (width, height) = (right - left, top - bottom);
    match turn {
        90 => Some((
            [0.0, -1.0, 1.0, 0.0, -bottom, right],
            [0.0, 0.0, height, width],
        )),
        180 => Some((
            [-1.0, 0.0, 0.0, -1.0, right, top],
            [0.0, 0.0, width, height],
        )),
        270 => Some(([0.0, 1.0, -1.0, 0.0, top, -left], [0.0, 0.0, height, width])),
        _ => None,
    }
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
    font_cache: &FontCache,
) -> Result<PageExtractSignals, String> {
    let (interpreter, inline_images) = interpret_page(doc, page_id, IDENTITY, font_cache)?;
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
        inline_images,
        image_coverage: images.image_coverage,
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
        interpreter.handle(op);
    }
    if content_data.filter_failed
        && interpreter.spans.is_empty()
        && interpreter.images_drawn == 0
        && page.inline_images == 0
    {
        return Err("could not decode the PDF page content stream".into());
    }
    let hidden = interpreter.hidden_letters();
    interpreter.hidden_text = take_hidden_text(&mut interpreter.spans, &hidden);
    Ok((interpreter, page.inline_images))
}

fn page_area(doc: &Document, page_id: ObjectId) -> f64 {
    page_box(doc, page_id)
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
    blanks: Vec<InnerBlank>,
    callout: bool,
    size: f64,
    bold: bool,
    italic: bool,
    monospace: bool,
    math: bool,
    family: u64,
    unmapped_subset: Option<lopdf::ObjectId>,
    invisible: bool,
    clipped: bool,
    mcid: Option<u32>,
    seq: usize,
    tex: Option<String>,
}

impl TextSpanOut {
    fn slope(&self) -> f64 {
        (self.end_y - self.y) / (self.end_x - self.x)
    }

    fn move_to(&mut self, y: f64) {
        self.end_y += y - self.y;
        self.y = y;
    }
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
