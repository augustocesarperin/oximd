use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::{ColorType, ImageFormat, write_buffer_with_format};
use lopdf::xobject::PdfImage;
use lopdf::{Dictionary, Document, Object, ObjectId, decode_text_string};
use oximd_cache::file_hash_prefix_from_path;
use oximd_core::{
    DocumentInfo, Error, PageRoutingKindOut, PageRoutingProfileOut, PageSignals, PdfAnalysis,
    StructuredBlockRecord,
};
use oximd_pdf::PageExtractSignals;

const GARBLED_TEXT_RATIO: f64 = 0.05;
const MIN_IMAGE_DIMENSION: i64 = 24;
const MAX_IMAGES_PER_PAGE: usize = 40;
const MAX_IMAGES_PER_DOCUMENT: usize = 2000;
const PREVIEW_PAGES: usize = 3;

const NATIVE_CAPABILITIES: [&str; 11] = [
    "native_text",
    "native_audit",
    "page_routing",
    "structured_json",
    "chunks_jsonl",
    "image_export",
    "encrypted_pdf",
    "fast_pdf_detection",
    "ocr_tesseract",
    "table_heuristics",
    "math_annotation",
];

pub fn inspect_path(
    input_path: &str,
    pdf_password: Option<&str>,
    sample_pages: usize,
) -> Result<DocumentInfo, Error> {
    let path = Path::new(input_path);
    let size_bytes = fs::metadata(path)
        .map_err(|err| Error::opening(path, err))?
        .len();
    let extension = path
        .extension()
        .map(|value| format!(".{}", value.to_string_lossy().to_ascii_lowercase()))
        .unwrap_or_default();
    let mut info = DocumentInfo {
        filename: path
            .file_name()
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_default(),
        path: absolute_display_path(path),
        size_bytes,
        size_mb: size_bytes as f64 / (1024.0 * 1024.0),
        extension,
        file_hash: file_hash_prefix_from_path(input_path)?,
        native_capabilities: NATIVE_CAPABILITIES
            .iter()
            .map(|name| name.to_string())
            .collect(),
        title: None,
        author: None,
        subject: None,
        creator: None,
        producer: None,
        keywords: None,
        format: None,
        encryption: None,
        creation_date: None,
        mod_date: None,
        analysis: None,
    };
    if info.extension == ".pdf" {
        let doc = oximd_pdf::open_document(input_path, pdf_password)?;
        fill_metadata(&mut info, &doc);
        let signals = oximd_pdf::probe_page_signals(input_path, pdf_password, sample_pages.max(1))?;
        info.analysis = Some(analyze(doc.get_pages().len(), &signals));
    }
    Ok(info)
}

fn analyze(page_count: usize, signals: &[PageExtractSignals]) -> PdfAnalysis {
    let chars: usize = signals.iter().map(|signal| signal.text_chars).sum();
    let is_scanned = oximd_pdf::sample_needs_ocr(signals);
    let has_encoding_issues = signals.iter().any(is_garbled);
    let mut risk_signals = Vec::new();
    if is_scanned {
        risk_signals.push("ocr_recommended".to_string());
    }
    if has_encoding_issues {
        risk_signals.push("encoding_suspect".to_string());
    }
    let confidence = match (is_scanned, has_encoding_issues) {
        (true, _) => 0.45,
        (false, true) => 0.62,
        (false, false) => 0.88,
    };
    PdfAnalysis {
        page_count,
        has_images: signals.iter().any(|signal| signal.image_op_count > 0),
        is_scanned,
        has_tables: false,
        has_encoding_issues,
        avg_chars_per_page: chars / signals.len().max(1),
        recommended_processing: if is_scanned { "ocr" } else { "native" }.to_string(),
        risk_signals,
        confidence,
        audit: None,
        page_routing: signals
            .iter()
            .enumerate()
            .map(|(index, signal)| page_routing(index + 1, signal))
            .collect(),
        error: None,
    }
}

fn is_garbled(signal: &PageExtractSignals) -> bool {
    signal.replacement_char_ratio() >= GARBLED_TEXT_RATIO
}

fn page_routing(page: usize, signal: &PageExtractSignals) -> PageRoutingProfileOut {
    let kind = if signal.likely_needs_ocr() {
        PageRoutingKindOut::ScannedPage
    } else if signal.image_op_count > 0 && signal.text_op_density() < 0.4 {
        PageRoutingKindOut::HybridPage
    } else {
        PageRoutingKindOut::NativeText
    };
    PageRoutingProfileOut {
        page,
        kind,
        garbled_text: is_garbled(signal),
        multi_column: false,
        table_heavy: false,
        code_heavy: false,
        likely_needs_ocr: signal.likely_needs_ocr(),
    }
}

fn fill_metadata(info: &mut DocumentInfo, doc: &Document) {
    info.format = Some(doc.version.clone());
    info.encryption = Some(
        if doc.is_encrypted() {
            "encrypted"
        } else {
            "none"
        }
        .to_string(),
    );
    let Some(dict) = doc
        .trailer
        .get(b"Info")
        .and_then(Object::as_reference)
        .and_then(|id| doc.get_dictionary(id))
        .ok()
    else {
        return;
    };
    info.title = info_value(dict, b"Title");
    info.author = info_value(dict, b"Author");
    info.subject = info_value(dict, b"Subject");
    info.creator = info_value(dict, b"Creator");
    info.producer = info_value(dict, b"Producer");
    info.keywords = info_value(dict, b"Keywords");
    info.creation_date = info_value(dict, b"CreationDate");
    info.mod_date = info_value(dict, b"ModDate");
}

fn info_value(dict: &Dictionary, key: &[u8]) -> Option<String> {
    let object = dict.get(key).ok()?;
    let text = match object {
        Object::String(..) => decode_text_string(object).ok()?,
        Object::Name(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        _ => return None,
    };
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

fn absolute_display_path(path: &Path) -> String {
    fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

pub fn needs_ocr_probe(
    input_pdf: &str,
    pdf_password: Option<&str>,
    pages_to_check: usize,
) -> Result<bool, Error> {
    let signals = oximd_pdf::probe_page_signals(input_pdf, pdf_password, pages_to_check)?;
    Ok(oximd_pdf::sample_needs_ocr(&signals))
}

pub fn render_pdf_pages_to_png_for_ocr(
    input_pdf: &str,
    pdf_password: Option<&str>,
    limit: usize,
    dpi: i32,
    tmpdir: &Path,
) -> Result<Vec<(usize, String)>, Error> {
    let pages: Vec<usize> = (0..limit).collect();
    oximd_pdf::render_pages_png(input_pdf, pdf_password, &pages, dpi, tmpdir)
}

pub fn render_pdf_selected_pages_to_png_for_ocr(
    input_pdf: &str,
    pdf_password: Option<&str>,
    page_indexes: &[usize],
    dpi: i32,
    tmpdir: &Path,
) -> Result<Vec<(usize, String)>, Error> {
    oximd_pdf::render_pages_png(input_pdf, pdf_password, page_indexes, dpi, tmpdir)
}

pub struct NativeDocument {
    pub pages: Vec<Vec<StructuredBlockRecord>>,
    pub page_signals: Vec<PageSignals>,
    pub outline: Vec<oximd_pdf::PdfOutlineEntry>,
    pub struct_tree_used: bool,
}

pub fn extract_native_document(
    input_pdf: &str,
    pdf_password: Option<&str>,
    limit: usize,
) -> Result<NativeDocument, Error> {
    let document = oximd_pdf::extract_document(input_pdf, pdf_password, limit)?;
    let (mut pages, page_signals): (Vec<_>, Vec<_>) = document
        .pages
        .into_iter()
        .map(|page| (page.blocks, page.signals))
        .unzip();
    for (page_index, page_tables) in oximd_pdf::extract_tables_from_pages(&pages) {
        if let Some(page) = pages.get_mut(page_index) {
            *page = oximd_pdf::apply_tables_to_page(page, &page_tables);
        }
    }
    Ok(NativeDocument {
        pages,
        page_signals,
        outline: document.outline,
        struct_tree_used: document.struct_tree_used,
    })
}

pub fn detect_math_signal(text: &str) -> bool {
    content_lines(text).any(line_looks_math_heavy)
}

pub fn detect_document_math_signal(text: &str) -> bool {
    let mut implicit_lines = 0usize;
    for line in content_lines(text) {
        if contains_explicit_math_markup(line) {
            return true;
        }
        if line_looks_math_heavy(line) {
            implicit_lines += 1;
        }
    }
    implicit_lines >= 2
}

fn content_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|line| !line.is_empty())
}

fn line_looks_math_heavy(line: &str) -> bool {
    if contains_explicit_math_markup(line) {
        return true;
    }
    let has_relation = line
        .chars()
        .any(|ch| matches!(ch, '=' | '<' | '>' | '≤' | '≥'));
    let has_power = line.contains('^') || line.contains("_{");
    let has_operator = line
        .chars()
        .any(|ch| matches!(ch, '=' | '<' | '>' | '^' | '_' | '±' | '×' | '÷'));
    line.chars().any(char::is_alphabetic) && (has_relation || has_power) && has_operator
}

fn contains_explicit_math_markup(text: &str) -> bool {
    [
        "$$", "\\(", "\\)", "\\[", "\\]", "\\int", "\\sum", "\\frac", "\\sqrt",
    ]
    .iter()
    .any(|marker| text.contains(marker))
}

pub fn detect_encoding_issues(text: &str) -> bool {
    let chars = text.chars().count();
    let replacement = text.chars().filter(|&ch| ch == '\u{fffd}').count();
    let control = text
        .chars()
        .filter(|&ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
        .count();
    (replacement >= 2 && replacement * 100 > chars) || (control >= 3 && control * 100 > chars * 3)
}

pub fn export_pdf_images(
    input_pdf: &str,
    pdf_password: Option<&str>,
    output_md: &str,
    preview_only: bool,
) -> Result<Vec<(usize, Vec<String>)>, Error> {
    let output_path = PathBuf::from(output_md);
    let stem = output_path
        .file_stem()
        .and_then(|value| value.to_str())
        .ok_or_else(|| Error::from("Invalid output markdown path.".to_string()))?;
    let assets_dir_name = format!("{stem}_assets");
    let assets_dir = output_path.with_file_name(&assets_dir_name);

    let doc = match oximd_pdf::open_document(input_pdf, pdf_password) {
        Ok(doc) => doc,
        Err(Error::PasswordRequired | Error::WrongPassword | Error::Damaged(_)) => {
            return Ok(Vec::new());
        }
        Err(err) => return Err(err),
    };
    fs::create_dir_all(&assets_dir)?;
    let pages = doc.get_pages();
    let limit = if preview_only {
        PREVIEW_PAGES
    } else {
        pages.len()
    };
    let mut mappings = Vec::new();
    let mut exported_total = 0usize;

    for (page_index, page_id) in pages.into_values().take(limit).enumerate() {
        let images = doc.get_page_images(page_id).unwrap_or_default();
        let content_images: Vec<_> = images
            .iter()
            .filter(|image| {
                image.width >= MIN_IMAGE_DIMENSION && image.height >= MIN_IMAGE_DIMENSION
            })
            .collect();
        if content_images.len() > MAX_IMAGES_PER_PAGE {
            continue;
        }
        let mut rels = Vec::new();
        for (image_index, image) in content_images.into_iter().enumerate() {
            if exported_total >= MAX_IMAGES_PER_DOCUMENT {
                break;
            }
            let Ok((extension, bytes)) = encode_page_image(&doc, image) else {
                continue;
            };
            let file_name = format!(
                "img_{:03}_{:02}.{extension}",
                page_index + 1,
                image_index + 1
            );
            fs::write(assets_dir.join(&file_name), bytes)?;
            rels.push(format!("{assets_dir_name}/{file_name}"));
            exported_total += 1;
        }
        if !rels.is_empty() {
            mappings.push((page_index, rels));
        }
        if exported_total >= MAX_IMAGES_PER_DOCUMENT {
            break;
        }
    }
    Ok(mappings)
}

fn encode_page_image(
    doc: &Document,
    image: &PdfImage<'_>,
) -> Result<(&'static str, Vec<u8>), String> {
    let filters = image.filters.as_deref().unwrap_or_default();
    for (filter, extension) in [("DCTDecode", "jpg"), ("JPXDecode", "jpx")] {
        if filters.last().is_some_and(|last| last == filter) {
            return Ok((
                extension,
                decode_stream_before(doc, image.id, Some(filter))?,
            ));
        }
    }
    let raw = decode_stream_before(doc, image.id, None)?;
    Ok(("png", encode_raw_image_to_png(image, &raw)?))
}

fn decode_stream_before(
    doc: &Document,
    image_id: ObjectId,
    terminal_filter: Option<&str>,
) -> Result<Vec<u8>, String> {
    let mut stream = doc
        .get_object(image_id)
        .and_then(Object::as_stream)
        .map_err(|err| err.to_string())?
        .clone();
    stream.dict.remove(b"Subtype");
    if let Some(filter) = terminal_filter {
        drop_last_filter(&mut stream.dict, filter);
    }
    if stream.dict.has(b"Filter") {
        stream.decompressed_content().map_err(|err| err.to_string())
    } else {
        Ok(stream.content)
    }
}

fn drop_last_filter(dict: &mut Dictionary, filter: &str) {
    let removed = match dict.get_mut(b"Filter") {
        Ok(Object::Name(name)) if name.as_slice() == filter.as_bytes() => true,
        Ok(Object::Array(items)) if matches!(items.last(), Some(Object::Name(name)) if name.as_slice() == filter.as_bytes()) =>
        {
            items.pop();
            items.is_empty()
        }
        _ => return,
    };
    if removed {
        dict.remove(b"Filter");
    }
    let params_emptied = match dict.get_mut(b"DecodeParms") {
        Ok(Object::Array(items)) => {
            items.pop();
            items.is_empty()
        }
        Ok(_) => true,
        Err(_) => false,
    };
    if params_emptied {
        dict.remove(b"DecodeParms");
    }
}

fn encode_raw_image_to_png(image: &PdfImage<'_>, raw: &[u8]) -> Result<Vec<u8>, String> {
    let width = u32::try_from(image.width).map_err(|err| err.to_string())?;
    let height = u32::try_from(image.height).map_err(|err| err.to_string())?;
    let bits = image.bits_per_component.unwrap_or(8);
    if bits != 8 {
        return Err(format!("unsupported BitsPerComponent {bits}"));
    }
    let (pixels, color_type) = match image.color_space.as_deref() {
        Some("DeviceGray") => (raw.to_vec(), ColorType::L8),
        Some("DeviceRGB") => (raw.to_vec(), ColorType::Rgb8),
        Some("DeviceCMYK") => (cmyk_to_rgb(raw), ColorType::Rgb8),
        other => return Err(format!("unsupported color space {other:?}")),
    };
    let expected = width as usize * height as usize * usize::from(color_type.channel_count());
    if pixels.len() != expected {
        return Err(format!(
            "image payload is {} bytes, expected {expected}",
            pixels.len()
        ));
    }
    let mut png = Cursor::new(Vec::new());
    write_buffer_with_format(
        &mut png,
        &pixels,
        width,
        height,
        color_type,
        ImageFormat::Png,
    )
    .map_err(|err| err.to_string())?;
    Ok(png.into_inner())
}

fn cmyk_to_rgb(raw: &[u8]) -> Vec<u8> {
    let mut rgb = Vec::with_capacity(raw.len() / 4 * 3);
    for &[c, m, y, k] in raw.as_chunks::<4>().0 {
        let ink = |value: u8| (255 - u16::from(value)) * (255 - u16::from(k));
        rgb.extend([c, m, y].map(|value| ((u32::from(ink(value)) + 127) / 255) as u8));
    }
    rgb
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn math_signal_needs_a_relation_or_markup_beside_letters() {
        assert!(detect_math_signal("Let x = y + 2"));
        assert!(detect_math_signal("\\frac{a}{b}"));
        assert!(!detect_math_signal("Plain prose without symbols."));
        assert!(!detect_math_signal("1 = 1"));
    }

    #[test]
    fn document_math_signal_wants_markup_or_two_formula_lines() {
        assert!(detect_document_math_signal("$$a+b$$"));
        assert!(!detect_document_math_signal("Only x = 1 here.\nAnd prose."));
        assert!(detect_document_math_signal("x = 1\ny < 2"));
    }

    #[test]
    fn encoding_issues_track_replacement_and_control_density() {
        assert!(detect_encoding_issues("ab\u{fffd}\u{fffd}cd"));
        assert!(!detect_encoding_issues(&format!(
            "{}\u{fffd}\u{fffd}",
            "a".repeat(500)
        )));
        assert!(detect_encoding_issues("a\u{1}b\u{2}c\u{3}"));
        assert!(!detect_encoding_issues("tabs\tand\nnewlines\r\n"));
    }

    #[test]
    fn cmyk_converts_by_subtracting_ink() {
        assert_eq!(cmyk_to_rgb(&[0, 0, 0, 0]), [255, 255, 255]);
        assert_eq!(cmyk_to_rgb(&[0, 0, 0, 255]), [0, 0, 0]);
        assert_eq!(cmyk_to_rgb(&[255, 0, 255, 0, 9]), [0, 255, 0]);
    }

    #[test]
    fn the_terminal_image_filter_is_stripped_with_its_parameters() {
        let mut dict = Dictionary::new();
        dict.set(
            "Filter",
            Object::Array(vec![
                Object::Name(b"FlateDecode".to_vec()),
                Object::Name(b"DCTDecode".to_vec()),
            ]),
        );
        dict.set(
            "DecodeParms",
            Object::Array(vec![Object::Null, Object::Null]),
        );
        drop_last_filter(&mut dict, "DCTDecode");
        assert_eq!(dict.get(b"Filter").unwrap().as_array().unwrap().len(), 1);
        assert_eq!(
            dict.get(b"DecodeParms").unwrap().as_array().unwrap().len(),
            1
        );

        let mut single = Dictionary::new();
        single.set("Filter", Object::Name(b"DCTDecode".to_vec()));
        single.set("DecodeParms", Object::Dictionary(Dictionary::new()));
        drop_last_filter(&mut single, "DCTDecode");
        assert!(!single.has(b"Filter") && !single.has(b"DecodeParms"));

        let mut other = Dictionary::new();
        other.set("Filter", Object::Name(b"FlateDecode".to_vec()));
        drop_last_filter(&mut other, "DCTDecode");
        assert!(other.has(b"Filter"));
    }
}
