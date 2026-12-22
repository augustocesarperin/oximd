use lopdf::{Dictionary, Document, Object, ObjectId};

const MAX_PAGE_TREE_DEPTH: usize = 32;

pub fn resolve<'a>(doc: &'a Document, object: &'a Object) -> &'a Object {
    match object {
        Object::Reference(id) => doc.get_object(*id).unwrap_or(object),
        _ => object,
    }
}

pub fn as_dict<'a>(doc: &'a Document, object: &'a Object) -> Option<&'a Dictionary> {
    resolve(doc, object).as_dict().ok()
}

pub fn dict_at<'a>(doc: &'a Document, dict: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
    as_dict(doc, dict.get(key).ok()?)
}

pub fn array_at<'a>(
    doc: &'a Document,
    dict: &'a Dictionary,
    key: &[u8],
) -> Option<&'a Vec<Object>> {
    resolve(doc, dict.get(key).ok()?).as_array().ok()
}

pub fn name_at<'a>(doc: &'a Document, dict: &'a Dictionary, key: &[u8]) -> Option<&'a [u8]> {
    resolve(doc, dict.get(key).ok()?).as_name().ok()
}

pub fn f64_at(doc: &Document, dict: &Dictionary, key: &[u8]) -> Option<f64> {
    as_f64(resolve(doc, dict.get(key).ok()?))
}

pub fn i64_at(doc: &Document, dict: &Dictionary, key: &[u8]) -> Option<i64> {
    as_i64(resolve(doc, dict.get(key).ok()?))
}

pub fn numbers_at<const N: usize>(
    doc: &Document,
    dict: &Dictionary,
    key: &[u8],
) -> Option<[f64; N]> {
    let items: &[Object; N] = array_at(doc, dict, key)?.as_slice().try_into().ok()?;
    let mut numbers = [0.0; N];
    for (number, item) in numbers.iter_mut().zip(items) {
        *number = as_f64(resolve(doc, item)).filter(|number| number.is_finite())?;
    }
    Some(numbers)
}

pub fn as_f64(object: &Object) -> Option<f64> {
    match object {
        Object::Integer(value) => Some(*value as f64),
        Object::Real(value) => Some(*value),
        _ => None,
    }
}

pub fn as_i64(object: &Object) -> Option<i64> {
    match object {
        Object::Integer(value) => Some(*value),
        Object::Real(value) => Some(*value as i64),
        _ => None,
    }
}

/// What a page has or takes from the nodes above it (ISO 32000-1, 7.7.3.4).
pub fn inherited<'a, T>(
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
