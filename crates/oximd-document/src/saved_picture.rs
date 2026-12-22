use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{DynamicImage, Rgb, RgbImage};
use pic_scale::{ImageStore, ImageStoreMut, ResamplingFunction, Scaler};
use png::{BitDepth, ColorType, Compression, Encoder, Filter};

const LONGEST_SIDE: u32 = 1_600;
const STEP_OF_INK: u8 = 17;
const STEPS_OF_INK: usize = 16;
const JPEG_QUALITY: u8 = 85;

pub(crate) type SavedPicture = (&'static str, Vec<u8>);

pub(crate) fn lighter(png: Vec<u8>) -> SavedPicture {
    let on_a_screen = image::load_from_memory(&png)
        .ok()
        .and_then(|picture| for_a_screen(picture.into_rgb8()));
    match on_a_screen {
        Some(seen) if seen.1.len() < png.len() => seen,
        _ => ("png", png),
    }
}

pub(crate) fn for_a_screen(image: RgbImage) -> Option<SavedPicture> {
    encode(&no_larger_than_a_screen(image)?)
}

fn no_larger_than_a_screen(image: RgbImage) -> Option<RgbImage> {
    let (width, height) = image.dimensions();
    let longest = width.max(height);
    if longest <= LONGEST_SIDE {
        return Some(image);
    }
    let shrunk = |side: u32| (side * LONGEST_SIDE / longest).max(1);
    let mut small = RgbImage::new(shrunk(width), shrunk(height));
    let (small_width, small_height) = (shrunk(width) as usize, shrunk(height) as usize);
    let from = ImageStore::<u8, 3>::borrow(&image, width as usize, height as usize).ok()?;
    let mut to = ImageStoreMut::borrow(&mut small, small_width, small_height).ok()?;
    let plan = Scaler::new(ResamplingFunction::Bilinear)
        .plan_rgb_resampling(from.size(), to.size())
        .ok()?;
    plan.resample(&from, &mut to).ok()?;
    Some(small)
}

fn encode(image: &RgbImage) -> Option<SavedPicture> {
    if let Some(png) = in_few_colors(image) {
        return Some(("png", png));
    }
    let has_color = image.pixels().any(|Rgb([r, g, b])| r != g || g != b);
    let image = DynamicImage::ImageRgb8(image.clone());
    let image = if has_color {
        image
    } else {
        DynamicImage::ImageLuma8(image.into_luma8())
    };
    let mut png = Cursor::new(Vec::new());
    image
        .write_with_encoder(PngEncoder::new_with_quality(
            &mut png,
            CompressionType::Default,
            FilterType::Adaptive,
        ))
        .ok()?;
    let mut jpeg = Cursor::new(Vec::new());
    image
        .write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY))
        .ok()?;
    let (png, jpeg) = (png.into_inner(), jpeg.into_inner());
    Some(if 2 * jpeg.len() < png.len() {
        ("jpg", jpeg)
    } else {
        ("png", png)
    })
}

fn in_few_colors(image: &RgbImage) -> Option<Vec<u8>> {
    let (width, height) = image.dimensions();
    let neighbors = image.pixels().zip(image.pixels().skip(1));
    let repeated = neighbors.filter(|(pixel, next)| pixel == next).count();
    if 2 * repeated < image.pixels().len() {
        return None;
    }
    let mut index_of = [None; STEPS_OF_INK.pow(3)];
    let mut sums: Vec<([u32; 3], u32)> = Vec::new();
    let mut indexes = Vec::with_capacity(image.pixels().len());
    for Rgb(pixel) in image.pixels() {
        let steps = pixel.map(|ink| ink.saturating_add(STEP_OF_INK / 2) / STEP_OF_INK);
        let color = steps
            .iter()
            .fold(0, |color, &step| color * STEPS_OF_INK + usize::from(step));
        let index = match index_of[color] {
            Some(index) => index,
            None => {
                let index = u8::try_from(sums.len()).ok()?;
                index_of[color] = Some(index);
                sums.push(([0; 3], 0));
                index
            }
        };
        let (sum, count) = &mut sums[usize::from(index)];
        *sum = std::array::from_fn(|ink| sum[ink] + u32::from(pixel[ink]));
        *count += 1;
        indexes.push(index);
    }
    let half_a_byte_is_enough = sums.len() <= 16;
    let mut palette: Vec<u8> = Vec::new();
    for (sum, count) in sums {
        palette.extend(sum.map(|ink| ((ink + count / 2) / count) as u8));
    }
    let rows = if half_a_byte_is_enough {
        let packed = |pair: &[u8]| pair[0] << 4 | pair.get(1).unwrap_or(&0);
        let rows = indexes.chunks(width as usize);
        rows.flat_map(|row| row.chunks(2).map(packed)).collect()
    } else {
        indexes
    };
    let mut png = Vec::new();
    let mut encoder = Encoder::new(&mut png, width, height);
    encoder.set_color(ColorType::Indexed);
    encoder.set_depth(if half_a_byte_is_enough {
        BitDepth::Four
    } else {
        BitDepth::Eight
    });
    encoder.set_palette(palette);
    encoder.set_compression(Compression::Balanced);
    encoder.set_filter(Filter::NoFilter);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&rows).ok()?;
    writer.finish().ok()?;
    Some(png)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GenericImageView, ImageFormat, imageops};

    #[test]
    fn a_drawing_keeps_its_lines_and_colors_in_a_palette() {
        for colors in [2, 40] {
            let drawing = RgbImage::from_fn(9, 400, |x, y| match y % colors {
                0 => Rgb([255; 3]),
                y => Rgb([
                    0,
                    17 * (y % 15) as u8,
                    if x < 5 { 0 } else { 17 * (y / 15) as u8 },
                ]),
            });

            let (extension, bytes) = encode(&drawing).unwrap();

            assert_eq!(extension, "png");
            assert_eq!(bytes[25], 3, "indexed");
            let read = image::load_from_memory(&bytes).unwrap().into_rgb8();
            assert!(read == drawing);
        }
    }

    #[test]
    fn the_plain_areas_of_a_drawing_keep_their_own_color() {
        let (paper, ground) = (Rgb([255; 3]), Rgb([243, 244, 248]));
        let drawing = RgbImage::from_fn(400, 400, |x, _| if x < 200 { paper } else { ground });

        let (_, bytes) = encode(&drawing).unwrap();

        let read = image::load_from_memory(&bytes).unwrap().into_rgb8();
        assert_eq!([read[(100, 9)], read[(300, 9)]], [paper, ground]);
    }

    #[test]
    fn a_photo_is_no_drawing() {
        let noise = |seed: u32| (seed.wrapping_mul(2_654_435_761) >> 30) as u8;
        let photo = RgbImage::from_fn(200, 200, |x, y| {
            let light = (x / 2 + y / 3) as u8;
            Rgb([
                light + noise(x * 211 + y),
                light + noise(x + 977 * y),
                light,
            ])
        });

        let (extension, _) = encode(&photo).unwrap();

        assert!(in_few_colors(&photo).is_none());
        assert_eq!(extension, "jpg");
    }

    #[test]
    fn a_copy_is_shrunk_too() {
        let shades = RgbImage::from_fn(3_200, 800, |x, y| Rgb([(x / 8 + y / 8) as u8; 3]));
        let mut png = Cursor::new(Vec::new());
        shades.write_to(&mut png, ImageFormat::Png).unwrap();

        let (_, bytes) = lighter(png.into_inner());

        let saved = image::load_from_memory(&bytes).unwrap();
        assert_eq!(saved.dimensions(), (1_600, 400));
    }

    #[test]
    fn a_whole_page_is_shrunk_to_what_a_screen_shows() {
        let page = RgbImage::from_pixel(2_400, 3_200, Rgb([255; 3]));

        let seen = no_larger_than_a_screen(page).unwrap();

        assert_eq!(seen.dimensions(), (1_200, 1_600));
    }

    #[test]
    fn a_shrunk_picture_keeps_its_shades() {
        let picture = RgbImage::from_fn(2_000, 500, |x, y| {
            let square = (x / 7 + y / 5) % 2 * 255;
            Rgb([x / 8, y / 2, square].map(|ink| ink as u8))
        });

        let small = no_larger_than_a_screen(picture.clone()).unwrap();

        let slow = imageops::resize(&picture, 1_600, 400, imageops::FilterType::Triangle);
        assert_eq!(small.dimensions(), slow.dimensions());
        let apart = small.iter().zip(slow.iter()).map(|(a, b)| a.abs_diff(*b));
        assert!(apart.max() <= Some(1));
    }
}
