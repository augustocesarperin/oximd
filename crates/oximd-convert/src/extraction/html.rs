use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use oximd_core::{Error, is_bullet_glyph};
use oximd_markdown::Block;

use super::MarkupDocument;
use super::charset::decode_markup;
use super::css::{FontSize, Stylesheet, font_size_of};
use super::dom::{self, Dom, Element, NodeData, NodeId};
use super::mathml;

mod assets;
mod code_styles;
mod converter;
mod elements;
mod inline;
mod links;
mod print_layout;
pub(crate) use code_styles::CodeStyles;
pub(crate) use links::Links;
pub(super) use print_layout::is_print_export;

pub(crate) use assets::{Assets, ImageUse, normalize_path, parent_dir, resource_path};

use assets::*;
use converter::*;
use elements::*;
use inline::*;

const SKIPPED: [&str; 25] = [
    "head", "script", "style", "noscript", "template", "nav", "button", "select", "textarea",
    "iframe", "object", "embed", "canvas", "audio", "video", "map", "datalist", "dialog", "title",
    "meta", "link", "base", "param", "source", "track",
];

#[derive(Default)]
pub(crate) struct Notes {
    labels: HashMap<String, usize>,
    markers: HashMap<String, usize>,
    marks: HashMap<usize, String>,
    defined: HashSet<usize>,
}

impl Notes {
    fn label(&mut self, key: &str) -> usize {
        let next = self.labels.len() + 1;
        *self.labels.entry(key.to_string()).or_insert(next)
    }
}

pub(crate) struct ContentsTitle {
    pub fragment: String,
    pub level: usize,
    pub text: String,
}

pub(crate) struct Page<'p> {
    pub(crate) contents: &'p [ContentsTitle],
    pub(crate) style: &'p Stylesheet,
    pub(crate) code_styles: &'p CodeStyles,
    pub(crate) path: &'p str,
    pub(crate) web_page: bool,
    pub(crate) notes: &'p mut Notes,
    pub(crate) links: &'p mut Links,
    pub(crate) images: &'p mut dyn FnMut(&str, ImageUse) -> Option<String>,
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
    Ok(extract_html(input_path, output_md, export_images, false, false)?.markdown())
}

pub(crate) fn extract_html(
    input_path: &str,
    output_md: &str,
    export_images: bool,
    read_glyphs: bool,
    preserve: bool,
) -> Result<MarkupDocument, Error> {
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

    let mut assets = Assets::new(output_md, export_images, read_glyphs);
    let mut images = |reference: &str, usage| {
        assets.resolve("", reference, usage, |file| {
            read_within(root.as_deref()?, file, usage)
        })
    };
    let blocks = page_blocks(&source, xhtml, &name, preserve, &mut images);
    assets.finish()?;
    if blocks.is_empty() {
        return Err("HTML document contained no convertible content.".into());
    }
    Ok(MarkupDocument {
        chapters: vec![blocks],
        ..MarkupDocument::default()
    })
}

fn read_within(root: &Path, file: &str, usage: ImageUse) -> Option<Vec<u8>> {
    let target = fs::canonicalize(root.join(file)).ok()?;
    if !target.starts_with(root) {
        return None;
    }
    if usage == ImageUse::Code {
        let metadata = target.metadata().ok()?;
        if !metadata.is_file() || metadata.len() > super::ocr::MAX_GLYPH_BYTES {
            return None;
        }
    }
    fs::read(target).ok()
}

fn placeholder_alt(alt: &str) -> bool {
    let alt = alt.trim();
    let label = alt
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(alt);
    label.trim().eq_ignore_ascii_case("image")
}

fn text_key(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub(crate) fn page_blocks(
    source: &str,
    xhtml: bool,
    path: &str,
    preserve: bool,
    images: &mut dyn FnMut(&str, ImageUse) -> Option<String>,
) -> Vec<Block> {
    let dom = dom::parse(source, xhtml);
    let sources = style_sources(&dom);
    let style = Stylesheet::parse(sources.iter().map(String::as_str));
    let mut notes = Notes::default();
    let mut links = Links::default();
    let page = Page {
        contents: &[],
        style: &style,
        code_styles: &CodeStyles::default(),
        path,
        web_page: true,
        notes: &mut notes,
        links: &mut links,
        images,
    };
    let root = if preserve {
        body(&dom)
    } else {
        content_root(&dom)
    };
    let content = dom.children(root);
    let mut blocks = convert_groups(&dom, [&title_nodes(&dom), content], page);
    links.resolve(
        &notes,
        &[path.to_owned()],
        std::slice::from_mut(&mut blocks),
    );
    blocks
}

fn title_nodes(dom: &Dom) -> Vec<NodeId> {
    let is_shown = |node: NodeId| !is_ignored(dom, node);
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
        web_base: page.web_page.then(|| web_base(dom)).flatten(),
        page,
        blocks: Vec::new(),
        inline: Inline::default(),
        mono: false,
        depth: 0,
        flatten: 0,
        in_heading: false,
        in_note: false,
        repeated_mark: None,
        anchored_note: None,
        zero_size: false,
    };
    let printed = print_layout::is_print_export(dom);
    for nodes in groups {
        if printed {
            print_layout::walk(&mut converter, nodes);
        } else {
            for &node in nodes {
                converter.walk(node);
            }
        }
        converter.flush();
    }
    if converter.page.web_page {
        converter.append_missing_notes();
    }
    lists_from_bullet_paragraphs(join_styled_code(converter.blocks))
}

fn web_base(dom: &Dom) -> Option<url::Url> {
    let first = |tag: &str, canonical: bool| {
        dom.elements_named(dom.document(), tag).find_map(|node| {
            let el = dom.element(node)?;
            if canonical && !el.has_token("rel", "canonical") {
                return None;
            }
            let url = url::Url::parse(el.attr("href")?).ok()?;
            (matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none())
            .then_some(url)
        })
    };
    first("base", false).or_else(|| first("link", true))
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
                items.push(vec![Block::Paragraph(body.to_string())]);
            }
            (Some(body), _) => {
                out.push(Block::List {
                    ordered: false,
                    start: 1,
                    items: vec![vec![Block::Paragraph(body.to_string())]],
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

fn bullet_item(text: &str) -> Option<&str> {
    let mut chars = text.chars();
    let glyph = chars.next()?;
    let rest = chars.as_str();
    ((is_bullet_glyph(glyph) || matches!(glyph, '❍' | '❏' | '❑' | '▸' | '◘'))
        && rest.starts_with(char::is_whitespace))
    .then(|| rest.trim_start())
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
        .or_else(|| {
            let article = only(&|el| el.name() == "article")?;
            let siblings = dom.children(dom.parent(article)?);
            let has_peer_section = siblings.iter().any(|&node| {
                dom.element(node)
                    .is_some_and(|el| el.name() == "section" && !is_ignored(dom, node))
            });
            (!has_peer_section).then_some(article)
        })
        .or_else(|| docbook_content(dom))
        .unwrap_or_else(|| body(dom))
}

/// A single DocBook chapter or reference entry between its navigation bars.
/// A lone class name is not enough to discard any text outside the element.
fn docbook_content(dom: &Dom) -> Option<NodeId> {
    let has_class = |id: NodeId, name: &str| {
        dom.element(id)
            .is_some_and(|element| element.classes().any(|class| class == name))
    };
    let mut headers = dom
        .elements_named(dom.document(), "div")
        .filter(|&id| has_class(id, "navheader"));
    let header = headers.next()?;
    if headers.next().is_some() {
        return None;
    }
    let mut parts = dom
        .children(dom.parent(header)?)
        .iter()
        .copied()
        .filter(|&id| dom.element(id).is_some());
    if parts.next()? != header {
        return None;
    }
    let content = parts.next()?;
    let footer = parts.next()?;
    (parts.next().is_none()
        && has_class(footer, "navfooter")
        && dom.element(content)?.classes().any(|c| {
            matches!(
                c,
                "refentry" | "book" | "part" | "chapter" | "section" | "appendix" | "article"
            )
        }))
    .then_some(content)
}

pub(crate) fn style_sources(dom: &Dom) -> Vec<String> {
    dom.elements_named(dom.document(), "style")
        .map(|node| dom.text_content(node))
        .collect()
}

#[cfg(test)]
mod tests;
