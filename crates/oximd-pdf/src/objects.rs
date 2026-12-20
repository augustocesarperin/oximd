use lopdf::{Dictionary, Document, Object, ObjectId};

const MAX_PAGE_TREE_DEPTH: usize = 32;

pub(crate) fn resolve<'a>(doc: &'a Document, object: &'a Object) -> &'a Object {
    match object {
        Object::Reference(id) => doc.get_object(*id).unwrap_or(object),
        _ => object,
    }
}

pub(crate) fn as_dict<'a>(doc: &'a Document, object: &'a Object) -> Option<&'a Dictionary> {
    resolve(doc, object).as_dict().ok()
}

pub(crate) fn dict_at<'a>(
    doc: &'a Document,
    dict: &'a Dictionary,
    key: &[u8],
) -> Option<&'a Dictionary> {
    as_dict(doc, dict.get(key).ok()?)
}

pub(crate) fn array_at<'a>(
    doc: &'a Document,
    dict: &'a Dictionary,
    key: &[u8],
) -> Option<&'a Vec<Object>> {
    resolve(doc, dict.get(key).ok()?).as_array().ok()
}

pub(crate) fn as_f64(object: &Object) -> Option<f64> {
    match object {
        Object::Integer(value) => Some(*value as f64),
        Object::Real(value) => Some(*value),
        _ => None,
    }
}

pub(crate) fn as_i64(object: &Object) -> Option<i64> {
    match object {
        Object::Integer(value) => Some(*value),
        Object::Real(value) => Some(*value as i64),
        _ => None,
    }
}

/// What a page has or takes from the nodes above it (ISO 32000-1, 7.7.3.4).
pub(crate) fn inherited<'a, T>(
    doc: &'a Document,
    page_id: ObjectId,
    read: impl Fn(&'a Dictionary) -> Option<T>,
) -> Option<T> {
    let mut node = doc.get_dictionary(page_id).ok()?;
    for _ in 0..MAX_PAGE_TREE_DEPTH {
        if let Some(found) = read(node) {
            return Some(found);
        }
        node = dict_at(doc, node, b"Parent")?;
    }
    None
}
