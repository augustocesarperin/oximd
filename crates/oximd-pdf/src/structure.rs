use std::collections::{BTreeMap, HashSet};

use lopdf::{Document, Object, ObjectId};

const MAX_STRUCT_DEPTH: usize = 256;

pub(crate) type DocumentReadingOrder = BTreeMap<ObjectId, BTreeMap<u32, usize>>;

pub fn mcid_reading_order(doc: &Document) -> Option<DocumentReadingOrder> {
    let root = struct_tree_root(doc)?;
    let start = root.get(b"K").ok()?;

    let mut order = BTreeMap::new();
    let mut next = 0usize;
    let mut visited = HashSet::new();
    collect_mcids(doc, start, None, 0, &mut visited, &mut order, &mut next);

    if order.is_empty() { None } else { Some(order) }
}

pub fn document_struct_tree_used(
    input_pdf: &str,
    pdf_password: Option<&str>,
) -> Result<bool, String> {
    let doc = crate::load_document(input_pdf, pdf_password)?;
    Ok(struct_tree_is_trustworthy(&doc))
}

pub fn struct_tree_is_trustworthy(doc: &Document) -> bool {
    mcid_reading_order(doc)
        .map(|order| !order.is_empty())
        .unwrap_or(false)
}

fn struct_tree_root(doc: &Document) -> Option<&lopdf::Dictionary> {
    let catalog = doc.catalog().ok()?;
    match catalog.get(b"StructTreeRoot").ok()? {
        Object::Reference(id) => doc.get_object(*id).ok()?.as_dict().ok(),
        Object::Dictionary(dict) => Some(dict),
        _ => None,
    }
}

fn collect_mcids(
    doc: &Document,
    node: &Object,
    page: Option<ObjectId>,
    depth: usize,
    visited: &mut HashSet<ObjectId>,
    order: &mut DocumentReadingOrder,
    next: &mut usize,
) {
    if depth > MAX_STRUCT_DEPTH {
        return;
    }

    match node {
        Object::Integer(mcid) => {
            record_mcid(page, *mcid, order, next);
        }
        Object::Array(items) => {
            for item in items {
                collect_mcids(doc, item, page, depth + 1, visited, order, next);
            }
        }
        Object::Reference(id) => {
            if visited.insert(*id) {
                if let Ok(resolved) = doc.get_object(*id) {
                    collect_mcids(doc, resolved, page, depth + 1, visited, order, next);
                }
            }
        }
        Object::Dictionary(dict) => {
            collect_from_dict(doc, dict, page, depth, visited, order, next);
        }
        _ => {}
    }
}

fn collect_from_dict(
    doc: &Document,
    dict: &lopdf::Dictionary,
    parent_page: Option<ObjectId>,
    depth: usize,
    visited: &mut HashSet<ObjectId>,
    order: &mut DocumentReadingOrder,
    next: &mut usize,
) {
    let page = match dict.get(b"Pg") {
        Ok(Object::Reference(id)) => Some(*id),
        Ok(_) => None,
        Err(_) => parent_page,
    };
    if let Ok(Object::Integer(mcid)) = dict.get(b"MCID") {
        if dict.get(b"Stm").is_err() {
            record_mcid(page, *mcid, order, next);
        }
        return;
    }

    if matches!(dict.get(b"Type"), Ok(Object::Name(name)) if name == b"OBJR") {
        return;
    }

    if let Ok(kids) = dict.get(b"K") {
        collect_mcids(doc, kids, page, depth + 1, visited, order, next);
    }
}

fn record_mcid(
    page: Option<ObjectId>,
    mcid: i64,
    order: &mut DocumentReadingOrder,
    next: &mut usize,
) {
    let (Some(page), Ok(mcid)) = (page, u32::try_from(mcid)) else {
        return;
    };
    order
        .entry(page)
        .or_default()
        .entry(mcid)
        .or_insert_with(|| {
            let position = *next;
            *next += 1;
            position
        });
}
