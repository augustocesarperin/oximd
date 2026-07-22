use std::collections::HashMap;

use lopdf::{Document, Object, ObjectId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfOutlineEntry {
    pub title: String,
    pub level: usize,
    pub page: Option<usize>,
}

pub fn extract_document_outline(
    input_pdf: &str,
    pdf_password: Option<&str>,
) -> Result<Vec<PdfOutlineEntry>, String> {
    let doc = crate::load_document(input_pdf, pdf_password)?;
    Ok(extract_outline_from_document(&doc))
}

pub fn extract_outline_from_document(doc: &Document) -> Vec<PdfOutlineEntry> {
    let Ok(catalog) = doc.catalog() else {
        return Vec::new();
    };
    let outlines = match catalog.get(b"Outlines") {
        Ok(Object::Reference(id)) => match doc.get_object(*id) {
            Ok(Object::Dictionary(dict)) => dict,
            _ => return Vec::new(),
        },
        Ok(Object::Dictionary(dict)) => dict,
        _ => return Vec::new(),
    };
    let Some(first) = outlines.get(b"First").ok() else {
        return Vec::new();
    };
    let page_index = build_page_object_index(doc);
    let mut out = Vec::new();
    walk_outline_siblings(doc, first, 1, &page_index, &mut out);
    out
}

fn build_page_object_index(doc: &Document) -> HashMap<ObjectId, usize> {
    let mut map = HashMap::new();
    let mut pages: Vec<(u32, ObjectId)> = doc.get_pages().into_iter().collect();
    pages.sort_by_key(|(num, _)| *num);
    for (index, (_, page_id)) in pages.into_iter().enumerate() {
        map.insert(page_id, index + 1);
    }
    map
}

fn walk_outline_siblings(
    doc: &Document,
    node: &Object,
    level: usize,
    page_index: &HashMap<ObjectId, usize>,
    out: &mut Vec<PdfOutlineEntry>,
) {
    let mut current = Some(node.clone());
    while let Some(obj) = current {
        let resolved = resolve_object(doc, &obj);
        let Object::Dictionary(dict) = resolved else {
            break;
        };
        let title = dict
            .get(b"Title")
            .ok()
            .map(decode_pdf_text)
            .unwrap_or_default();
        let title = sanitize_outline_title(&title);
        let page = destination_page(doc, dict, page_index);
        if !title.is_empty() {
            out.push(PdfOutlineEntry {
                title,
                level: level.max(1),
                page,
            });
        }
        if let Ok(first_child) = dict.get(b"First") {
            walk_outline_siblings(doc, first_child, level + 1, page_index, out);
        }
        current = dict.get(b"Next").ok().cloned();
    }
}

fn destination_page(
    doc: &Document,
    dict: &lopdf::Dictionary,
    page_index: &HashMap<ObjectId, usize>,
) -> Option<usize> {
    if let Ok(dest) = dict.get(b"Dest") {
        if let Some(page) = resolve_destination(doc, dest, page_index) {
            return Some(page);
        }
    }
    let action = match dict.get(b"A") {
        Ok(Object::Reference(id)) => doc.get_object(*id).ok(),
        Ok(other) => Some(other),
        Err(_) => None,
    };
    if let Some(Object::Dictionary(action_dict)) = action {
        if let Ok(dest) = action_dict.get(b"D") {
            return resolve_destination(doc, dest, page_index);
        }
    }
    None
}

fn resolve_destination(
    doc: &Document,
    dest: &Object,
    page_index: &HashMap<ObjectId, usize>,
) -> Option<usize> {
    let resolved = resolve_object(doc, dest);
    match resolved {
        Object::Array(items) if !items.is_empty() => match &items[0] {
            Object::Reference(id) => page_index.get(id).copied(),
            Object::Integer(n) if *n >= 0 => Some((*n as usize) + 1),
            _ => None,
        },
        Object::Dictionary(dict) => dict
            .get(b"D")
            .ok()
            .and_then(|inner| resolve_destination(doc, inner, page_index)),
        _ => None,
    }
}

fn resolve_object<'a>(doc: &'a Document, obj: &'a Object) -> &'a Object {
    match obj {
        Object::Reference(id) => doc.get_object(*id).unwrap_or(obj),
        other => other,
    }
}

fn decode_pdf_text(obj: &Object) -> String {
    match obj {
        Object::String(bytes, _) => decode_pdf_bytes(bytes.as_slice()),
        Object::Name(name) => String::from_utf8_lossy(name).into_owned(),
        _ => String::new(),
    }
}

fn decode_pdf_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xfe, 0xff]) && bytes.len() >= 2 {
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>();
        return String::from_utf16_lossy(&units);
    }
    if bytes.starts_with(&[0xff, 0xfe]) && bytes.len() >= 2 {
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn sanitize_outline_title(title: &str) -> String {
    title
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::{extract_document_outline, sanitize_outline_title};

    #[test]
    fn sanitize_strips_cr_and_collapses_space() {
        assert_eq!(
            sanitize_outline_title("1: History and Standards\r"),
            "1: History and Standards"
        );
    }
}
