mod palette;

use std::io::Cursor;

use image::{ColorType, ImageFormat, write_buffer_with_format};
use lopdf::{Document, Object, ObjectId};
use oximd_core::Bbox;

use super::area;
use super::saved_picture::SavedPicture;
use crate::objects::{as_i64, i64_at, numbers_at, resolve};
use crate::page_images::PageImages;
use crate::stream::{DecodedStream, decode_stream};

const MIN_IMAGE_DIMENSION: i64 = 24;
/// Decoding a larger picture only to see whether it is blank would slow down a scanned book.
const MAX_PIXELS_TO_LOOK_AT: i64 = 1_000_000;
const LETTER_INK_SQUARE_POINTS: f64 = 4.0;
const MAX_IMAGE_PIXELS: u64 = 40_000_000;
const BYTES_PER_PIXEL: u64 = 4;

pub(super) struct ImageObject {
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
    pub(super) fn read(doc: &Document, id: ObjectId) -> Option<Self> {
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

    pub(super) fn is_content(&self) -> bool {
        self.width >= MIN_IMAGE_DIMENSION && self.height >= MIN_IMAGE_DIMENSION
    }

    pub(super) fn is_seen_as_stored(&self, doc: &Document) -> bool {
        let is_opaque = |mask| {
            samples(doc, mask)
                .is_some_and(|samples| samples.iter().all(|&sample| sample == u8::MAX))
        };
        self.color.is_some() && !self.has_cutout && self.soft_mask.is_none_or(is_opaque)
    }

    pub(super) fn has_less_ink_than_a_letter(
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

pub(super) fn encode_image(doc: &Document, image: &ImageObject) -> Result<SavedPicture, String> {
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

pub(super) fn decode_within_budget(bytes: &[u8]) -> Option<image::DynamicImage> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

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
}
