use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use image::{DynamicImage, ImageDecoder, ImageError, ImageReader, Rgb, RgbImage};
use lopdf::{Document, Object, Stream, dictionary};
use oximd_core::Error;

const POINTS_PER_INCH: f32 = 72.0;
const SHEET_INCHES: f32 = 11.7;
const LEAST_DPI: f32 = 96.0;
const MOST_DPI: f32 = 300.0;

type PictureReader = ImageReader<BufReader<File>>;

pub fn is_picture(path: &Path) -> bool {
    let format = reader(path).ok().and_then(|reader| reader.format());
    format.is_some_and(|format| format.reading_enabled())
}

/// Puts a picture on a page about as long as a sheet of paper, so that it is read like a scan.
pub fn save_picture_as_pdf(picture: &Path, pdf: &Path) -> Result<(), Error> {
    let image = upright(reader(picture)?)
        .map_err(|error| Error::Conversion(format!("the picture cannot be read: {error}")))?;
    let image = on_white(image);
    let (width, height) = image.dimensions();
    let dpi = (width.max(height) as f32 / SHEET_INCHES).clamp(LEAST_DPI, MOST_DPI);
    let points = |pixels: u32| pixels as f32 * POINTS_PER_INCH / dpi;
    let drawing = format!(
        "{} 0 0 {} 0 0 cm /Picture Do",
        points(width),
        points(height)
    );

    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let form = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Image",
        "Width" => i64::from(width),
        "Height" => i64::from(height),
        "ColorSpace" => "DeviceRGB",
        "BitsPerComponent" => 8,
    };
    let picture = doc.add_object(Stream::new(form, image.into_raw()));
    let contents = doc.add_object(Stream::new(dictionary! {}, drawing.into_bytes()));
    let page = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages,
        "MediaBox" => vec![0.into(), 0.into(), points(width).into(), points(height).into()],
        "Resources" => dictionary! { "XObject" => dictionary! { "Picture" => picture } },
        "Contents" => contents,
    });
    doc.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page.into()],
            "Count" => 1,
        }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    doc.save(pdf)?;
    Ok(())
}

fn reader(path: &Path) -> Result<PictureReader, Error> {
    let file = File::open(path).map_err(|error| Error::opening(path, error))?;
    Ok(ImageReader::new(BufReader::new(file)).with_guessed_format()?)
}

fn upright(reader: PictureReader) -> Result<DynamicImage, ImageError> {
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn on_white(image: DynamicImage) -> RgbImage {
    if !image.color().has_alpha() {
        return image.into_rgb8();
    }
    let image = image.into_rgba8();
    RgbImage::from_fn(image.width(), image.height(), |x, y| {
        let [red, green, blue, opacity] = image.get_pixel(x, y).0.map(u32::from);
        let blend = |ink: u32| ((ink * opacity + 255 * (255 - opacity)) / 255) as u8;
        Rgb([blend(red), blend(green), blend(blue)])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PageImages;
    use image::codecs::jpeg::JpegEncoder;
    use image::{ExtendedColorType, ImageEncoder, Rgba, RgbaImage};

    const TURNED_BY_THE_CAMERA: &[u8] =
        b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";

    fn page_of(name: &str, save: impl FnOnce(&Path)) -> RgbImage {
        let folder = std::env::temp_dir().join(format!("oximd-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (picture, pdf) = (folder.join(name), folder.join("page.pdf"));
        save(&picture);
        assert!(is_picture(&picture) && !is_picture(&folder.join("missing.png")));
        save_picture_as_pdf(&picture, &pdf).unwrap();
        assert!(!is_picture(&pdf));
        let pages = PageImages::open(&pdf.to_string_lossy(), None, MOST_DPI).unwrap();
        let page = pages.image(0).unwrap().pixels;
        std::fs::remove_dir_all(&folder).unwrap();
        page
    }

    #[test]
    fn a_photo_stands_as_the_camera_was_held() {
        let page = page_of("photo.jpg", |path| {
            let mut encoder = JpegEncoder::new(File::create(path).unwrap());
            encoder
                .set_exif_metadata(TURNED_BY_THE_CAMERA.to_vec())
                .unwrap();
            let gray = vec![90; 40 * 20 * 3];
            encoder
                .write_image(&gray, 40, 20, ExtendedColorType::Rgb8)
                .unwrap();
        });
        assert_eq!(page.width() * 2, page.height());
    }

    #[test]
    fn what_shows_through_a_picture_is_white_paper() {
        let page = page_of("clear.png", |path| {
            RgbaImage::from_pixel(300, 200, Rgba([0, 0, 0, 0]))
                .save(path)
                .unwrap();
        });
        let middle = page.get_pixel(page.width() / 2, page.height() / 2);
        assert_eq!(middle, &Rgb([255, 255, 255]));
    }
}
