mod page_cutter;
mod saved_picture;
mod stored;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use image::ImageFormat;
use lopdf::{Document, Object, ObjectId};
use oximd_core::{Bbox, Error, PageSignals, PlacedImage, bbox_intersection, bbox_union};
use rayon::prelude::*;

use crate::open_document;
use crate::page_images::PageImages;
use page_cutter::{DPI, PageCutter};
use saved_picture::{SavedPicture, lighter};
use stored::{ImageObject, decode_within_budget, encode_image};

pub const MAX_IMAGES_PER_PAGE: usize = 40;
const MAX_IMAGES_PER_DOCUMENT: usize = 2000;
const DECORATION_MIN_PAGES: usize = 3;
const SAME_SIDE_POINTS: f64 = 1.0;
const PAGES_AT_ONCE: usize = 8;
const PAGES_FOR_EACH_THREAD: usize = 8;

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
    let doc = match open_document(input_pdf, pdf_password) {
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

    let doc = match open_document(input_pdf, pdf_password) {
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

#[cfg(test)]
mod tests;
