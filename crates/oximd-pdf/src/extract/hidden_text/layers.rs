use rustc_hash::FxHashSet;

use super::*;
use crate::objects::{array_at, as_dict};

#[derive(Default)]
pub(in crate::extract) struct Layers {
    are_used: bool,
    switched_off: FxHashSet<ObjectId>,
}

impl Layers {
    pub(in crate::extract) fn of(doc: &Document) -> Self {
        let Some(properties) = doc
            .catalog()
            .ok()
            .and_then(|catalog| dict_at(doc, catalog, b"OCProperties"))
        else {
            return Self::default();
        };
        let state = dict_at(doc, properties, b"D");
        let listed = |dict: Option<&lopdf::Dictionary>, key: &[u8]| -> FxHashSet<ObjectId> {
            dict.and_then(|dict| array_at(doc, dict, key))
                .into_iter()
                .flatten()
                .filter_map(|layer| layer.as_reference().ok())
                .collect()
        };
        let starts_off = state.and_then(|state| name_at(doc, state, b"BaseState")) == Some(b"OFF");
        let mut switched_off = listed(state, b"OFF");
        if starts_off {
            let switched_on = listed(state, b"ON");
            switched_off.extend(&listed(Some(properties), b"OCGs") - &switched_on);
        }
        Self {
            are_used: true,
            switched_off,
        }
    }

    pub(in crate::extract) fn hide(&self, doc: &Document, layer: &Object) -> bool {
        if !self.are_used {
            return false;
        }
        let is_off = |layer: &Object| {
            layer
                .as_reference()
                .is_ok_and(|id| self.switched_off.contains(&id))
        };
        let Some(membership) =
            as_dict(doc, layer).filter(|dict| name_at(doc, dict, b"Type") == Some(b"OCMD"))
        else {
            return is_off(layer);
        };
        let Ok(layers) = membership.get(b"OCGs") else {
            return false;
        };
        let layers = match resolve(doc, layers) {
            Object::Array(layers) => layers.as_slice(),
            _ => std::slice::from_ref(layers),
        };
        if layers.is_empty() || membership.has(b"VE") {
            return false;
        }
        let shows = match name_at(doc, membership, b"P") {
            Some(b"AllOn") => !layers.iter().any(is_off),
            Some(b"AnyOff") => layers.iter().any(is_off),
            Some(b"AllOff") => layers.iter().all(is_off),
            _ => !layers.iter().all(is_off),
        };
        !shows
    }
}
