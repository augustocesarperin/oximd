use std::fs;
use std::path::PathBuf;

use mupdf::document::MetadataName;
use mupdf::text_page::TextBlockType;
use mupdf::{Document, ImageFormat, TextPageFlags};
use oximd_cache::file_hash_prefix_from_path;
use oximd_core::{DocumentInfo, PdfAnalysis};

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

pub fn inspect_path(
    input_path: &str,
    pdf_password: Option<&str>,
    sample_pages: usize,
) -> Result<DocumentInfo, String> {
    let path = PathBuf::from(input_path);
    let metadata = fs::metadata(&path).map_err(|err| err.to_string())?;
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
) -> Result<PdfAnalysis, String> {
    let doc = open_document_with_password(input_pdf, pdf_password)?;
    let page_count = usize::try_from(doc.page_count().map_err(|err| err.to_string())?)
        .map_err(|err| err.to_string())?;
    if page_count == 0 {
        return Ok(PdfAnalysis {
            page_count: 0,
            has_images: false,
            is_scanned: false,
            has_tables: false,
            has_encoding_issues: false,
            avg_chars_per_page: 0,
            recommended_processing: "manual_review".to_string(),
            risk_signals: vec!["empty_document".to_string()],
            confidence: 0.25,
            audit: None,
            error: None,
        });
    }

    let sample_pages = sample_pages.min(page_count).max(1);
    let mut total_text_chars = 0usize;
    let mut total_images = 0usize;
    let mut table_cluster_pages = 0usize;
    let mut compact_grid_pages = 0usize;
    let mut vector_only_cluster_pages = 0usize;
    let mut sample_text = String::new();

    for page_index in 0..sample_pages {
        let page = doc
            .load_page(i32::try_from(page_index).map_err(|err| err.to_string())?)
            .map_err(|err| err.to_string())?;
        let text_page = page
            .to_text_page(
                TextPageFlags::PRESERVE_IMAGES
                    | TextPageFlags::COLLECT_VECTORS
                    | TextPageFlags::TABLE_HUNT,
            )
            .map_err(|err| err.to_string())?;
        let text = text_page.to_text().map_err(|err| err.to_string())?;
        sample_text.push_str(&text);
        total_text_chars += text.len();

        let mut image_blocks = 0usize;
        let mut vector_blocks = 0usize;
        let mut grid_blocks = 0usize;
        let mut text_blocks = 0usize;

        for block in text_page.blocks() {
            match block.r#type() {
                TextBlockType::Image => image_blocks += 1,
                TextBlockType::Vector => vector_blocks += 1,
                TextBlockType::Grid => grid_blocks += 1,
                TextBlockType::Text => text_blocks += 1,
                _ => {}
            }
        }

        total_images += image_blocks;

        if grid_blocks >= 1 || vector_blocks >= 12 || (vector_blocks >= 6 && text_blocks >= 12) {
            table_cluster_pages += 1;
            if grid_blocks == 0 {
                vector_only_cluster_pages += 1;
            }
        }

        if page_count <= 3
            && (grid_blocks >= 1 || vector_blocks >= 4)
            && text_blocks >= 2
            && image_blocks == 0
            && text.len() < 200
        {
            compact_grid_pages += 1;
        }
    }

    let encoding_issues = detect_encoding_issues(&sample_text);
    let math_signal = detect_document_math_signal(&sample_text);
    let avg_chars_per_page = total_text_chars / sample_pages.max(1);
    let avg_images_per_page = total_images as f64 / sample_pages.max(1) as f64;
    let is_scanned = avg_chars_per_page < 100 && avg_images_per_page > 0.0;
    let has_tables = table_cluster_pages >= 1 || compact_grid_pages >= 1;
    let has_images = total_images > 0;
    let strong_table_signal = strong_table_signal(
        table_cluster_pages,
        compact_grid_pages,
        vector_only_cluster_pages,
        page_count,
        math_signal,
    );
    let risk_signals = build_risk_signals(
        is_scanned,
        has_images,
        strong_table_signal,
        encoding_issues,
        math_signal,
        avg_chars_per_page,
    );
    let recommended_processing = recommended_processing(
        is_scanned,
        encoding_issues,
        strong_table_signal,
        math_signal,
    );

    Ok(PdfAnalysis {
        page_count,
        has_images,
        is_scanned,
        has_tables,
        has_encoding_issues: encoding_issues,
        avg_chars_per_page,
        recommended_processing,
        risk_signals,
        confidence: estimate_analysis_confidence(
            is_scanned,
            has_tables,
            encoding_issues,
            avg_chars_per_page,
        ),
        audit: None,
        error: None,
    })
}

fn native_capabilities() -> Vec<String> {
    vec![
        "native_text".to_string(),
        "native_audit".to_string(),
        "structured_json".to_string(),
        "chunks_jsonl".to_string(),
        "image_export".to_string(),
        "encrypted_pdf".to_string(),
        "ocr_tesseract".to_string(),
        "ocr_ocrmypdf".to_string(),
        "table_heuristics".to_string(),
        "math_annotation".to_string(),
    ]
}

fn recommended_processing(
    is_scanned: bool,
    encoding_issues: bool,
    strong_table_signal: bool,
    math_signal: bool,
) -> String {
    if is_scanned {
        "native_ocr".to_string()
    } else if encoding_issues || strong_table_signal || math_signal {
        "manual_review".to_string()
    } else {
        "native_text".to_string()
    }
}

fn strong_table_signal(
    table_cluster_pages: usize,
    compact_grid_pages: usize,
    vector_only_cluster_pages: usize,
    page_count: usize,
    math_signal: bool,
) -> bool {
    if compact_grid_pages >= 1 {
        return true;
    }
    if table_cluster_pages == 0 {
        return false;
    }
    if math_signal
        && vector_only_cluster_pages == table_cluster_pages
        && compact_grid_pages == 0
        && page_count <= 5
    {
        return false;
    }
    table_cluster_pages >= 2 || (table_cluster_pages >= 1 && page_count <= 5)
}

fn build_risk_signals(
    is_scanned: bool,
    has_images: bool,
    strong_table_signal: bool,
    encoding_issues: bool,
    math_signal: bool,
    avg_chars_per_page: usize,
) -> Vec<String> {
    let mut signals = Vec::new();
    if is_scanned {
        signals.push("ocr_needed".to_string());
    }
    if strong_table_signal {
        signals.push("table_layout".to_string());
    }
    if encoding_issues {
        signals.push("encoding_loss".to_string());
    }
    if has_images {
        signals.push("embedded_images".to_string());
    }
    if math_signal {
        signals.push("math_notation".to_string());
    }
    if avg_chars_per_page < 120 {
        signals.push("sparse_text".to_string());
    }
    signals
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

    (has_relation && operator_count >= 1) || (has_power && operator_count >= 1)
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

pub fn open_document_with_password(
    input_pdf: &str,
    pdf_password: Option<&str>,
) -> Result<Document, String> {
    let mut doc = Document::open(input_pdf).map_err(|err| err.to_string())?;
    let needs_password = doc.needs_password().map_err(|err| err.to_string())?;
    if needs_password {
        let Some(password) = pdf_password else {
            return Err("Password required to open this PDF.".to_string());
        };
        let authenticated = doc.authenticate(password).map_err(|err| err.to_string())?;
        if !authenticated {
            return Err("Incorrect PDF password or cannot decrypt.".to_string());
        }
    }
    Ok(doc)
}

pub fn open_document_with_password_with_status(
    input_pdf: &str,
    pdf_password: Option<&str>,
) -> Result<(Document, bool), String> {
    let mut doc = Document::open(input_pdf).map_err(|err| err.to_string())?;
    let needs_password = doc.needs_password().map_err(|err| err.to_string())?;
    if needs_password {
        let Some(password) = pdf_password else {
            return Err("Password required to open this PDF.".to_string());
        };
        let authenticated = doc.authenticate(password).map_err(|err| err.to_string())?;
        if !authenticated {
            return Err("Incorrect PDF password or cannot decrypt.".to_string());
        }
    }
    Ok((doc, needs_password))
}

pub fn export_pdf_images(
    input_pdf: &str,
    pdf_password: Option<&str>,
    output_md: &str,
    preview_only: bool,
) -> Result<Vec<(usize, Vec<String>)>, String> {
    let output_path = PathBuf::from(output_md);
    let stem = output_path
        .file_stem()
        .and_then(|value| value.to_str())
        .ok_or_else(|| "Invalid output markdown path.".to_string())?;
    let assets_dir = output_path.with_file_name(format!("{stem}_assets"));
    fs::create_dir_all(&assets_dir).map_err(|err| err.to_string())?;
    let assets_dir_name = assets_dir
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| "Invalid assets directory path.".to_string())?
        .to_string();

    let doc = open_document_with_password(input_pdf, pdf_password)?;
    let total = usize::try_from(doc.page_count().map_err(|err| err.to_string())?)
        .map_err(|err| err.to_string())?;
    let limit = if preview_only { total.min(3) } else { total };
    let mut mappings = Vec::new();

    for page_index in 0..limit {
        let page = doc
            .load_page(i32::try_from(page_index).map_err(|err| err.to_string())?)
            .map_err(|err| err.to_string())?;
        let text_page = page
            .to_text_page(TextPageFlags::PRESERVE_IMAGES)
            .map_err(|err| err.to_string())?;
        let mut rels = Vec::new();

        for (image_index, block) in text_page
            .blocks()
            .filter(|block| block.r#type() == TextBlockType::Image)
            .enumerate()
        {
            let Some(image) = block.image() else {
                continue;
            };
            let pixmap = image.to_pixmap().map_err(|err| err.to_string())?;
            let file_name = format!("img_{:03}_{:02}.png", page_index + 1, image_index + 1);
            let output_file = assets_dir.join(&file_name);
            let mut bytes = Vec::new();
            pixmap
                .write_to(&mut bytes, ImageFormat::PNG)
                .map_err(|err| err.to_string())?;
            fs::write(&output_file, bytes).map_err(|err| err.to_string())?;
            rels.push(format!("{assets_dir_name}/{file_name}"));
        }

        if !rels.is_empty() {
            mappings.push((page_index, rels));
        }
    }

    Ok(mappings)
}

fn read_pdf_metadata(
    input_pdf: &str,
    pdf_password: Option<&str>,
) -> Result<PdfMetadataNative, String> {
    let doc = open_document_with_password(input_pdf, pdf_password)?;
    Ok(PdfMetadataNative {
        title: normalize_metadata_value(
            doc.metadata(MetadataName::Title)
                .map_err(|err| err.to_string())?,
        ),
        author: normalize_metadata_value(
            doc.metadata(MetadataName::Author)
                .map_err(|err| err.to_string())?,
        ),
        subject: normalize_metadata_value(
            doc.metadata(MetadataName::Subject)
                .map_err(|err| err.to_string())?,
        ),
        creator: normalize_metadata_value(
            doc.metadata(MetadataName::Creator)
                .map_err(|err| err.to_string())?,
        ),
        producer: normalize_metadata_value(
            doc.metadata(MetadataName::Producer)
                .map_err(|err| err.to_string())?,
        ),
        keywords: normalize_metadata_value(
            doc.metadata(MetadataName::Keywords)
                .map_err(|err| err.to_string())?,
        ),
        format: normalize_metadata_value(
            doc.metadata(MetadataName::Format)
                .map_err(|err| err.to_string())?,
        ),
        encryption: normalize_metadata_value(
            doc.metadata(MetadataName::Encryption)
                .map_err(|err| err.to_string())?,
        ),
        creation_date: normalize_metadata_value(
            doc.metadata(MetadataName::CreationDate)
                .map_err(|err| err.to_string())?,
        ),
        mod_date: normalize_metadata_value(
            doc.metadata(MetadataName::ModDate)
                .map_err(|err| err.to_string())?,
        ),
    })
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
    if text.is_empty() {
        return false;
    }

    let replacement_count = text.matches('\u{fffd}').count();
    if replacement_count as f64 > (text.chars().count() as f64 * 0.01) {
        return true;
    }

    let non_printable = text
        .chars()
        .filter(|ch| !ch.is_control() && !ch.is_whitespace())
        .count();
    let control_like = text
        .chars()
        .filter(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
        .count();
    if control_like as f64 > ((text.chars().count().max(1)) as f64 * 0.05) {
        return true;
    }

    control_like > non_printable && control_like > 8
}

fn estimate_analysis_confidence(
    is_scanned: bool,
    has_tables: bool,
    has_encoding_issues: bool,
    avg_chars_per_page: usize,
) -> f64 {
    let mut confidence = 0.92_f64;
    if is_scanned {
        confidence -= 0.30;
    }
    if has_tables {
        confidence -= 0.14;
    }
    if has_encoding_issues {
        confidence -= 0.22;
    }
    if avg_chars_per_page < 60 {
        confidence -= 0.12;
    }
    confidence.clamp(0.05, 0.99)
}

fn absolute_display_path(path: &str) -> String {
    let input = PathBuf::from(path);
    if let Ok(canonical) = fs::canonicalize(&input) {
        return canonical.to_string_lossy().into_owned();
    }
    input.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recommended_processing_prefers_ocr_and_manual_review_states() {
        assert_eq!(
            recommended_processing(true, false, false, false),
            "native_ocr"
        );
        assert_eq!(
            recommended_processing(false, true, false, false),
            "manual_review"
        );
        assert_eq!(
            recommended_processing(false, false, true, false),
            "manual_review"
        );
        assert_eq!(
            recommended_processing(false, false, false, true),
            "manual_review"
        );
        assert_eq!(
            recommended_processing(false, false, false, false),
            "native_text"
        );
    }

    #[test]
    fn strong_table_signal_ignores_vector_only_math_pages() {
        assert!(!strong_table_signal(1, 0, 1, 1, true));
        assert!(strong_table_signal(1, 0, 1, 1, false));
        assert!(strong_table_signal(1, 1, 1, 1, true));
        assert!(!strong_table_signal(2, 0, 2, 4, true));
        assert!(strong_table_signal(2, 0, 1, 4, true));
    }

    #[test]
    fn risk_signals_include_math_when_notation_is_dense() {
        assert!(detect_math_signal("$$\\int_0^1 x^2 dx = 1/3$$"));
        let signals = build_risk_signals(false, false, false, false, true, 240);
        assert!(signals.iter().any(|signal| signal == "math_notation"));
    }

    #[test]
    fn absolute_display_path_keeps_filename() {
        let shown = absolute_display_path("example.pdf");
        assert!(shown.ends_with("example.pdf"));
    }

    #[test]
    fn encoding_issue_detector_catches_replacements() {
        assert!(detect_encoding_issues("abc\u{fffd}\u{fffd}"));
    }

    #[test]
    fn detect_math_signal_ignores_numeric_table_rows() {
        assert!(!detect_math_signal(
            "Quarter  Revenue  Margin  Notes\nQ1-2025 1200.50 0.41 baseline"
        ));
        assert!(!detect_math_signal("North 1200.5 +18.2 0.412 stable"));
    }

    #[test]
    fn detect_math_signal_ignores_marker_tokens_with_underscores() {
        assert!(!detect_math_signal(
            "LEFT_A RIGHT_A LEFT_B RIGHT_B OUTRO_MARKER"
        ));
    }

    #[test]
    fn detect_document_math_signal_requires_corroboration_for_implicit_math() {
        assert!(!detect_document_math_signal("Y = µ(X, z) + ϵ"));
        assert!(!detect_document_math_signal(
            "North 1200.5 +18.2 0.412 stable"
        ));
        assert!(detect_document_math_signal(
            "Y = µ(X, z) + ϵ\nEz∼Q [log P(Yi|z, Xi)] = Ez∼Q [log P(z|Yi, Xi)]"
        ));
        assert!(detect_document_math_signal("$$\\int_0^1 x^2 dx = 1/3$$"));
    }
}
