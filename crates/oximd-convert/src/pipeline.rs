mod audit;
mod compile;
mod figures;
pub(crate) mod prepare;
mod scans;
mod text_signals;

use std::cell::RefCell;
use std::fs;
use std::path::Path;
use std::time::Instant;

use oximd_core::{
    ConvertRequest, DocumentAudit, Error, OcrMode, Options, PageSignals, PhaseTiming,
    StructuredPageRecord,
};
use oximd_pdf::{ExportedImage, PdfDocument, export_pdf_images};
use tempfile::TempDir;

use crate::formats::{epub, html, office};
use crate::ocr::OcrOptions;
use audit::compare_page;
use audit::quality_notice::{put_notices_on_top, strict_quality_error};
use compile::markdown_finalization::clean_markup_prose;
use compile::{
    CompiledDocumentOutputs, Sidecars, compile_document_outputs, export_sidecars, markup_structure,
};
use figures::drawn_figures::Drawings;
use prepare::reading_order::reorder_structured_page_for_reading;
use prepare::{page_furniture, seen_edges};
use scans::{compile_with_ocr_on_every_page, compile_with_ocr_where_text_is_missing, pictures};

fn write_files(
    request: &ConvertRequest,
    markdown: &str,
    sidecars: Sidecars,
    audit: &DocumentAudit,
) -> Result<(), Error> {
    let ConvertRequest { paths, options, .. } = request;
    if let Some(path) = paths.output_audit.as_ref().filter(|_| options.export_audit) {
        let json = serde_json::to_string_pretty(audit).map_err(|err| err.to_string())?;
        fs::write(path, json)?;
    }
    if options.strict_quality
        && let Some(error) = strict_quality_error(audit, options.ocr_mode)
    {
        return Err(error.into());
    }
    fs::write(&paths.output_md, markdown)?;
    for (path, text) in [
        (&paths.output_json, sidecars.json),
        (&paths.output_chunks, sidecars.chunks),
    ] {
        if let (Some(path), Some(text)) = (path, text) {
            fs::write(path, text)?;
        }
    }
    Ok(())
}

fn write_markup_outputs(
    mut source: crate::formats::MarkupDocument,
    request: &ConvertRequest,
) -> Result<String, Error> {
    let options = &request.options;
    for chapter in &mut source.chapters {
        clean_markup_prose(chapter);
    }
    let markdown = source.markdown(options.tidies_the_text(), options.mark_pages);
    let needs_the_structure = options.export_json
        || options.export_chunks
        || options.export_audit
        || options.strict_quality;
    if !needs_the_structure {
        fs::write(&request.paths.output_md, &markdown)?;
        return Ok(markdown);
    }
    let document = markup_structure::structured_document(source, options);
    let sidecars = export_sidecars(&document, options)?;
    write_files(request, &markdown, sidecars, &document.metadata.audit)?;
    Ok(markdown)
}

pub fn convert_path(request: &ConvertRequest) -> Result<String, Error> {
    let options = &request.options;
    let built_in = OcrOptions::of(options).built_in_reader_will_do();
    let read_glyphs = options.ocr_mode.reads_pictures() && built_in;
    let input = request.input.as_str();
    let output = request.paths.output_md.as_str();
    if oximd_pdf::is_picture(Path::new(input)) {
        return convert_picture(request);
    }
    if office::file_looks_like_office(input) {
        let source = office::extract_office(input, output, options.export_images)?;
        return write_markup_outputs(source, request);
    }
    if epub::file_looks_like_epub(input) {
        let source = epub::extract_epub(input, output, options.export_images, read_glyphs)?;
        return write_markup_outputs(source, request);
    }
    if html::file_looks_like_html(input) {
        let source = html::extract_html(
            input,
            output,
            options.export_images,
            read_glyphs,
            !options.tidies_the_text(),
        )?;
        return write_markup_outputs(source, request);
    }
    match options.ocr_mode {
        OcrMode::Off => compile_without_ocr(request),
        OcrMode::Auto | OcrMode::Pictures => compile_with_ocr_where_text_is_missing(request),
        OcrMode::Force => compile_with_ocr_on_every_page(request),
    }
}

fn convert_picture(request: &ConvertRequest) -> Result<String, Error> {
    let folder = create_temp_dir()?;
    let picture = Path::new(&request.input);
    let name = picture.file_name().unwrap_or_default();
    let sheet = folder.path().join(name).with_extension("pdf");
    oximd_pdf::save_picture_as_pdf(picture, &sheet)?;
    let mut request = request.clone();
    request.input = sheet.to_string_lossy().into_owned();
    request.options.ocr_mode = OcrMode::Force;
    compile_with_ocr_on_every_page(&request)
}

pub fn read_path(
    input: &str,
    pdf_password: Option<&str>,
    options: &Options,
) -> Result<String, Error> {
    let folder = create_temp_dir()?;
    let output = folder.path().join("read.md");
    let options = Options {
        export_images: false,
        export_json: false,
        export_chunks: false,
        export_audit: false,
        ..options.clone()
    };
    convert_path(&crate::conversion_request(
        input,
        &output.to_string_lossy(),
        pdf_password,
        options,
    ))
}

fn create_temp_dir() -> Result<TempDir, Error> {
    Ok(tempfile::Builder::new().prefix("oximd_").tempdir()?)
}

fn read_pages(
    input: &str,
    pdf_password: Option<&str>,
    options: &Options,
) -> Result<PdfDocument, Error> {
    let phase = Instant::now();
    let mut document = oximd_pdf::read_pdf(input, pdf_password)?;
    log_phase_timing("extract.pages", phase);
    document.pages = document
        .pages
        .into_iter()
        .map(reorder_structured_page_for_reading)
        .collect();
    if options.keep_headers_footers {
        return Ok(document);
    }
    page_furniture::mark_repeated_page_furniture(&mut document.pages);
    if !options.is_fast() {
        let phase = Instant::now();
        seen_edges::mark_edges_seen_on_pages(
            input,
            pdf_password,
            &mut document.pages,
            &document.page_signals,
        );
        log_phase_timing("extract.seen_edges", phase);
    }
    Ok(document)
}

fn read_document(
    input: &str,
    pdf_password: Option<&str>,
    options: &Options,
) -> Result<PdfDocument, Error> {
    let mut document = read_pages(input, pdf_password, options)?;
    if matches!(options.ocr_mode, OcrMode::Auto | OcrMode::Pictures)
        && OcrOptions::of(options).built_in_reader_will_do()
    {
        pictures::recover_unmapped_runs(
            &mut document.pages,
            &mut document.page_signals,
            input,
            pdf_password,
        );
    }
    for (page, signal) in document.pages.iter_mut().zip(&mut document.page_signals) {
        figures::identify(page, signal);
    }
    let drawings = Drawings::find(&document.pages, &document.page_signals);
    drawings.keep_labels_out_of_titles(&mut document.pages);
    if options.export_images {
        drawings.cut_from_pages(&mut document.page_signals);
    }
    Ok(document)
}

fn check_lines_in_step(pages: &[StructuredPageRecord], stage: &str) {
    if cfg!(debug_assertions)
        && let Some(block) = pages.iter().flatten().find(|block| !block.lines_in_step())
    {
        let joined = block.raw_lines.join("\n");
        let at = block
            .text
            .char_indices()
            .zip(joined.chars())
            .find(|((_, a), b)| a != b)
            .map_or(block.text.len().min(joined.len()), |((at, _), _)| at);
        let around = |text: &str| -> String {
            text.chars()
                .skip(
                    text[..at.min(text.len())]
                        .chars()
                        .count()
                        .saturating_sub(20),
                )
                .take(60)
                .collect()
        };
        let line = block
            .raw_lines
            .iter()
            .zip(&block.lines)
            .find(|(raw, line)| raw.trim() != line.text.trim() || line.text.contains('\n'));
        panic!(
            "{stage} left a block's text out of step with its lines: text {:?} vs joined raw lines {:?}; first raw line unlike its line {:?}",
            around(&block.text),
            around(&joined),
            line.map(|(raw, line)| (raw, &line.text))
        );
    }
}

thread_local! {
    static RECORDED_PHASES: RefCell<Option<Vec<PhaseTiming>>> = const { RefCell::new(None) };
}

fn log_phase_timing(name: &'static str, started: Instant) {
    let millis = started.elapsed().as_millis();
    if oximd_core::phase_timings_are_shown() {
        eprintln!("[oximd-timing] {name}: {millis} ms");
    }
    RECORDED_PHASES.with_borrow_mut(|phases| {
        if let Some(phases) = phases {
            phases.push(PhaseTiming { name, millis });
        }
    });
}

pub fn audit_path(
    input: &str,
    pdf_password: Option<&str>,
    options: &Options,
) -> Result<DocumentAudit, Error> {
    let mut document = read_document(input, pdf_password, options)?;
    figures::settle_labels(&mut document.pages, &document.page_signals, &[]);
    Ok(compile_document_outputs(document, Vec::new(), options)?.audit)
}

pub fn time_conversion_phases(
    input: &str,
    pdf_password: Option<&str>,
    options: &Options,
) -> Result<Vec<PhaseTiming>, Error> {
    RECORDED_PHASES.set(Some(Vec::new()));
    let compiled = read_document(input, pdf_password, options)
        .and_then(|document| compile_document_outputs(document, Vec::new(), options));
    let phases = RECORDED_PHASES.take().unwrap_or_default();
    compiled.map(|_| phases)
}

fn compile_without_ocr(request: &ConvertRequest) -> Result<String, Error> {
    let ConvertRequest {
        input,
        pdf_password,
        options,
        ..
    } = request;
    let mut document = read_document(input, pdf_password.as_deref(), options)?;
    let exported_images = export_page_images(request, &document.page_signals)?;
    figures::settle_labels(
        &mut document.pages,
        &document.page_signals,
        &exported_images,
    );
    let outputs = compile_document_outputs(document, exported_images, options)?;
    write_outputs(request, outputs)
}

fn write_outputs(
    request: &ConvertRequest,
    outputs: CompiledDocumentOutputs,
) -> Result<String, Error> {
    let CompiledDocumentOutputs {
        markdown,
        text_by_page,
        sidecars,
        audit,
    } = outputs;
    let markdown = put_notices_on_top(markdown, &audit, request.options.ocr_mode);
    write_files(request, &markdown, sidecars, &audit)?;
    if let (Some(path), Some(text)) = (&request.paths.output_compare, text_by_page) {
        fs::write(path, compare_page::html(request, &text, &audit)?)?;
    }
    Ok(markdown)
}

fn export_page_images(
    request: &ConvertRequest,
    page_signals: &[PageSignals],
) -> Result<Vec<Vec<ExportedImage>>, Error> {
    if !request.options.export_images {
        return Ok(Vec::new());
    }
    export_pdf_images(
        &request.input,
        request.pdf_password.as_deref(),
        &request.paths.output_md,
        page_signals,
    )
}

#[cfg(test)]
mod tests;
