use std::collections::{HashMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId};

use crate::unicode::decode_pdf_text_string;

const MAX_OUTLINE_DEPTH: usize = 32;
const MAX_OUTLINE_ENTRIES: usize = 50_000;
const MAX_DESTINATION_HOPS: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfOutlineEntry {
    pub title: String,
    pub level: usize,
    pub page: Option<usize>,
}

pub fn extract_outline_from_document(doc: &Document) -> Vec<PdfOutlineEntry> {
    let Some(first) = doc
        .catalog()
        .ok()
        .and_then(|catalog| catalog.get(b"Outlines").ok())
        .and_then(|outlines| resolve(doc, outlines).as_dict().ok())
        .and_then(|outlines| outlines.get(b"First").ok())
    else {
        return Vec::new();
    };
    let destinations = Destinations::new(doc);
    let mut visited = HashSet::new();
    let mut entries = Vec::new();
    let mut pending = vec![(first, 1)];
    while let Some((node, level)) = pending.pop() {
        if entries.len() >= MAX_OUTLINE_ENTRIES {
            break;
        }
        if let Object::Reference(id) = node {
            if !visited.insert(*id) {
                continue;
            }
        }
        let Ok(item) = resolve(doc, node).as_dict() else {
            continue;
        };
        let title = match item.get(b"Title").map(|title| resolve(doc, title)) {
            Ok(Object::String(bytes, _)) => {
                sanitize_outline_title(&decode_pdf_text_string(doc, bytes))
            }
            _ => String::new(),
        };
        if !title.is_empty() {
            entries.push(PdfOutlineEntry {
                title,
                level,
                page: destinations.page_of(item),
            });
        }
        if let Ok(next) = item.get(b"Next") {
            pending.push((next, level));
        }
        if level < MAX_OUTLINE_DEPTH {
            if let Ok(child) = item.get(b"First") {
                pending.push((child, level + 1));
            }
        }
    }
    entries
}

struct Destinations<'a> {
    doc: &'a Document,
    pages: HashMap<ObjectId, usize>,
    named: HashMap<&'a [u8], &'a Object>,
}

impl<'a> Destinations<'a> {
    fn new(doc: &'a Document) -> Self {
        let pages = doc
            .get_pages()
            .into_iter()
            .map(|(number, id)| (id, number as usize))
            .collect();
        Self {
            doc,
            pages,
            named: named_destinations(doc),
        }
    }

    fn page_of(&self, item: &Dictionary) -> Option<usize> {
        item.get(b"Dest")
            .ok()
            .and_then(|dest| self.page_at(dest, 0))
            .or_else(|| {
                let action = resolve(self.doc, item.get(b"A").ok()?).as_dict().ok()?;
                if !matches!(action.get(b"S"), Ok(Object::Name(kind)) if kind == b"GoTo") {
                    return None;
                }
                self.page_at(action.get(b"D").ok()?, 0)
            })
    }

    fn page_at(&self, dest: &Object, hops: usize) -> Option<usize> {
        if hops > MAX_DESTINATION_HOPS {
            return None;
        }
        match resolve(self.doc, dest) {
            Object::Array(items) => match items.first()? {
                Object::Reference(id) => self.pages.get(id).copied(),
                Object::Integer(index) => usize::try_from(*index).ok().map(|index| index + 1),
                _ => None,
            },
            Object::Dictionary(dict) => self.page_at(dict.get(b"D").ok()?, hops + 1),
            Object::Name(name) | Object::String(name, _) => {
                self.page_at(self.named.get(name.as_slice())?, hops + 1)
            }
            _ => None,
        }
    }
}

fn named_destinations(doc: &Document) -> HashMap<&[u8], &Object> {
    let mut named = HashMap::new();
    let Ok(catalog) = doc.catalog() else {
        return named;
    };
    if let Ok(Object::Dictionary(dests)) = catalog.get(b"Dests").map(|dests| resolve(doc, dests)) {
        named.extend(dests.iter().map(|(name, dest)| (name.as_slice(), dest)));
    }
    let mut pending: Vec<&Object> = catalog
        .get(b"Names")
        .ok()
        .and_then(|names| resolve(doc, names).as_dict().ok())
        .and_then(|names| names.get(b"Dests").ok())
        .into_iter()
        .collect();
    let mut visited = HashSet::new();
    while let Some(node) = pending.pop() {
        if let Object::Reference(id) = node {
            if !visited.insert(*id) {
                continue;
            }
        }
        let Ok(node) = resolve(doc, node).as_dict() else {
            continue;
        };
        if let Ok(Object::Array(pairs)) = node.get(b"Names").map(|pairs| resolve(doc, pairs)) {
            for [key, dest] in pairs.as_chunks::<2>().0 {
                if let Object::String(key, _) = resolve(doc, key) {
                    named.insert(key.as_slice(), dest);
                }
            }
        }
        if let Ok(Object::Array(kids)) = node.get(b"Kids").map(|kids| resolve(doc, kids)) {
            pending.extend(kids);
        }
    }
    named
}

fn resolve<'a>(doc: &'a Document, object: &'a Object) -> &'a Object {
    match object {
        Object::Reference(id) => doc.get_object(*id).unwrap_or(object),
        other => other,
    }
}

fn sanitize_outline_title(title: &str) -> String {
    title
        .split(|ch: char| ch.is_whitespace() || ch.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::{PdfOutlineEntry, extract_outline_from_document, sanitize_outline_title};
    use lopdf::{Document, Object, ObjectId, StringFormat, dictionary};

    fn text(value: &[u8]) -> Object {
        Object::String(value.to_vec(), StringFormat::Literal)
    }

    fn document_with_pages(count: usize) -> (Document, ObjectId, Vec<ObjectId>) {
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let pages: Vec<ObjectId> = (0..count)
            .map(|_| doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id }))
            .collect();
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => pages.iter().map(|id| Object::Reference(*id)).collect::<Vec<_>>(),
                "Count" => count as i64,
                "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            }),
        );
        (doc, pages_id, pages)
    }

    fn finish(mut doc: Document, pages: ObjectId, mut catalog: lopdf::Dictionary) -> Document {
        catalog.set("Type", "Catalog");
        catalog.set("Pages", pages);
        let root = doc.add_object(catalog);
        doc.trailer.set("Root", root);
        doc
    }

    fn entry(title: &str, level: usize, page: Option<usize>) -> PdfOutlineEntry {
        PdfOutlineEntry {
            title: title.to_string(),
            level,
            page,
        }
    }

    #[test]
    fn bookmarks_resolve_direct_named_and_action_destinations() {
        let (mut doc, root, pages) = document_with_pages(3);
        let outlines = doc.new_object_id();
        let [intro, setup, usage] = [(); 3].map(|_| doc.new_object_id());
        doc.objects.insert(
            intro,
            Object::Dictionary(dictionary! {
                "Title" => text(b"1 Introduction"), "Parent" => outlines,
                "Dest" => vec![pages[0].into(), "Fit".into()],
                "First" => setup, "Last" => setup, "Next" => usage,
            }),
        );
        doc.objects.insert(
            setup,
            Object::Dictionary(dictionary! {
                "Title" => text(b"1.1 Setup"), "Parent" => intro, "Dest" => text(b"section.1.1"),
            }),
        );
        doc.objects.insert(
            usage,
            Object::Dictionary(dictionary! {
                "Title" => text(b"2 Usage"), "Parent" => outlines,
                "A" => dictionary! { "S" => "GoTo", "D" => Object::Name(b"chapter.2".to_vec()) },
            }),
        );
        doc.objects.insert(
            outlines,
            Object::Dictionary(dictionary! {
                "Type" => "Outlines", "First" => intro, "Last" => usage,
            }),
        );
        let leaf = doc.add_object(dictionary! {
            "Names" => vec![text(b"section.1.1"), vec![pages[1].into(), "XYZ".into()].into()],
        });
        let tree = doc.add_object(dictionary! { "Kids" => vec![leaf.into()] });
        let doc = finish(
            doc,
            root,
            dictionary! {
                "Outlines" => outlines,
                "Names" => dictionary! { "Dests" => tree },
                "Dests" => dictionary! { "chapter.2" => dictionary! { "D" => vec![pages[2].into(), "Fit".into()] } },
            },
        );

        assert_eq!(
            extract_outline_from_document(&doc),
            vec![
                entry("1 Introduction", 1, Some(1)),
                entry("1.1 Setup", 2, Some(2)),
                entry("2 Usage", 1, Some(3)),
            ]
        );
    }

    #[test]
    fn cyclic_bookmarks_are_listed_once() {
        let (mut doc, root, pages) = document_with_pages(1);
        let outlines = doc.new_object_id();
        let [first, second] = [(); 2].map(|_| doc.new_object_id());
        doc.objects.insert(
            first,
            Object::Dictionary(dictionary! {
                "Title" => text(b"First"), "Next" => second, "First" => first,
                "Dest" => vec![pages[0].into(), "Fit".into()],
            }),
        );
        doc.objects.insert(
            second,
            Object::Dictionary(dictionary! {
                "Title" => text(b"Second"), "Next" => first, "First" => outlines,
            }),
        );
        doc.objects.insert(
            outlines,
            Object::Dictionary(dictionary! { "First" => first }),
        );
        let doc = finish(doc, root, dictionary! { "Outlines" => outlines });

        assert_eq!(
            extract_outline_from_document(&doc),
            vec![entry("First", 1, Some(1)), entry("Second", 1, None)]
        );
    }

    #[test]
    fn remote_jumps_have_no_local_page_and_titles_use_pdf_text_encodings() {
        let (mut doc, root, _) = document_with_pages(1);
        let wide = doc.add_object(dictionary! {
            "Title" => text(b"\xfe\xff\x00R\x00\xe9\x00s\x00u\x00m\x00\xe9"),
        });
        let remote = doc.add_object(dictionary! {
            "Title" => text(b"Caf\xe9"), "Next" => wide,
            "A" => dictionary! { "S" => "GoToR", "F" => text(b"other.pdf"), "D" => vec![0.into(), "Fit".into()] },
        });
        let outlines = doc.add_object(dictionary! { "First" => remote });
        let doc = finish(doc, root, dictionary! { "Outlines" => outlines });

        assert_eq!(
            extract_outline_from_document(&doc),
            vec![entry("Café", 1, None), entry("Résumé", 1, None)]
        );
    }

    #[test]
    fn titles_collapse_control_characters_and_space() {
        assert_eq!(
            sanitize_outline_title("1: History\tand  Standards\r"),
            "1: History and Standards"
        );
    }
}
