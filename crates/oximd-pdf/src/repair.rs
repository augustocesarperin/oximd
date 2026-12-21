use std::collections::BTreeMap;
use std::io::Write;

use lopdf::xref::XrefEntry;
use lopdf::{Object, ObjectStream};

use crate::bytes::{find, is_whitespace, rfind};

pub(crate) fn has_misplaced_objects(doc: &lopdf::Document, data: &[u8]) -> bool {
    let is_lost = |number: u32| {
        let mut found = doc.objects.range((number, 0)..=(number, u16::MAX));
        found.next().is_none()
    };
    let mut lost = doc
        .reference_table
        .entries
        .iter()
        .filter(|(_, entry)| matches!(entry, XrefEntry::Normal { .. }))
        .map(|(&number, _)| number)
        .filter(|&number| is_lost(number))
        .peekable();
    if lost.peek().is_none() {
        return false;
    }
    let objects = scan_objects(data);
    lost.any(|number| objects.contains_key(&number))
}

pub(crate) fn rebuild_cross_reference(data: &[u8]) -> Option<Vec<u8>> {
    let objects = scan_objects(data);
    let size = objects.keys().next_back()? + 1;
    let root = reference_after_last(data, b"/Root")
        .filter(|(num, _)| objects.contains_key(num))
        .or_else(|| find_catalog(data, &objects))?;

    let mut out = data.to_vec();
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    let xref_offset = out.len();
    out.extend_from_slice(b"xref\n0 1\n0000000000 65535 f\r\n");
    let entries: Vec<(u32, u16, usize)> = objects
        .iter()
        .filter(|&(&num, _)| num != 0)
        .map(|(&num, &(generation, offset))| (num, generation, offset))
        .collect();
    for run in entries.chunk_by(|a, b| b.0 == a.0 + 1) {
        writeln!(out, "{} {}", run[0].0, run.len()).ok()?;
        for &(_, generation, offset) in run {
            write!(out, "{offset:010} {generation:05} n\r\n").ok()?;
        }
    }
    write!(
        out,
        "trailer\n<< /Size {size} /Root {} {} R",
        root.0, root.1
    )
    .ok()?;
    for key in [b"/Info".as_slice(), b"/Encrypt"] {
        if let Some((num, generation)) = reference_after_last(data, key) {
            write!(
                out,
                " {} {num} {generation} R",
                String::from_utf8_lossy(key)
            )
            .ok()?;
        }
    }
    if let Some(id) = id_array(data) {
        out.extend_from_slice(b" /ID ");
        out.extend_from_slice(id);
    }
    write!(out, " >>\nstartxref\n{xref_offset}\n%%EOF\n").ok()?;
    Some(out)
}

struct NextKeyword<'a> {
    word: &'static [u8],
    data: &'a [u8],
    next: Option<usize>,
}

impl<'a> NextKeyword<'a> {
    fn new(word: &'static [u8], data: &'a [u8]) -> Self {
        Self {
            word,
            data,
            next: find(data, word),
        }
    }

    fn at_or_after(&mut self, from: usize) -> Option<usize> {
        if self.next.is_some_and(|next| next < from) {
            self.next = find(&self.data[from..], self.word).map(|found| from + found);
        }
        self.next
    }
}

fn scan_objects(data: &[u8]) -> BTreeMap<u32, (u16, usize)> {
    let mut objects = BTreeMap::new();
    let mut bodies = ObjectBodies::new(data);
    let mut pos = 0;
    while let Some(found) = find(&data[pos..], b"obj") {
        let at = pos + found;
        let terminated = data.get(at + 3).is_none_or(|&b| !b.is_ascii_alphanumeric());
        match terminated.then(|| object_header(data, at)).flatten() {
            Some((num, generation, start)) => {
                objects.insert(num, (generation, start));
                pos = bodies.end_of_the_one_at(at + 3);
            }
            None => pos = at + 3,
        }
    }
    objects
}

fn object_header(data: &[u8], obj_at: usize) -> Option<(u32, u16, usize)> {
    let generation_end = skip_whitespace_back(data, obj_at);
    let generation_start = skip_digits_back(data, generation_end);
    let number_end = skip_whitespace_back(data, generation_start);
    let number_start = skip_digits_back(data, number_end);
    let separated = number_end > number_start && generation_start > number_end;
    let bounded = number_start == 0 || !data[number_start - 1].is_ascii_alphanumeric();
    if !separated || !bounded || generation_end == generation_start {
        return None;
    }
    let number = parse_number(&data[number_start..number_end])?;
    let generation = parse_number(&data[generation_start..generation_end])?;
    Some((number, generation, number_start))
}

struct ObjectBodies<'a> {
    data: &'a [u8],
    endobj: NextKeyword<'a>,
    stream: NextKeyword<'a>,
    endstream: NextKeyword<'a>,
}

impl<'a> ObjectBodies<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            endobj: NextKeyword::new(b"endobj", data),
            stream: NextKeyword::new(b"stream", data),
            endstream: NextKeyword::new(b"endstream", data),
        }
    }

    fn end_of_the_one_at(&mut self, from: usize) -> usize {
        let endobj = self.endobj.at_or_after(from);
        let end = match self.stream_before(from, endobj.unwrap_or(self.data.len())) {
            Some(stream) => (self.endstream.at_or_after(stream)).map(|at| at + b"endstream".len()),
            None => endobj.map(|at| at + b"endobj".len()),
        };
        end.unwrap_or(from)
    }

    fn stream_before(&mut self, mut from: usize, end: usize) -> Option<usize> {
        while let Some(at) = self.stream.at_or_after(from).filter(|&at| at < end) {
            if self.data[..skip_whitespace_back(self.data, at)].ends_with(b">>") {
                return Some(at);
            }
            from = at + 1;
        }
        None
    }
}

fn reference_after_last(data: &[u8], key: &[u8]) -> Option<(u32, u16)> {
    let mut end = data.len();
    while let Some(at) = rfind(&data[..end], key) {
        let after = at + key.len();
        if data.get(after).is_none_or(|&b| !b.is_ascii_alphanumeric())
            && let Some(reference) = parse_reference(&data[after..])
        {
            return Some(reference);
        }
        end = at;
    }
    None
}

fn parse_reference(data: &[u8]) -> Option<(u32, u16)> {
    let mut tokens = data
        .split(|&b| is_whitespace(b))
        .filter(|token| !token.is_empty());
    let number = parse_number(tokens.next()?)?;
    let generation = parse_number(tokens.next()?)?;
    (tokens.next()?.first() == Some(&b'R')).then_some((number, generation))
}

fn find_catalog(data: &[u8], objects: &BTreeMap<u32, (u16, usize)>) -> Option<(u32, u16)> {
    const CATALOG_WINDOW: usize = 512;
    objects
        .iter()
        .rev()
        .find(|&(_, &(_, offset))| {
            let window = &data[offset..data.len().min(offset + CATALOG_WINDOW)];
            let window = &window[..find(window, b"endobj").unwrap_or(window.len())];
            find(window, b"/Catalog").is_some()
        })
        .map(|(&num, &(generation, _))| (num, generation))
}

fn id_array(data: &[u8]) -> Option<&[u8]> {
    let at = rfind(data, b"/ID")? + b"/ID".len();
    let rest = &data[at..];
    let open = rest.iter().position(|&b| !is_whitespace(b))?;
    if rest[open] != b'[' {
        return None;
    }
    let close = rest[open..].iter().position(|&b| b == b']')?;
    Some(&rest[open..=open + close])
}

fn skip_whitespace_back(data: &[u8], mut at: usize) -> usize {
    while at > 0 && is_whitespace(data[at - 1]) {
        at -= 1;
    }
    at
}

fn skip_digits_back(data: &[u8], mut at: usize) -> usize {
    while at > 0 && data[at - 1].is_ascii_digit() {
        at -= 1;
    }
    at
}

fn parse_number<T: std::str::FromStr>(digits: &[u8]) -> Option<T> {
    std::str::from_utf8(digits).ok()?.parse().ok()
}

pub(crate) fn fill_streams_without_length(doc: &mut lopdf::Document, data: &[u8]) {
    for object in doc.objects.values_mut() {
        let Object::Stream(stream) = object else {
            continue;
        };
        let Some(start) = stream.start_position else {
            continue;
        };
        if !stream.content.is_empty() || stream.dict.has(b"Length") {
            continue;
        }
        if let Some(body) = data.get(start..).and_then(stream_body) {
            stream.set_content(body.to_vec());
        }
    }
}

fn stream_body(rest: &[u8]) -> Option<&[u8]> {
    let body = &rest[..find(rest, b"endstream")?];
    let body = body.strip_suffix(b"\n").unwrap_or(body);
    Some(body.strip_suffix(b"\r").unwrap_or(body))
}

pub(crate) fn pin_compressed_objects(doc: &mut lopdf::Document) {
    let mut members: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (&id, entry) in &doc.reference_table.entries {
        if let XrefEntry::Compressed { container, .. } = *entry {
            members.entry(container).or_default().push(id);
        }
    }
    for (container, ids) in members {
        let Some(Object::Stream(stream)) = doc.objects.get(&(container, 0)) else {
            continue;
        };
        let mut stream = stream.clone();
        if stream.decompress().is_err() {
            continue;
        }
        blank_nul_separators(&mut stream);
        let Ok(mut parsed) = ObjectStream::new(&stream) else {
            continue;
        };
        for id in ids {
            if let Some(object) = parsed.objects.remove(&(id, 0)) {
                doc.objects.insert((id, 0), object);
            }
        }
    }
}

fn blank_nul_separators(stream: &mut lopdf::Stream) {
    let first = stream
        .dict
        .get(b"First")
        .and_then(Object::as_i64)
        .ok()
        .and_then(|first| usize::try_from(first).ok());
    if let Some(index) = first.and_then(|first| stream.content.get_mut(..first)) {
        index
            .iter_mut()
            .filter(|byte| **byte == 0)
            .for_each(|byte| *byte = b' ');
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{Document, Object, Stream, dictionary};
    use std::time::{Duration, Instant};

    fn sample_pdf() -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let pages = doc.new_object_id();
        let font = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        });
        let content = doc.add_object(Stream::new(
            dictionary! {},
            b"BT /F1 12 Tf 72 700 Td (endobj stream obj) Tj ET".to_vec(),
        ));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        });
        doc.objects.insert(
            pages,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
            }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", catalog);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        bytes
    }

    fn break_startxref(mut bytes: Vec<u8>) -> Vec<u8> {
        let at = rfind(&bytes, b"startxref").unwrap();
        bytes.truncate(at);
        bytes.extend_from_slice(b"startxref\r\r99\r%%EOF\r\n");
        bytes
    }

    fn page_text(doc: &Document) -> String {
        let page = *doc.get_pages().values().next().unwrap();
        String::from_utf8_lossy(&doc.get_page_content(page)).into_owned()
    }

    #[test]
    fn broken_startxref_is_rebuilt_from_the_objects() {
        let broken = break_startxref(sample_pdf());
        let repaired = Document::load_mem(&rebuild_cross_reference(&broken).unwrap()).unwrap();
        assert_eq!(repaired.get_pages().len(), 1);
        assert!(page_text(&repaired).contains("(endobj stream obj)"));
    }

    #[test]
    fn objects_away_from_their_place_in_the_table_are_found() {
        let sound = sample_pdf();
        let end = rfind(&sound, b"startxref").unwrap();
        let table = std::str::from_utf8(&sound[end..]).unwrap();
        let table: usize = table.lines().nth(1).unwrap().parse().unwrap();
        let page = find(&sound, b"/MediaBox").unwrap();
        let page = rfind(&sound[..page], b" 0 obj").unwrap() - 1
            ..page + find(&sound[page..], b"endobj").unwrap() + b"endobj\n".len();
        let mut moved = sound[..table].to_vec();
        moved[page.clone()].fill(b' ');
        moved.extend([&sound[page.clone()], &sound[table..end]].concat());
        write!(moved, "startxref\n{}\n%%EOF\n", table + page.len()).unwrap();
        let doc = |data: &[u8]| Document::load_mem(data).unwrap();

        assert!(!has_misplaced_objects(&doc(&sound), &sound));
        assert!(has_misplaced_objects(&doc(&moved), &moved));

        let repaired = doc(&rebuild_cross_reference(&moved).unwrap());
        assert!(page_text(&repaired).contains("(endobj stream obj)"));
    }

    #[test]
    fn missing_trailer_falls_back_to_the_catalog_object() {
        let mut broken = sample_pdf();
        let at = rfind(&broken, b"endobj").unwrap();
        broken.truncate(at + b"endobj".len());
        let repaired = Document::load_mem(&rebuild_cross_reference(&broken).unwrap()).unwrap();
        assert_eq!(repaired.get_pages().len(), 1);
    }

    #[test]
    fn a_huge_object_number_does_not_inflate_the_rebuilt_xref() {
        let mut broken = break_startxref(sample_pdf());
        broken.extend_from_slice(b"\n999999999 0 obj\n<< /Junk true >>\nendobj\n");
        let rebuilt = rebuild_cross_reference(&broken).unwrap();
        assert!(rebuilt.len() < broken.len() + 1024);
        let repaired = Document::load_mem(&rebuilt).unwrap();
        assert!(page_text(&repaired).contains("(endobj stream obj)"));
    }

    #[test]
    fn many_small_objects_are_found_in_one_pass_over_the_file() {
        for end in ["endobj\n", ""] {
            let mut broken = break_startxref(sample_pdf());
            let known = scan_objects(&broken).len();
            for number in 100..60_100 {
                broken.extend_from_slice(format!("{number} 0 obj\n7\n{end}").as_bytes());
            }
            let started = Instant::now();
            assert_eq!(scan_objects(&broken).len(), known + 60_000);
            assert!(started.elapsed() < Duration::from_secs(5), "{end:?}");
        }
    }

    #[test]
    fn data_without_objects_is_not_repaired() {
        assert!(rebuild_cross_reference(b"%PDF-1.7\nnot really a pdf").is_none());
    }

    fn object_stream(objects: &[(u32, &str)]) -> lopdf::Object {
        let mut header = String::new();
        let mut body = String::new();
        for (id, text) in objects {
            header.push_str(&format!("{id} {} ", body.len()));
            body.push_str(text);
            body.push(' ');
        }
        let dict = lopdf::dictionary! {
            "Type" => "ObjStm",
            "N" => objects.len() as i64,
            "First" => header.len() as i64,
        };
        lopdf::Object::Stream(lopdf::Stream::new(
            dict,
            format!("{header}{body}").into_bytes(),
        ))
    }

    #[test]
    fn compressed_objects_come_from_the_container_the_xref_names() {
        use lopdf::xref::XrefEntry;
        let mut doc = lopdf::Document::with_version("1.5");
        doc.objects
            .insert((10, 0), object_stream(&[(5, "(stale)")]));
        doc.objects
            .insert((11, 0), object_stream(&[(5, "(current)"), (6, "42")]));
        doc.objects
            .insert((5, 0), lopdf::Object::string_literal("stale"));
        doc.reference_table.entries.insert(
            5,
            XrefEntry::Compressed {
                container: 11,
                index: 0,
            },
        );
        doc.reference_table.entries.insert(
            6,
            XrefEntry::Compressed {
                container: 11,
                index: 1,
            },
        );

        pin_compressed_objects(&mut doc);

        assert_eq!(
            doc.get_object((5, 0)).unwrap().as_str().unwrap(),
            b"current"
        );
        assert_eq!(doc.get_object((6, 0)).unwrap().as_i64().unwrap(), 42);
    }

    #[test]
    fn an_object_stream_index_may_use_nul_as_white_space() {
        use lopdf::xref::XrefEntry;
        let Object::Stream(mut stream) = object_stream(&[(5, "(kept)"), (6, "42")]) else {
            unreachable!()
        };
        let first = stream.dict.get(b"First").and_then(Object::as_i64).unwrap() as usize;
        stream.content[..first]
            .iter_mut()
            .filter(|byte| **byte == b' ')
            .for_each(|byte| *byte = 0);
        let mut doc = lopdf::Document::with_version("1.5");
        doc.objects.insert((11, 0), Object::Stream(stream));
        for (id, index) in [(5, 0), (6, 1)] {
            doc.reference_table.entries.insert(
                id,
                XrefEntry::Compressed {
                    container: 11,
                    index,
                },
            );
        }

        pin_compressed_objects(&mut doc);

        assert_eq!(doc.get_object((5, 0)).unwrap().as_str().unwrap(), b"kept");
        assert_eq!(doc.get_object((6, 0)).unwrap().as_i64().unwrap(), 42);
    }
}
