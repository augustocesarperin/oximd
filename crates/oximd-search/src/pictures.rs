use std::fs;
use std::io::Cursor;
use std::ops::Range;
use std::path::{Component, Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, ImageResult, Rgb, RgbImage};
use percent_encoding::percent_decode_str;

const MAX_FILE_BYTES: u64 = 32 << 20;
const MAX_BYTES_SENT: usize = 300 << 10;
const JPEG_QUALITY: u8 = 85;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Link<'a> {
    pub(super) range: Range<usize>,
    pub(super) alt: &'a str,
    pub(super) target: &'a str,
}

pub(super) fn links_in(text: &str) -> Vec<Link<'_>> {
    let mut links = Vec::new();
    let mut from = 0;
    while let Some(found) = text[from..].find("![") {
        let start = from + found;
        from = start + "![".len();
        let Some((alt, rest)) = text[from..].split_once("](") else {
            break;
        };
        let Some(length) = end_of_target(rest) else {
            continue;
        };
        let target = &rest[..length];
        if alt.contains("\n\n") || target.contains('\n') {
            continue;
        }
        from += alt.len() + "](".len() + length + ")".len();
        links.push(Link {
            range: start..from,
            alt,
            target,
        });
    }
    links
}

pub(super) fn end_of_target(text: &str) -> Option<usize> {
    let mut depth = 0;
    text.find(|ch| {
        match ch {
            '(' => depth += 1,
            ')' if depth == 0 => return true,
            ')' => depth -= 1,
            _ => {}
        }
        false
    })
}

pub(super) fn without_pictures(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut from = 0;
    for link in links_in(text) {
        kept.push_str(&text[from..link.range.start]);
        from = link.range.end;
    }
    kept.push_str(&text[from..]);
    kept
}

#[derive(Debug, PartialEq, Eq)]
pub struct Picture {
    pub mime: &'static str,
    pub base64: String,
}

pub(super) fn load(folder: &Path, target: &str, longest_side: u32) -> Option<Picture> {
    let bytes = bytes_below(folder, target)?;
    let format = image::guess_format(&bytes).ok()?;
    let (format, bytes) = fitted(bytes, format, longest_side).ok()?;
    let mime = match format {
        ImageFormat::Png => "image/png",
        ImageFormat::Jpeg => "image/jpeg",
        ImageFormat::Gif => "image/gif",
        ImageFormat::WebP => "image/webp",
        _ => return None,
    };
    Some(Picture {
        mime,
        base64: STANDARD.encode(bytes),
    })
}

pub(super) fn file_below(folder: &Path, target: &str) -> Option<PathBuf> {
    let target = target.split(" \"").next()?.trim();
    let target = target
        .strip_prefix('<')
        .and_then(|target| target.strip_suffix('>'))
        .unwrap_or(target);
    let name = percent_decode_str(target).decode_utf8().ok()?;
    let name = Path::new(name.as_ref());
    let stays_below = name
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    let path = folder.join(name);
    (stays_below && path.is_file()).then_some(path)
}

fn bytes_below(folder: &Path, target: &str) -> Option<Vec<u8>> {
    let file = file_below(folder, target)?;
    let is_small_enough = fs::metadata(&file).ok()?.len() <= MAX_FILE_BYTES;
    is_small_enough.then(|| fs::read(&file).ok()).flatten()
}

fn fitted(
    bytes: Vec<u8>,
    format: ImageFormat,
    longest_side: u32,
) -> ImageResult<(ImageFormat, Vec<u8>)> {
    let decoder = ImageReader::with_format(Cursor::new(&bytes), format).into_decoder()?;
    let is_see_through = decoder.color_type().has_alpha();
    let mut picture = DynamicImage::from_decoder(decoder)?;
    let is_too_large = picture.width().max(picture.height()) > longest_side;
    if !is_see_through && !is_too_large && bytes.len() <= MAX_BYTES_SENT {
        return Ok((format, bytes));
    }
    if is_too_large {
        picture = picture.resize(longest_side, longest_side, FilterType::CatmullRom);
    }
    let picture = if is_see_through {
        on_white(&picture)
    } else {
        picture.into_rgb8()
    };
    if format != ImageFormat::Jpeg {
        let mut drawing = Vec::new();
        picture.write_to(&mut Cursor::new(&mut drawing), ImageFormat::Png)?;
        if drawing.len() <= MAX_BYTES_SENT {
            return Ok((ImageFormat::Png, drawing));
        }
    }
    let mut photograph = Vec::new();
    JpegEncoder::new_with_quality(&mut photograph, JPEG_QUALITY).encode_image(&picture)?;
    Ok((ImageFormat::Jpeg, photograph))
}

fn on_white(picture: &DynamicImage) -> RgbImage {
    let picture = picture.to_rgba8();
    RgbImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [red, green, blue, alpha] = picture.get_pixel(x, y).0.map(u16::from);
        Rgb([red, green, blue].map(|part| {
            let mixed = (part * alpha + 255 * (255 - alpha)) / 255;
            u8::try_from(mixed).unwrap_or(u8::MAX)
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn scratch(name: &str) -> std::path::PathBuf {
        let folder =
            std::env::temp_dir().join(format!("oximd_pictures_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("book_assets")).unwrap();
        folder
    }

    fn seen(picture: &Picture) -> DynamicImage {
        image::load_from_memory(&STANDARD.decode(&picture.base64).unwrap()).unwrap()
    }

    #[test]
    fn pictures_are_found_among_the_words() {
        let text = "See ![](a.png) and ![a [new] saw](b/c%20(1).png \"Saw\").\n![open](x";
        let links: Vec<(&str, &str)> = links_in(text)
            .iter()
            .map(|link| (link.alt, link.target))
            .collect();
        assert_eq!(
            links,
            [("", "a.png"), ("a [new] saw", "b/c%20(1).png \"Saw\"")]
        );
        assert_eq!(without_pictures(text), "See  and .\n![open](x");
        assert_eq!(links_in("![one\n\ntwo](a.png)"), []);
    }

    #[test]
    fn a_small_picture_is_sent_as_it_is_and_a_large_one_is_made_smaller() {
        let folder = scratch("sizes");
        let photo = RgbImage::from_fn(90, 30, |x, y| Rgb([x as u8, y as u8, 7]));
        photo.save(folder.join("book_assets/a saw.jpg")).unwrap();
        let bytes = fs::read(folder.join("book_assets/a saw.jpg")).unwrap();
        let whole = load(&folder, "book_assets/a%20saw.jpg", 90).unwrap();
        assert_eq!(whole.mime, "image/jpeg");
        assert_eq!(STANDARD.decode(&whole.base64).unwrap(), bytes);
        let smaller = seen(&load(&folder, "<book_assets/a saw.jpg>", 45).unwrap());
        assert_eq!((smaller.width(), smaller.height()), (45, 15));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_drawing_without_a_background_gets_a_white_one() {
        let folder = scratch("see_through");
        let ink = |x: u32| if x < 4 { 255 } else { 0 };
        RgbaImage::from_fn(8, 2, |x, _| Rgba([0, 0, 0, ink(x)]))
            .save(folder.join("sum.png"))
            .unwrap();
        let picture = load(&folder, "sum.png", 100).unwrap();
        assert_eq!(picture.mime, "image/png");
        let colours = seen(&picture).into_rgb8();
        assert_eq!(colours.get_pixel(0, 0).0, [0; 3]);
        assert_eq!(colours.get_pixel(7, 1).0, [255; 3]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn every_kind_of_picture_is_fitted_and_a_damaged_one_is_left_out() {
        let folder = scratch("kinds");
        let photo = RgbImage::from_fn(90, 30, |x, y| Rgb([x as u8, y as u8, 7]));
        for name in ["a.gif", "a.webp", "a.png", "a.jpg"] {
            let path = folder.join(name);
            photo.save(&path).unwrap();
            let picture = seen(&load(&folder, name, 45).unwrap());
            assert_eq!((picture.width(), picture.height()), (45, 15), "{name}");
            let whole = fs::read(&path).unwrap();
            fs::write(&path, &whole[..whole.len() / 2]).unwrap();
            assert_eq!(load(&folder, name, 90), None, "{name}");
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_pictures_below_the_folder_of_the_text_are_read() {
        let folder = scratch("below");
        RgbImage::new(2, 2).save(folder.join("out.png")).unwrap();
        fs::write(folder.join("book_assets/notes.png"), "no picture").unwrap();
        let book = folder.join("book_assets");
        let absolute = folder.join("out.png").to_string_lossy().into_owned();
        assert!(load(&folder, "./out.png", 100).is_some());
        for target in [
            "../out.png",
            "%2e%2e/out.png",
            &absolute,
            "//host/share/out.png",
            "https://example.org/out.png",
            "notes.png",
            "missing.png",
            "",
        ] {
            assert_eq!(load(&book, target, 100), None, "{target}");
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
