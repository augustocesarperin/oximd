mod broken_items;
mod chapter_lists;
pub(super) mod code_in_sentences;
mod dehyphenation;
pub(super) mod letter_spacing;
mod line_shapes;
pub(super) mod list_items;
mod margin_notes;
pub(super) mod math;
pub(super) mod page_furniture;
pub(super) mod paragraphs;
mod private_glyphs;
pub(super) mod reading_order;
pub(crate) mod seen_edges;
mod sentence_breaks;
pub(super) mod tables;
pub(super) mod text_frame;
pub(super) mod text_normalization;

use std::time::Instant;

use oximd_core::{Error, Options, PageSignals, StructuredBlockRecord, StructuredDocumentRecord};
use oximd_pdf::ExportedImage;

use super::audit::text_coverage;
use super::compile::block_semantics::code::annotate_pre_repair_semantic_roles;
use super::compile::page_plan::estimate_body_sizes_from_structured_document_records;
use super::compile::{footnote_links, listings};
use super::{check_lines_in_step, log_phase_timing};
use math::annotate_math_document_records;
use reading_order::{reorder_structured_document_for_reading, reorder_structured_page_for_reading};
use tables::page_fragments::assemble_document_page_fragments;
use tables::positioned_tables::mark_tables;
use tables::{apply_basic_table_heuristics, demote_mirrored_diagram_table_blocks};

pub(super) struct PreparedDocumentRecords {
    pub(super) transformed: StructuredDocumentRecord,
    pub(super) body_sizes: Vec<f64>,
    pub(super) taken_from_blocks: Vec<oximd_core::LeftOutLine>,
    pub(super) page_images: Vec<PageSignals>,
    pub(super) exported_images: Vec<Vec<ExportedImage>>,
    pub(super) source_pages: Vec<Vec<text_coverage::SourceText>>,
}

pub(super) fn prepare_document_records(
    mut extracted: Vec<Vec<StructuredBlockRecord>>,
    options: &Options,
) -> Result<PreparedDocumentRecords, Error> {
    let phase = Instant::now();
    margin_notes::set_margin_notes_apart(extracted.as_mut_slice());
    let mut extracted_records: StructuredDocumentRecord = extracted
        .into_iter()
        .map(reorder_structured_page_for_reading)
        .collect();
    for page in &mut extracted_records {
        footnote_links::reattach_note_labels(page);
    }
    page_furniture::settle_page_edges(&mut extracted_records, !options.keep_headers_footers);
    log_phase_timing("prepare.reading_order", phase);
    check_lines_in_step(&extracted_records, "reading order and page edges");
    let source_pages: Vec<Vec<text_coverage::SourceText>> = extracted_records
        .iter()
        .map(|page| page.iter().map(text_coverage::SourceText::of).collect())
        .collect();
    let phase = Instant::now();
    broken_items::join_lone_bullets(&mut extracted_records);
    let mut transformed = reorder_structured_document_for_reading(extracted_records);
    let rejoined = broken_items::rejoin_items_drawn_in_pieces(&mut transformed);
    let listed = chapter_lists::list_chapters_named_in_a_row(&mut transformed);
    transformed = apply_basic_table_heuristics(transformed);
    log_phase_timing("prepare.tables", phase);
    check_lines_in_step(&transformed, "table heuristics");
    let phase = Instant::now();
    let before_math = transformed.iter().map(Vec::len).sum::<usize>();
    transformed = annotate_math_document_records(transformed);
    let equations_joined = transformed.iter().map(Vec::len).sum::<usize>() != before_math;
    if rejoined > 0 || listed > 0 || equations_joined {
        transformed = reorder_structured_document_for_reading(transformed);
    }
    transformed = assemble_document_page_fragments(transformed);
    transformed = annotate_pre_repair_semantic_roles(transformed);
    listings::rejoin_listings_split_at_blank_lines(transformed.as_mut_slice());
    private_glyphs::decode_private_use_glyphs(transformed.as_mut_slice());
    demote_mirrored_diagram_table_blocks(transformed.as_mut_slice());
    if !options.keep_headers_footers {
        page_furniture::mark_standalone_page_number_blocks(transformed.as_mut_slice());
    }
    let taken_from_blocks = page_furniture::leave_out_detached_scripts(&mut transformed);
    transformed = reorder_structured_document_for_reading(transformed);
    transformed = paragraphs::settle_paragraphs(transformed);
    math::rejoin_broken_formulas(&mut transformed);
    check_lines_in_step(&transformed, "math, page numbers and paragraphs");
    dehyphenation::join_line_end_hyphens(transformed.as_mut_slice());
    dehyphenation::join_line_end_code_splits(transformed.as_mut_slice());
    letter_spacing::close_up_letter_spaced_words(transformed.as_mut_slice());
    log_phase_timing("prepare.math_fragments_roles", phase);
    transformed.iter_mut().for_each(|page| mark_tables(page));
    check_lines_in_step(&transformed, "line repairs and table metadata");
    let body_sizes = estimate_body_sizes_from_structured_document_records(transformed.as_slice());
    Ok(PreparedDocumentRecords {
        transformed,
        body_sizes,
        taken_from_blocks,
        page_images: Vec::new(),
        exported_images: Vec::new(),
        source_pages,
    })
}
