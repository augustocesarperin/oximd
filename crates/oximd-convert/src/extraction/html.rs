use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use oximd_core::{Error, is_bullet_glyph};
use oximd_markdown::{Block, render_blocks};

use super::charset::decode_markup;
use super::css::{FontSize, Stylesheet, font_size_of};
use super::dom::{self, Dom, Element, NodeData, NodeId};
use super::mathml;

const MAX_DEPTH: usize = 256;
const MAX_SPAN: usize = 256;

const SKIPPED: [&str; 25] = [
    "head", "script", "style", "noscript", "template", "nav", "button", "select", "textarea",
    "iframe", "object", "embed", "canvas", "audio", "video", "map", "datalist", "dialog", "title",
    "meta", "link", "base", "param", "source", "track",
];

const LEADING_ID_NODES: usize = 6;

#[derive(Default)]
pub(crate) struct Notes {
    labels: HashMap<String, usize>,
    markers: HashSet<String>,
}

impl Notes {
    fn label(&mut self, key: &str) -> usize {
        let next = self.labels.len() + 1;
        *self.labels.entry(key.to_string()).or_insert(next)
    }
}

pub(crate) struct Page<'p> {
    pub(crate) style: &'p Stylesheet,
    pub(crate) path: &'p str,
    pub(crate) web_page: bool,
    pub(crate) notes: &'p mut Notes,
    pub(crate) images: &'p mut dyn FnMut(&str) -> Option<String>,
    pub(crate) generic_alts: &'p HashSet<String>,
}

pub fn file_looks_like_html(input_path: &str) -> bool {
    let path = Path::new(input_path);
    if path.extension().is_some_and(|ext| {
        matches!(
            ext.to_string_lossy().to_ascii_lowercase().as_str(),
            "html" | "htm" | "xhtml"
        )
    }) {
        return true;
    }
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut header = [0u8; 512];
    let Ok(read) = file.read(&mut header) else {
        return false;
    };
    let head = decode_markup(&header[..read]).to_ascii_lowercase();
    head.contains("<!doctype html") || head.contains("<html")
}

pub fn convert_html_to_markdown(
    input_path: &str,
    output_md: &str,
    export_images: bool,
) -> Result<String, Error> {
    let raw = fs::read(input_path).map_err(|err| format!("Failed to read HTML file: {err}"))?;
    let source = decode_markup(&raw);
    let path = Path::new(input_path);
    let xhtml = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("xhtml"))
        || source.trim_start().starts_with("<?xml");
    let base = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let root = fs::canonicalize(base).ok();
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();

    let mut assets = Assets::new(output_md, export_images);
    let mut images = |reference: &str| {
        if !assets.enabled() {
            return None;
        }
        let file = resource_path("", reference)?;
        let root = root.as_deref()?;
        assets.save(&file, || read_within(root, &file))
    };
    let markdown = page_markdown(&source, xhtml, &name, &mut images);
    if markdown.trim().is_empty() {
        return Err("HTML document contained no convertible content.".into());
    }
    Ok(markdown)
}

fn read_within(root: &Path, file: &str) -> Option<Vec<u8>> {
    let target = fs::canonicalize(root.join(file)).ok()?;
    target
        .starts_with(root)
        .then(|| fs::read(target).ok())
        .flatten()
}

const MIN_GENERIC_ALT_USES: usize = 3;

pub(crate) fn generic_alt_texts(
    doms: impl IntoIterator<Item = impl Borrow<Dom>>,
) -> HashSet<String> {
    let mut uses: HashMap<String, usize> = HashMap::new();
    for dom in doms {
        let dom = dom.borrow();
        for id in dom.elements_named(dom.document(), "img") {
            let alt = dom.element(id).and_then(|el| el.attr("alt")).map(text_key);
            if let Some(alt) = alt.filter(|alt| !alt.is_empty()) {
                *uses.entry(alt).or_default() += 1;
            }
        }
    }
    uses.into_iter()
        .filter(|&(_, count)| count >= MIN_GENERIC_ALT_USES)
        .map(|(alt, _)| alt)
        .collect()
}

fn is_inline_or_script(src: &str) -> bool {
    let scheme = src.get(..11).unwrap_or(src).to_ascii_lowercase();
    scheme.starts_with("data:") || scheme.starts_with("javascript:")
}

fn link_destination(src: &str) -> String {
    let mut link = String::with_capacity(src.len());
    for ch in src.chars() {
        match ch {
            ' ' => link.push_str("%20"),
            '(' => link.push_str("%28"),
            ')' => link.push_str("%29"),
            '<' => link.push_str("%3C"),
            '>' => link.push_str("%3E"),
            ch if ch.is_whitespace() => {}
            ch => link.push(ch),
        }
    }
    link
}

fn text_key(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn page_markdown(
    source: &str,
    xhtml: bool,
    path: &str,
    images: &mut dyn FnMut(&str) -> Option<String>,
) -> String {
    let dom = dom::parse(source, xhtml);
    let sources = style_sources(&dom);
    let style = Stylesheet::parse(sources.iter().map(String::as_str));
    let generic_alts = generic_alt_texts([&dom]);
    let mut notes = Notes::default();
    let page = Page {
        style: &style,
        path,
        web_page: true,
        notes: &mut notes,
        images,
        generic_alts: &generic_alts,
    };
    let content = dom.children(content_root(&dom));
    render_blocks(&convert_groups(&dom, [&title_nodes(&dom), content], page))
}

fn title_nodes(dom: &Dom) -> Vec<NodeId> {
    let is_shown = |node: NodeId| dom.element(node).is_some_and(|el| !is_ignored(el));
    let page_header = |title: NodeId| {
        dom.ancestors(title)
            .find(|&node| dom.element(node).is_some_and(|el| el.name() == "header"))
            .filter(|&header| !inside_content(dom, header) && is_shown(header))
    };
    let titles: Vec<NodeId> = dom
        .elements_named(dom.document(), "h1")
        .filter(|&title| is_shown(title))
        .collect();
    let Some((title, header)) = titles
        .iter()
        .find_map(|&title| Some((title, page_header(title)?)))
    else {
        return Vec::new();
    };
    let names_the_page = dom
        .elements_named(dom.document(), "title")
        .next()
        .is_some_and(|node| {
            text_key(&dom.text_content(node)) == text_key(&dom.text_content(title))
        });
    if titles.len() > 1 && !names_the_page {
        return Vec::new();
    }
    let is_site_menu = dom.descendants(header).any(|node| {
        dom.element(node).is_some_and(|el| {
            matches!(
                el.name(),
                "nav" | "form" | "button" | "input" | "select" | "ul" | "ol" | "menu"
            ) || el
                .attr("role")
                .is_some_and(|role| matches!(role.trim(), "navigation" | "search"))
        })
    });
    if !is_site_menu {
        return dom.children(header).to_vec();
    }
    let is_link = |node: NodeId| dom.element(node).is_some_and(|el| el.name() == "a");
    if dom.descendants(title).any(is_link) || dom.ancestors(title).any(is_link) {
        return Vec::new();
    }
    vec![title]
}

fn inside_content(dom: &Dom, id: NodeId) -> bool {
    dom.ancestors(id).any(|node| {
        dom.element(node).is_some_and(|el| {
            matches!(el.name(), "article" | "main" | "section")
                || el.attr("role").is_some_and(|role| role.trim() == "main")
        })
    })
}

pub(crate) fn convert(dom: &Dom, root: NodeId, page: Page<'_>) -> Vec<Block> {
    convert_groups(dom, [dom.children(root)], page)
}

fn convert_groups<'d>(
    dom: &'d Dom,
    groups: impl IntoIterator<Item = &'d [NodeId]>,
    page: Page<'_>,
) -> Vec<Block> {
    let mut converter = Converter {
        dom,
        page,
        blocks: Vec::new(),
        inline: Inline::default(),
        mono: false,
        depth: 0,
        flatten: 0,
        in_heading: false,
        in_note: false,
        zero_size: false,
    };
    for nodes in groups {
        for &node in nodes {
            converter.walk(node);
        }
        converter.flush();
    }
    lists_from_bullet_paragraphs(join_styled_code(converter.blocks))
}

fn lists_from_bullet_paragraphs(blocks: Vec<Block>) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::with_capacity(blocks.len());
    let mut open = false;
    for block in blocks {
        let item = match &block {
            Block::Paragraph(text) => bullet_item(text),
            _ => None,
        };
        match (item, out.last_mut()) {
            (Some(body), Some(Block::List { items, .. })) if open => {
                items.push(vec![Block::Paragraph(body)]);
            }
            (Some(body), _) => {
                out.push(Block::List {
                    ordered: false,
                    start: 1,
                    items: vec![vec![Block::Paragraph(body)]],
                });
                open = true;
            }
            (None, _) => {
                out.push(block);
                open = false;
            }
        }
    }
    out
}

fn bullet_item(text: &str) -> Option<String> {
    let mut chars = text.chars();
    let glyph = chars.next()?;
    let rest = chars.as_str();
    (is_bullet_glyph(glyph) && rest.starts_with(char::is_whitespace))
        .then(|| rest.trim_start().to_string())
        .filter(|body| !body.is_empty())
}

pub(crate) fn body(dom: &Dom) -> NodeId {
    dom.elements_named(dom.document(), "body")
        .next()
        .unwrap_or(dom.document())
}

fn content_root(dom: &Dom) -> NodeId {
    let only = |matches: &dyn Fn(&Element) -> bool| {
        let mut found = dom
            .descendants(dom.document())
            .filter(|&node| dom.element(node).is_some_and(matches));
        match (found.next(), found.next()) {
            (Some(node), None) => Some(node),
            _ => None,
        }
    };
    only(&|el| el.name() == "main")
        .or_else(|| only(&|el| el.attr("role").is_some_and(|role| role.trim() == "main")))
        .or_else(|| only(&|el| el.name() == "article"))
        .unwrap_or_else(|| body(dom))
}

pub(crate) fn style_sources(dom: &Dom) -> Vec<String> {
    dom.elements_named(dom.document(), "style")
        .map(|node| dom.text_content(node))
        .collect()
}

enum Target {
    External(String),
    Internal(String),
    Nowhere,
}

struct Converter<'d, 'p> {
    dom: &'d Dom,
    page: Page<'p>,
    blocks: Vec<Block>,
    inline: Inline,
    mono: bool,
    depth: usize,
    flatten: usize,
    in_heading: bool,
    in_note: bool,
    zero_size: bool,
}

impl<'d> Converter<'d, '_> {
    fn children(&mut self, id: NodeId) {
        let dom = self.dom;
        for &child in dom.children(id) {
            self.walk(child);
        }
    }

    fn walk(&mut self, id: NodeId) {
        let dom = self.dom;
        match dom.data(id) {
            NodeData::Text(_) if self.zero_size => {}
            NodeData::Text(text) => self.inline.push_text(text),
            NodeData::Element(element) if self.depth < MAX_DEPTH => {
                self.depth += 1;
                self.element(id, element);
                self.depth -= 1;
            }
            NodeData::Element(_) if self.zero_size => {}
            NodeData::Element(_) => self.inline.push_text(&dom.text_content(id)),
            NodeData::Document => self.children(id),
            NodeData::Other => {}
        }
    }

    fn element(&mut self, id: NodeId, el: &'d Element) {
        if is_ignored(el) {
            return;
        }
        self.sized_as(el, |this| this.render_element(id, el));
    }

    fn sized_as<T>(&mut self, el: &Element, render: impl FnOnce(&mut Self) -> T) -> T {
        let outer = self.zero_size;
        self.zero_size = self.is_zero_size(el, outer);
        let result = render(self);
        self.zero_size = outer;
        result
    }

    fn is_zero_size(&self, el: &Element, inherited: bool) -> bool {
        let classes = el.attr("class").map(str::split_whitespace);
        let own = el.attr("style").and_then(font_size_of).or_else(|| {
            let mut classes = classes?.peekable();
            classes.peek()?;
            Some(
                classes
                    .filter_map(|class| self.page.style.class_size(class))
                    .next_back()
                    .unwrap_or(FontSize::Sized),
            )
        });
        match own {
            Some(FontSize::Zero) => true,
            Some(FontSize::Sized) => false,
            Some(FontSize::Relative) | None => inherited,
        }
    }

    fn render_element(&mut self, id: NodeId, el: &'d Element) {
        let name = el.name();
        if self.flatten == 0 && is_block(name) {
            if let Some(label) = self.note_label(id, el) {
                self.flush();
                if let Some(note) = self.note(id, label) {
                    self.blocks.push(note);
                }
                return;
            }
        }
        if self.is_chrome(id, el) {
            return;
        }
        let font = self.font(el);
        match name {
            "br" if self.flatten > 0 => self.inline.space(),
            "br" => self.inline.line_break(),
            "img" => self.image(el.attr("src"), el.attr("alt")),
            "svg" => self.svg_images(id),
            "math" => self.math(id, el),
            "input" => self.checkbox(el),
            "pre" | "listing" | "xmp" | "plaintext" => self.preformatted(id, el),
            "a" => self.anchor(id, el),
            "em" | "i" | "dfn" | "var" => self.emphasis(id, "*"),
            "strong" | "b" => self.emphasis(id, "**"),
            "del" | "s" | "strike" => self.emphasis(id, "~~"),
            "code" | "kbd" | "samp" | "tt" => self.code_span(id),
            "sup" => self.superscript(id),
            "q" => {
                self.inline.push_text("\"");
                self.children(id);
                self.inline.push_text("\"");
            }
            _ if self.flatten > 0 && is_block(name) => {
                self.inline.space();
                self.children(id);
                self.inline.space();
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let tagged = usize::from(name.as_bytes()[1] - b'0');
                let dom = self.dom;
                let nesting = dom
                    .ancestors(id)
                    .filter(|&node| {
                        dom.element(node)
                            .is_some_and(|el| matches!(el.name(), "section" | "article"))
                    })
                    .count();
                self.heading(id, tagged.max(nesting).min(6))
            }
            "ul" | "ol" | "menu" | "dir" => self.list(id, el, name == "ol"),
            "dl" => self.definitions(id),
            "table" => self.table(id, el),
            "blockquote" => self.quote(id),
            "hr" => {
                self.flush();
                self.blocks.push(Block::Rule);
            }
            _ if is_block(name) => self.container(id, font),
            _ => self.inline_element(id, font),
        }
    }

    fn is_chrome(&self, id: NodeId, el: &Element) -> bool {
        let role = el.attr("role").map_or("", str::trim);
        let chrome = matches!(el.name(), "header" | "footer" | "aside")
            || matches!(role, "banner" | "contentinfo" | "complementary" | "search");
        self.page.web_page && chrome && !inside_content(self.dom, id)
    }

    fn font(&self, el: &Element) -> Option<bool> {
        el.attr("style")
            .and_then(|style| self.page.style.font_of(style))
            .or_else(|| {
                el.classes()
                    .filter_map(|class| self.page.style.class_font(class))
                    .last()
            })
    }

    fn flush(&mut self) {
        let text = self.inline.take();
        if !text.is_empty() {
            self.blocks
                .push(Block::Paragraph(escape_line_starts(&text)));
        }
    }

    fn collect(&mut self, nodes: &[NodeId]) -> Vec<Block> {
        let outer_blocks = std::mem::take(&mut self.blocks);
        let outer_inline = std::mem::take(&mut self.inline);
        for &node in nodes {
            self.walk(node);
        }
        self.flush();
        let blocks = std::mem::replace(&mut self.blocks, outer_blocks);
        self.inline = outer_inline;
        join_styled_code(blocks)
    }

    fn inline_of(&mut self, id: NodeId) -> Inline {
        let outer = std::mem::take(&mut self.inline);
        self.flatten += 1;
        self.children(id);
        self.flatten -= 1;
        std::mem::replace(&mut self.inline, outer)
    }

    fn container(&mut self, id: NodeId, font: Option<bool>) {
        let mono = font.unwrap_or(self.mono);
        self.flush();
        if mono && !self.holds_blocks(id) {
            let text = tidy_code(&self.code_text(id, false));
            self.blocks.push(Block::Code {
                language: None,
                text,
                styled: true,
            });
            return;
        }
        let outer = std::mem::replace(&mut self.mono, mono);
        self.children(id);
        self.flush();
        self.mono = outer;
    }

    fn inline_element(&mut self, id: NodeId, font: Option<bool>) {
        if font == Some(true) && !self.mono {
            self.code_span(id);
            return;
        }
        let mono = font.unwrap_or(self.mono);
        let outer = std::mem::replace(&mut self.mono, mono);
        self.children(id);
        self.mono = outer;
    }

    fn holds_blocks(&self, id: NodeId) -> bool {
        let dom = self.dom;
        dom.descendants(id)
            .any(|node| dom.element(node).is_some_and(|el| is_block(el.name())))
    }

    fn heading(&mut self, id: NodeId, level: usize) {
        self.flush();
        let outer = std::mem::replace(&mut self.in_heading, true);
        let text = self.inline_of(id).take();
        self.in_heading = outer;
        if text.is_empty() {
            self.container(id, None);
        } else {
            self.blocks.push(Block::Heading { level, text });
        }
    }

    fn preformatted(&mut self, id: NodeId, el: &Element) {
        if self.flatten > 0 {
            self.code_span(id);
            return;
        }
        self.flush();
        let text = tidy_code(&self.code_text(id, true));
        if text.is_empty() || self.is_line_gutter(id, &text) {
            return;
        }
        let language = self.code_language(id, el);
        self.blocks.push(Block::Code {
            language,
            text,
            styled: false,
        });
    }

    fn is_line_gutter(&self, id: NodeId, text: &str) -> bool {
        let dom = self.dom;
        let in_cell = dom.ancestors(id).take(3).any(|node| {
            dom.element(node)
                .is_some_and(|el| matches!(el.name(), "td" | "th"))
        });
        let numbers: Option<Vec<usize>> =
            text.lines().map(|line| line.trim().parse().ok()).collect();
        in_cell
            && numbers.is_some_and(|numbers| {
                numbers.len() > 1 && numbers.windows(2).all(|pair| pair[1] == pair[0] + 1)
            })
    }

    fn code_language(&self, id: NodeId, el: &Element) -> Option<String> {
        let dom = self.dom;
        let inner = dom
            .children(id)
            .iter()
            .find_map(|&child| dom.element(child).filter(|child| child.name() == "code"));
        let mut outer = dom
            .ancestors(id)
            .filter_map(|node| dom.element(node))
            .take(2);
        let candidates = [Some(el), inner, outer.next(), outer.next()];
        candidates.into_iter().flatten().find_map(declared_language)
    }

    fn code_span(&mut self, id: NodeId) {
        let raw = self.dom.text_content(id);
        let content = self.code_text(id, false).replace('\n', " ");
        if raw.starts_with(char::is_whitespace) {
            self.inline.space();
        }
        if !content.is_empty() {
            self.inline.push_code(&content);
        }
        if raw.ends_with(char::is_whitespace) {
            self.inline.space();
        }
    }

    fn code_text(&self, id: NodeId, preserve: bool) -> String {
        let dom = self.dom;
        let mut out = String::new();
        let mut space = false;
        let mut stack: Vec<(NodeId, bool)> = dom
            .children(id)
            .iter()
            .rev()
            .map(|&child| (child, self.zero_size))
            .collect();
        while let Some((node, zero_size)) = stack.pop() {
            match dom.data(node) {
                NodeData::Text(_) if zero_size => {}
                NodeData::Text(text) => {
                    for ch in text.chars() {
                        match ch {
                            '\u{ad}' | '\u{200b}' | '\u{2060}' | '\u{feff}' | '\r' => {}
                            ch if !preserve && ch.is_ascii_whitespace() => space = true,
                            ch => {
                                if space && !out.is_empty() && !out.ends_with('\n') {
                                    out.push(' ');
                                }
                                space = false;
                                out.push(if ch == '\u{a0}' { ' ' } else { ch });
                            }
                        }
                    }
                }
                NodeData::Element(el) if el.name() == "br" => {
                    out.push('\n');
                    space = false;
                }
                NodeData::Element(el) if SKIPPED.contains(&el.name()) || is_hidden(el) => {}
                NodeData::Element(el) => {
                    let zero_size = self.is_zero_size(el, zero_size);
                    stack.extend(
                        dom.children(node)
                            .iter()
                            .rev()
                            .map(|&child| (child, zero_size)),
                    );
                }
                _ => {}
            }
        }
        out
    }

    fn anchor(&mut self, id: NodeId, el: &Element) {
        let Some(href) = el
            .attr("href")
            .map(str::trim)
            .filter(|href| !href.is_empty())
        else {
            self.children(id);
            return;
        };
        match self.target(href) {
            Target::External(url) => self.link(id, &url),
            Target::Internal(key) => self.internal_link(id, el, &key),
            Target::Nowhere => self.children(id),
        }
    }

    fn target(&self, href: &str) -> Target {
        let lower = href.to_ascii_lowercase();
        let external = ["http://", "https://", "mailto:", "ftp://"]
            .iter()
            .any(|scheme| lower.starts_with(scheme))
            || href.starts_with("//");
        if external {
            return Target::External(href.to_string());
        }
        if lower.starts_with("javascript:") || lower.starts_with("data:") {
            return Target::Nowhere;
        }
        let (path, fragment) = href.split_once('#').unwrap_or((href, ""));
        let path = path.split('?').next().unwrap_or_default();
        let document = if path.is_empty() {
            self.page.path.to_string()
        } else {
            join_path(parent_dir(self.page.path), &percent_decode(path))
        };
        Target::Internal(if fragment.is_empty() {
            document
        } else {
            format!("{document}#{fragment}")
        })
    }

    fn internal_link(&mut self, id: NodeId, el: &Element, key: &str) {
        let referenced_anchor = el
            .attr("id")
            .is_some_and(|anchor| self.page.notes.labels.contains_key(&self.key(anchor)));
        let back = self.page.notes.markers.contains(key)
            || referenced_anchor
            || el
                .attr("role")
                .is_some_and(|role| role.trim() == "doc-backlink");
        if self.in_note && back {
            return;
        }
        if key.contains('#') && self.is_note_reference(id, el) {
            let label = self.page.notes.label(key);
            self.mark_reference(id, el);
            self.inline.push_atom(&format!("[^{label}]"));
            return;
        }
        let dom = self.dom;
        let silent = !dom.text_content(id).chars().any(char::is_alphanumeric)
            && dom.elements_named(id, "img").next().is_none();
        if !silent {
            self.children(id);
        }
    }

    fn is_note_reference(&self, id: NodeId, el: &Element) -> bool {
        let dom = self.dom;
        let typed = el.has_token("epub:type", "noteref")
            || el
                .attr("role")
                .is_some_and(|role| role.trim() == "doc-noteref")
            || el
                .attr("data-type")
                .is_some_and(|kind| kind.trim() == "noteref")
            || el.has_token("class", "footnote-ref")
            || el.has_token("class", "noteref");
        let raised = dom
            .parent(id)
            .and_then(|parent| dom.element(parent))
            .is_some_and(|parent| parent.name() == "sup")
            || dom.children(id).iter().any(|&child| {
                dom.element(child)
                    .is_some_and(|child| child.name() == "sup")
            });
        typed || raised
    }

    fn mark_reference(&mut self, id: NodeId, el: &Element) {
        let dom = self.dom;
        let parent = dom
            .parent(id)
            .and_then(|parent| dom.element(parent))
            .filter(|parent| parent.name() == "sup");
        for value in [el.attr("id"), parent.and_then(|parent| parent.attr("id"))]
            .into_iter()
            .flatten()
        {
            let key = self.key(value);
            self.page.notes.markers.insert(key);
        }
    }

    fn link(&mut self, id: NodeId, url: &str) {
        if self.in_heading || self.holds_blocks(id) {
            self.children(id);
            return;
        }
        let mut inner = self.inline_of(id);
        let (leading, trailing) = (inner.leading, inner.space);
        let text = inner.take();
        if text.is_empty() {
            return;
        }
        if leading {
            self.inline.space();
        }
        if text == url || url.strip_prefix("mailto:") == Some(text.as_str()) {
            self.inline.push_atom(&text);
        } else {
            let target = url
                .replace(' ', "%20")
                .replace('(', "%28")
                .replace(')', "%29");
            self.inline.push_atom(&format!("[{text}]({target})"));
        }
        if trailing {
            self.inline.space();
        }
    }

    fn emphasis(&mut self, id: NodeId, token: &'static str) {
        if self.in_heading {
            self.children(id);
            return;
        }
        self.inline.open(token);
        self.children(id);
        self.inline.close();
    }

    fn superscript(&mut self, id: NodeId) {
        let dom = self.dom;
        let refers = dom.elements_named(id, "a").any(|anchor| {
            dom.element(anchor)
                .and_then(|el| el.attr("href"))
                .is_some_and(|href| href.contains('#'))
        });
        if refers {
            self.children(id);
            return;
        }
        let text = self.inline_of(id).take();
        if text.is_empty() {
            return;
        }
        let bare = text
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '+' | '-' | '*'));
        let atom = if bare {
            format!("^{text}")
        } else {
            format!("^({text})")
        };
        self.inline.push_atom(&atom);
    }

    fn image(&mut self, src: Option<&str>, alt: Option<&str>) {
        if self.in_heading {
            return;
        }
        let Some(src) = src.map(str::trim).filter(|src| !src.is_empty()) else {
            return;
        };
        let raw_alt = alt.unwrap_or_default();
        let alt = raw_alt.replace(['[', ']'], " ");
        let alt = alt.split_whitespace().collect::<Vec<_>>().join(" ");
        let link = match (self.page.images)(src) {
            Some(link) => link,
            None if alt.is_empty()
                || is_inline_or_script(src)
                || self.page.generic_alts.contains(&text_key(raw_alt)) =>
            {
                return;
            }
            None => link_destination(src),
        };
        self.inline.push_atom(&format!("![{alt}]({link})"));
    }

    fn svg_images(&mut self, id: NodeId) {
        let dom = self.dom;
        for image in dom.elements_named(id, "image") {
            if let Some(el) = dom.element(image) {
                self.image(el.attr("href"), None);
            }
        }
    }

    fn math(&mut self, id: NodeId, el: &Element) {
        let dom = self.dom;
        let tex = el
            .attr("alttext")
            .map(str::to_string)
            .or_else(|| {
                dom.elements_named(id, "annotation")
                    .find(|&node| {
                        dom.element(node)
                            .and_then(|annotation| annotation.attr("encoding"))
                            .is_some_and(|encoding| encoding.contains("tex"))
                    })
                    .map(|node| dom.text_content(node))
            })
            .unwrap_or_else(|| mathml::tex(dom, id));
        let tex = tex.split_whitespace().collect::<Vec<_>>().join(" ");
        if tex.is_empty() {
            return;
        }
        if el.attr("display") == Some("block") && self.flatten == 0 {
            self.flush();
            self.blocks.push(Block::Paragraph(format!("$${tex}$$")));
        } else {
            self.inline.push_atom(&format!("${tex}$"));
        }
    }

    fn checkbox(&mut self, el: &Element) {
        if el
            .attr("type")
            .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("checkbox"))
        {
            let mark = if el.attr("checked").is_some() {
                "[x]"
            } else {
                "[ ]"
            };
            self.inline.push_atom(mark);
            self.inline.space();
        }
    }

    fn list(&mut self, id: NodeId, el: &Element, ordered: bool) {
        self.flush();
        let dom = self.dom;
        let start = el
            .attr("start")
            .and_then(|value| value.trim().parse::<u64>().ok())
            .unwrap_or(1);
        let mut items: Vec<Vec<Block>> = Vec::new();
        let mut notes = Vec::new();
        for &child in dom.children(id) {
            match dom.data(child) {
                NodeData::Element(item) if item.name() == "li" => {
                    if is_ignored(item) {
                        continue;
                    }
                    if let Some(label) = self.note_label(child, item) {
                        notes.extend(self.note(child, label));
                        continue;
                    }
                    let blocks = self.sized_as(item, |this| this.collect(dom.children(child)));
                    if !blocks.is_empty() {
                        items.push(blocks);
                    }
                }
                NodeData::Text(text) if text.trim().is_empty() => {}
                NodeData::Element(_) | NodeData::Text(_) => {
                    let blocks = self.collect(std::slice::from_ref(&child));
                    match items.last_mut() {
                        Some(item) => item.extend(blocks),
                        None if !blocks.is_empty() => items.push(blocks),
                        None => {}
                    }
                }
                _ => {}
            }
        }
        if !items.is_empty() {
            self.blocks.push(Block::List {
                ordered,
                start,
                items,
            });
        }
        self.blocks.extend(notes);
    }

    fn definitions(&mut self, id: NodeId) {
        self.flush();
        let dom = self.dom;
        for &child in dom.children(id) {
            let Some(el) = dom.element(child) else {
                continue;
            };
            if is_ignored(el) {
                continue;
            }
            match el.name() {
                "dt" => {
                    let text = self.sized_as(el, |this| this.inline_of(child)).take();
                    if !text.is_empty() {
                        self.blocks.push(Block::Term(escape_line_starts(&text)));
                    }
                }
                "dd" => {
                    let blocks = self.sized_as(el, |this| this.collect(dom.children(child)));
                    if !blocks.is_empty() {
                        self.blocks.push(Block::Detail(blocks));
                    }
                }
                "div" => self.definitions(child),
                _ => {
                    self.walk(child);
                    self.flush();
                }
            }
        }
    }

    fn table(&mut self, id: NodeId, el: &Element) {
        let dom = self.dom;
        let rows = table_rows(dom, id);
        let widest = rows
            .iter()
            .map(|&row| row_cells(dom, row).count())
            .max()
            .unwrap_or(0);
        let layout = el
            .attr("role")
            .is_some_and(|role| matches!(role.trim(), "presentation" | "none"))
            || widest < 2
            || dom.descendants(id).any(|node| {
                dom.element(node).is_some_and(|el| {
                    matches!(
                        el.name(),
                        "pre" | "table" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                    )
                })
            });
        if layout {
            self.container(id, None);
            return;
        }
        self.flush();
        let caption = dom
            .children(id)
            .iter()
            .copied()
            .find(|&child| dom.element(child).is_some_and(|el| el.name() == "caption"));
        if let Some(caption) = caption {
            let text = self.inline_of(caption).take();
            if !text.is_empty() {
                self.blocks
                    .push(Block::Paragraph(escape_line_starts(&text)));
            }
        }
        let grid = tidy_grid(self.grid(&rows));
        if grid.len() >= 2 && grid[0].len() >= 2 {
            self.blocks.push(Block::Table(grid));
            return;
        }
        for row in grid {
            let line = row
                .into_iter()
                .filter(|cell| !cell.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            if !line.is_empty() {
                self.blocks.push(Block::Paragraph(line));
            }
        }
    }

    fn grid(&mut self, rows: &[NodeId]) -> Vec<Vec<String>> {
        let dom = self.dom;
        let mut grid = Vec::with_capacity(rows.len());
        let mut covered: Vec<usize> = Vec::new();
        for &row in rows {
            let mut cells: Vec<String> = Vec::new();
            for cell in row_cells(dom, row) {
                while covered.get(cells.len()).is_some_and(|&rows| rows > 0) {
                    let column = cells.len();
                    covered[column] -= 1;
                    cells.push(String::new());
                }
                let span = |name: &str| {
                    dom.element(cell)
                        .and_then(|el| el.attr(name))
                        .and_then(|value| value.trim().parse::<usize>().ok())
                        .unwrap_or(1)
                        .clamp(1, MAX_SPAN)
                };
                let (across, down) = (span("colspan"), span("rowspan"));
                let mut text = match dom.element(cell) {
                    Some(el) => self.sized_as(el, |this| this.inline_of(cell)),
                    None => self.inline_of(cell),
                }
                .take()
                .replace('|', "\\|");
                for _ in 0..across {
                    let column = cells.len();
                    if covered.len() <= column {
                        covered.resize(column + 1, 0);
                    }
                    covered[column] = down - 1;
                    cells.push(std::mem::take(&mut text));
                }
            }
            for rest in covered.iter_mut().skip(cells.len()) {
                *rest = rest.saturating_sub(1);
            }
            grid.push(cells);
        }
        grid
    }

    fn quote(&mut self, id: NodeId) {
        self.flush();
        let dom = self.dom;
        let blocks = self.collect(dom.children(id));
        if !blocks.is_empty() {
            self.blocks.push(Block::Quote(blocks));
        }
    }

    fn key(&self, fragment: &str) -> String {
        format!("{}#{fragment}", self.page.path)
    }

    fn note_label(&mut self, id: NodeId, el: &Element) -> Option<usize> {
        let own = el
            .attr("id")
            .map(str::trim)
            .filter(|value| !value.is_empty());
        if is_note(el) {
            let referenced = own
                .into_iter()
                .chain(self.leading_ids(id))
                .map(|value| self.key(value))
                .find(|key| self.page.notes.labels.contains_key(key));
            let key = referenced.unwrap_or_else(|| {
                own.or_else(|| self.leading_ids(id).next()).map_or_else(
                    || format!("{}##{id}", self.page.path),
                    |value| self.key(value),
                )
            });
            return Some(self.page.notes.label(&key));
        }
        let dom = self.dom;
        let holds_notes = dom
            .descendants(id)
            .skip(1)
            .any(|node| dom.element(node).is_some_and(is_note));
        if holds_notes {
            return None;
        }
        let anchor = own.or_else(|| self.leading_ids(id).next())?;
        let key = self.key(anchor);
        self.page.notes.labels.get(&key).copied()
    }

    fn leading_ids(&self, id: NodeId) -> impl Iterator<Item = &'d str> + 'd {
        let dom = self.dom;
        dom.descendants(id)
            .take(LEADING_ID_NODES)
            .take_while(move |&node| {
                !matches!(dom.data(node), NodeData::Text(text) if !text.trim().is_empty())
            })
            .filter_map(move |node| dom.element(node))
            .filter_map(|el| el.attr("id").map(str::trim).filter(|value| !value.is_empty()))
    }

    fn note(&mut self, id: NodeId, label: usize) -> Option<Block> {
        let outer = std::mem::replace(&mut self.in_note, true);
        let text = self.inline_of(id).take();
        self.in_note = outer;
        (!text.is_empty()).then_some(Block::Note { label, text })
    }
}

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "body"
            | "caption"
            | "center"
            | "dd"
            | "details"
            | "dialog"
            | "dir"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hgroup"
            | "hr"
            | "html"
            | "legend"
            | "li"
            | "listing"
            | "main"
            | "menu"
            | "nav"
            | "ol"
            | "p"
            | "plaintext"
            | "pre"
            | "search"
            | "section"
            | "summary"
            | "table"
            | "tbody"
            | "td"
            | "tfoot"
            | "th"
            | "thead"
            | "tr"
            | "ul"
            | "xmp"
    )
}

fn is_ignored(el: &Element) -> bool {
    let role = el.attr("role").map_or("", str::trim);
    SKIPPED.contains(&el.name())
        || is_hidden(el)
        || matches!(role, "navigation" | "doc-pagebreak")
        || el.has_token("epub:type", "pagebreak")
}

fn is_hidden(el: &Element) -> bool {
    el.attr("hidden").is_some()
        || el
            .attr("aria-hidden")
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("true"))
        || el.attr("style").is_some_and(|style| {
            let style: String = style
                .chars()
                .filter(|ch| !ch.is_whitespace())
                .collect::<String>()
                .to_ascii_lowercase();
            style.contains("display:none") || style.contains("visibility:hidden")
        })
}

fn is_note(el: &Element) -> bool {
    ["footnote", "endnote", "rearnote"]
        .iter()
        .any(|kind| el.has_token("epub:type", kind))
        || el
            .attr("role")
            .is_some_and(|role| matches!(role.trim(), "doc-footnote" | "doc-endnote"))
        || el
            .attr("data-type")
            .is_some_and(|kind| matches!(kind.trim(), "footnote" | "endnote"))
        || el.has_token("class", "footnote")
        || el.has_token("class", "endnote")
}

fn declared_language(el: &Element) -> Option<String> {
    let attributes = ["data-code-language", "data-lang", "data-language"]
        .into_iter()
        .filter_map(|name| el.attr(name));
    let classes: Vec<&str> = el.classes().collect();
    let prefixed = classes.iter().filter_map(|class| {
        ["language-", "lang-", "highlight-source-", "highlight-"]
            .iter()
            .find_map(|prefix| class.strip_prefix(*prefix))
    });
    let pandoc = classes
        .contains(&"sourceCode")
        .then(|| classes.iter().copied().find(|&class| class != "sourceCode"))
        .flatten();
    attributes
        .chain(prefixed)
        .chain(pandoc)
        .find_map(language_name)
}

fn language_name(raw: &str) -> Option<String> {
    let name = raw.trim().to_ascii_lowercase();
    let valid = !name.is_empty()
        && name.len() <= 24
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '#' | '-' | '.' | '_'));
    let generic = matches!(
        name.as_str(),
        "none"
            | "default"
            | "text"
            | "plain"
            | "plaintext"
            | "nohighlight"
            | "no-highlight"
            | "highlight"
            | "notranslate"
            | "code"
            | "source"
    );
    (valid && !generic).then_some(name)
}

fn table_rows(dom: &Dom, table: NodeId) -> Vec<NodeId> {
    let is_row = |node: NodeId| dom.element(node).is_some_and(|el| el.name() == "tr");
    let mut rows = Vec::new();
    for &child in dom.children(table) {
        match dom.element(child).map(Element::name) {
            Some("tr") => rows.push(child),
            Some("thead" | "tbody" | "tfoot") => rows.extend(
                dom.children(child)
                    .iter()
                    .copied()
                    .filter(|&row| is_row(row)),
            ),
            _ => {}
        }
    }
    rows
}

fn row_cells(dom: &Dom, row: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    dom.children(row).iter().copied().filter(|&cell| {
        dom.element(cell)
            .is_some_and(|el| matches!(el.name(), "td" | "th"))
    })
}

fn tidy_grid(mut rows: Vec<Vec<String>>) -> Vec<Vec<String>> {
    rows.retain(|row| row.iter().any(|cell| !cell.is_empty()));
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    for row in &mut rows {
        row.resize(width, String::new());
    }
    let used: Vec<bool> = (0..width)
        .map(|column| rows.iter().any(|row| !row[column].is_empty()))
        .collect();
    for row in &mut rows {
        let mut column = 0;
        row.retain(|_| {
            column += 1;
            used[column - 1]
        });
    }
    rows
}

fn tidy_code(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let start = lines
        .iter()
        .position(|line| !line.is_empty())
        .unwrap_or(lines.len());
    let end = lines
        .iter()
        .rposition(|line| !line.is_empty())
        .map_or(start, |last| last + 1);
    lines[start..end].join("\n")
}

fn join_styled_code(blocks: Vec<Block>) -> Vec<Block> {
    let mut out = Vec::with_capacity(blocks.len());
    let mut run: Vec<String> = Vec::new();
    for block in blocks {
        match block {
            Block::Code {
                text, styled: true, ..
            } => run.push(text),
            other => {
                push_listings(&mut run, &mut out);
                out.push(other);
            }
        }
    }
    push_listings(&mut run, &mut out);
    out
}

fn push_listings(run: &mut Vec<String>, out: &mut Vec<Block>) {
    let mut lines: Vec<String> = Vec::new();
    for text in run.drain(..) {
        if text.contains('\n') {
            push_listing(&lines.join("\n"), out);
            lines.clear();
            push_listing(&text, out);
        } else {
            lines.push(text);
        }
    }
    push_listing(&lines.join("\n"), out);
}

fn push_listing(text: &str, out: &mut Vec<Block>) {
    let text = tidy_code(text);
    if !text.is_empty() {
        out.push(Block::Code {
            language: None,
            text,
            styled: true,
        });
    }
}

#[derive(Default)]
struct Inline {
    text: String,
    space: bool,
    leading: bool,
    marks: Vec<Mark>,
    code: Option<(usize, usize, String)>,
    closed: Option<(&'static str, usize)>,
}

struct Mark {
    token: &'static str,
    shown: bool,
}

impl Inline {
    fn space(&mut self) {
        if self.text.is_empty() {
            self.leading = true;
        } else {
            self.space = true;
        }
    }

    fn push_text(&mut self, raw: &str) {
        let mut chars = raw.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                ' ' | '\t' | '\n' | '\r' | '\u{c}' | '\u{a0}' => self.space(),
                '\u{ad}' | '\u{200b}' | '\u{2060}' | '\u{feff}' => {}
                _ => {
                    self.begin();
                    let previous = self.text.chars().next_back();
                    if needs_escape(ch, previous, chars.peek().copied()) {
                        self.text.push('\\');
                    }
                    self.text.push(ch);
                }
            }
        }
    }

    fn push_atom(&mut self, atom: &str) {
        self.begin();
        self.text.push_str(atom);
    }

    fn push_code(&mut self, content: &str) {
        if let Some((start, end, held)) = self.code.take() {
            if !self.space && end == self.text.len() && self.marks.iter().all(|mark| mark.shown) {
                let joined = held + content;
                self.text.truncate(start);
                self.text.push_str(&code_span(&joined));
                self.code = Some((start, self.text.len(), joined));
                return;
            }
        }
        self.begin();
        let start = self.text.len();
        self.text.push_str(&code_span(content));
        self.code = Some((start, self.text.len(), content.to_string()));
    }

    fn open(&mut self, token: &'static str) {
        if let Some((closed, end)) = self.closed.take() {
            if closed == token && end == self.text.len() && !self.space {
                self.text.truncate(end - token.len());
                self.marks.push(Mark { token, shown: true });
                return;
            }
        }
        self.marks.push(Mark {
            token,
            shown: false,
        });
    }

    fn close(&mut self) {
        let Some(mark) = self.marks.pop() else {
            return;
        };
        if !mark.shown {
            return;
        }
        let newline = self.text.ends_with('\n');
        if newline {
            self.text.pop();
        }
        self.text.push_str(mark.token);
        if newline {
            self.text.push('\n');
        } else {
            self.closed = Some((mark.token, self.text.len()));
        }
    }

    fn line_break(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
        self.space = false;
    }

    fn begin(&mut self) {
        if self.space && !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push(' ');
        }
        self.space = false;
        for mark in &mut self.marks {
            if !mark.shown {
                self.text.push_str(mark.token);
                mark.shown = true;
            }
        }
    }

    fn take(&mut self) -> String {
        let end = self.text.trim_end().len();
        self.text.truncate(end);
        for mark in self.marks.iter_mut().rev() {
            if mark.shown {
                self.text.push_str(mark.token);
                mark.shown = false;
            }
        }
        self.space = false;
        self.leading = false;
        self.code = None;
        self.closed = None;
        std::mem::take(&mut self.text)
    }
}

fn code_span(content: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for ch in content.chars() {
        run = if ch == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat(longest + 1);
    if content.starts_with('`') || content.ends_with('`') {
        format!("{fence} {content} {fence}")
    } else {
        format!("{fence}{content}{fence}")
    }
}

fn needs_escape(ch: char, previous: Option<char>, next: Option<char>) -> bool {
    match ch {
        '\\' => next.is_none_or(|next| next.is_ascii_punctuation()),
        '`' => true,
        '*' => !(previous.is_none_or(char::is_whitespace) && next.is_some_and(char::is_whitespace)),
        '_' => {
            !(previous.is_some_and(char::is_alphanumeric)
                && next.is_some_and(char::is_alphanumeric))
        }
        '<' => {
            next.is_some_and(|next| next.is_ascii_alphabetic() || matches!(next, '/' | '!' | '?'))
        }
        '[' => next == Some('^'),
        ']' => next == Some('('),
        '~' => next == Some('~') || previous == Some('~'),
        _ => false,
    }
}

fn escape_line_starts(text: &str) -> String {
    text.split('\n')
        .map(|line| match block_marker(line) {
            Some(at) => format!("{}\\{}", &line[..at], &line[at..]),
            None => line.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn block_marker(line: &str) -> Option<usize> {
    let first = line.chars().next()?;
    match first {
        '#' => {
            let hashes = line.chars().take_while(|&ch| ch == '#').count();
            let after = line[hashes..].chars().next();
            (hashes <= 6 && after.is_none_or(char::is_whitespace)).then_some(0)
        }
        '>' => Some(0),
        '-' | '+' | '*' => {
            let rest = &line[1..];
            let marker = rest.is_empty() || rest.starts_with([' ', '\t']);
            let rule = line.chars().all(|ch| ch == first || ch == ' ');
            (marker || rule).then_some(0)
        }
        '=' => line.chars().all(|ch| ch == '=' || ch == ' ').then_some(0),
        '0'..='9' => {
            let digits = line.chars().take_while(char::is_ascii_digit).count();
            let rest = &line[digits..];
            let marker =
                rest.starts_with(". ") || rest.starts_with(") ") || rest == "." || rest == ")";
            (digits <= 9 && marker).then_some(digits)
        }
        _ => None,
    }
}

pub(crate) struct Assets {
    dir: PathBuf,
    dir_name: String,
    enabled: bool,
    written: HashMap<String, String>,
}

impl Assets {
    pub(crate) fn new(output_md: &str, enabled: bool) -> Self {
        let output = Path::new(output_md);
        let stem = output
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("output");
        let dir_name = format!("{stem}_assets");
        let dir = output.with_file_name(&dir_name);
        if enabled {
            remove_written_assets(&dir);
        }
        Self {
            dir,
            dir_name,
            enabled,
            written: HashMap::new(),
        }
    }

    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }

    pub(crate) fn save(
        &mut self,
        key: &str,
        load: impl FnOnce() -> Option<Vec<u8>>,
    ) -> Option<String> {
        if let Some(link) = self.written.get(key) {
            return Some(link.clone());
        }
        let bytes = load().filter(|bytes| !bytes.is_empty())?;
        fs::create_dir_all(&self.dir).ok()?;
        let base = key.rsplit('/').next().unwrap_or(key);
        let name = format!(
            "{:03}_{}",
            self.written.len() + 1,
            sanitize_asset_name(base)
        );
        fs::write(self.dir.join(&name), bytes).ok()?;
        let link = format!("{}/{name}", self.dir_name);
        self.written.insert(key.to_string(), link.clone());
        Some(link)
    }
}

fn remove_written_assets(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let numbered = name.len() > 4
            && name.as_bytes()[..3].iter().all(u8::is_ascii_digit)
            && name.as_bytes()[3] == b'_';
        if numbered && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn sanitize_asset_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if name.is_empty() {
        "image".to_string()
    } else {
        name
    }
}

pub(crate) fn parent_dir(path: &str) -> &str {
    path.rfind('/').map_or("", |at| &path[..at])
}

pub(crate) fn normalize_path(path: &str) -> String {
    let path = path.split('#').next().unwrap_or(path);
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

fn join_path(dir: &str, relative: &str) -> String {
    match relative.strip_prefix('/') {
        Some(absolute) => normalize_path(absolute),
        None if dir.is_empty() => normalize_path(relative),
        None => normalize_path(&format!("{dir}/{relative}")),
    }
}

pub(crate) fn resource_path(dir: &str, reference: &str) -> Option<String> {
    let reference = reference.trim();
    let lower = reference.to_ascii_lowercase();
    let remote = lower.contains("://")
        || lower.starts_with("data:")
        || lower.starts_with("mailto:")
        || reference.starts_with("//");
    if reference.is_empty() || remote {
        return None;
    }
    let path = reference.split(['#', '?']).next().unwrap_or(reference);
    let joined = join_path(dir, &percent_decode(path));
    (!joined.is_empty()).then_some(joined)
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escaped = (bytes[index] == b'%')
            .then(|| bytes.get(index + 1..index + 3))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escaped {
            Some(byte) => {
                out.push(byte);
                index += 3;
            }
            None => {
                out.push(bytes[index]);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests;
