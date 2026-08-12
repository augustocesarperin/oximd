use std::borrow::Cow;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
    TokenizerResult,
};
use html5ever::tree_builder::{
    ElementFlags, NodeOrText, QuirksMode, TreeBuilder, TreeBuilderOpts, TreeSink,
};
use html5ever::{Attribute, ExpandedName, LocalName, QualName};

pub(crate) type NodeId = usize;

const DOCUMENT: NodeId = 0;

pub(crate) struct Dom {
    nodes: Vec<Node>,
}

struct Node {
    parent: Option<NodeId>,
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
    let mut tokenizer = Tokenizer::new(Tags { builder, xhtml }, TokenizerOpts::default());
    let mut input = BufferQueue::default();
    input.push_back(StrTendril::from_slice(source));
    while let TokenizerResult::Script(_) = tokenizer.feed(&mut input) {}
    tokenizer.end();
    tokenizer.sink.builder.sink.finish()
}

struct Tags {
    builder: TreeBuilder<NodeId, DomSink>,
    xhtml: bool,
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
}

impl TokenSink for Tags {
    type Handle = NodeId;

    fn process_token(&mut self, token: Token, line_number: u64) -> TokenSinkResult<NodeId> {
        match token {
            Token::TagToken(tag) if self.closes_itself(&tag) => {
                let end = Tag {
                    kind: TagKind::EndTag,
                    name: tag.name.clone(),
                    self_closing: false,
                    attrs: Vec::new(),
                };
                let start = Tag {
                    self_closing: false,
                    ..tag
                };
                let _ = self
                    .builder
                    .process_token(Token::TagToken(start), line_number);
                self.builder
                    .process_token(Token::TagToken(end), line_number)
            }
            token => self.builder.process_token(token, line_number),
        }
    }

    fn end(&mut self) {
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

struct DomSink {
    nodes: Vec<Node>,
}

impl DomSink {
    fn new() -> Self {
        let mut sink = Self { nodes: Vec::new() };
        sink.push(NodeData::Document);
        sink
    }

    fn push(&mut self, data: NodeData) -> NodeId {
        self.nodes.push(Node {
            parent: None,
            children: Vec::new(),
            data,
        });
        self.nodes.len() - 1
    }

    fn detach(&mut self, id: NodeId) {
        if let Some(parent) = self.nodes[id].parent.take() {
            self.nodes[parent].children.retain(|&child| child != id);
        }
    }

    fn insert(&mut self, parent: NodeId, before: Option<NodeId>, child: NodeOrText<NodeId>) {
        let id = match child {
            NodeOrText::AppendNode(id) => {
                self.detach(id);
                id
            }
            NodeOrText::AppendText(text) => {
                let at = self.position(parent, before);
                let previous = at
                    .checked_sub(1)
                    .map(|index| self.nodes[parent].children[index]);
                if let Some(NodeData::Text(existing)) =
                    previous.map(|node| &mut self.nodes[node].data)
                {
                    existing.push_str(&text);
                    return;
                }
                self.push(NodeData::Text(text.to_string()))
            }
        };
        let at = self.position(parent, before);
        self.nodes[id].parent = Some(parent);
        self.nodes[parent].children.insert(at, id);
    }

    fn position(&self, parent: NodeId, before: Option<NodeId>) -> usize {
        let children = &self.nodes[parent].children;
        before
            .and_then(|sibling| children.iter().position(|&child| child == sibling))
            .unwrap_or(children.len())
    }
}

impl TreeSink for DomSink {
    type Handle = NodeId;
    type Output = Dom;

    fn finish(self) -> Dom {
        Dom { nodes: self.nodes }
    }

    fn parse_error(&mut self, _message: Cow<'static, str>) {}

    fn get_document(&mut self) -> NodeId {
        DOCUMENT
    }

    fn elem_name<'a>(&'a self, target: &'a NodeId) -> ExpandedName<'a> {
        match &self.nodes[*target].data {
            NodeData::Element(element) => element.name.expanded(),
            _ => unreachable!("the tree builder asks only elements for their name"),
        }
    }

    fn create_element(
        &mut self,
        name: QualName,
        attrs: Vec<Attribute>,
        flags: ElementFlags,
    ) -> NodeId {
        let template_contents = flags.template.then(|| self.push(NodeData::Document));
        self.push(NodeData::Element(Element {
            name,
            attrs,
            template_contents,
        }))
    }

    fn create_comment(&mut self, _text: StrTendril) -> NodeId {
        self.push(NodeData::Other)
    }

    fn create_pi(&mut self, _target: StrTendril, _data: StrTendril) -> NodeId {
        self.push(NodeData::Other)
    }

    fn append(&mut self, parent: &NodeId, child: NodeOrText<NodeId>) {
        self.insert(*parent, None, child);
    }

    fn append_based_on_parent_node(
        &mut self,
        element: &NodeId,
        prev_element: &NodeId,
        child: NodeOrText<NodeId>,
    ) {
        if self.nodes[*element].parent.is_some() {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(&mut self, _: StrTendril, _: StrTendril, _: StrTendril) {}

    fn get_template_contents(&mut self, target: &NodeId) -> NodeId {
        match &self.nodes[*target].data {
            NodeData::Element(Element {
                template_contents: Some(contents),
                ..
            }) => *contents,
            _ => unreachable!("the tree builder asks only templates for their contents"),
        }
    }

    fn same_node(&self, x: &NodeId, y: &NodeId) -> bool {
        x == y
    }

    fn set_quirks_mode(&mut self, _mode: QuirksMode) {}

    fn append_before_sibling(&mut self, sibling: &NodeId, new_node: NodeOrText<NodeId>) {
        if let Some(parent) = self.nodes[*sibling].parent {
            self.insert(parent, Some(*sibling), new_node);
        }
    }

    fn add_attrs_if_missing(&mut self, target: &NodeId, attrs: Vec<Attribute>) {
        if let NodeData::Element(element) = &mut self.nodes[*target].data {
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

    fn remove_from_parent(&mut self, target: &NodeId) {
        self.detach(*target);
    }

    fn reparent_children(&mut self, node: &NodeId, new_parent: &NodeId) {
        let children = std::mem::take(&mut self.nodes[*node].children);
        for &child in &children {
            self.nodes[child].parent = Some(*new_parent);
        }
        self.nodes[*new_parent].children.extend(children);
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
