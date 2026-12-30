use std::collections::HashMap;
use std::fmt::{Display, Write};
use std::ops::Range;

use oximd_core::Error;
use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::name::{Namespace, NamespaceResolver, ResolveResult};
use quick_xml::{NsReader, XmlVersion};

use crate::extraction::charset::decode_markup;

const MAX_DEPTH: usize = 50_000;
const UNDERSTOOD: [&str; 6] = ["a14", "cx", "sle15", "wpc", "wpg", "wps"];

fn usual_prefix(namespace: &str) -> &'static str {
    let official = [
        "http://schemas.openxmlformats.org/",
        "http://purl.oclc.org/ooxml/",
    ]
    .iter()
    .find_map(|family| namespace.strip_prefix(family))
    .map(|path| path.replace("/2006/", "/"));
    match official.as_deref().unwrap_or(namespace) {
        "wordprocessingml/main" => "w",
        "spreadsheetml/main" => "x",
        "presentationml/main" => "p",
        "drawingml/main" => "a",
        "drawingml/wordprocessingDrawing" => "wp",
        "drawingml/spreadsheetDrawing" => "xdr",
        "drawingml/picture" => "pic",
        "drawingml/chart" => "c",
        "drawingml/diagram" => "dgm",
        "officeDocument/relationships" => "r",
        "officeDocument/math" => "m",
        "package/relationships" => "rel",
        "package/content-types" => "ct",
        "markup-compatibility/2006" => "mc",
        "http://www.w3.org/XML/1998/namespace" => "xml",
        "http://schemas.microsoft.com/office/word/2010/wordml" => "w14",
        "http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas" => "wpc",
        "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup" => "wpg",
        "http://schemas.microsoft.com/office/word/2010/wordprocessingShape" => "wps",
        "http://schemas.microsoft.com/office/drawing/2010/main" => "a14",
        "http://schemas.microsoft.com/office/drawing/2012/slicer" => "sle15",
        "urn:schemas-microsoft-com:vml" => "v",
        "urn:schemas-microsoft-com:office:office" => "o",
        charts if charts.ends_with("/chartex") => "cx",
        _ => "?",
    }
}

#[derive(Default)]
pub(super) struct Tree {
    nodes: Vec<Node>,
    attributes: Vec<Attribute>,
    names: Vec<String>,
    text: String,
}

struct Node {
    name: u32,
    attributes: Range<u32>,
    text: Range<u32>,
    end: u32,
}

struct Attribute {
    name: u32,
    value: Range<u32>,
}

impl Tree {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let source = decode_markup(bytes);
        let mut reader = NsReader::from_str(&source);
        reader.config_mut().expand_empty_elements = true;
        let mut builder = Builder::default();
        loop {
            match reader.read_event().map_err(damaged)? {
                Event::Start(start) => {
                    if builder.open.len() >= MAX_DEPTH {
                        return Err(damaged("too many elements stand inside one another"));
                    }
                    if !builder.open(&start, reader.resolver()) {
                        reader.read_to_end(start.name()).map_err(damaged)?;
                    }
                }
                Event::End(_) => builder.close(),
                Event::Text(text) => builder.text(&text.decode().map_err(damaged)?),
                Event::CData(text) => builder.text(&text.decode().map_err(damaged)?),
                Event::GeneralRef(reference) => {
                    if let Some(sign) = sign_of(&reference) {
                        builder.text(sign.encode_utf8(&mut [0; 4]));
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        builder.finish()
    }

    pub(super) fn root(&self) -> Element<'_> {
        Element { tree: self, at: 0 }
    }
}

pub(super) fn damaged(error: impl std::fmt::Display) -> Error {
    format!("The document is damaged: {error}").into()
}

pub(super) fn sign_of(reference: &BytesRef<'_>) -> Option<char> {
    if let Ok(Some(sign)) = reference.resolve_char_ref() {
        return Some(sign);
    }
    match &reference[..] {
        b"amp" => Some('&'),
        b"lt" => Some('<'),
        b"gt" => Some('>'),
        b"quot" => Some('"'),
        b"apos" => Some('\''),
        _ => None,
    }
}

enum Frame {
    Node(usize),
    Through,
    Alternatives { taken: bool },
}

#[derive(Default)]
struct Builder {
    tree: Tree,
    ids: HashMap<String, u32>,
    elements_seen: HashMap<Vec<u8>, u32>,
    attributes_seen: HashMap<Vec<u8>, u32>,
    open: Vec<(Frame, bool)>,
}

impl Builder {
    fn open(&mut self, start: &BytesStart<'_>, resolver: &NamespaceResolver) -> bool {
        let redefines = start
            .attributes_raw()
            .windows(5)
            .any(|word| word == b"xmlns");
        if redefines {
            self.forget_prefixes();
        }
        let name = self.element_name(start, resolver);
        let frame = match (
            self.tree.names[name as usize].as_str(),
            self.open.last_mut(),
        ) {
            ("mc:AlternateContent", _) => Frame::Alternatives { taken: false },
            (branch @ ("mc:Choice" | "mc:Fallback"), Some((Frame::Alternatives { taken }, _))) => {
                if *taken || branch == "mc:Choice" && !is_understood(start, resolver) {
                    if redefines {
                        self.forget_prefixes();
                    }
                    return false;
                }
                *taken = true;
                Frame::Through
            }
            _ => Frame::Node(self.push(name, start, resolver)),
        };
        self.open.push((frame, redefines));
        true
    }

    fn push(&mut self, name: u32, start: &BytesStart<'_>, resolver: &NamespaceResolver) -> usize {
        let first = self.tree.attributes.len() as u32;
        for attribute in start.attributes().with_checks(false).flatten() {
            let key = attribute.key.as_ref();
            if key.starts_with(b"xmlns") {
                continue;
            }
            let name = match self.attributes_seen.get(key) {
                Some(&name) => name,
                None => {
                    let (space, local) = resolver.resolve_attribute(attribute.key);
                    let name = self.id_of(&canonical(space, local.as_ref()));
                    self.attributes_seen.insert(key.to_vec(), name);
                    name
                }
            };
            let from = self.tree.text.len() as u32;
            if let Ok(value) = attribute.normalized_value(XmlVersion::Implicit1_0) {
                self.tree.text.push_str(&value);
            }
            self.tree.attributes.push(Attribute {
                name,
                value: from..self.tree.text.len() as u32,
            });
        }
        self.add(name, first)
    }

    fn add(&mut self, name: u32, first_attribute: u32) -> usize {
        let at = self.tree.nodes.len();
        let text = self.tree.text.len() as u32;
        self.tree.nodes.push(Node {
            name,
            attributes: first_attribute..self.tree.attributes.len() as u32,
            text: text..text,
            end: at as u32 + 1,
        });
        at
    }

    fn close(&mut self) {
        let Some((frame, redefines)) = self.open.pop() else {
            return;
        };
        if let Frame::Node(at) = frame {
            self.tree.nodes[at].end = self.tree.nodes.len() as u32;
        }
        if redefines {
            self.forget_prefixes();
        }
    }

    fn text(&mut self, text: &str) {
        if let Some((Frame::Node(at), _)) = self.open.last() {
            let node = &mut self.tree.nodes[*at];
            if node.text.end as usize == self.tree.text.len() {
                self.tree.text.push_str(text);
                node.text.end = self.tree.text.len() as u32;
            }
        }
    }

    fn element_name(&mut self, start: &BytesStart<'_>, resolver: &NamespaceResolver) -> u32 {
        let raw = start.name();
        if let Some(&name) = self.elements_seen.get(raw.as_ref()) {
            return name;
        }
        let (space, local) = resolver.resolve_element(raw);
        let name = self.id_of(&canonical(space, local.as_ref()));
        self.elements_seen.insert(raw.as_ref().to_vec(), name);
        name
    }

    fn id_of(&mut self, name: &str) -> u32 {
        if let Some(&id) = self.ids.get(name) {
            return id;
        }
        let id = self.tree.names.len() as u32;
        self.tree.names.push(name.to_owned());
        self.ids.insert(name.to_owned(), id);
        id
    }

    fn forget_prefixes(&mut self) {
        self.elements_seen.clear();
        self.attributes_seen.clear();
    }

    fn finish(mut self) -> Result<Tree, Error> {
        while !self.open.is_empty() {
            self.close();
        }
        if self.tree.nodes.is_empty() {
            return Err(damaged("a part of it is empty"));
        }
        Ok(self.tree)
    }
}

#[derive(Default)]
pub(super) struct Writer(Builder);

impl Writer {
    pub(super) fn open(&mut self, name: &str, attributes: &[(&str, &dyn Display)]) {
        let name = self.0.id_of(name);
        let first = self.0.tree.attributes.len() as u32;
        for (name, value) in attributes {
            let name = self.0.id_of(name);
            let from = self.0.tree.text.len() as u32;
            let _ = write!(self.0.tree.text, "{value}");
            self.0.tree.attributes.push(Attribute {
                name,
                value: from..self.0.tree.text.len() as u32,
            });
        }
        let at = self.0.add(name, first);
        self.0.open.push((Frame::Node(at), false));
    }

    pub(super) fn close(&mut self) {
        self.0.close();
    }

    pub(super) fn leaf(&mut self, name: &str, attributes: &[(&str, &dyn Display)]) {
        self.open(name, attributes);
        self.close();
    }

    pub(super) fn text(&mut self, text: &str) {
        self.0.text(text);
    }

    pub(super) fn finished(self) -> Result<Tree, Error> {
        self.0.finish()
    }
}

fn canonical(space: ResolveResult<'_>, local: &[u8]) -> String {
    let local = String::from_utf8_lossy(local);
    match space {
        ResolveResult::Unbound => local.into_owned(),
        ResolveResult::Bound(Namespace(name)) => {
            let prefix = std::str::from_utf8(name).map_or("?", usual_prefix);
            format!("{prefix}:{local}")
        }
        ResolveResult::Unknown(_) => format!("?:{local}"),
    }
}

fn is_understood(choice: &BytesStart<'_>, resolver: &NamespaceResolver) -> bool {
    let Ok(Some(requires)) = choice.try_get_attribute("Requires") else {
        return false;
    };
    let value = String::from_utf8_lossy(&requires.value).into_owned();
    let mut prefixes = value.split_ascii_whitespace().peekable();
    prefixes.peek().is_some()
        && prefixes.all(|prefix| {
            let name = format!("{prefix}:any");
            let (space, _) = resolver.resolve_element(quick_xml::name::QName(name.as_bytes()));
            matches!(space, ResolveResult::Bound(Namespace(name))
                if std::str::from_utf8(name).is_ok_and(|name| UNDERSTOOD.contains(&usual_prefix(name))))
        })
}

#[derive(Clone, Copy)]
pub(super) struct Element<'t> {
    tree: &'t Tree,
    at: usize,
}

impl<'t> Element<'t> {
    fn node(self) -> &'t Node {
        &self.tree.nodes[self.at]
    }

    pub(super) fn name(self) -> &'t str {
        &self.tree.names[self.node().name as usize]
    }

    pub(super) fn is(self, name: &str) -> bool {
        self.name() == name
    }

    pub(super) fn attr(self, name: &str) -> Option<&'t str> {
        let range = &self.node().attributes;
        self.tree.attributes[range.start as usize..range.end as usize]
            .iter()
            .find(|attribute| self.tree.names[attribute.name as usize] == name)
            .map(|attribute| self.slice(&attribute.value))
    }

    pub(super) fn text(self) -> &'t str {
        self.slice(&self.node().text)
    }

    fn slice(self, range: &Range<u32>) -> &'t str {
        &self.tree.text[range.start as usize..range.end as usize]
    }

    pub(super) fn children(self) -> impl Iterator<Item = Self> + use<'t> {
        let (tree, end) = (self.tree, self.node().end as usize);
        let first = Some(self.at + 1).filter(|&at| at < end);
        std::iter::successors(first, move |&at| {
            Some(tree.nodes[at].end as usize).filter(|&next| next < end)
        })
        .map(move |at| Self { tree, at })
    }

    pub(super) fn descendants(self) -> impl Iterator<Item = Self> + use<'t> {
        let tree = self.tree;
        (self.at + 1..self.node().end as usize).map(move |at| Self { tree, at })
    }

    pub(super) fn child(self, name: &str) -> Option<Self> {
        self.children().find(|child| child.is(name))
    }

    pub(super) fn all(self, name: &'static str) -> impl Iterator<Item = Self> + use<'t> {
        self.children().filter(move |child| child.is(name))
    }

    pub(super) fn down(self, path: &[&str]) -> Option<Self> {
        path.iter().try_fold(self, |node, name| node.child(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(source: &str) -> Tree {
        Tree::parse(source.as_bytes()).unwrap()
    }

    #[test]
    fn a_vocabulary_has_one_name_whatever_prefix_the_file_gives_it() {
        let transitional = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
        let strict = "http://purl.oclc.org/ooxml/wordprocessingml/main";
        for source in [
            format!("<w:document xmlns:w='{transitional}'><w:p w:id='7'/></w:document>"),
            format!("<document xmlns='{strict}' xmlns:q='{strict}'><p q:id='7'/></document>"),
        ] {
            let tree = tree(&source);
            let root = tree.root();
            assert_eq!(root.name(), "w:document");
            assert_eq!(root.child("w:p").unwrap().attr("w:id"), Some("7"));
        }
    }

    #[test]
    fn an_attribute_without_a_prefix_is_not_the_one_with_a_prefix() {
        let relationships = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let tree = tree(&format!(
            "<s xmlns:k='{relationships}' id='256' k:id='rId2'/>"
        ));
        assert_eq!(tree.root().attr("id"), Some("256"));
        assert_eq!(tree.root().attr("r:id"), Some("rId2"));
    }

    #[test]
    fn text_keeps_its_references_and_the_children_their_order() {
        let tree = tree("<r><t>a &lt; b &amp;&#32;c&#x2026;</t><b><t>in</t></b><t/></r>");
        let root = tree.root();
        let names: Vec<&str> = root.children().map(Element::name).collect();
        assert_eq!(names, ["t", "b", "t"]);
        assert_eq!(root.child("t").unwrap().text(), "a < b & c\u{2026}");
        let texts: Vec<&str> = root
            .descendants()
            .filter(|node| node.is("t"))
            .map(Element::text)
            .collect();
        assert_eq!(texts, ["a < b & c\u{2026}", "in", ""]);
    }

    #[test]
    fn one_of_the_alternatives_is_read_and_only_one() {
        let source = |requires: &str| {
            format!(
                "<r xmlns:mc='http://schemas.openxmlformats.org/markup-compatibility/2006'
                    xmlns:wps='http://schemas.microsoft.com/office/word/2010/wordprocessingShape'
                    xmlns:ink='http://schemas.microsoft.com/ink/2010/main'>
                 <mc:AlternateContent>
                   <mc:Choice Requires='{requires}'><t>new</t></mc:Choice>
                   <mc:Fallback><t>old</t></mc:Fallback>
                 </mc:AlternateContent><t>after</t></r>"
            )
        };
        let read = |requires| {
            let tree = tree(&source(requires));
            let texts = tree.root().children().map(|node| node.text().to_owned());
            texts.collect::<Vec<_>>()
        };
        assert_eq!(read("wps"), ["new", "after"]);
        assert_eq!(read("ink"), ["old", "after"]);
        assert_eq!(read("wps ink"), ["old", "after"]);
    }

    #[test]
    fn a_cut_or_broken_file_gives_what_was_read_or_an_error_and_never_a_panic() {
        let whole = "<r a='1'><p><t>one</t></p><p><t>two</t></p></r>";
        for end in 0..=whole.len() {
            let _ = Tree::parse(&whole.as_bytes()[..end]);
        }
        assert!(Tree::parse(b"").is_err());
        assert!(Tree::parse(b"not xml").is_err());
        assert!(Tree::parse(b"<a><b></a>").is_err());
        let deep = "<a>".repeat(200_000);
        assert!(Tree::parse(deep.as_bytes()).is_err());
    }
}
