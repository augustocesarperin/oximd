//! The tagged elements the content of every page belongs to, from the structure tree (ISO 32000-1,
//! 14.7 and 14.8).

use std::collections::{BTreeMap, HashSet};

use lopdf::{Document, Object, ObjectId};
use oximd_core::BlockRole;

use crate::objects::{dict_at, i64_at, name_at};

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
}

impl From<TagRole> for BlockRole {
    fn from(role: TagRole) -> Self {
        match role {
            TagRole::Heading(level) => Self::Heading(level),
            TagRole::Paragraph | TagRole::ListItem => Self::Paragraph,
            TagRole::Code => Self::Code,
            TagRole::TableCell => Self::TableCell,
            TagRole::Caption => Self::Caption,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaggedElement {
    pub id: usize,
    pub role: TagRole,
}

pub(crate) type PageTags = BTreeMap<u32, Option<TaggedElement>>;
pub(crate) type DocumentTags = BTreeMap<ObjectId, PageTags>;

struct Walk<'a> {
    doc: &'a Document,
    role_map: Option<&'a lopdf::Dictionary>,
    visited: HashSet<ObjectId>,
    tags: DocumentTags,
    next_element: usize,
}

pub(crate) fn document_tags(doc: &Document) -> Option<DocumentTags> {
    let root = dict_at(doc, doc.catalog().ok()?, b"StructTreeRoot")?;
    let start = root.get(b"K").ok()?;
    let mut walk = Walk {
        doc,
        role_map: dict_at(doc, root, b"RoleMap"),
        visited: HashSet::new(),
        tags: BTreeMap::new(),
        next_element: 0,
    };
    walk.collect(start, None, None, 0);
    (!walk.tags.is_empty()).then_some(walk.tags)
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
                if self.visited.insert(*id)
                    && let Ok(resolved) = self.doc.get_object(*id)
                {
                    self.collect(resolved, page, element, depth + 1);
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
        if let Some(mcid) = i64_at(self.doc, dict, b"MCID") {
            if dict.get(b"Stm").is_err() {
                self.record(page, mcid, element);
            }
            return;
        }

        if name_at(self.doc, dict, b"Type") == Some(b"OBJR") {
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
        let mut name = name_at(self.doc, dict, b"S")?;
        for _ in 0..8 {
            if let Some(role) = TagRole::from_standard_name(name) {
                return Some(role);
            }
            name = name_at(self.doc, self.role_map?, name).filter(|mapped| *mapped != name)?;
        }
        None
    }

    fn record(&mut self, page: Option<ObjectId>, mcid: i64, element: Option<TaggedElement>) {
        let (Some(page), Ok(mcid)) = (page, u32::try_from(mcid)) else {
            return;
        };
        let page = self.tags.entry(page).or_default();
        page.entry(mcid).or_insert(element);
    }
}
