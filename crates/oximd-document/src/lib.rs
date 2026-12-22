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
use oximd_pdf::objects::{as_i64, dict_at, i64_at, numbers_at, resolve};
use oximd_pdf::{DecodedStream, PageExtractSignals, decode_stream};
use rayon::prelude::*;

use page_cutter::{DPI, PageCutter};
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
const PAGES_AT_ONCE: usize = 8;
const PAGES_FOR_EACH_THREAD: usize = 8;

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
    let Some(dict) = dict_at(doc, &doc.trailer, b"Info") else {
        return;
    };
    info.title = info_value(doc, dict, b"Title");
    info.author = info_value(doc, dict, b"Author");
    info.subject = info_value(doc, dict, b"Subject");
    info.creator = info_value(doc, dict, b"Creator");
    info.producer = info_value(doc, dict, b"Producer");
    info.keywords = info_value(doc, dict, b"Keywords");
    info.creation_date = info_value(doc, dict, b"CreationDate");
    info.mod_date = info_value(doc, dict, b"ModDate");
}

fn info_value(doc: &Document, dict: &Dictionary, key: &[u8]) -> Option<String> {
    let object = resolve(doc, dict.get(key).ok()?);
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
        let items = match resolve(doc, space) {
            Object::Name(name) => return Components::named(name).map(Self::Direct),
            Object::Array(items) => items,
            _ => return None,
        };
        match resolve(doc, items.first()?).as_name().ok()? {
            b"ICCBased" => {
                let profile = resolve(doc, items.get(1)?).as_stream().ok()?;
                Components::counted(i64_at(doc, &profile.dict, b"N")?).map(Self::Direct)
            }
            b"Indexed" | b"I" => {
                let Self::Direct(base) = Self::read(doc, items.get(1)?)? else {
                    return None;
                };
                let high = u8::try_from(as_i64(resolve(doc, items.get(2)?))?).ok()?;
                let length = (usize::from(high) + 1) * base.count();
                let bytes;
                let palette = match resolve(doc, items.get(3)?) {
                    Object::String(data, _) => data.as_slice(),
                    Object::Stream(stream) => {
                        bytes = decode_stream(doc, stream).bytes;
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

impl ImageObject {
    fn read(doc: &Document, id: ObjectId) -> Option<Self> {
        let dict = &doc.get_object(id).ok()?.as_stream().ok()?.dict;
        Some(Self {
            id,
            width: i64_at(doc, dict, b"Width")?,
            height: i64_at(doc, dict, b"Height")?,
            color: dict
                .get(b"ColorSpace")
                .ok()
                .and_then(|space| ColorModel::read(doc, space)),
            bits_per_component: i64_at(doc, dict, b"BitsPerComponent"),
            index_range: numbers_at(doc, dict, b"Decode"),
            soft_mask: dict.get(b"SMask").and_then(Object::as_reference).ok(),
            has_cutout: dict.has(b"Mask"),
        })
    }

    fn alpha(&self, doc: &Document) -> Option<Vec<u8>> {
        let mask = Self::read(doc, self.soft_mask?)?;
        let fits = mask.width == self.width
            && mask.height == self.height
            && mask.bits_per_component.unwrap_or(8) == 8;
        rows(samples(doc, mask.id).filter(|_| fits)?, pixel_count(self))
    }

    fn is_content(&self) -> bool {
        self.width >= MIN_IMAGE_DIMENSION && self.height >= MIN_IMAGE_DIMENSION
    }

    fn is_seen_as_stored(&self, doc: &Document) -> bool {
        let is_opaque = |mask| {
            samples(doc, mask)
                .is_some_and(|samples| samples.iter().all(|&sample| sample == u8::MAX))
        };
        self.color.is_some() && !self.has_cutout && self.soft_mask.is_none_or(is_opaque)
    }

    fn has_less_ink_than_a_letter(
        &self,
        doc: &Document,
        pages: Option<&PageImages>,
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
            None => pages
                .and_then(|pages| pages.grays_of(self.id, (self.width as u32, self.height as u32)))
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
    let has_pictures =
        |page: &PageSignals| !page.images.is_empty() || !page.composite_figures.is_empty();
    let book = Book {
        decoration: repeated_images(&doc, pages),
        pages: if pages.iter().any(has_pictures) {
            PageImages::of(Some(&doc), input_pdf, pdf_password, DPI).ok()
        } else {
            None
        },
        doc: &doc,
    };
    let mut copies: HashMap<ObjectId, String> = HashMap::new();
    let mut exported = Vec::with_capacity(pages.len());
    for some_pages in pages.chunks(PAGES_AT_ONCE * PAGES_FOR_EACH_THREAD) {
        if assets.is_full() {
            break;
        }
        let first = exported.len();
        let pictures: Vec<_> = some_pages
            .par_iter()
            .enumerate()
            .with_min_len(PAGES_FOR_EACH_THREAD)
            .map(|(at, signals)| book.pictures_of(first + at, signals, &copies))
            .collect();
        for pictures in pictures {
            let page = exported.len() + 1;
            let mut page_images: Vec<ExportedImage> = Vec::with_capacity(pictures.len());
            for picture in pictures {
                let known = picture.copied.and_then(|object| copies.get(&object));
                let path = match (known, picture.saved) {
                    (Some(path), _) => path.clone(),
                    (None, Some((extension, bytes))) if !assets.is_full() => {
                        let (kind, at) = (picture.kind, page_images.len() + 1);
                        let name = format!("{kind}_{page:03}_{at:02}.{extension}");
                        let path = assets.write(&name, &bytes)?;
                        copies.extend(picture.copied.map(|object| (object, path.clone())));
                        path
                    }
                    _ => continue,
                };
                page_images.push(ExportedImage {
                    bbox: picture.bbox,
                    path,
                });
            }
            exported.push(page_images);
        }
    }
    exported.resize_with(pages.len(), Vec::new);
    Ok(exported)
}

struct Book<'a> {
    doc: &'a Document,
    pages: Option<PageImages>,
    decoration: HashSet<ObjectId>,
}

struct Picture {
    bbox: Bbox,
    kind: &'static str,
    copied: Option<ObjectId>,
    saved: Option<SavedPicture>,
}

impl Book<'_> {
    fn pictures_of(
        &self,
        page: usize,
        signals: &PageSignals,
        copies: &HashMap<ObjectId, String>,
    ) -> Vec<Picture> {
        let mut seen = HashSet::new();
        let mut content: Vec<_> = signals
            .images
            .iter()
            .filter(|placed| {
                (!self.decoration.contains(&placed.object)
                    || large_placement(signals.sheet, placed.bbox))
                    && seen.insert(placed.object)
            })
            .filter(|placed| {
                ImageObject::read(self.doc, placed.object).is_some_and(|image| {
                    image.is_content()
                        && !image.has_less_ink_than_a_letter(
                            self.doc,
                            self.pages.as_ref(),
                            placed.bbox,
                        )
                })
            })
            .collect();
        let mut cuts = signals.composite_figures.clone();
        content.retain(|placed| !is_shown_in(&cuts, placed.bbox));
        cuts.extend(made_of_pictures(content.iter().map(|placed| placed.bbox)));
        let cutter = PageCutter::new(self.pages.as_ref(), page, signals);
        let cut = |kind, bbox| {
            let saved = cutter.cut(bbox)?;
            Some(Picture {
                bbox,
                kind,
                copied: None,
                saved: Some(saved),
            })
        };
        let cuts = cuts.into_iter().take(MAX_IMAGES_PER_PAGE);
        let mut pictures: Vec<_> = cuts.filter_map(|bbox| cut("figure", bbox)).collect();
        let shown: Vec<Bbox> = pictures.iter().map(|picture| picture.bbox).collect();
        content.retain(|placed| !is_shown_in(&shown, placed.bbox));
        if content.len() + pictures.len() > MAX_IMAGES_PER_PAGE {
            return pictures;
        }
        pictures.extend(content.into_iter().filter_map(|placed| {
            let is_known = placed.upright && copies.contains_key(&placed.object);
            let saved = (!is_known).then(|| copy_of(self.doc, placed)).flatten();
            if !is_known && saved.is_none() {
                return cut("img", placed.bbox);
            }
            Some(Picture {
                bbox: placed.bbox,
                kind: "img",
                copied: Some(placed.object),
                saved,
            })
        }));
        pictures
    }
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
    let is_in_printing_inks = matches!(image.color, Some(ColorModel::Direct(Components::Cmyk)));
    let picture = stored_picture(doc, image.id).ok_or("no stream")?;
    match picture.filters_left.as_slice() {
        [] => {
            let alpha = image.alpha(doc);
            let png = encode_raw_image_to_png(image, &picture.bytes, alpha.as_deref())?;
            Ok(("png", png))
        }
        [b"DCTDecode"] if !is_in_printing_inks => Ok(("jpg", picture.bytes)),
        [filter, ..] => Err(format!(
            "unsupported image filter {}",
            String::from_utf8_lossy(filter)
        )),
    }
}

fn stored_picture(doc: &Document, id: ObjectId) -> Option<DecodedStream<'_>> {
    Some(decode_stream(
        doc,
        doc.get_object(id).ok()?.as_stream().ok()?,
    ))
}

fn samples(doc: &Document, id: ObjectId) -> Option<Vec<u8>> {
    let picture = stored_picture(doc, id)?;
    picture.filters_left.is_empty().then_some(picture.bytes)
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
    fn a_picture_shown_both_ways_up_is_saved_both_ways() {
        let dark_above_light = [vec![0; 12 * 24], vec![200; 12 * 24]].concat();
        let mut doc = Document::with_version("1.7");
        let picture = picture(&mut doc, "DeviceGray".into(), dark_above_light, None);

        let saved = saved(
            doc,
            &[
                (picture, UPRIGHT),
                (picture, "q 100 0 0 -50 20 80 cm /P Do Q"),
            ],
        );

        let top_is_dark = |page: usize| {
            let image = &saved[page][0];
            image.get_pixel(image.width() / 2, image.height() / 4).0[0] < 10
        };
        assert_eq!([top_is_dark(0), top_is_dark(1)], [true, false]);
    }

    #[test]
    fn each_page_of_a_long_book_keeps_its_own_picture() {
        let shades: Vec<u8> = (0..150).collect();
        let mut doc = Document::with_version("1.7");
        let pages: Vec<_> = shades
            .iter()
            .map(|&shade| {
                let samples = [vec![shade; 12 * 24], vec![255; 12 * 24]].concat();
                let picture = picture(&mut doc, "DeviceGray".into(), samples, None);
                (picture, UPRIGHT)
            })
            .collect();

        let saved = saved(doc, &pages);

        let shade_of = |page: &Vec<image::GrayImage>| page[0].get_pixel(9, 3).0[0];
        assert_eq!(saved.iter().map(shade_of).collect::<Vec<_>>(), shades);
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
    fn a_jpeg_inside_another_filter_is_saved_as_the_jpeg_it_is() {
        let jpeg = [&[0xFF, 0xD8][..], &[7; 200]].concat();
        let mut stored = lopdf::Stream::new(
            dictionary! { "Width" => 24, "Height" => 24, "ColorSpace" => "DeviceGray" },
            jpeg.clone(),
        );
        stored.compress().unwrap();
        let filters = vec!["FlateDecode".into(), "DCTDecode".into()];
        stored.dict.set("Filter", filters);
        let mut doc = Document::new();
        let id = doc.add_object(stored);

        let picture = encode_image(&doc, &ImageObject::read(&doc, id).unwrap());

        assert_eq!(picture, Ok(("jpg", jpeg)));
    }

    #[test]
    fn a_picture_whose_values_are_objects_of_their_own_is_read_through_them() {
        let each_row_adds_to_the_one_above = [[vec![2], vec![100; 24]], [vec![2], vec![1; 24]]]
            .map(|row| row.concat())
            .concat();
        let mut stored = lopdf::Stream::new(
            dictionary! {
                "Width" => 24, "Height" => 2, "ColorSpace" => "DeviceGray",
                "BitsPerComponent" => 8,
                "DecodeParms" => dictionary! { "Predictor" => 15, "Columns" => 24 },
            },
            each_row_adds_to_the_one_above,
        );
        stored.compress().unwrap();
        assert!(stored.dict.has(b"Filter"));
        let mut doc = Document::new();
        for (_, value) in stored.dict.iter_mut() {
            *value = doc.add_object(value.clone()).into();
        }
        let id = doc.add_object(stored);

        let (_, png) = encode_image(&doc, &ImageObject::read(&doc, id).unwrap()).unwrap();

        let pixels = image::load_from_memory(&png).unwrap().into_luma8();
        assert_eq!(pixels.into_raw(), [[100; 24], [101; 24]].concat());
    }

    #[test]
    fn the_title_of_a_document_may_be_an_object_of_its_own() {
        let mut doc = Document::new();
        let title = doc.add_object(Object::string_literal("Sample Title"));
        let info = dictionary! { "Title" => title };

        let title = info_value(&doc, &info, b"Title");

        assert_eq!(title.as_deref(), Some("Sample Title"));
    }
}
