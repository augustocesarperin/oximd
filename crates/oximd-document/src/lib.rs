mod page_cutter;
mod page_images;
mod palette;
mod saved_picture;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::{ColorType, ImageFormat, write_buffer_with_format};
use lopdf::{Dictionary, Document, Object, ObjectId, decode_text_string};
use oximd_cache::file_hash_prefix_from_path;
use oximd_core::{
    Bbox, DocumentInfo, Error, PageRoutingKindOut, PageRoutingProfileOut, PageSignals, PdfAnalysis,
    PlacedImage, StructuredBlockRecord, bbox_intersection, bbox_union, full_path,
};
use oximd_pdf::PageExtractSignals;

use page_cutter::PageCutter;
pub use page_images::{PageImage, PageImages};
use saved_picture::{SavedPicture, lighter};

const GARBLED_TEXT_RATIO: f64 = 0.05;
const MIN_IMAGE_DIMENSION: i64 = 24;
/// Decoding a larger picture only to see whether it is blank would slow down a scanned book.
const MAX_PIXELS_TO_LOOK_AT: i64 = 1_000_000;
const LETTER_INK_SQUARE_POINTS: f64 = 4.0;
pub const MAX_IMAGES_PER_PAGE: usize = 40;
const MAX_IMAGES_PER_DOCUMENT: usize = 2000;
const DECORATION_MIN_PAGES: usize = 3;
const SAME_SIDE_POINTS: f64 = 1.0;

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
        path: full_path(path),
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

pub fn write_selected_images_for_ocr(
    input_pdf: &str,
    pdf_password: Option<&str>,
    pages: &[PageSignals],
    dir: &Path,
    min_area: f64,
    include: impl Fn(usize, Bbox) -> bool,
) -> Result<Vec<ImageForOcr>, Error> {
    let mut selected = pages
        .iter()
        .enumerate()
        .flat_map(|(page, signals)| signals.images.iter().map(move |placed| (page, placed)))
        .filter(|&(page, placed)| {
            let (x0, y0, x1, y1) = placed.bbox;
            (x1 - x0) * (y1 - y0) >= min_area && include(page, placed.bbox)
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
    let decoration = repeated_images(&doc, pages);
    let mut written: HashMap<ObjectId, Option<WrittenImage>> = HashMap::new();
    let mut images = Vec::new();
    for (page, placed) in selected.filter(|(_, placed)| !decoration.contains(&placed.object)) {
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
    has_cutout: bool,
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
            has_cutout: dict.has(b"Mask"),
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
        rows(alpha, pixel_count(self))
    }

    fn is_content(&self) -> bool {
        self.width >= MIN_IMAGE_DIMENSION && self.height >= MIN_IMAGE_DIMENSION
    }

    fn is_seen_as_stored(&self, doc: &Document) -> bool {
        let is_opaque = |mask| {
            decode_stream_before(doc, mask, None)
                .is_ok_and(|samples| samples.iter().all(|&sample| sample == u8::MAX))
        };
        self.color.is_some() && !self.has_cutout && self.soft_mask.is_none_or(is_opaque)
    }

    fn has_less_ink_than_a_letter(
        &self,
        doc: &Document,
        cutter: &PageCutter<'_>,
        shown: Bbox,
    ) -> bool {
        if self.width * self.height > MAX_PIXELS_TO_LOOK_AT {
            return false;
        }
        let picture = encode_image(doc, self)
            .ok()
            .and_then(|(_, picture)| decode_within_budget(&picture));
        let inked = match picture {
            Some(picture) => {
                share_not_of_the_main_color(picture.into_rgba8().pixels().map(|pixel| pixel.0))
            }
            None => cutter
                .grays_of(self.id, (self.width as u32, self.height as u32))
                .and_then(|grays| share_not_of_the_main_color(grays.into_iter())),
        };
        inked.is_some_and(|share| share * area(shown) < LETTER_INK_SQUARE_POINTS)
    }
}

fn share_not_of_the_main_color<T: Copy + Ord>(pixels: impl Iterator<Item = T>) -> Option<f64> {
    let mut pixels: Vec<T> = pixels.collect();
    let middle = pixels.len() / 2;
    pixels.get(middle)?;
    let main_color = *pixels.select_nth_unstable(middle).1;
    let others = pixels.iter().filter(|&&pixel| pixel != main_color);
    Some(others.count() as f64 / pixels.len() as f64)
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
    let mut assets = Assets::beside(&output_path, stem);

    let doc = match oximd_pdf::open_document(input_pdf, pdf_password) {
        Ok(doc) => doc,
        Err(Error::PasswordRequired | Error::WrongPassword | Error::Damaged(_)) => {
            return Ok(Vec::new());
        }
        Err(err) => return Err(err),
    };
    let decoration = repeated_images(&doc, pages);
    let mut copies: HashMap<ObjectId, String> = HashMap::new();
    let mut cutter = PageCutter::new(input_pdf, pdf_password);
    let mut exported = Vec::with_capacity(pages.len());
    for (page_index, signals) in pages.iter().enumerate() {
        let mut drawn = HashSet::new();
        let mut page_images: Vec<ExportedImage> = Vec::new();
        let mut content: Vec<_> = signals
            .images
            .iter()
            .filter(|placed| {
                (!decoration.contains(&placed.object)
                    || large_placement(signals.sheet, placed.bbox))
                    && drawn.insert(placed.object)
            })
            .filter(|placed| {
                ImageObject::read(&doc, placed.object).is_some_and(|image| {
                    image.is_content()
                        && !image.has_less_ink_than_a_letter(&doc, &cutter, placed.bbox)
                })
            })
            .collect();
        let mut cuts = signals.composite_figures.clone();
        content.retain(|placed| !is_shown_in(&cuts, placed.bbox));
        cuts.extend(made_of_pictures(content.iter().map(|placed| placed.bbox)));
        for bbox in cuts.into_iter().take(MAX_IMAGES_PER_PAGE) {
            if assets.is_full() {
                break;
            }
            let Some((extension, bytes)) = cutter.cut(page_index, signals, bbox) else {
                continue;
            };
            let (page, at) = (page_index + 1, page_images.len() + 1);
            let path = assets.write(&format!("figure_{page:03}_{at:02}.{extension}"), &bytes)?;
            page_images.push(ExportedImage { bbox, path });
        }
        let shown: Vec<Bbox> = page_images.iter().map(|image| image.bbox).collect();
        content.retain(|placed| !is_shown_in(&shown, placed.bbox));
        if content.len() + page_images.len() <= MAX_IMAGES_PER_PAGE {
            for placed in content {
                let bbox = placed.bbox;
                if let Some(path) = copies.get(&placed.object).cloned() {
                    page_images.push(ExportedImage { bbox, path });
                    continue;
                }
                if assets.is_full() {
                    break;
                }
                let copy = copy_of(&doc, placed);
                let is_copy = copy.is_some();
                let Some((extension, bytes)) =
                    copy.or_else(|| cutter.cut(page_index, signals, bbox))
                else {
                    continue;
                };
                let (page, at) = (page_index + 1, page_images.len() + 1);
                let path = assets.write(&format!("img_{page:03}_{at:02}.{extension}"), &bytes)?;
                if is_copy {
                    copies.insert(placed.object, path.clone());
                }
                page_images.push(ExportedImage { bbox, path });
            }
        }
        exported.push(page_images);
    }
    Ok(exported)
}

struct Assets {
    folder: PathBuf,
    name: String,
    count: usize,
}

impl Assets {
    fn beside(output_md: &Path, stem: &str) -> Self {
        let name = format!("{stem}_assets");
        Self {
            folder: output_md.with_file_name(&name),
            name,
            count: 0,
        }
    }

    fn is_full(&self) -> bool {
        self.count >= MAX_IMAGES_PER_DOCUMENT
    }

    fn write(&mut self, name: &str, bytes: &[u8]) -> Result<String, Error> {
        fs::create_dir_all(&self.folder)?;
        fs::write(self.folder.join(name), bytes)?;
        self.count += 1;
        Ok(format!("{}/{name}", self.name))
    }
}

fn made_of_pictures(pictures: impl Iterator<Item = Bbox>) -> impl Iterator<Item = Bbox> {
    let mut figures: Vec<(Bbox, usize)> = Vec::new();
    for picture in pictures {
        let (mut figure, mut pieces) = (picture, 1);
        while let Some(at) = figures.iter().position(|&(other, _)| {
            shows_most_of(other, figure)
                || shows_most_of(figure, other)
                || share_a_side(other, figure)
        }) {
            let (other, more) = figures.remove(at);
            figure = bbox_union(other, figure);
            pieces += more;
        }
        figures.push((figure, pieces));
    }
    let of_pieces = |(figure, pieces)| (pieces > 1).then_some(figure);
    figures.into_iter().filter_map(of_pieces)
}

fn share_a_side(a: Bbox, b: Bbox) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= SAME_SIDE_POINTS;
    let below = |a: Bbox, b: Bbox| near(a.1, b.3) && near(a.0, b.0) && near(a.2, b.2);
    let beside = |a: Bbox, b: Bbox| near(a.0, b.2) && near(a.1, b.1) && near(a.3, b.3);
    below(a, b) || below(b, a) || beside(a, b) || beside(b, a)
}

fn is_shown_in(figures: &[Bbox], image: Bbox) -> bool {
    figures.iter().any(|&figure| shows_most_of(figure, image))
}

fn area(b: Bbox) -> f64 {
    (b.2 - b.0) * (b.3 - b.1)
}

fn shows_most_of(figure: Bbox, image: Bbox) -> bool {
    bbox_intersection(figure, image).is_some_and(|shown| 2.0 * area(shown) >= area(image))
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

fn repeated_images(doc: &Document, pages: &[PageSignals]) -> HashSet<ObjectId> {
    let stored = |object| match doc.get_object(object) {
        Ok(Object::Stream(stream)) => stream.content.as_slice(),
        _ => &[],
    };
    let mut first_stored: HashMap<&[u8], ObjectId> = HashMap::new();
    let mut first_alike: HashMap<ObjectId, ObjectId> = HashMap::new();
    let mut pages_with: HashMap<ObjectId, HashSet<usize>> = HashMap::new();
    for (page, signals) in pages.iter().enumerate() {
        for &PlacedImage { object, .. } in &signals.images {
            let first = *first_alike
                .entry(object)
                .or_insert_with(|| *first_stored.entry(stored(object)).or_insert(object));
            pages_with.entry(first).or_default().insert(page);
        }
    }
    let on_many_pages = |first| pages_with[first].len() >= DECORATION_MIN_PAGES;
    first_alike
        .iter()
        .filter(|&(_, first)| on_many_pages(first))
        .map(|(&object, _)| object)
        .collect()
}

fn copy_of(doc: &Document, placed: &PlacedImage) -> Option<SavedPicture> {
    let image = ImageObject::read(doc, placed.object)?;
    if !placed.upright || !image.is_seen_as_stored(doc) {
        return None;
    }
    Some(match encode_image(doc, &image).ok()? {
        ("png", png) => lighter(png),
        jpeg => jpeg,
    })
}

fn encode_image(doc: &Document, image: &ImageObject) -> Result<SavedPicture, String> {
    if image.filters.last().is_some_and(|last| last == "DCTDecode") {
        if matches!(image.color, Some(ColorModel::Direct(Components::Cmyk))) {
            return Err("a JPEG of printing inks".to_string());
        }
        return Ok((
            "jpg",
            decode_stream_before(doc, image.id, Some("DCTDecode"))?,
        ));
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

fn rows(mut samples: Vec<u8>, size: usize) -> Option<Vec<u8>> {
    let is_whole = samples.len() >= size;
    samples.truncate(size);
    is_whole.then_some(samples)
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
    let pixels = rows(pixels, expected).ok_or("the last rows are missing")?;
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
    use std::sync::atomic::{AtomicUsize, Ordering};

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
            (0..24 * 24).map(|at| at as u8).collect(),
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
        let placed = |top| PlacedImage {
            object: image,
            bbox: (10.0, top, 110.0, top + 50.0),
            upright: true,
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

    const UPRIGHT: &str = "q 100 0 0 50 20 30 cm /P Do Q";
    const WRITTEN_OVER: &str = "q 40 0 0 40 20 30 cm /P Do Q 40 50 9 9 re f";

    fn picture(
        doc: &mut Document,
        color: Object,
        samples: Vec<u8>,
        soft_mask: Option<ObjectId>,
    ) -> ObjectId {
        let mut entries = dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 24, "Height" => 24,
            "ColorSpace" => color, "BitsPerComponent" => 8,
        };
        if samples.starts_with(&[0xFF, 0xD8]) {
            entries.set("Filter", "DCTDecode");
        }
        if let Some(soft_mask) = soft_mask {
            entries.set("SMask", soft_mask);
        }
        doc.add_object(lopdf::Stream::new(entries, samples))
    }

    fn saved(mut doc: Document, pages: &[(ObjectId, &str)]) -> Vec<Vec<image::GrayImage>> {
        static SAVED: AtomicUsize = AtomicUsize::new(0);
        let tree = doc.new_object_id();
        let mut kids: Vec<Object> = Vec::new();
        for &(picture, content) in pages {
            let content = doc.add_object(lopdf::Stream::new(dictionary! {}, content.into()));
            let page = doc.add_object(dictionary! {
                "Type" => "Page", "Parent" => tree, "Contents" => content,
                "MediaBox" => vec![0.into(), 0.into(), 200.into(), 100.into()],
                "Resources" => dictionary! { "XObject" => dictionary! { "P" => picture } },
            });
            kids.push(page.into());
        }
        let count = pages.len() as i64;
        doc.objects.insert(
            tree,
            Object::Dictionary(dictionary! { "Type" => "Pages", "Count" => count, "Kids" => kids }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
        doc.trailer.set("Root", catalog);
        let dir = std::env::temp_dir().join(format!(
            "oximd-picture-{}-{}",
            std::process::id(),
            SAVED.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let (input, output) = (dir.join("input.pdf"), dir.join("out.md"));
        doc.save(&input).unwrap();
        let (input, output) = (input.to_str().unwrap(), output.to_str().unwrap());
        let signals = extract_native_document(input, None, usize::MAX)
            .unwrap()
            .page_signals;

        let exported = export_pdf_images(input, None, output, &signals).unwrap();

        let read = |image: &ExportedImage| image::open(dir.join(&image.path)).unwrap();
        let read =
            |page: &Vec<ExportedImage>| page.iter().map(|at| read(at).into_luma8()).collect();
        let saved = exported.iter().map(read).collect();
        fs::remove_dir_all(&dir).unwrap();
        saved
    }

    #[test]
    fn a_picture_in_the_ink_of_a_printer_is_saved_in_the_shades_the_page_shows() {
        let tint = dictionary! {
            "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "N" => 1,
            "C0" => vec![1.into()], "C1" => vec![0.into()],
        };
        let black_ink = vec![
            Object::Name(b"Separation".to_vec()),
            Object::Name(b"Black".to_vec()),
            Object::Name(b"DeviceGray".to_vec()),
            Object::Dictionary(tint),
        ];

        let ink = |at| if at % 24 < 16 { 255 } else { 0 };
        let ink: Vec<u8> = (0..24 * 24).map(ink).collect();
        let mut jpeg = Cursor::new(Vec::new());
        write_buffer_with_format(&mut jpeg, &ink, 24, 24, ColorType::L8, ImageFormat::Jpeg)
            .unwrap();

        for samples in [ink, jpeg.into_inner()] {
            let mut doc = Document::with_version("1.7");
            let picture = picture(&mut doc, black_ink.clone().into(), samples, None);

            let saved = &saved(doc, &[(picture, UPRIGHT)])[0][0];

            assert_eq!(saved.dimensions(), (200, 150));
            assert!(saved.pixels().all(|pixel| pixel.0[0] < 10));
        }
    }

    #[test]
    fn a_picture_with_clear_parts_is_saved_as_each_page_shows_it() {
        let shades = (0..24 * 24).map(|at| (at % 24) as u8).collect();
        let is_clear = |at| at % 24 >= 12;
        let mask = (0..24 * 24).map(|at| if is_clear(at) { 0 } else { 255 });
        let mut doc = Document::with_version("1.7");
        let mask = picture(&mut doc, "DeviceGray".into(), mask.collect(), None);
        let picture = picture(&mut doc, "DeviceGray".into(), shades, Some(mask));
        let under_a_label = format!("{UPRIGHT} 0 g 90 30 10 50 re f");

        let saved = saved(doc, &[(picture, UPRIGHT), (picture, &under_a_label)]);

        let (alone, labeled) = (&saved[0][0], &saved[1][0]);
        assert!((150..160).contains(&alone.width()), "{}", alone.width());
        assert!(alone.get_pixel(75, 75).0[0] < 24);
        assert!(
            (240..=241).contains(&labeled.width()),
            "{}",
            labeled.width()
        );
        assert_eq!(labeled.get_pixel(180, 75).0, [255]);
        assert!(labeled.get_pixel(225, 75).0[0] < 10);
    }

    #[test]
    fn a_picture_painted_upside_down_is_saved_as_the_page_shows_it() {
        let dark_above_light = [vec![0; 12 * 24], vec![200; 12 * 24]].concat();

        let mut doc = Document::with_version("1.7");
        let picture = picture(&mut doc, "DeviceGray".into(), dark_above_light, None);

        let saved = &saved(doc, &[(picture, "q 100 0 0 -50 20 80 cm /P Do Q")])[0][0];

        let shade = |y| saved.get_pixel(saved.width() / 2, y).0[0];
        assert!(shade(saved.height() / 4) > 190);
        assert!(shade(saved.height() * 3 / 4) < 10);
    }

    #[test]
    fn pictures_laid_over_each_other_are_one_figure() {
        let paper = (0.0, 0.0, 400.0, 600.0);
        let ink = (20.0, 20.0, 380.0, 580.0);
        let photo = (450.0, 0.0, 550.0, 100.0);

        let figures = made_of_pictures([ink, paper, photo].into_iter());

        assert_eq!(figures.collect::<Vec<_>>(), [paper]);
    }

    #[test]
    fn the_tiles_of_a_picture_are_one_figure() {
        let tile = |x: f64, y: f64| (x, y, x + 100.0, y + 50.0);
        let tiles = [
            tile(0.0, 0.0),
            tile(100.0, 0.2),
            tile(0.0, 50.0),
            tile(100.0, 50.2),
        ];
        let near_by = tile(0.0, 110.0);

        let figures = made_of_pictures(tiles.into_iter().chain([near_by]));

        assert_eq!(figures.collect::<Vec<_>>(), [(0.0, 0.0, 200.0, 100.2)]);
    }

    #[test]
    fn a_picture_mostly_inside_a_figure_is_not_saved_again() {
        let figure = [(100.0, 100.0, 300.0, 300.0)];

        assert!(is_shown_in(&figure, (90.0, 120.0, 150.0, 160.0)));
        assert!(!is_shown_in(&figure, (40.0, 120.0, 120.0, 160.0)));
    }

    #[test]
    fn a_picture_with_less_ink_than_a_letter_is_left_out() {
        let mut doc = Document::with_version("1.7");
        let pictures = [0, 1, 24].map(|inked| {
            let samples = (0..24 * 24).map(|at| if at < inked { 0 } else { 200 });
            let gray = Object::Name(b"DeviceGray".to_vec());
            picture(&mut doc, gray, samples.collect(), None)
        });

        let saved = saved(doc, &pictures.map(|picture| (picture, WRITTEN_OVER)));

        assert_eq!(saved.iter().map(Vec::len).collect::<Vec<_>>(), [0, 0, 1]);
    }

    #[test]
    fn a_blank_piece_of_a_scanned_page_is_left_out() {
        let blank = vec![0xFF; 3];
        let black_below = vec![0xFF, 0xF2, 0x6A, 0x05, 0xFF, 0xFF, 0xFF];
        let mut doc = Document::with_version("1.7");
        let pictures = [blank, black_below].map(|rows| {
            let fax = dictionary! {
                "K" => -1, "Columns" => 24, "Rows" => 24, "EndOfBlock" => false,
            };
            doc.add_object(lopdf::Stream::new(
                dictionary! {
                    "Type" => "XObject", "Subtype" => "Image", "Width" => 24, "Height" => 24,
                    "ColorSpace" => "DeviceGray", "BitsPerComponent" => 1,
                    "Filter" => "CCITTFaxDecode", "DecodeParms" => fax,
                },
                rows,
            ))
        });

        let saved = saved(doc, &pictures.map(|picture| (picture, WRITTEN_OVER)));

        assert_eq!(saved.iter().map(Vec::len).collect::<Vec<_>>(), [0, 1]);
    }

    #[test]
    fn what_follows_the_last_row_is_no_part_of_a_picture() {
        let mut doc = Document::with_version("1.7");
        let name = |name: &str| Object::Name(name.as_bytes().to_vec());
        let shades = (0..=255).collect::<Vec<u8>>();
        let palette = vec![
            name("Indexed"),
            name("DeviceGray"),
            255.into(),
            Object::string_literal(shades),
        ];
        for space in [name("DeviceGray"), Object::Array(palette)] {
            let id = doc.add_object(lopdf::Stream::new(
                dictionary! {
                    "Width" => 2, "Height" => 2, "ColorSpace" => space, "BitsPerComponent" => 8,
                },
                vec![10, 20, 30, 40, 99, 99],
            ));
            let image = ImageObject::read(&doc, id).unwrap();

            let (_, png) = encode_image(&doc, &image).unwrap();

            let pixels = image::load_from_memory(&png).unwrap().into_luma8();
            assert_eq!(pixels.into_raw(), [10, 20, 30, 40]);
        }
    }

    #[test]
    fn a_picture_shown_on_many_pages_is_decoration_however_often_the_file_holds_it() {
        let mut doc = Document::with_version("1.7");
        let mut picture = |start: usize| {
            let samples = (start..start + 24 * 24).map(|at| at as u8).collect();
            picture(&mut doc, "DeviceGray".into(), samples, None)
        };
        let (figure, logo) = (picture(1), picture(0));
        let copies_of_the_logo = [picture(0), picture(0)];
        let mut pages = vec![(figure, UPRIGHT), (figure, UPRIGHT)];

        let shown = |pages: &[(ObjectId, &str)]| {
            let saved = saved(doc.clone(), pages);
            saved.iter().map(Vec::len).collect::<Vec<_>>()
        };

        pages.extend([logo; 3].map(|logo| (logo, UPRIGHT)));
        assert_eq!(shown(&pages), [1, 1, 0, 0, 0]);
        pages.truncate(3);
        pages.extend(copies_of_the_logo.map(|logo| (logo, UPRIGHT)));
        assert_eq!(shown(&pages), [1, 1, 0, 0, 0]);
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
