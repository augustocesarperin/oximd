use oximd_core::Error;
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::path::PathBuf;

use image::{ColorType as RustColorType, ImageFormat as RustImageFormat, write_buffer_with_format};
use lopdf::{
    Document as LoDocument, Object as LoObject, decode_text_string as lopdf_decode_text_string,
};
use oximd_cache::file_hash_prefix_from_path;
use oximd_core::{
    DocumentInfo, PageRoutingKindOut, PageRoutingProfileOut, PdfAnalysis, StructuredBlockInput,
};

mod detector;

pub use detector::{
    FastPdfDetection, FastPdfDetectionConfig, FastPdfKind, FastPdfPageSignal, FastPdfScanStrategy,
    detect_pdf_kind, detect_pdf_kind_from_document,
};

#[derive(Debug, Clone, Default)]
struct PdfMetadataNative {
    title: Option<String>,
    author: Option<String>,
    subject: Option<String>,
    creator: Option<String>,
    producer: Option<String>,
    keywords: Option<String>,
    format: Option<String>,
    encryption: Option<String>,
    creation_date: Option<String>,
    mod_date: Option<String>,
}

fn analyze_pdf_complexity_native(
    input_pdf: &str,
    pdf_password: Option<&str>,
    sample_pages: usize,
) -> Result<PdfAnalysis, Error> {
    let doc = oximd_pdf::load_document_repairing(input_pdf)?;
    let page_count = doc.get_pages().len();
    let signals = oximd_pdf::probe_page_signals(input_pdf, pdf_password, sample_pages.max(1))?;
    let chars: usize = signals.iter().map(|s| s.text_chars).sum();
    let avg = if signals.is_empty() {
        0
    } else {
        chars / signals.len()
    };
    let has_images = signals.iter().any(|s| s.image_op_count > 0);
    let is_scanned = oximd_pdf::sample_needs_ocr(&signals);
    let has_encoding_issues = signals.iter().any(|s| s.replacement_char_ratio() >= 0.05);
    let mut risk_signals = Vec::new();
    if is_scanned {
        risk_signals.push("ocr_recommended".to_string());
    }
    if has_encoding_issues {
        risk_signals.push("encoding_suspect".to_string());
    }
    let confidence = if is_scanned {
        0.45
    } else if has_encoding_issues {
        0.62
    } else {
        0.88
    };
    let recommended = if is_scanned {
        "ocr".to_string()
    } else {
        "native".to_string()
    };
    let page_routing = signals
        .iter()
        .enumerate()
        .map(|(idx, s)| PageRoutingProfileOut {
            page: idx + 1,
            kind: if s.likely_needs_ocr() {
                PageRoutingKindOut::ScannedPage
            } else if s.image_op_count > 0 && s.text_op_density() < 0.4 {
                PageRoutingKindOut::HybridPage
            } else {
                PageRoutingKindOut::NativeText
            },
            garbled_text: s.replacement_char_ratio() >= 0.05,
            multi_column: false,
            table_heavy: false,
            code_heavy: false,
            likely_needs_ocr: s.likely_needs_ocr(),
        })
        .collect();
    Ok(PdfAnalysis {
        page_count,
        has_images,
        is_scanned,
        has_tables: false,
        has_encoding_issues,
        avg_chars_per_page: avg,
        recommended_processing: recommended,
        risk_signals,
        confidence,
        audit: None,
        page_routing,
        error: None,
    })
}

pub fn inspect_path(
    input_path: &str,
    pdf_password: Option<&str>,
    sample_pages: usize,
) -> Result<DocumentInfo, Error> {
    inspect_path_impl(input_path, pdf_password, sample_pages)
}

fn inspect_path_impl(
    input_path: &str,
    pdf_password: Option<&str>,
    sample_pages: usize,
) -> Result<DocumentInfo, Error> {
    let path = PathBuf::from(input_path);
    let metadata = fs::metadata(&path).map_err(|err| Error::opening(&path, err))?;
    let filename = path
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    let extension = path
        .extension()
        .map(|value| format!(".{}", value.to_string_lossy().to_ascii_lowercase()))
        .unwrap_or_default();

    let mut info = DocumentInfo {
        filename,
        path: absolute_display_path(input_path),
        size_bytes: metadata.len(),
        size_mb: (metadata.len() as f64) / (1024.0 * 1024.0),
        extension: extension.clone(),
        file_hash: file_hash_prefix_from_path(input_path)?,
        native_capabilities: native_capabilities(),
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

    if extension == ".pdf" {
        if let Ok(pdf_metadata) = read_pdf_metadata(input_path, pdf_password) {
            info.title = pdf_metadata.title;
            info.author = pdf_metadata.author;
            info.subject = pdf_metadata.subject;
            info.creator = pdf_metadata.creator;
            info.producer = pdf_metadata.producer;
            info.keywords = pdf_metadata.keywords;
            info.format = pdf_metadata.format;
            info.encryption = pdf_metadata.encryption;
            info.creation_date = pdf_metadata.creation_date;
            info.mod_date = pdf_metadata.mod_date;
        }

        info.analysis = Some(analyze_pdf_complexity(
            input_path,
            pdf_password,
            sample_pages,
        )?);
    }

    Ok(info)
}

pub fn analyze_pdf_complexity(
    input_pdf: &str,
    pdf_password: Option<&str>,
    sample_pages: usize,
) -> Result<PdfAnalysis, Error> {
    analyze_pdf_complexity_native(input_pdf, pdf_password, sample_pages)
}

pub fn needs_ocr_probe(
    input_pdf: &str,
    pdf_password: Option<&str>,
    pages_to_check: usize,
) -> Result<bool, Error> {
    let signals = oximd_pdf::probe_page_signals(input_pdf, pdf_password, pages_to_check)?;
    Ok(oximd_pdf::sample_needs_ocr(&signals))
}

pub fn prepare_ocr_input(
    input_pdf: &str,
    pdf_password: Option<&str>,
    tmpdir: &Path,
) -> Result<String, Error> {
    let _ = pdf_password;
    oximd_pdf::prepare_ocr_input_copy(input_pdf, tmpdir)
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
    pub pages: Vec<Vec<StructuredBlockInput>>,
    pub page_signals: Vec<oximd_core::PageSignals>,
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

fn native_capabilities() -> Vec<String> {
    vec![
        "native_text".to_string(),
        "native_audit".to_string(),
        "page_routing".to_string(),
        "structured_json".to_string(),
        "chunks_jsonl".to_string(),
        "image_export".to_string(),
        "encrypted_pdf".to_string(),
        "fast_pdf_detection".to_string(),
        "ocr_tesseract".to_string(),
        "table_heuristics".to_string(),
        "math_annotation".to_string(),
    ]
}

pub fn detect_math_signal(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let math_like_lines = trimmed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|line| line_looks_math_heavy(line))
        .count();
    math_like_lines >= 1
}

pub fn detect_document_math_signal(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }

    let mut explicit_lines = 0usize;
    let mut implicit_lines = 0usize;
    for line in trimmed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        if contains_explicit_math_markup(line) {
            explicit_lines += 1;
        } else if line_looks_math_heavy(line) {
            implicit_lines += 1;
        }
    }

    explicit_lines >= 1 || implicit_lines >= 2
}

fn line_looks_math_heavy(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    if contains_explicit_math_markup(trimmed) {
        return true;
    }

    let letters = trimmed.chars().filter(|ch| ch.is_alphabetic()).count();
    if letters == 0 {
        return false;
    }

    let has_relation = trimmed
        .chars()
        .any(|ch| matches!(ch, '=' | '<' | '>' | '≤' | '≥'));
    let has_power = trimmed.contains('^') || trimmed.contains("_{") || trimmed.contains("^{");
    let operator_count = trimmed
        .chars()
        .filter(|ch| matches!(ch, '=' | '<' | '>' | '^' | '_' | '±' | '×' | '÷'))
        .count();

    (has_relation || has_power) && operator_count >= 1
}

fn contains_explicit_math_markup(text: &str) -> bool {
    text.contains("$$")
        || text.contains("\\(")
        || text.contains("\\)")
        || text.contains("\\[")
        || text.contains("\\]")
        || text.contains("\\int")
        || text.contains("\\sum")
        || text.contains("\\frac")
        || text.contains("\\sqrt")
}

pub fn export_pdf_images(
    input_pdf: &str,
    pdf_password: Option<&str>,
    output_md: &str,
    preview_only: bool,
) -> Result<Vec<(usize, Vec<String>)>, Error> {
    export_pdf_images_impl(input_pdf, pdf_password, output_md, preview_only)
}

pub fn extract_tables_from_path(
    _input_pdf: &str,
    _pdf_password: Option<&str>,
    _page_indices: &[usize],
) -> Result<Vec<(usize, Vec<()>)>, Error> {
    Ok(Vec::new())
}

fn export_pdf_images_impl(
    input_pdf: &str,
    pdf_password: Option<&str>,
    output_md: &str,
    preview_only: bool,
) -> Result<Vec<(usize, Vec<String>)>, Error> {
    let output_path = PathBuf::from(output_md);
    let stem = output_path
        .file_stem()
        .and_then(|value| value.to_str())
        .ok_or_else(|| "Invalid output markdown path.".to_string())?;
    let assets_dir = output_path.with_file_name(format!("{stem}_assets"));
    fs::create_dir_all(&assets_dir)?;
    let assets_dir_name = assets_dir
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| "Invalid assets directory path.".to_string())?
        .to_string();

    let doc = match load_lopdf_document(input_pdf, pdf_password) {
        Ok(doc) => doc,
        Err(Error::PasswordRequired | Error::WrongPassword | Error::Damaged(_)) => {
            return Ok(Vec::new());
        }
        Err(err) => return Err(err),
    };
    let pages = doc.get_pages();
    let total = pages.len();
    let limit = if preview_only { total.min(3) } else { total };
    let mut mappings = Vec::new();

    const MIN_IMAGE_DIMENSION: i64 = 24;
    const MAX_IMAGES_PER_PAGE: usize = 40;
    const MAX_IMAGES_PER_DOCUMENT: usize = 2000;
    let mut exported_total = 0usize;

    for (page_index, (_, page_id)) in pages.into_iter().take(limit).enumerate() {
        if exported_total >= MAX_IMAGES_PER_DOCUMENT {
            break;
        }
        let mut rels = Vec::new();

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
        for (image_index, image) in content_images.into_iter().enumerate() {
            if exported_total >= MAX_IMAGES_PER_DOCUMENT {
                break;
            }
            let Ok((extension, bytes)) = decode_lopdf_page_image(&doc, image) else {
                continue;
            };
            let file_name = format!(
                "img_{:03}_{:02}.{extension}",
                page_index + 1,
                image_index + 1
            );
            let output_file = assets_dir.join(&file_name);
            fs::write(&output_file, bytes)?;
            rels.push(format!("{assets_dir_name}/{file_name}"));
            exported_total += 1;
        }

        if !rels.is_empty() {
            mappings.push((page_index, rels));
        }
    }

    Ok(mappings)
}

fn decode_lopdf_page_image(
    doc: &LoDocument,
    image: &lopdf::xobject::PdfImage<'_>,
) -> Result<(String, Vec<u8>), Error> {
    let filters = image.filters.as_deref().unwrap_or(&[]);
    if has_terminal_filter(filters, "DCTDecode") {
        let bytes = decode_image_stream_except_terminal_filter(doc, image.id, "DCTDecode")?;
        return Ok(("jpg".to_string(), bytes));
    }
    if has_terminal_filter(filters, "JPXDecode") {
        let bytes = decode_image_stream_except_terminal_filter(doc, image.id, "JPXDecode")?;
        return Ok(("jpx".to_string(), bytes));
    }

    let raw = decode_image_stream_except_terminal_filter(doc, image.id, "")?;
    let png = encode_raw_image_to_png(image, raw.as_slice())?;
    Ok(("png".to_string(), png))
}

fn has_terminal_filter(filters: &[String], expected: &str) -> bool {
    filters
        .last()
        .map(|value| value == expected)
        .unwrap_or(false)
}

fn decode_image_stream_except_terminal_filter(
    doc: &LoDocument,
    image_id: lopdf::ObjectId,
    terminal_filter: &str,
) -> Result<Vec<u8>, String> {
    let stream = doc
        .get_object(image_id)
        .map_err(|err| err.to_string())?
        .as_stream()
        .map_err(|err| err.to_string())?;
    let mut stream = stream.clone();
    stream.dict.remove(b"Subtype");

    if !terminal_filter.is_empty() {
        strip_terminal_filter(stream.dict.get_mut(b"Filter").ok(), terminal_filter)?;
        strip_terminal_filter_params(stream.dict.get_mut(b"DecodeParms").ok())?;
        if matches!(stream.dict.get(b"Filter"), Ok(LoObject::Null)) {
            stream.dict.remove(b"Filter");
        }
        if matches!(stream.dict.get(b"DecodeParms"), Ok(LoObject::Null)) {
            stream.dict.remove(b"DecodeParms");
        }
    }

    if stream.dict.has(b"Filter") {
        stream.decompressed_content().map_err(|err| err.to_string())
    } else {
        Ok(stream.content.clone())
    }
}

fn strip_terminal_filter(
    value: Option<&mut LoObject>,
    terminal_filter: &str,
) -> Result<(), String> {
    let Some(value) = value else {
        return Ok(());
    };
    match value {
        LoObject::Name(name) if name.as_slice() == terminal_filter.as_bytes() => {
            *value = LoObject::Null;
        }
        LoObject::Array(items) => {
            if matches!(
                items.last(),
                Some(LoObject::Name(name)) if name.as_slice() == terminal_filter.as_bytes()
            ) {
                items.pop();
                if items.is_empty() {
                    *value = LoObject::Null;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn strip_terminal_filter_params(value: Option<&mut LoObject>) -> Result<(), String> {
    let Some(value) = value else {
        return Ok(());
    };
    match value {
        LoObject::Array(items) => {
            items.pop();
            if items.is_empty() {
                *value = LoObject::Null;
            }
        }
        _ => {
            *value = LoObject::Null;
        }
    }
    Ok(())
}

fn encode_raw_image_to_png(
    image: &lopdf::xobject::PdfImage<'_>,
    raw: &[u8],
) -> Result<Vec<u8>, String> {
    let width = u32::try_from(image.width).map_err(|err| err.to_string())?;
    let height = u32::try_from(image.height).map_err(|err| err.to_string())?;
    let bits = image.bits_per_component.unwrap_or(8);
    if bits != 8 {
        return Err(format!("Unsupported image BitsPerComponent: {bits}"));
    }

    let (pixels, color_type) = match image.color_space.as_deref() {
        Some("DeviceGray") => (raw.to_vec(), RustColorType::L8),
        Some("DeviceRGB") => (raw.to_vec(), RustColorType::Rgb8),
        Some("DeviceCMYK") => (convert_cmyk8_to_rgb8(raw), RustColorType::Rgb8),
        other => {
            return Err(format!(
                "Unsupported image color space for Rust export: {:?}",
                other
            ));
        }
    };

    let expected = expected_buffer_len(width, height, color_type);
    if pixels.len() != expected {
        return Err(format!(
            "Unexpected image payload size: got {}, expected {}",
            pixels.len(),
            expected
        ));
    }

    let mut png = Cursor::new(Vec::new());
    write_buffer_with_format(
        &mut png,
        pixels.as_slice(),
        width,
        height,
        color_type,
        RustImageFormat::Png,
    )
    .map_err(|err| err.to_string())?;
    Ok(png.into_inner())
}

fn expected_buffer_len(width: u32, height: u32, color_type: RustColorType) -> usize {
    let channels = match color_type {
        RustColorType::L8 => 1usize,
        RustColorType::Rgb8 => 3usize,
        _ => 0usize,
    };
    width as usize * height as usize * channels
}

fn convert_cmyk8_to_rgb8(raw: &[u8]) -> Vec<u8> {
    let mut rgb = Vec::with_capacity(raw.len() / 4 * 3);
    for chunk in raw.as_chunks::<4>().0 {
        let c = chunk[0] as f32 / 255.0;
        let m = chunk[1] as f32 / 255.0;
        let y = chunk[2] as f32 / 255.0;
        let k = chunk[3] as f32 / 255.0;
        let r = ((1.0 - c) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8;
        let g = ((1.0 - m) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8;
        let b = ((1.0 - y) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8;
        rgb.extend_from_slice(&[r, g, b]);
    }
    rgb
}

fn read_pdf_metadata(
    input_pdf: &str,
    pdf_password: Option<&str>,
) -> Result<PdfMetadataNative, Error> {
    read_pdf_metadata_rust(input_pdf, pdf_password)
}

fn load_lopdf_document(input_pdf: &str, pdf_password: Option<&str>) -> Result<LoDocument, Error> {
    oximd_pdf::open_document(input_pdf, pdf_password)
}

fn count_lopdf_page_images(doc: &LoDocument, page_id: lopdf::ObjectId) -> usize {
    doc.get_page_images(page_id)
        .map(|images| images.len())
        .unwrap_or_default()
}

fn read_pdf_metadata_rust(
    input_pdf: &str,
    pdf_password: Option<&str>,
) -> Result<PdfMetadataNative, Error> {
    let doc = load_lopdf_document(input_pdf, pdf_password)?;
    let info_dict = doc
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|object| object.as_reference().ok())
        .and_then(|object_id| doc.get_dictionary(object_id).ok());

    Ok(PdfMetadataNative {
        title: info_dict.and_then(|dict| decode_lopdf_info_value(dict.get(b"Title").ok())),
        author: info_dict.and_then(|dict| decode_lopdf_info_value(dict.get(b"Author").ok())),
        subject: info_dict.and_then(|dict| decode_lopdf_info_value(dict.get(b"Subject").ok())),
        creator: info_dict.and_then(|dict| decode_lopdf_info_value(dict.get(b"Creator").ok())),
        producer: info_dict.and_then(|dict| decode_lopdf_info_value(dict.get(b"Producer").ok())),
        keywords: info_dict.and_then(|dict| decode_lopdf_info_value(dict.get(b"Keywords").ok())),
        format: Some(doc.version.clone()),
        encryption: if doc.is_encrypted() {
            Some("encrypted".to_string())
        } else {
            Some("none".to_string())
        },
        creation_date: info_dict
            .and_then(|dict| decode_lopdf_info_value(dict.get(b"CreationDate").ok())),
        mod_date: info_dict.and_then(|dict| decode_lopdf_info_value(dict.get(b"ModDate").ok())),
    })
}

fn decode_lopdf_info_value(value: Option<&LoObject>) -> Option<String> {
    let object = value?;
    let decoded = match object {
        LoObject::String(_, _) => lopdf_decode_text_string(object).ok(),
        LoObject::Name(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        _ => object.as_string().ok().map(|value| value.into_owned()),
    }?;
    normalize_metadata_value(decoded)
}

fn normalize_metadata_value(value: String) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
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

fn absolute_display_path(path: &str) -> String {
    let input = PathBuf::from(path);
    if let Ok(canonical) = fs::canonicalize(&input) {
        return canonical.to_string_lossy().into_owned();
    }
    input.to_string_lossy().into_owned()
}
