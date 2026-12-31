use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};
use html5ever::tree_builder::{
    ElementFlags, NodeOrText, QuirksMode, TreeBuilder, TreeBuilderOpts, TreeSink,
};
use html5ever::{Attribute, LocalName, QualName, TokenizerResult};

pub(crate) type NodeId = usize;

const DOCUMENT: NodeId = 0;
const MAX_ELEMENT_DEPTH: usize = 512;

pub(crate) struct Dom {
    nodes: Vec<Node>,
}

struct Node {
    parent: Option<NodeId>,
    depth: usize,
    children: Vec<NodeId>,
    data: NodeData,
}

pub(crate) enum NodeData {
    Document,
    Element(Element),
    Text(String),
    Other,
}

pub(crate) struct Element {
    name: QualName,
    attrs: Vec<Attribute>,
    template_contents: Option<NodeId>,
}

impl Element {
    pub(crate) fn name(&self) -> &str {
        &self.name.local
    }

    pub(crate) fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|attr| &*attr.name.local == name)
            .map(|attr| &*attr.value)
    }

    pub(crate) fn classes(&self) -> impl Iterator<Item = &str> {
        self.attr("class").unwrap_or("").split_ascii_whitespace()
    }

    pub(crate) fn has_token(&self, attr: &str, token: &str) -> bool {
        self.attr(attr)
            .is_some_and(|value| value.split_ascii_whitespace().any(|t| t == token))
    }
}

impl Dom {
    pub(crate) fn document(&self) -> NodeId {
        DOCUMENT
    }

    pub(crate) fn data(&self, id: NodeId) -> &NodeData {
        &self.nodes[id].data
    }

    pub(crate) fn element(&self, id: NodeId) -> Option<&Element> {
        match &self.nodes[id].data {
            NodeData::Element(element) => Some(element),
            _ => None,
        }
    }

    pub(crate) fn children(&self, id: NodeId) -> &[NodeId] {
        &self.nodes[id].children
    }

    pub(crate) fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id].parent
    }

    pub(crate) fn ancestors(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self.parent(id), |&node| self.parent(node))
    }

    pub(crate) fn descendants(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let mut stack: Vec<NodeId> = self.children(id).iter().rev().copied().collect();
        std::iter::from_fn(move || {
            let node = stack.pop()?;
            stack.extend(self.children(node).iter().rev());
            Some(node)
        })
    }

    pub(crate) fn elements_named<'a>(
        &'a self,
        id: NodeId,
        name: &'a str,
    ) -> impl Iterator<Item = NodeId> + 'a {
        self.descendants(id)
            .filter(move |&node| self.element(node).is_some_and(|el| el.name() == name))
    }

    pub(crate) fn text_content(&self, id: NodeId) -> String {
        let mut text = String::new();
        for node in self.descendants(id) {
            if let NodeData::Text(value) = self.data(node) {
                text.push_str(value);
            }
        }
        text
    }
}

pub(crate) fn parse(source: &str, xhtml: bool) -> Dom {
    let builder = TreeBuilder::new(DomSink::new(), TreeBuilderOpts::default());
    let tokenizer = Tokenizer::new(
        Tags {
            builder,
            xhtml,
            cut_short: RefCell::default(),
        },
        TokenizerOpts::default(),
    );
    let input = BufferQueue::default();
    input.push_back(StrTendril::from_slice(source));
    while !matches!(tokenizer.feed(&input), TokenizerResult::Done) {}
    tokenizer.end();
    tokenizer.sink.builder.sink.finish()
}

struct Tags {
    builder: TreeBuilder<Handle, DomSink>,
    xhtml: bool,
    cut_short: RefCell<Vec<LocalName>>,
}

impl Tags {
    fn closes_itself(&self, tag: &Tag) -> bool {
        self.xhtml
            && matches!(tag.kind, TagKind::StartTag)
            && tag.self_closing
            && !is_void(&tag.name)
            && !self
                .builder
                .adjusted_current_node_present_but_not_in_html_namespace()
    }

    fn open(&self, tag: Tag, line_number: u64) -> TokenSinkResult<Handle> {
        let name = tag.name.clone();
        let result = self
            .builder
            .process_token(Token::TagToken(tag), line_number);
        let too_deep = self.builder.sink.newest_depth() > MAX_ELEMENT_DEPTH;
        if !too_deep || is_void(&name) || !matches!(result, TokenSinkResult::Continue) {
            return result;
        }
        self.cut_short.borrow_mut().push(name.clone());
        self.close(name, line_number)
    }

    fn close(&self, name: LocalName, line_number: u64) -> TokenSinkResult<Handle> {
        let end = Tag {
            kind: TagKind::EndTag,
            name,
            self_closing: false,
            attrs: Vec::new(),
            had_duplicate_attributes: false,
        };
        self.builder
            .process_token(Token::TagToken(end), line_number)
    }

    fn was_cut_short(&self, name: &LocalName) -> bool {
        let mut cut_short = self.cut_short.borrow_mut();
        let is_newest = cut_short.last() == Some(name);
        if is_newest {
            cut_short.pop();
        }
        is_newest
    }
}

impl TokenSink for Tags {
    type Handle = Handle;

    fn process_token(&self, token: Token, line_number: u64) -> TokenSinkResult<Handle> {
        let Token::TagToken(tag) = token else {
            return self.builder.process_token(token, line_number);
        };
        if self.closes_itself(&tag) {
            let name = tag.name.clone();
            let start = Tag {
                self_closing: false,
                ..tag
            };
            let _ = self
                .builder
                .process_token(Token::TagToken(start), line_number);
            return self.close(name, line_number);
        }
        match tag.kind {
            TagKind::StartTag => self.open(tag, line_number),
            TagKind::EndTag if self.was_cut_short(&tag.name) => TokenSinkResult::Continue,
            TagKind::EndTag => self
                .builder
                .process_token(Token::TagToken(tag), line_number),
        }
    }

    fn end(&self) {
        self.builder.end();
    }

    fn adjusted_current_node_present_but_not_in_html_namespace(&self) -> bool {
        self.builder
            .adjusted_current_node_present_but_not_in_html_namespace()
    }
}

fn is_void(name: &LocalName) -> bool {
    matches!(
        &**name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

#[derive(Clone)]
struct Handle {
    id: NodeId,
    name: Option<Rc<QualName>>,
}

impl Handle {
    fn nameless(id: NodeId) -> Self {
        Self { id, name: None }
    }
}

#[derive(Default)]
struct Nodes {
    all: Vec<Node>,
    newest_element: NodeId,
}

impl Nodes {
    fn push(&mut self, data: NodeData) -> NodeId {
        self.all.push(Node {
            parent: None,
            depth: 0,
            children: Vec::new(),
            data,
        });
        self.all.len() - 1
    }

    fn detach(&mut self, id: NodeId) {
        if let Some(parent) = self.all[id].parent.take() {
            self.all[parent].children.retain(|&child| child != id);
        }
    }

    fn insert(&mut self, parent: NodeId, before: Option<NodeId>, child: NodeOrText<Handle>) {
        let id = match child {
            NodeOrText::AppendNode(node) => {
                self.detach(node.id);
                node.id
            }
            NodeOrText::AppendText(text) => {
                let at = self.position(parent, before);
                let previous = at
                    .checked_sub(1)
                    .map(|index| self.all[parent].children[index]);
                if let Some(NodeData::Text(existing)) =
                    previous.map(|node| &mut self.all[node].data)
                {
                    existing.push_str(&text);
                    return;
                }
                self.push(NodeData::Text(text.to_string()))
            }
        };
        let at = self.position(parent, before);
        self.all[id].parent = Some(parent);
        self.all[id].depth = self.all[parent].depth + 1;
        if matches!(self.all[id].data, NodeData::Element(_)) {
            self.newest_element = id;
        }
        self.all[parent].children.insert(at, id);
    }

    fn position(&self, parent: NodeId, before: Option<NodeId>) -> usize {
        let children = &self.all[parent].children;
        before
            .and_then(|sibling| children.iter().rposition(|&child| child == sibling))
            .unwrap_or(children.len())
    }
}

struct DomSink(RefCell<Nodes>);

impl DomSink {
    fn new() -> Self {
        let mut nodes = Nodes::default();
        nodes.push(NodeData::Document);
        Self(RefCell::new(nodes))
    }

    fn newest_depth(&self) -> usize {
        let nodes = self.0.borrow();
        nodes.all[nodes.newest_element].depth
    }
}

impl TreeSink for DomSink {
    type Handle = Handle;
    type Output = Dom;
    type ElemName<'a> = &'a QualName;

    fn finish(self) -> Dom {
        Dom {
            nodes: self.0.into_inner().all,
        }
    }

    fn parse_error(&self, _message: Cow<'static, str>) {}

    fn get_document(&self) -> Handle {
        Handle::nameless(DOCUMENT)
    }

    fn elem_name<'a>(&'a self, target: &'a Handle) -> &'a QualName {
        match &target.name {
            Some(name) => name,
            None => unreachable!("the tree builder asks only elements for their name"),
        }
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> Handle {
        let mut nodes = self.0.borrow_mut();
        let template_contents = flags.template.then(|| nodes.push(NodeData::Document));
        let id = nodes.push(NodeData::Element(Element {
            name: name.clone(),
            attrs,
            template_contents,
        }));
        Handle {
            id,
            name: Some(Rc::new(name)),
        }
    }

    fn create_comment(&self, _text: StrTendril) -> Handle {
        Handle::nameless(self.0.borrow_mut().push(NodeData::Other))
    }

    fn create_pi(&self, _target: StrTendril, _data: StrTendril) -> Handle {
        Handle::nameless(self.0.borrow_mut().push(NodeData::Other))
    }

    fn append(&self, parent: &Handle, child: NodeOrText<Handle>) {
        self.0.borrow_mut().insert(parent.id, None, child);
    }

    fn append_based_on_parent_node(
        &self,
        element: &Handle,
        prev_element: &Handle,
        child: NodeOrText<Handle>,
    ) {
        let has_parent = self.0.borrow().all[element.id].parent.is_some();
        if has_parent {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}

    fn get_template_contents(&self, target: &Handle) -> Handle {
        match &self.0.borrow().all[target.id].data {
            NodeData::Element(Element {
                template_contents: Some(contents),
                ..
            }) => Handle::nameless(*contents),
            _ => unreachable!("the tree builder asks only templates for their contents"),
        }
    }

    fn same_node(&self, x: &Handle, y: &Handle) -> bool {
        x.id == y.id
    }

    fn set_quirks_mode(&self, _mode: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &Handle, new_node: NodeOrText<Handle>) {
        let mut nodes = self.0.borrow_mut();
        if let Some(parent) = nodes.all[sibling.id].parent {
            nodes.insert(parent, Some(sibling.id), new_node);
        }
    }

    fn add_attrs_if_missing(&self, target: &Handle, attrs: Vec<Attribute>) {
        if let NodeData::Element(element) = &mut self.0.borrow_mut().all[target.id].data {
            for attr in attrs {
                if !element
                    .attrs
                    .iter()
                    .any(|existing| existing.name == attr.name)
                {
                    element.attrs.push(attr);
                }
            }
        }
    }

    fn remove_from_parent(&self, target: &Handle) {
        self.0.borrow_mut().detach(target.id);
    }

    fn reparent_children(&self, node: &Handle, new_parent: &Handle) {
        let mut nodes = self.0.borrow_mut();
        let children = std::mem::take(&mut nodes.all[node.id].children);
        for &child in &children {
            nodes.all[child].parent = Some(new_parent.id);
        }
        nodes.all[new_parent.id].children.extend(children);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(dom: &Dom, id: NodeId) -> Vec<String> {
        dom.descendants(id)
            .filter_map(|node| dom.element(node).map(|el| el.name().to_string()))
            .collect()
    }

    #[test]
    fn xhtml_self_closing_elements_hold_no_text() {
        let source = r#"<html><head><script src="a.js"/></head><body><p><a id="p1"/>Kept text.</p></body></html>"#;
        let dom = parse(source, true);
        let paragraph = dom
            .elements_named(dom.document(), "p")
            .next()
            .expect("paragraph");
        assert_eq!(dom.text_content(paragraph), "Kept text.");
        let anchor = dom
            .elements_named(dom.document(), "a")
            .next()
            .expect("anchor");
        assert!(dom.children(anchor).is_empty());

        let html = parse(source, false);
        assert_eq!(html.elements_named(html.document(), "p").count(), 0);
    }

    #[test]
    fn a_page_goes_on_after_it_names_its_encoding() {
        let dom = parse(
            r#"<html><head><meta charset="utf-8"><title>Name</title></head><body><p>Kept text.</p></body></html>"#,
            false,
        );
        assert_eq!(
            names(&dom, dom.document()),
            ["html", "head", "meta", "title", "body", "p"]
        );
        assert_eq!(dom.text_content(dom.document()), "NameKept text.");
    }

    #[test]
    fn elements_that_stand_too_deep_leave_their_text_to_the_one_around_them() {
        let levels = 2000;
        for tag in ["div", "blockquote", "b"] {
            let source = format!(
                "<main>{}deepest{}<p>next</p></main><p>last</p>",
                format!("<{tag}>x ").repeat(levels),
                format!("</{tag}>").repeat(levels)
            );
            let dom = parse(&source, false);
            let deepest = dom
                .descendants(dom.document())
                .map(|node| dom.ancestors(node).count())
                .max();
            assert!(deepest <= Some(MAX_ELEMENT_DEPTH + 1), "{tag}: {deepest:?}");
            assert_eq!(
                dom.text_content(dom.document()),
                format!("{}deepestnextlast", "x ".repeat(levels))
            );
            let paragraphs: Vec<NodeId> = dom.elements_named(dom.document(), "p").collect();
            let parents = paragraphs.iter().map(|&p| {
                let parent = dom.parent(p).and_then(|parent| dom.element(parent));
                parent.map(Element::name)
            });
            assert!(parents.eq([Some("main"), Some("body")]), "{tag}");
        }
    }

    #[test]
    fn a_script_that_stands_too_deep_does_not_turn_into_text() {
        let source = format!(
            "{}<script>if (a < b) {{}}</script>kept",
            "<div>".repeat(600)
        );
        let dom = parse(&source, false);
        let script = dom.elements_named(dom.document(), "script").next();
        assert_eq!(dom.text_content(script.unwrap()), "if (a < b) {}");
    }

    #[test]
    fn foreign_content_keeps_its_own_self_closing_rules() {
        let dom = parse(
            r#"<html><body><svg><path d="M0 0"/><image href="a.png"/></svg><p>after</p></body></html>"#,
            true,
        );
        let svg = dom.elements_named(dom.document(), "svg").next().unwrap();
        assert_eq!(names(&dom, svg), ["path", "image"]);
    }

    #[test]
    fn adjacent_text_is_merged_and_misnested_markup_is_repaired() {
        let dom = parse("<p>one <b>two <i>three</b> four</i></p><p>five", false);
        let paragraphs: Vec<NodeId> = dom.elements_named(dom.document(), "p").collect();
        assert_eq!(paragraphs.len(), 2);
        assert_eq!(dom.text_content(paragraphs[0]), "one two three four");
        assert_eq!(dom.text_content(paragraphs[1]), "five");
    }
}
