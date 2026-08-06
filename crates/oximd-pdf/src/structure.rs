use std::collections::{BTreeMap, HashSet};

use lopdf::{Document, Object, ObjectId};

const MAX_STRUCT_DEPTH: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagRole {
    Heading(u8),
    Paragraph,
    ListItem,
    Code,
    TableCell,
    Caption,
}

impl TagRole {
    fn from_standard_name(name: &[u8]) -> Option<Self> {
        Some(match name {
            b"H" => Self::Heading(2),
            [b'H', level @ b'1'..=b'6'] => Self::Heading(level - b'0'),
            b"P" | b"BlockQuote" | b"Note" => Self::Paragraph,
            b"LI" => Self::ListItem,
            b"Code" => Self::Code,
            b"TD" | b"TH" => Self::TableCell,
            b"Caption" => Self::Caption,
            _ => return None,
        })
    }

    fn opens_block_inside(self, parent: Option<Self>) -> bool {
        self != Self::Code || matches!(parent, None | Some(Self::ListItem))
    }

    pub fn semantic_role(self) -> String {
        match self {
            Self::Heading(level) => format!("heading:{level}"),
            Self::Paragraph | Self::ListItem => "paragraph".to_string(),
            Self::Code => "code".to_string(),
            Self::TableCell => "table_cell".to_string(),
            Self::Caption => "caption".to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaggedElement {
    pub id: usize,
    pub role: TagRole,
}

#[derive(Clone, Copy, Debug)]
pub struct TaggedContent {
    pub position: usize,
    pub element: Option<TaggedElement>,
}

pub(crate) type DocumentReadingOrder = BTreeMap<ObjectId, BTreeMap<u32, TaggedContent>>;

struct Walk<'a> {
    doc: &'a Document,
    role_map: Option<&'a lopdf::Dictionary>,
    visited: HashSet<ObjectId>,
    order: DocumentReadingOrder,
    next_position: usize,
    next_element: usize,
}

pub fn mcid_reading_order(doc: &Document) -> Option<DocumentReadingOrder> {
    let root = struct_tree_root(doc)?;
    let start = root.get(b"K").ok()?;
    let role_map = match root.get(b"RoleMap") {
        Ok(Object::Reference(id)) => doc.get_object(*id).ok().and_then(|o| o.as_dict().ok()),
        Ok(Object::Dictionary(dict)) => Some(dict),
        _ => None,
    };

    let mut walk = Walk {
        doc,
        role_map,
        visited: HashSet::new(),
        order: BTreeMap::new(),
        next_position: 0,
        next_element: 0,
    };
    walk.collect(start, None, None, 0);
    let order = walk.order;

    if order.is_empty() { None } else { Some(order) }
}

fn struct_tree_root(doc: &Document) -> Option<&lopdf::Dictionary> {
    let catalog = doc.catalog().ok()?;
    match catalog.get(b"StructTreeRoot").ok()? {
        Object::Reference(id) => doc.get_object(*id).ok()?.as_dict().ok(),
        Object::Dictionary(dict) => Some(dict),
        _ => None,
    }
}

impl Walk<'_> {
    fn collect(
        &mut self,
        node: &Object,
        page: Option<ObjectId>,
        element: Option<TaggedElement>,
        depth: usize,
    ) {
        if depth > MAX_STRUCT_DEPTH {
            return;
        }
        match node {
            Object::Integer(mcid) => self.record(page, *mcid, element),
            Object::Array(items) => {
                for item in items {
                    self.collect(item, page, element, depth + 1);
                }
            }
            Object::Reference(id) => {
                if self.visited.insert(*id) {
                    if let Ok(resolved) = self.doc.get_object(*id) {
                        self.collect(resolved, page, element, depth + 1);
                    }
                }
            }
            Object::Dictionary(dict) => self.collect_from_dict(dict, page, element, depth),
            _ => {}
        }
    }

    fn collect_from_dict(
        &mut self,
        dict: &lopdf::Dictionary,
        parent_page: Option<ObjectId>,
        element: Option<TaggedElement>,
        depth: usize,
    ) {
        let page = match dict.get(b"Pg") {
            Ok(Object::Reference(id)) => Some(*id),
            Ok(_) => None,
            Err(_) => parent_page,
        };
        if let Ok(Object::Integer(mcid)) = dict.get(b"MCID") {
            if dict.get(b"Stm").is_err() {
                self.record(page, *mcid, element);
            }
            return;
        }

        if matches!(dict.get(b"Type"), Ok(Object::Name(name)) if name == b"OBJR") {
            return;
        }

        let element = match self.role_of(dict) {
            Some(role) if role.opens_block_inside(element.map(|e| e.role)) => {
                self.next_element += 1;
                Some(TaggedElement {
                    id: self.next_element,
                    role,
                })
            }
            _ => element,
        };
        if let Ok(kids) = dict.get(b"K") {
            self.collect(kids, page, element, depth + 1);
        }
    }

    fn role_of(&self, dict: &lopdf::Dictionary) -> Option<TagRole> {
        let Ok(Object::Name(mut name)) = dict.get(b"S").cloned() else {
            return None;
        };
        for _ in 0..8 {
            if let Some(role) = TagRole::from_standard_name(&name) {
                return Some(role);
            }
            match self.role_map?.get(&name) {
                Ok(Object::Name(mapped)) if *mapped != name => name = mapped.clone(),
                _ => return None,
            }
        }
        None
    }

    fn record(&mut self, page: Option<ObjectId>, mcid: i64, element: Option<TaggedElement>) {
        let (Some(page), Ok(mcid)) = (page, u32::try_from(mcid)) else {
            return;
        };
        let next_position = &mut self.next_position;
        self.order
            .entry(page)
            .or_default()
            .entry(mcid)
            .or_insert_with(|| {
                let position = *next_position;
                *next_position += 1;
                TaggedContent { position, element }
            });
    }
}
