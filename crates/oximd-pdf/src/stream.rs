use std::borrow::Cow;
use std::io::Read;

use flate2::read::ZlibDecoder;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use weezl::{BitOrder, LzwStatus, decode::Decoder};

use crate::objects::{as_dict, i64_at, resolve};

const MAX_DECODED_STREAM_BYTES: usize = 128 << 20;
const MAX_PAGE_CONTENT_BYTES: usize = 256 << 20;

pub struct DecodedStream<'a> {
    pub bytes: Vec<u8>,
    pub filters_left: Vec<&'a [u8]>,
}

pub fn decode_stream<'a>(doc: &'a Document, stream: &'a Stream) -> DecodedStream<'a> {
    decode_stream_up_to(doc, stream, MAX_DECODED_STREAM_BYTES)
}

pub(crate) fn decode_stream_up_to<'a>(
    doc: &'a Document,
    stream: &'a Stream,
    cap: usize,
) -> DecodedStream<'a> {
    let mut filters = filters_of(doc, &stream.dict);
    let params = filter_params(doc, &stream.dict, filters.len());
    let mut bytes = Cow::Borrowed(stream.content.as_slice());
    let mut undone = 0;
    for (filter, params) in filters.iter().zip(params) {
        let Some(decoded) = apply_filter(doc, filter, &bytes, params, cap) else {
            break;
        };
        bytes = Cow::Owned(decoded);
        undone += 1;
    }
    let mut bytes = bytes.into_owned();
    bytes.truncate(cap);
    DecodedStream {
        bytes,
        filters_left: filters.split_off(undone),
    }
}

fn filters_of<'a>(doc: &'a Document, dict: &'a Dictionary) -> Vec<&'a [u8]> {
    match dict.get(b"Filter").map(|filter| resolve(doc, filter)) {
        Ok(Object::Name(name)) => vec![name],
        Ok(Object::Array(items)) => items
            .iter()
            .filter_map(|item| resolve(doc, item).as_name().ok())
            .collect(),
        _ => Vec::new(),
    }
}

pub(crate) struct PageContent {
    pub bytes: Vec<u8>,
    pub filter_failed: bool,
}

pub(crate) fn page_content(doc: &Document, page_id: ObjectId) -> PageContent {
    let mut content = Vec::new();
    let mut filter_failed = false;
    for stream in doc
        .get_page_contents(page_id)
        .into_iter()
        .filter_map(|id| doc.get_object(id).and_then(Object::as_stream).ok())
    {
        if content.len() >= MAX_PAGE_CONTENT_BYTES {
            break;
        }
        if !content.is_empty() {
            content.push(b'\n');
        }
        let decoded = decode_stream(doc, stream);
        filter_failed |= !decoded.filters_left.is_empty();
        content.extend(decoded.bytes);
    }
    content.truncate(MAX_PAGE_CONTENT_BYTES);
    PageContent {
        bytes: content,
        filter_failed,
    }
}

fn filter_params<'a>(
    doc: &'a Document,
    dict: &'a Dictionary,
    count: usize,
) -> Vec<Option<&'a Dictionary>> {
    match dict.get(b"DecodeParms").map(|params| resolve(doc, params)) {
        Ok(Object::Dictionary(params)) => vec![Some(params); count],
        Ok(Object::Array(items)) => (0..count).map(|i| as_dict(doc, items.get(i)?)).collect(),
        _ => vec![None; count],
    }
}

fn apply_filter(
    doc: &Document,
    name: &[u8],
    data: &[u8],
    params: Option<&Dictionary>,
    cap: usize,
) -> Option<Vec<u8>> {
    let decoded = match name {
        b"FlateDecode" | b"Fl" => undo_predictor(doc, inflate(data, cap)?, params),
        b"LZWDecode" | b"LZW" => {
            undo_predictor(doc, lzw(data, early_change(doc, params), cap), params)
        }
        b"ASCII85Decode" | b"A85" => ascii85(data),
        b"ASCIIHexDecode" | b"AHx" => ascii_hex(data),
        b"RunLengthDecode" | b"RL" => run_length(data, cap),
        _ => return None,
    };
    Some(decoded)
}

fn inflate(data: &[u8], cap: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let read = ZlibDecoder::new(data)
        .take(cap as u64)
        .read_to_end(&mut out);
    (read.is_ok() || !out.is_empty()).then_some(out)
}

fn early_change(doc: &Document, params: Option<&Dictionary>) -> bool {
    params
        .and_then(|params| i64_at(doc, params, b"EarlyChange"))
        .is_none_or(|value| value != 0)
}

fn lzw(data: &[u8], early_change: bool, cap: usize) -> Vec<u8> {
    let mut decoder = if early_change {
        Decoder::with_tiff_size_switch(BitOrder::Msb, 8)
    } else {
        Decoder::new(BitOrder::Msb, 8)
    };
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    let mut input = data;
    while out.len() < cap {
        let step = decoder.decode_bytes(input, &mut buf);
        input = &input[step.consumed_in..];
        out.extend_from_slice(&buf[..step.consumed_out]);
        let progressed = step.consumed_in > 0 || step.consumed_out > 0;
        if !matches!(step.status, Ok(LzwStatus::Ok)) || !progressed {
            break;
        }
    }
    out.truncate(cap);
    out
}

fn ascii85(data: &[u8]) -> Vec<u8> {
    let start = data
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(data.len());
    let body = data[start..].strip_prefix(b"<~").unwrap_or(&data[start..]);
    let mut out = Vec::with_capacity(body.len() / 5 * 4 + 4);
    let mut group = [0u8; 5];
    let mut filled = 0;
    for &byte in body {
        match byte {
            b'~' => break,
            b'z' if filled == 0 => out.extend_from_slice(&[0; 4]),
            b'!'..=b'u' => {
                group[filled] = byte - b'!';
                filled += 1;
                if filled == 5 {
                    push_base85_group(&mut out, &group, 4);
                    filled = 0;
                }
            }
            _ => {}
        }
    }
    if filled > 1 {
        group[filled..].fill(84);
        push_base85_group(&mut out, &group, filled - 1);
    }
    out
}

fn push_base85_group(out: &mut Vec<u8>, group: &[u8; 5], bytes: usize) {
    let value = group.iter().fold(0u32, |acc, &digit| {
        acc.wrapping_mul(85).wrapping_add(u32::from(digit))
    });
    out.extend_from_slice(&value.to_be_bytes()[..bytes]);
}

fn ascii_hex(data: &[u8]) -> Vec<u8> {
    let digits: Vec<u8> = data
        .iter()
        .take_while(|&&byte| byte != b'>')
        .filter_map(|&byte| char::from(byte).to_digit(16))
        .map(|digit| digit as u8)
        .collect();
    digits
        .chunks(2)
        .map(|pair| pair[0] << 4 | pair.get(1).copied().unwrap_or(0))
        .collect()
}

fn run_length(data: &[u8], cap: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&length) = data.get(i) {
        if out.len() >= cap {
            break;
        }
        match length {
            128 => break,
            0..=127 => {
                let end = (i + 2 + usize::from(length)).min(data.len());
                out.extend_from_slice(&data[i + 1..end]);
                i = end;
            }
            _ => {
                let Some(&byte) = data.get(i + 1) else { break };
                out.resize(out.len() + 257 - usize::from(length), byte);
                i += 2;
            }
        }
    }
    out.truncate(cap);
    out
}

fn undo_predictor(doc: &Document, data: Vec<u8>, params: Option<&Dictionary>) -> Vec<u8> {
    let number = |key: &[u8]| i64_at(doc, params?, key);
    let predictor = number(b"Predictor").unwrap_or(1);
    if predictor < 2 {
        return data;
    }
    let param = |key: &[u8], default: u64| {
        number(key)
            .and_then(|value| u64::try_from(value).ok())
            .filter(|&value| value > 0)
            .unwrap_or(default)
            .min(1 << 24)
    };
    let bits_per_pixel = param(b"Colors", 1).saturating_mul(param(b"BitsPerComponent", 8));
    let pixel_bytes = bits_per_pixel.div_ceil(8) as usize;
    let row_bytes = bits_per_pixel
        .saturating_mul(param(b"Columns", 1))
        .div_ceil(8) as usize;
    if predictor == 2 {
        if bits_per_pixel % 8 == 0 {
            undo_tiff_predictor(data, row_bytes, pixel_bytes)
        } else {
            data
        }
    } else {
        undo_png_predictor(&data, row_bytes, pixel_bytes)
    }
}

fn undo_tiff_predictor(mut data: Vec<u8>, row_bytes: usize, pixel_bytes: usize) -> Vec<u8> {
    for row in data.chunks_mut(row_bytes) {
        for i in pixel_bytes..row.len() {
            row[i] = row[i].wrapping_add(row[i - pixel_bytes]);
        }
    }
    data
}

fn undo_png_predictor(data: &[u8], row_bytes: usize, pixel_bytes: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(data.len());
    let mut previous: Option<usize> = None;
    for chunk in data.chunks(row_bytes.saturating_add(1)) {
        let Some((&kind, encoded)) = chunk.split_first() else {
            break;
        };
        let start = out.len();
        let previous_len = previous.map_or(0, |p| start - p);
        for (i, &byte) in encoded.iter().enumerate() {
            let above = |offset: usize| match previous {
                Some(p) if offset < previous_len => out[p + offset],
                _ => 0,
            };
            let left = if i >= pixel_bytes {
                out[start + i - pixel_bytes]
            } else {
                0
            };
            let up = above(i);
            let up_left = if i >= pixel_bytes {
                above(i - pixel_bytes)
            } else {
                0
            };
            let predicted = match kind {
                1 => left,
                2 => up,
                3 => ((u16::from(left) + u16::from(up)) / 2) as u8,
                4 => paeth(left, up, up_left),
                _ => 0,
            };
            out.push(byte.wrapping_add(predicted));
        }
        previous = Some(start);
    }
    out
}

fn paeth(left: u8, up: u8, up_left: u8) -> u8 {
    let estimate = i16::from(left) + i16::from(up) - i16::from(up_left);
    let distance = |value: u8| (estimate - i16::from(value)).abs();
    if distance(left) <= distance(up) && distance(left) <= distance(up_left) {
        left
    } else if distance(up) <= distance(up_left) {
        up
    } else {
        up_left
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::{Compression, write::ZlibEncoder};
    use lopdf::{Stream, dictionary};

    use super::*;

    const TEXT: &[u8] = b"BT /F1 12 Tf 72 700 Td (Hello) Tj ET";

    fn zlib(data: &[u8]) -> Vec<u8> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(data).unwrap();
        encoder.finish().unwrap()
    }

    fn lzw_encode(data: &[u8]) -> Vec<u8> {
        weezl::encode::Encoder::with_tiff_size_switch(BitOrder::Msb, 8)
            .encode(data)
            .unwrap()
    }

    fn hex(data: &[u8]) -> Vec<u8> {
        let mut out: String = data.iter().map(|byte| format!("{byte:02X} ")).collect();
        out.push('>');
        out.into_bytes()
    }

    fn filtered(filter: Object, data: Vec<u8>) -> Stream {
        Stream::new(dictionary! { "Filter" => filter }, data)
    }

    fn flate_stream(compressed: Vec<u8>) -> Stream {
        filtered("FlateDecode".into(), compressed)
    }

    fn decoded(stream: &Stream) -> Vec<u8> {
        decode_stream(&Document::new(), stream).bytes
    }

    fn decoded_up_to(stream: &Stream, cap: usize) -> Vec<u8> {
        decode_stream_up_to(&Document::new(), stream, cap).bytes
    }

    #[test]
    fn inflated_size_is_capped() {
        let bomb = flate_stream(zlib(&vec![b'q'; 1 << 20]));
        assert_eq!(decoded_up_to(&bomb, 4096).len(), 4096);
    }

    #[test]
    fn a_smaller_cap_applies_to_every_filter_path() {
        let plain = Stream::new(dictionary! {}, vec![b'a'; 10_000]);
        assert_eq!(decoded_up_to(&plain, 100).len(), 100);
        let bomb = flate_stream(zlib(&vec![b'q'; 1 << 20]));
        assert_eq!(decoded_up_to(&bomb, 100).len(), 100);
    }

    #[test]
    fn chained_and_expanding_filters_stay_capped() {
        let double = filtered(
            vec!["FlateDecode".into(), "FlateDecode".into()].into(),
            zlib(&zlib(&vec![0; 64 << 20])),
        );
        assert_eq!(decoded_up_to(&double, 1 << 20).len(), 1 << 20);
        let lzw = filtered("LZWDecode".into(), lzw_encode(&vec![b'x'; 8 << 20]));
        assert_eq!(decoded_up_to(&lzw, 1 << 16).len(), 1 << 16);
        let runs = filtered("RunLengthDecode".into(), [129, b'r'].repeat(100_000));
        assert_eq!(decoded_up_to(&runs, 1000).len(), 1000);
    }

    #[test]
    fn every_text_filter_decodes() {
        let cases = [
            ("LZWDecode", lzw_encode(TEXT)),
            ("ASCIIHexDecode", hex(TEXT)),
            (
                "ASCII85Decode",
                br#"<~6<#'\7PQ#?1*BP.+?)%u2_Zp.<+I+"87cURD^cf.C*5rE~>"#.to_vec(),
            ),
            ("RunLengthDecode", [&[35u8][..], TEXT, &[128]].concat()),
        ];
        for (filter, encoded) in cases {
            assert_eq!(decoded(&filtered(filter.into(), encoded)), TEXT, "{filter}");
        }
        let chained = filtered(
            vec!["ASCIIHexDecode".into(), "FlateDecode".into()].into(),
            hex(&zlib(TEXT)),
        );
        assert_eq!(decoded(&chained), TEXT);
    }

    #[test]
    fn png_predictor_rows_are_undone() {
        let encoded = [1, 10, 10, 10, 2, 1, 2, 3];
        let stream = Stream::new(
            dictionary! {
                "Filter" => "FlateDecode",
                "DecodeParms" => dictionary! { "Predictor" => 12, "Columns" => 3 },
            },
            zlib(&encoded),
        );
        assert_eq!(decoded(&stream), [10, 20, 30, 11, 22, 33]);
    }

    #[test]
    fn a_huge_predictor_row_width_is_not_allocated() {
        let stream = Stream::new(
            dictionary! {
                "Filter" => "FlateDecode",
                "DecodeParms" => dictionary! {
                    "Predictor" => 15,
                    "Columns" => i64::MAX,
                    "Colors" => i64::MAX,
                },
            },
            zlib(&[2, 1, 2, 3]),
        );
        assert_eq!(decoded(&stream), [1, 2, 3]);
    }

    #[test]
    fn truncated_stream_keeps_the_decoded_prefix() {
        let text: Vec<u8> = (0..2000)
            .flat_map(|i| {
                format!("BT 72 {} Td (line {}) Tj ET ", i % 700, i * 7919 % 9973).into_bytes()
            })
            .collect();
        let mut compressed = zlib(&text);
        let half = compressed.len() / 2;
        compressed.truncate(half);
        let decoded = decoded(&flate_stream(compressed));
        assert!(!decoded.is_empty());
        assert!(text.starts_with(&decoded));
    }

    #[test]
    fn unfiltered_and_undecodable_streams_pass_through() {
        let plain = Stream::new(dictionary! {}, b"BT ET".to_vec());
        assert_eq!(decoded(&plain), b"BT ET");
        let doc = Document::new();
        let garbage = flate_stream(b"not zlib".to_vec());
        let garbage = decode_stream(&doc, &garbage);
        assert_eq!(garbage.bytes, b"not zlib");
        assert_eq!(garbage.filters_left, [b"FlateDecode"]);
        let blank = flate_stream(zlib(b""));
        let blank = decode_stream(&doc, &blank);
        assert!(blank.bytes.is_empty() && blank.filters_left.is_empty());
    }
}
