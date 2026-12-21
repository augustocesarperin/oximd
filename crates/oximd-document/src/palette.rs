//! Indexed PDF and PNG rows have the same packing, including padding to whole bytes.
//! Translate the small color table, not millions of individual pixels.
use super::{ImageObject, MAX_IMAGE_PIXELS, resolve};
use lopdf::{Dictionary, Document, Object};
use png::{BitDepth, ColorType, Encoder};

pub(super) fn decode_range(doc: &Document, dict: &Dictionary) -> Option<[f64; 2]> {
    let [low, high] = resolve(doc, dict.get(b"Decode").ok()?)?
        .as_array()
        .ok()?
        .as_slice()
    else {
        return None;
    };
    let number = |obj| match resolve(doc, obj)? {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) if r.is_finite() => Some(*r),
        _ => None,
    };
    Some([number(low)?, number(high)?])
}

pub(super) fn encode(
    image: &ImageObject,
    rgb: &[u8],
    raw: &[u8],
    alpha: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let bits = image.bits_per_component.unwrap_or(8);
    let depth = match bits {
        1 => BitDepth::One,
        2 => BitDepth::Two,
        4 => BitDepth::Four,
        8 => BitDepth::Eight,
        _ => return Err(format!("unsupported indexed BitsPerComponent {bits}")),
    };
    let (width, height) = (image.width as u32, image.height as u32);
    let bits = bits as usize;
    let stride = (u64::from(width) * bits as u64).div_ceil(8);
    let raw = usize::try_from(stride * u64::from(height))
        .ok()
        .filter(|&size| size > 0)
        .and_then(|size| raw.get(..size))
        .ok_or("invalid packed image size")?;

    let max = (1usize << bits) - 1;
    let [start, end] = image.index_range.unwrap_or([0.0, max as f64]);
    let colors = rgb.as_chunks::<3>().0;
    let mut palette = Vec::with_capacity(3 * (max + 1));
    for i in 0..=max {
        let index = (start + (end - start) * i as f64 / max as f64).round() as usize;
        palette.extend_from_slice(&colors[index.min(colors.len() - 1)]);
    }

    let mut out = Vec::new();
    let mut encoder = Encoder::new(&mut out, width, height);
    encoder.set_compression(png::Compression::Fast);
    let rgba;
    let pixels = if let Some(alpha) = alpha {
        let count = u64::from(width) * u64::from(height);
        if count > MAX_IMAGE_PIXELS || count != alpha.len() as u64 {
            return Err("invalid or oversized indexed soft mask".into());
        }
        encoder.set_color(ColorType::Rgba);
        let mut data = Vec::with_capacity(4 * alpha.len());
        for (row, mask) in raw
            .chunks_exact(stride as usize)
            .zip(alpha.chunks_exact(width as usize))
        {
            for (x, &opacity) in mask.iter().enumerate() {
                let offset = x * bits;
                let value = row[offset / 8] >> (8 - bits - offset % 8);
                let index = (usize::from(value) & max) * 3;
                data.extend_from_slice(&palette[index..index + 3]);
                data.push(opacity);
            }
        }
        rgba = data;
        &rgba
    } else {
        encoder.set_color(ColorType::Indexed);
        encoder.set_depth(depth);
        encoder.set_palette(palette);
        raw
    };
    let mut writer = encoder.write_header().map_err(|err| err.to_string())?;
    writer
        .write_image_data(pixels)
        .map_err(|err| err.to_string())?;
    writer.finish().map_err(|err| err.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encode_image;
    use lopdf::{Stream, StringFormat, dictionary};

    #[test]
    fn packed_rows_preserve_colors_padding_and_decode_direction() {
        for (bits, raw) in [
            (1, vec![0b0101_1111, 0b1011_1111]),
            (2, vec![0b0001_0011, 0b0100_0111]),
            (4, vec![0x01, 0x0F, 0x10, 0x1F]),
            (8, vec![0, 1, 0, 1, 0, 1]),
        ] {
            let mut doc = Document::new();
            let id = doc.add_object(Stream::new(
                dictionary! {
                    "Width" => 3, "Height" => 2,
                    "BitsPerComponent" => bits,
                    "ColorSpace" => vec![
                        Object::Name(b"Indexed".to_vec()),
                        Object::Name(b"DeviceGray".to_vec()),
                        Object::Integer(1),
                        Object::String(vec![10, 245], StringFormat::Hexadecimal),
                    ],
                },
                raw,
            ));
            let mut image = ImageObject::read(&doc, id).unwrap();
            let pixels = |image: &ImageObject| {
                let (_, bytes) = encode_image(&doc, image).unwrap();
                assert_eq!(bytes[24], bits as u8);
                image::load_from_memory(&bytes)
                    .unwrap()
                    .into_luma8()
                    .into_raw()
            };
            assert_eq!(pixels(&image), [10, 245, 10, 245, 10, 245]);
            image.index_range = Some([1.0, 2.0 - (1 << bits) as f64]);
            assert_eq!(pixels(&image), [245, 10, 245, 10, 245, 10]);
        }
    }
}
