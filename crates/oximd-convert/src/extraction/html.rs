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
mod tests {
    use super::*;

    #[test]
    fn headings_take_their_level_from_nested_sections() {
        let md = markdown(
            "<section><h1>Chapter</h1><p>Intro.</p><section><h1>Part</h1><p>Body.</p><section><h2>Detail</h2><p>More.</p></section></section></section>",
        );
        let headings: Vec<&str> = md.lines().filter(|line| line.starts_with('#')).collect();
        assert_eq!(headings, vec!["# Chapter", "## Part", "### Detail"]);
    }

    #[test]
    fn a_page_with_one_section_keeps_its_heading_tags() {
        let md =
            markdown("<section><h1>Title</h1><p>Intro.</p><h2>Topic</h2><p>Body.</p></section>");
        let headings: Vec<&str> = md.lines().filter(|line| line.starts_with('#')).collect();
        assert_eq!(headings, vec!["# Title", "## Topic"]);
    }

    fn markdown(source: &str) -> String {
        page_markdown(source, false, "page.html", &mut |_| None)
    }

    #[test]
    fn alt_text_shared_by_many_images_says_nothing_and_is_dropped() {
        let md = markdown(concat!(
            r#"<p><a href="https://x.test/share"><img src="a.png" alt="Image"></a> A</p>"#,
            r#"<p><img src="b.png" alt="image"> B</p><p><img src="c.png" alt="Image"> C</p>"#,
            r#"<p><img src="d (1).png" alt="Two slices"> D <img src="data:image/png;base64,AA" alt="Logo"></p>"#,
            "<pre><code>![Image](path/to/img.png)</code></pre>",
        ));
        assert_eq!(
            md,
            "A\n\nB\n\nC\n\n![Two slices](d%20%281%29.png) D\n\n```\n![Image](path/to/img.png)\n```"
        );
    }

    #[test]
    fn a_note_that_opens_with_a_page_marker_keeps_the_label_of_its_reference() {
        let html = "<p>Tools by Don Roberts<sup><a href=\"#en11a\" id=\"en11\">11</a></sup>.</p>\
            <p class=\"footnote\"><a id=\"page_398\"></a><sup><a href=\"#en11\" id=\"en11a\">11</a></sup> \
            Roberts, Don. An Automated Refactoring Tool.</p>";
        assert_eq!(
            markdown(html),
            "Tools by Don Roberts[^1].\n\n[^1]: Roberts, Don. An Automated Refactoring Tool."
        );
    }

    #[test]
    fn paragraphs_written_with_a_bullet_glyph_become_one_list() {
        let html = "<p>Some common names:</p>\
            <p>\u{2022} <code>from</code>\u{2014}A <em>type-conversion</em> method</p>\
            <p>\u{2022}\u{a0}<code>of</code>\u{2014}An aggregation method</p>\
            <p>After the list.</p>\
            <p>\u{2022}Not an item without its space</p>";
        assert_eq!(
            markdown(html),
            "Some common names:\n\
             - `from`\u{2014}A *type-conversion* method\n\
             - `of`\u{2014}An aggregation method\n\n\
             After the list.\n\n\
             \u{2022}Not an item without its space"
        );
    }

    #[test]
    fn emphasis_closing_one_paragraph_does_not_reach_into_the_next() {
        let md = markdown("<p><b>Warning</b></p><p>He said \u{201c}<b>x</b>\u{201d}</p>");
        assert_eq!(md, "**Warning**\n\nHe said \u{201c}**x**\u{201d}");
    }

    #[test]
    fn adjacent_emphasis_reads_as_one_span() {
        assert_eq!(
            markdown("<p><i>A</i><i>B</i><i>C</i> and <b>x</b> <b>y</b></p>").trim(),
            "*ABC* and **x** **y**"
        );
    }

    #[test]
    fn an_image_keeps_its_alt_text_and_a_bare_image_is_dropped() {
        let md = markdown(
            r#"<p>See <img src="sales chart.png" alt="Q3 sales"> and <img src="dot.png"></p>"#,
        );
        assert_eq!(md.trim(), "See ![Q3 sales](sales%20chart.png) and");
    }

    #[test]
    fn text_set_at_zero_size_is_hidden() {
        let hidden = [
            r#"<div style="font-size: 0px"><span>secret words</span></div>"#,
            r#"<div style="font-size:0 !important">secret words</div>"#,
            r#"<div style="font-size:0rem">secret words</div>"#,
            r#"<div style="font-size:0%">secret words</div>"#,
            r#"<div style="font-size:0">secret words<span style="font-size:1px">.</span></div>"#,
            r#"<div style="font-size:0"><span style="font-size:1em">secret words</span></div>"#,
            r#"<pre>ls<span style="font-size:0"> secret words</span></pre>"#,
            r#"<ul><li>one</li><li style="font-size:0">secret words</li></ul>"#,
            r#"<style>.tiny { font-size: 0 }</style><p class="tiny">secret words</p>"#,
        ];
        for html in hidden {
            let md = markdown(&format!("<p>shown</p>{html}"));
            assert!(!md.contains("secret"), "{html} -> {md}");
            assert!(md.contains("shown"), "{html} -> {md}");
        }
    }

    #[test]
    fn text_sized_again_inside_a_zero_size_container_is_shown() {
        let shown = [
            r#"<div style="font-size:0"><div style="font-size:16px">Pricing</div></div>"#,
            r#"<style>.col { font-size: 16px }</style><div style="font-size:0"><div class="col">Pricing</div></div>"#,
            r#"<div style="font-size:0"><div class="col">Pricing</div></div>"#,
            r#"<div style="font-size:0;font-size:12px">Pricing</div>"#,
        ];
        for html in shown {
            assert_eq!(markdown(html), "Pricing", "{html}");
        }
    }

    #[test]
    fn an_inline_or_script_image_source_is_never_written() {
        assert_eq!(
            markdown(r#"<p>A <img src="DATA:image/png;base64,AAAA" alt="Logo"> B</p>"#),
            "A B"
        );
        assert_eq!(
            markdown(r#"<p>A <img src="JavaScript:alert(1)" alt="Logo"> B</p>"#),
            "A B"
        );
        assert_eq!(
            markdown("<p><img src=\"a b\tc<d>.png\" alt=\"Plot\"></p>"),
            "![Plot](a%20bc%3Cd%3E.png)"
        );
    }

    #[test]
    fn a_bracketed_placeholder_alt_shared_by_many_images_is_dropped() {
        let md = markdown(
            r#"<p>A <img src="1.png" alt="[image]"></p><p>B <img src="2.png" alt="[image]"></p><p>C <img src="3.png" alt="[image]"></p>"#,
        );
        assert_eq!(md, "A\n\nB\n\nC");
    }

    #[test]
    fn headings_paragraphs_and_inline_marks() {
        let md = markdown(
            "<h1>Title</h1><p>Some <em>emphasis</em>, <strong>bold</strong> and <code>x &lt; y</code>.</p>",
        );
        assert_eq!(md, "# Title\n\nSome *emphasis*, **bold** and `x < y`.");
    }

    #[test]
    fn markup_whitespace_collapses_and_spaces_stay_outside_marks() {
        let md = markdown(
            "<p>\n  one<em> two </em>three\n  <b></b> four<code>a</code><code>()</code></p>",
        );
        assert_eq!(md, "one *two* three four`a()`");
    }

    #[test]
    fn listings_keep_their_text_and_declared_language() {
        let md = markdown(
            "<pre class=\"language-rust\"><code>fn main() {\n    let v: Vec&lt;u8&gt; = vec![];\n}\n</code></pre>\
             <div class=\"highlight-python\"><pre>print(1)</pre></div>\
             <pre data-code-language=\"sql\">SELECT 1;</pre><pre>```\nnested\n```</pre>",
        );
        assert_eq!(
            md,
            "```rust\nfn main() {\n    let v: Vec<u8> = vec![];\n}\n```\n\n```python\nprint(1)\n```\n\n```sql\nSELECT 1;\n```\n\n````\n```\nnested\n```\n````"
        );
    }

    #[test]
    fn monospace_classes_mark_listings_and_inline_code() {
        let md = markdown(
            r#"<style>.programs, .pre { font-family: "Courier New", monospace } .literal { font-family: UbuntuMono }</style>
            <p>Run <span class="literal">python3</span> first:</p>
            <p class="programs">$ <span class="codestrong">python --version</span><br/>Python 3.8.2</p>
            <p class="pre">def f():</p><p class="pre">&#160;&#160;&#160;&#160;return 1</p>"#,
        );
        assert_eq!(
            md,
            "Run `python3` first:\n\n```\n$ python --version\nPython 3.8.2\n```\n\n```\ndef f():\n    return 1\n```"
        );
    }

    #[test]
    fn lists_nest_and_keep_their_numbers() {
        let md = markdown(
            "<ul><li>one<ul><li>inner</li></ul></li><li><p>two</p><p>more</p></li></ul><ol start=\"3\"><li>three</li><li>four</li></ol>",
        );
        assert_eq!(
            md,
            "- one\n  - inner\n\n- two\n\n  more\n\n3. three\n4. four"
        );
    }

    #[test]
    fn data_tables_become_pipe_tables_and_layout_tables_unwrap() {
        let md = markdown(
            "<table><caption>Prices</caption><tr><th>Name</th><th colspan=\"2\">Qty | unit</th></tr>\
             <tr><td>Apple</td><td>3</td><td>kg</td></tr></table>\
             <table><tr><td><pre>let x = 1;</pre></td><td>a callout</td></tr><tr><td>b</td><td>c</td></tr></table>\
             <table><tr><td>Constants:</td><td><code>true  false</code></td></tr></table>\
             <table><tr><td><p>Note</p><ul><li>a boxed list</li></ul></td></tr></table>",
        );
        assert_eq!(
            md,
            "Prices\n\n| Name | Qty \\| unit | |\n| --- | --- | --- |\n| Apple | 3 | kg |\n\n```\nlet x = 1;\n```\n\na callout\n\nb\n\nc\n\nConstants: `true false`\n\nNote\n- a boxed list"
        );
    }

    #[test]
    fn notes_are_numbered_and_lose_their_back_links() {
        let md = markdown(
            r##"<p>A claim<a data-type="noteref" id="r1" href="#n1">1</a> and another<sup><a href="#cite-2">[2]</a></sup>.</p>
            <aside data-type="footnote" id="n1"><p><sup><a href="#r1">1</a></sup> First note.</p></aside>
            <ol class="references"><li id="cite-2"><a href="#ref">^</a> Second note.</li></ol>"##,
        );
        assert_eq!(
            md,
            "A claim[^1] and another[^2].\n\n[^1]: First note.\n[^2]: Second note."
        );
    }

    #[test]
    fn a_note_found_through_the_anchor_inside_it_keeps_its_number() {
        let md = markdown(
            r##"<p>A claim.<sup><a href="#en01a">1</a></sup> Another.<sup><a href="#en02a" id="en02">2</a></sup></p>
            <p class="footnote"><sup><a href="#en01" id="en01a">1</a></sup> First note.</p>
            <p class="footnote"><sup><a href="#en02" id="en02a">2</a></sup> Second note.</p>"##,
        );
        assert_eq!(
            md,
            "A claim.[^1] Another.[^2]\n\n[^1]: First note.\n[^2]: Second note."
        );
    }

    #[test]
    fn notes_gathered_in_one_container_stay_separate() {
        let md = markdown(
            r##"<p>A<sup><a data-type="noteref" href="#n1" id="n1-marker">1</a></sup> B<sup><a data-type="noteref" href="#n2" id="n2-marker">2</a></sup></p>
            <div data-type="footnotes"><p data-type="footnote" id="n1"><sup><a href="#n1-marker">1</a></sup> One.</p><p data-type="footnote" id="n2"><sup><a href="#n2-marker">2</a></sup> Two.</p></div>"##,
        );
        assert_eq!(md, "A[^1] B[^2]\n\n[^1]: One.\n[^2]: Two.");
    }

    #[test]
    fn a_web_page_keeps_its_main_content() {
        let md = markdown(
            r##"<html><body><nav><h2>Shortcuts</h2></nav><header><p>Site banner</p></header>
            <div role="main"><h1>Classes<a class="headerlink" href="#classes">¶</a></h1>
            <h2 id="s"><a href="#s">Scopes and <em>Namespaces</em></a></h2>
            <p>See the <a href="tutorial.html#x">tutorial</a> or <a href="https://docs.python.org/">https://docs.python.org/</a> and <a href="https://example.com/a b">this page</a>.</p>
            <p hidden>secret</p><script>alert(1)</script></div>
            <footer><p>Copyright</p></footer></body></html>"##,
        );
        assert_eq!(
            md,
            "# Classes\n\n## Scopes and Namespaces\n\nSee the tutorial or https://docs.python.org/ and [this page](https://example.com/a%20b)."
        );
    }

    #[test]
    fn a_title_set_in_the_page_header_is_kept() {
        let pandoc = markdown(
            r#"<html><head><title>My Paper</title></head><body><header id="title-block-header"><h1 class="title">My Paper</h1><p class="author">Jane Roe</p></header><h1>Intro</h1><p>Text.</p></body></html>"#,
        );
        assert_eq!(pandoc, "# My Paper\n\nJane Roe\n\n# Intro\n\nText.");
        let beside_main = markdown(
            "<body><header><nav><a href=\"/\">Home</a></nav><h1>The Post</h1><ul><li>Menu</li></ul></header><main><p>Text.</p></main></body>",
        );
        assert_eq!(beside_main, "# The Post\n\nText.");
    }

    #[test]
    fn a_site_name_in_the_page_header_is_not_the_title() {
        let md = markdown(
            "<html><head><title>The Post - My Site</title></head><body><header><h1>My Site</h1><p>Tagline</p></header><main><h1>The Post</h1><p>Text.</p></main></body></html>",
        );
        assert_eq!(md, "# The Post\n\nText.");
        let linked = markdown(
            "<body><header><h1><a href=\"/\">My Site</a></h1><nav>Menu</nav></header><main><h2>News</h2><p>Text.</p></main></body>",
        );
        assert_eq!(linked, "## News\n\nText.");
    }

    #[test]
    fn a_fraction_in_a_page_is_not_read_as_one_number() {
        assert_eq!(
            markdown("<p>Use <math><mfrac><mn>1</mn><mn>2</mn></mfrac></math> cup.</p>"),
            r"Use $\frac{1}{2}$ cup."
        );
    }

    #[test]
    fn a_page_that_is_not_utf8_keeps_its_accents() {
        let dir = std::env::temp_dir().join(format!("tp_html_charset_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let western = dir.join("antiga.html");
        let wide = dir.join("wide.bin");
        fs::write(
            &western,
            b"<html><body><p>Programa\xe7\xe3o b\xe1sica</p></body></html>",
        )
        .unwrap();
        let units = "\u{feff}<html><body><p>Ação</p></body></html>".encode_utf16();
        fs::write(&wide, units.flat_map(u16::to_le_bytes).collect::<Vec<u8>>()).unwrap();
        let convert = |path: &Path| {
            let output = dir.join("out.md");
            convert_html_to_markdown(path.to_str().unwrap(), output.to_str().unwrap(), false)
        };
        let found = (
            convert(&western),
            convert(&wide),
            file_looks_like_html(wide.to_str().unwrap()),
        );
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(found.0.unwrap(), "Programação básica");
        assert_eq!(found.1.unwrap(), "Ação");
        assert!(found.2);
    }

    #[test]
    fn text_that_looks_like_markup_is_escaped_only_where_needed() {
        let md = markdown(
            "<p>2024. A year</p><p># not a heading, *not emphasis*, snake_case, 2 * 3, Vec&lt;T&gt;, `tick`</p><p>-</p>",
        );
        assert_eq!(
            md,
            "2024\\. A year\n\n\\# not a heading, \\*not emphasis\\*, snake_case, 2 * 3, Vec\\<T>, \\`tick\\`\n\n\\-"
        );
    }

    #[test]
    fn line_breaks_definitions_quotes_and_rules() {
        let md = markdown(
            "<p>first<br/>- second</p><dl><dt>HTTP</dt><dd>A protocol.</dd><dt>main.rs</dt><dd><pre>fn main() {}</pre></dd></dl><blockquote><p>Quoted</p><p>twice</p></blockquote><hr/><p>x<sup>2</sup></p>",
        );
        assert_eq!(
            md,
            "first\n\\- second\n\nHTTP\n: A protocol.\n\nmain.rs\n\n```\nfn main() {}\n```\n\n> Quoted\n>\n> twice\n\n---\n\nx^2"
        );
    }

    #[test]
    fn images_outside_the_page_folder_are_never_copied() {
        let top = std::env::temp_dir().join(format!("tp_html_outside_{}", std::process::id()));
        let dir = top.join("site");
        fs::create_dir_all(&dir).unwrap();
        fs::write(top.join("secret.png"), b"secret").unwrap();
        fs::write(dir.join("inside.png"), b"png").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(top.join("secret.png"), dir.join("link.png")).unwrap();
        let absolute = top.join("secret.png");
        let input = dir.join("page.html");
        fs::write(
            &input,
            format!(
                r#"<p><img src="../secret.png" alt="Up"><img src="{}" alt="Absolute"><img src="link.png" alt="Link"><img src="inside.png" alt="Here"></p>"#,
                absolute.to_string_lossy().replace('\\', "/")
            ),
        )
        .unwrap();
        let output = dir.join("page.md");
        convert_html_to_markdown(input.to_str().unwrap(), output.to_str().unwrap(), true).unwrap();
        let mut copied: Vec<String> = fs::read_dir(dir.join("page_assets"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        copied.sort();
        let _ = fs::remove_dir_all(&top);
        assert_eq!(copied, vec!["001_inside.png"]);
    }

    #[test]
    fn exporting_again_keeps_files_the_program_did_not_write() {
        let dir = std::env::temp_dir().join(format!("tp_html_keep_{}", std::process::id()));
        fs::create_dir_all(dir.join("page_assets")).unwrap();
        fs::write(dir.join("page_assets").join("notes.txt"), b"mine").unwrap();
        fs::write(dir.join("page_assets").join("007_old.png"), b"old").unwrap();
        fs::write(dir.join("fig.png"), b"png").unwrap();
        let input = dir.join("page.html");
        fs::write(&input, r#"<p>See <img src="fig.png" alt="Fig"></p>"#).unwrap();
        let output = dir.join("page.md");
        convert_html_to_markdown(input.to_str().unwrap(), output.to_str().unwrap(), true).unwrap();
        let assets = dir.join("page_assets");
        let kept = assets.join("notes.txt").exists();
        let stale = assets.join("007_old.png").exists();
        let fresh = assets.join("001_fig.png").exists();
        let _ = fs::remove_dir_all(&dir);
        assert!(kept && !stale && fresh);
    }

    #[test]
    fn images_are_saved_beside_the_markdown_when_asked() {
        let dir = std::env::temp_dir().join(format!("tp_html_images_{}", std::process::id()));
        fs::create_dir_all(dir.join("img")).unwrap();
        fs::write(dir.join("img").join("fig 1.png"), b"png").unwrap();
        let input = dir.join("page.html");
        fs::write(
            &input,
            r#"<p>Look: <img src="img/fig%201.png" alt="A [chart]"></p>"#,
        )
        .unwrap();
        let output = dir.join("page.md");
        let md = convert_html_to_markdown(input.to_str().unwrap(), output.to_str().unwrap(), true)
            .unwrap();
        let without =
            convert_html_to_markdown(input.to_str().unwrap(), output.to_str().unwrap(), false)
                .unwrap();
        let saved = dir.join("page_assets").join("001_fig_1.png").exists();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(md, "Look: ![A chart](page_assets/001_fig_1.png)");
        assert_eq!(without, "Look: ![A chart](img/fig%201.png)");
        assert!(saved);
    }

    #[test]
    fn detects_html_by_extension_and_content() {
        let dir = std::env::temp_dir().join(format!("tp_html_detect_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let named = dir.join("page.HTM");
        let sniffed = dir.join("page.bin");
        let other = dir.join("notes.txt");
        fs::write(&named, "x").unwrap();
        fs::write(&sniffed, "<!DOCTYPE html><html></html>").unwrap();
        fs::write(&other, "plain text").unwrap();
        let found =
            [&named, &sniffed, &other].map(|path| file_looks_like_html(path.to_str().unwrap()));
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(found, [true, true, false]);
    }
}
