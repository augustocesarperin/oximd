mod page_images;
mod palette;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::{ColorType, ImageFormat, write_buffer_with_format};
use lopdf::{Dictionary, Document, Object, ObjectId, decode_text_string};
use oximd_cache::file_hash_prefix_from_path;
use oximd_core::{
    Bbox, DocumentInfo, Error, PageRoutingKindOut, PageRoutingProfileOut, PageSignals, PdfAnalysis,
    StructuredBlockRecord,
};
use oximd_pdf::PageExtractSignals;

pub use page_images::{PageImage, PageImages};

const GARBLED_TEXT_RATIO: f64 = 0.05;
const MIN_IMAGE_DIMENSION: i64 = 24;
pub const MAX_IMAGES_PER_PAGE: usize = 40;
const MAX_IMAGES_PER_DOCUMENT: usize = 2000;
const DECORATION_MIN_PAGES: usize = 3;

const NATIVE_CAPABILITIES: [&str; 11] = [
    "native_text",
    "native_audit",
    "page_routing",
    "structured_json",
    "chunks_jsonl",
    "image_export",
    "encrypted_pdf",
    "fast_pdf_detection",
    "ocr",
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

pub struct ExportedImage {
    pub bbox: Bbox,
    pub path: String,
}

pub struct ImageForOcr {
    pub page: usize,
    pub bbox: Bbox,
    pub path: PathBuf,
    pub pixels: (u32, u32),
}

type WrittenImage = (PathBuf, (u32, u32));

const MAX_IMAGE_PIXELS: u64 = 40_000_000;
const BYTES_PER_PIXEL: u64 = 4;

fn decode_within_budget(bytes: &[u8]) -> Option<image::DynamicImage> {
    decode_within(bytes, MAX_IMAGE_PIXELS)
}

fn decode_within(bytes: &[u8], max_pixels: u64) -> Option<image::DynamicImage> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(max_pixels * BYTES_PER_PIXEL);
    reader.limits(limits);
    reader.decode().ok()
}

pub fn write_page_images_for_ocr(
    input_pdf: &str,
    pdf_password: Option<&str>,
    pages: &[PageSignals],
    dir: &Path,
    min_area: f64,
) -> Result<Vec<ImageForOcr>, Error> {
    write_selected_images_for_ocr(input_pdf, pdf_password, pages, dir, min_area, |_, _| true)
}

pub fn write_selected_images_for_ocr(
    input_pdf: &str,
    pdf_password: Option<&str>,
    pages: &[PageSignals],
    dir: &Path,
    min_area: f64,
    include: impl Fn(usize, Bbox) -> bool,
) -> Result<Vec<ImageForOcr>, Error> {
    let decoration = repeated_images(pages);
    let mut selected = pages
        .iter()
        .enumerate()
        .flat_map(|(page, signals)| signals.images.iter().map(move |placed| (page, placed)))
        .filter(|&(page, placed)| {
            let (x0, y0, x1, y1) = placed.bbox;
            !decoration.contains(&placed.object)
                && (x1 - x0) * (y1 - y0) >= min_area
                && include(page, placed.bbox)
        })
        .peekable();
    if selected.peek().is_none() {
        return Ok(Vec::new());
    }
    let doc = match oximd_pdf::open_document(input_pdf, pdf_password) {
        Ok(doc) => doc,
        Err(Error::PasswordRequired | Error::WrongPassword | Error::Damaged(_)) => {
            return Ok(Vec::new());
        }
        Err(err) => return Err(err),
    };
    let mut written: HashMap<ObjectId, Option<WrittenImage>> = HashMap::new();
    let mut images = Vec::new();
    for (page, placed) in selected {
        if !written.contains_key(&placed.object) {
            if written.len() >= MAX_IMAGES_PER_DOCUMENT {
                return Ok(images);
            }
            let path = dir.join(format!("ocr-{}-{}.png", placed.object.0, placed.object.1));
            let file = ImageObject::read(&doc, placed.object)
                .filter(ImageObject::is_content)
                .and_then(|image| encode_image(&doc, &image).ok())
                .and_then(|(_, bytes)| decode_within_budget(&bytes))
                .and_then(|decoded| {
                    decoded
                        .save_with_format(&path, ImageFormat::Png)
                        .ok()
                        .map(|()| (path, (decoded.width(), decoded.height())))
                });
            written.insert(placed.object, file);
        }
        if let Some(Some((path, pixels))) = written.get(&placed.object) {
            images.push(ImageForOcr {
                page,
                bbox: placed.bbox,
                path: path.clone(),
                pixels: *pixels,
            });
        }
    }
    Ok(images)
}

struct ImageObject {
    id: ObjectId,
    width: i64,
    height: i64,
    color: Option<ColorModel>,
    filters: Vec<String>,
    bits_per_component: Option<i64>,
    index_range: Option<[f64; 2]>,
    soft_mask: Option<ObjectId>,
}

#[derive(Clone, Copy)]
enum Components {
    Gray,
    Rgb,
    Cmyk,
}

enum ColorModel {
    Direct(Components),
    Indexed(Vec<u8>),
}

impl Components {
    fn named(name: &[u8]) -> Option<Self> {
        match name {
            b"DeviceGray" | b"CalGray" | b"G" => Some(Self::Gray),
            b"DeviceRGB" | b"CalRGB" | b"RGB" => Some(Self::Rgb),
            b"DeviceCMYK" | b"CMYK" => Some(Self::Cmyk),
            _ => None,
        }
    }

    fn counted(count: i64) -> Option<Self> {
        match count {
            1 => Some(Self::Gray),
            3 => Some(Self::Rgb),
            4 => Some(Self::Cmyk),
            _ => None,
        }
    }

    fn count(self) -> usize {
        match self {
            Self::Gray => 1,
            Self::Rgb => 3,
            Self::Cmyk => 4,
        }
    }

    fn pixels(self, samples: &[u8]) -> (Vec<u8>, ColorType) {
        match self {
            Self::Gray => (samples.to_vec(), ColorType::L8),
            Self::Rgb => (samples.to_vec(), ColorType::Rgb8),
            Self::Cmyk => (cmyk_to_rgb(samples), ColorType::Rgb8),
        }
    }
}

impl ColorModel {
    fn read(doc: &Document, space: &Object) -> Option<Self> {
        let items = match resolve(doc, space)? {
            Object::Name(name) => return Components::named(name).map(Self::Direct),
            Object::Array(items) => items,
            _ => return None,
        };
        match items.first()?.as_name().ok()? {
            b"ICCBased" => {
                let profile = resolve(doc, items.get(1)?)?.as_stream().ok()?;
                Components::counted(profile.dict.get(b"N").ok()?.as_i64().ok()?).map(Self::Direct)
            }
            b"Indexed" | b"I" => {
                let Self::Direct(base) = Self::read(doc, items.get(1)?)? else {
                    return None;
                };
                let high = u8::try_from(resolve(doc, items.get(2)?)?.as_i64().ok()?).ok()?;
                let length = (usize::from(high) + 1) * base.count();
                let bytes;
                let palette = match resolve(doc, items.get(3)?)? {
                    Object::String(data, _) => data.as_slice(),
                    Object::Stream(stream) => {
                        bytes = oximd_pdf::decoded_stream_bytes(stream);
                        bytes.as_slice()
                    }
                    _ => return None,
                };
                let samples = palette.get(..length)?;
                Some(Self::Indexed(match base {
                    Components::Rgb => samples.to_vec(),
                    Components::Gray => samples.iter().flat_map(|&v| [v; 3]).collect(),
                    Components::Cmyk => cmyk_to_rgb(samples),
                }))
            }
            family => Components::named(family).map(Self::Direct),
        }
    }
}

fn resolve<'a>(doc: &'a Document, object: &'a Object) -> Option<&'a Object> {
    match object {
        Object::Reference(id) => doc.get_object(*id).ok(),
        other => Some(other),
    }
}

impl ImageObject {
    fn read(doc: &Document, id: ObjectId) -> Option<Self> {
        let dict = &doc.get_object(id).ok()?.as_stream().ok()?.dict;
        let name = |object: &Object| {
            object
                .as_name()
                .ok()
                .map(|name| String::from_utf8_lossy(name).into_owned())
        };
        let filters = match dict.get(b"Filter") {
            Ok(Object::Array(items)) => items.iter().filter_map(name).collect(),
            Ok(other) => name(other).into_iter().collect(),
            Err(_) => Vec::new(),
        };
        Some(Self {
            id,
            width: dict.get(b"Width").ok()?.as_i64().ok()?,
            height: dict.get(b"Height").ok()?.as_i64().ok()?,
            color: dict
                .get(b"ColorSpace")
                .ok()
                .and_then(|space| ColorModel::read(doc, space)),
            filters,
            bits_per_component: dict.get(b"BitsPerComponent").and_then(Object::as_i64).ok(),
            index_range: palette::decode_range(doc, dict),
            soft_mask: dict.get(b"SMask").and_then(Object::as_reference).ok(),
        })
    }

    fn alpha(&self, doc: &Document) -> Option<Vec<u8>> {
        let mask = Self::read(doc, self.soft_mask?)?;
        let fits = mask.width == self.width
            && mask.height == self.height
            && mask.bits_per_component.unwrap_or(8) == 8;
        let alpha = decode_stream_before(doc, mask.id, None)
            .ok()
            .filter(|_| fits)?;
        (alpha.len() == pixel_count(self)).then_some(alpha)
    }

    fn is_content(&self) -> bool {
        self.width >= MIN_IMAGE_DIMENSION && self.height >= MIN_IMAGE_DIMENSION
    }
}

pub fn export_pdf_images(
    input_pdf: &str,
    pdf_password: Option<&str>,
    output_md: &str,
    pages: &[PageSignals],
) -> Result<Vec<Vec<ExportedImage>>, Error> {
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
    let decoration = repeated_images(pages);
    let mut written: HashMap<ObjectId, Option<String>> = HashMap::new();
    let renderer = std::cell::OnceCell::new();
    let mut composites = 0;
    let mut exported = Vec::with_capacity(pages.len());
    for (page_index, signals) in pages.iter().enumerate() {
        let mut drawn = HashSet::new();
        let mut page_images = Vec::new();
        if !signals.composite_figures.is_empty()
            && written.len() + composites < MAX_IMAGES_PER_DOCUMENT
        {
            let pdf = renderer.get_or_init(|| PageImages::open(input_pdf, pdf_password, 216.).ok());
            if let Some((sheet, page)) = signals
                .sheet
                .zip(pdf.as_ref().and_then(|p| p.image(page_index).ok()))
            {
                for &bbox in signals.composite_figures.iter().take(MAX_IMAGES_PER_PAGE) {
                    if written.len() + composites >= MAX_IMAGES_PER_DOCUMENT {
                        break;
                    }
                    let Some(pixels) = page.crop(sheet, bbox) else {
                        continue;
                    };
                    let name = format!(
                        "figure_{:03}_{:02}.png",
                        page_index + 1,
                        page_images.len() + 1
                    );
                    fs::create_dir_all(&assets_dir)?;
                    pixels
                        .save(assets_dir.join(&name))
                        .map_err(|err| Error::Conversion(err.to_string()))?;
                    page_images.push(ExportedImage {
                        bbox,
                        path: format!("{assets_dir_name}/{name}"),
                    });
                    composites += 1;
                }
            }
        }
        let content: Vec<_> = signals
            .images
            .iter()
            .filter(|placed| {
                !page_images
                    .iter()
                    .any(|figure| oximd_core::bbox_contains(figure.bbox, placed.bbox))
            })
            .filter(|placed| {
                (!decoration.contains(&placed.object)
                    || large_placement(signals.sheet, placed.bbox))
                    && drawn.insert(placed.object)
            })
            .filter(|placed| {
                ImageObject::read(&doc, placed.object).is_some_and(|image| image.is_content())
            })
            .collect();
        if content.len() + page_images.len() <= MAX_IMAGES_PER_PAGE {
            for placed in content {
                if !written.contains_key(&placed.object) {
                    if written.len() + composites >= MAX_IMAGES_PER_DOCUMENT {
                        break;
                    }
                    let file_name = write_image(
                        &doc,
                        placed.object,
                        &assets_dir,
                        page_index,
                        page_images.len(),
                    )?;
                    written.insert(
                        placed.object,
                        file_name.map(|name| format!("{assets_dir_name}/{name}")),
                    );
                }
                if let Some(Some(path)) = written.get(&placed.object) {
                    page_images.push(ExportedImage {
                        bbox: placed.bbox,
                        path: path.clone(),
                    });
                }
            }
        }
        exported.push(page_images);
    }
    Ok(exported)
}

fn large_placement(sheet: Option<Bbox>, image: Bbox) -> bool {
    let Some((x0, y0, x1, y1)) = sheet else {
        return false;
    };
    let width = image.2.min(x1) - image.0.max(x0);
    let height = image.3.min(y1) - image.1.max(y0);
    let full_bleed = width.round() >= (x1 - x0).round() && height.round() >= (y1 - y0).round();
    !full_bleed && width > 0. && height > 0. && width * height >= (x1 - x0) * (y1 - y0) * 0.3
}

fn repeated_images(pages: &[PageSignals]) -> HashSet<ObjectId> {
    let mut pages_drawn: HashMap<ObjectId, usize> = HashMap::new();
    for signals in pages {
        let objects: HashSet<ObjectId> =
            signals.images.iter().map(|placed| placed.object).collect();
        for object in objects {
            *pages_drawn.entry(object).or_default() += 1;
        }
    }
    pages_drawn
        .into_iter()
        .filter(|&(_, count)| count >= DECORATION_MIN_PAGES)
        .map(|(object, _)| object)
        .collect()
}

fn write_image(
    doc: &Document,
    id: ObjectId,
    assets_dir: &Path,
    page_index: usize,
    page_image_index: usize,
) -> Result<Option<String>, Error> {
    let Some(Ok((extension, bytes))) =
        ImageObject::read(doc, id).map(|image| encode_image(doc, &image))
    else {
        return Ok(None);
    };
    let file_name = format!(
        "img_{:03}_{:02}.{extension}",
        page_index + 1,
        page_image_index + 1
    );
    fs::create_dir_all(assets_dir)?;
    fs::write(assets_dir.join(&file_name), bytes)?;
    Ok(Some(file_name))
}

fn encode_image(doc: &Document, image: &ImageObject) -> Result<(&'static str, Vec<u8>), String> {
    for (filter, extension) in [("DCTDecode", "jpg"), ("JPXDecode", "jpx")] {
        if image.filters.last().is_some_and(|last| last == filter) {
            return Ok((
                extension,
                decode_stream_before(doc, image.id, Some(filter))?,
            ));
        }
    }
    let raw = decode_stream_before(doc, image.id, None)?;
    let alpha = image.alpha(doc);
    Ok((
        "png",
        encode_raw_image_to_png(image, &raw, alpha.as_deref())?,
    ))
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
    if !stream.dict.has(b"Filter") {
        return Ok(stream.content);
    }
    let filters = stream.filters().map_err(|err| err.to_string())?;
    if let Some(filter) = filters
        .iter()
        .find(|filter| !DECODABLE_FILTERS.contains(filter))
    {
        return Err(format!(
            "unsupported image filter {}",
            String::from_utf8_lossy(filter)
        ));
    }
    Ok(oximd_pdf::decoded_stream_bytes(&stream))
}

const DECODABLE_FILTERS: [&[u8]; 10] = [
    b"FlateDecode",
    b"Fl",
    b"LZWDecode",
    b"LZW",
    b"ASCII85Decode",
    b"A85",
    b"ASCIIHexDecode",
    b"AHx",
    b"RunLengthDecode",
    b"RL",
];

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

fn pixel_count(image: &ImageObject) -> usize {
    image
        .width
        .max(0)
        .checked_mul(image.height.max(0))
        .and_then(|count| usize::try_from(count).ok())
        .unwrap_or(0)
}

fn encode_raw_image_to_png(
    image: &ImageObject,
    raw: &[u8],
    alpha: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let width = u32::try_from(image.width).map_err(|err| err.to_string())?;
    let height = u32::try_from(image.height).map_err(|err| err.to_string())?;
    let bits = image.bits_per_component.unwrap_or(8);
    let color = match &image.color {
        Some(ColorModel::Indexed(rgb)) => return palette::encode(image, rgb, raw, alpha),
        Some(ColorModel::Direct(color)) => color,
        None => return Err("unsupported color space".to_string()),
    };
    if bits != 8 {
        return Err(format!("unsupported BitsPerComponent {bits}"));
    }
    let (pixels, color_type) = color.pixels(raw);
    let expected = width as usize * height as usize * usize::from(color_type.channel_count());
    if pixels.len() != expected {
        return Err(format!(
            "image payload is {} bytes, expected {expected}",
            pixels.len()
        ));
    }
    let (pixels, color_type) = match alpha {
        Some(alpha) => with_alpha(&pixels, color_type, alpha),
        None => (pixels, color_type),
    };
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

fn with_alpha(pixels: &[u8], color_type: ColorType, alpha: &[u8]) -> (Vec<u8>, ColorType) {
    let channels = usize::from(color_type.channel_count());
    let mut blended = Vec::with_capacity(pixels.len() + alpha.len());
    for (pixel, &opacity) in pixels.chunks_exact(channels).zip(alpha) {
        blended.extend_from_slice(pixel);
        blended.push(opacity);
    }
    let blended_type = if channels == 1 {
        ColorType::La8
    } else {
        ColorType::Rgba8
    };
    (blended, blended_type)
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
    use lopdf::dictionary;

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
    fn an_image_drawn_on_two_pages_is_written_once_and_placed_on_both() {
        let mut doc = Document::with_version("1.7");
        let image = doc.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 24, "Height" => 24,
                "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
            },
            vec![128; 24 * 24],
        ));
        let pages = doc.new_object_id();
        let page = doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages });
        doc.objects.insert(
            pages,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Count" => 1, "Kids" => vec![Object::Reference(page)],
            }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", catalog);
        let dir = std::env::temp_dir().join(format!("oximd-images-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let input = dir.join("input.pdf");
        doc.save(&input).unwrap();
        let placed = |top| oximd_core::PlacedImage {
            object: image,
            bbox: (10.0, top, 110.0, top + 50.0),
        };
        let pages = [
            PageSignals {
                images: vec![placed(100.0), placed(300.0)],
                ..PageSignals::default()
            },
            PageSignals {
                images: vec![placed(200.0)],
                ..PageSignals::default()
            },
        ];
        let output = dir.join("out.md");
        let exported = export_pdf_images(
            input.to_str().unwrap(),
            None,
            output.to_str().unwrap(),
            &pages,
        )
        .unwrap();
        let paths: Vec<Vec<(f64, &str)>> = exported
            .iter()
            .map(|page| {
                page.iter()
                    .map(|image| (image.bbox.1, image.path.as_str()))
                    .collect()
            })
            .collect();
        assert_eq!(
            paths,
            [
                vec![(100.0, "out_assets/img_001_01.png")],
                vec![(200.0, "out_assets/img_001_01.png")],
            ]
        );
        assert_eq!(fs::read_dir(dir.join("out_assets")).unwrap().count(), 1);
        let mut repeated = vec![pages[0].clone(); 3];
        for page in &mut repeated {
            page.sheet = Some((0., 0., 612., 792.));
        }
        repeated[0].images[0].bbox = (0., 0., 612., 792.);
        repeated[1].images[1].bbox = (20., 80., 580., 600.);
        let figures = export_pdf_images(
            input.to_str().unwrap(),
            None,
            dir.join("again.md").to_str().unwrap(),
            &repeated,
        )
        .unwrap();
        assert!(figures[0].is_empty() && figures[2].is_empty());
        assert_eq!(figures[1].len(), 1);
        assert_eq!(figures[1][0].bbox, repeated[1].images[1].bbox);
        let selected = write_selected_images_for_ocr(
            input.to_str().unwrap(),
            None,
            &pages,
            &dir,
            1.,
            |page, _| page == 1,
        )
        .unwrap();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].page, 1);
        assert!(
            write_selected_images_for_ocr("not-opened.pdf", None, &pages, &dir, 1., |_, _| false,)
                .unwrap()
                .is_empty()
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_image_drawn_on_many_pages_is_decoration() {
        let placed = |object| oximd_core::PlacedImage {
            object,
            bbox: (0.0, 0.0, 10.0, 10.0),
        };
        let page = |objects: &[ObjectId]| PageSignals {
            images: objects.iter().copied().map(placed).collect(),
            ..PageSignals::default()
        };
        let pages = [
            page(&[(1, 0), (2, 0), (1, 0)]),
            page(&[(1, 0), (3, 0)]),
            page(&[(1, 0), (3, 0)]),
        ];
        assert_eq!(repeated_images(&pages), HashSet::from([(1, 0)]));
    }

    #[test]
    fn a_palette_image_with_a_soft_mask_keeps_its_colors_and_transparency() {
        let mut doc = Document::with_version("1.7");
        let mask = doc.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 1,
                "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
            },
            vec![255, 0],
        ));
        let palette = Object::String(vec![255, 0, 0, 0, 0, 255], lopdf::StringFormat::Hexadecimal);
        let image = doc.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 1,
                "ColorSpace" => vec![
                    Object::Name(b"Indexed".to_vec()),
                    Object::Name(b"DeviceRGB".to_vec()),
                    Object::Integer(1),
                    palette,
                ],
                "BitsPerComponent" => 8, "SMask" => mask,
            },
            vec![0, 1],
        ));
        let object = ImageObject::read(&doc, image).unwrap();
        let (extension, png) = encode_image(&doc, &object).unwrap();
        let decoded = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(extension, "png");
        assert_eq!(decoded.as_raw(), &[255, 0, 0, 255, 0, 0, 255, 0]);
    }

    #[test]
    fn a_picture_larger_than_the_budget_is_not_decoded() {
        let mut png = Cursor::new(Vec::new());
        write_buffer_with_format(
            &mut png,
            &[0; 200 * 100 * 4],
            200,
            100,
            ColorType::Rgba8,
            ImageFormat::Png,
        )
        .unwrap();
        let bytes = png.into_inner();
        assert!(decode_within(&bytes, 1_000).is_none());
        assert!(decode_within(&bytes, 1_000_000).is_some());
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
