use super::*;

pub(super) const MAX_DEPTH: usize = 256;
pub(super) const MAX_SPAN: usize = 256;

pub(super) const LEADING_ID_NODES: usize = 6;

pub(super) fn is_inline_or_script(src: &str) -> bool {
    let scheme = src.get(..11).unwrap_or(src).to_ascii_lowercase();
    scheme.starts_with("data:") || scheme.starts_with("javascript:")
}

pub(super) fn link_destination(src: &str) -> String {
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

pub(super) enum Target {
    External(String),
    Internal(String),
    Nowhere,
}

pub(super) struct Converter<'d, 'p> {
    pub(super) dom: &'d Dom,
    pub(super) web_base: Option<url::Url>,
    pub(super) page: Page<'p>,
    pub(super) blocks: Vec<Block>,
    pub(super) inline: Inline,
    pub(super) mono: bool,
    pub(super) depth: usize,
    pub(super) flatten: usize,
    pub(super) in_heading: bool,
    pub(super) in_note: bool,
    pub(super) zero_size: bool,
}

impl<'d> Converter<'d, '_> {
    pub(super) fn children(&mut self, id: NodeId) {
        let dom = self.dom;
        for &child in dom.children(id) {
            self.walk(child);
        }
    }

    pub(super) fn walk(&mut self, id: NodeId) {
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

    pub(super) fn element(&mut self, id: NodeId, el: &'d Element) {
        if is_ignored(el) {
            return;
        }
        self.sized_as(el, |this| this.render_element(id, el));
    }

    pub(super) fn sized_as<T>(&mut self, el: &Element, render: impl FnOnce(&mut Self) -> T) -> T {
        let outer = self.zero_size;
        self.zero_size = self.is_zero_size(el, outer);
        let result = render(self);
        self.zero_size = outer;
        result
    }

    pub(super) fn is_zero_size(&self, el: &Element, inherited: bool) -> bool {
        let classes = el.attr("class").map(str::split_whitespace);
        let own = el.attr("style").and_then(font_size_of).or_else(|| {
            let mut classes = classes?.peekable();
            classes.peek()?;
            Some(
                classes
                    .filter_map(|class| self.page.style.class_size(el.name(), class))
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

    pub(super) fn render_element(&mut self, id: NodeId, el: &'d Element) {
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
            "p" | "div" if self.flatten == 0 && self.styled_listing(id, el, font) => {
                self.flush();
                let preserve = self.preserve_whitespace(el);
                let text = tidy_code(&self.code_text(id, preserve));
                self.blocks.push(Block::Code {
                    language: None,
                    text,
                    styled: true,
                });
            }
            "span" if self.in_heading && !self.zero_size => {
                let gaps = self.page.style.span_margins(el.classes(), el.attr("style"));
                if gaps.start == Some(true) {
                    self.inline.space();
                }
                self.inline_element(id, font);
                if gaps.end == Some(true) {
                    self.inline.space();
                }
            }
            "a" => self.anchor(id, el),
            "em" | "i" | "dfn" | "var" => self.emphasis(id, "*"),
            "strong" | "b" => self.emphasis(id, "**"),
            "del" | "s" | "strike" => self.emphasis(id, "~~"),
            "code" | "kbd" | "samp" | "tt" => self.code_span(id),
            "sup" => self.script(id, '^'),
            "sub" => self.script(id, '_'),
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

    pub(super) fn is_chrome(&self, id: NodeId, el: &Element) -> bool {
        if !self.page.web_page {
            return false;
        }
        let role = el.attr("role").map_or("", str::trim);
        if el.name() == "a"
            && el.has_token("rel", "nofollow")
            && (role == "button" || el.classes().any(|class| matches!(class, "btn" | "button")))
            && el.attr("href").is_some_and(is_return_action)
        {
            return true;
        }
        if el.name() == "details" {
            return is_choice_menu(self.dom, id);
        }
        let chrome = matches!(el.name(), "header" | "footer" | "aside")
            || matches!(role, "banner" | "contentinfo" | "complementary" | "search");
        chrome && !inside_content(self.dom, id)
    }

    fn preserve_whitespace(&self, el: &Element) -> bool {
        el.attr("style")
            .and_then(super::super::css::preserves_space)
            .or_else(|| {
                el.classes()
                    .filter_map(|c| self.page.style.class_preserves_space(el.name(), c))
                    .last()
            })
            .unwrap_or(false)
    }

    fn styled_listing(&self, id: NodeId, el: &Element, font: Option<bool>) -> bool {
        let named = el.classes().any(|c| c.eq_ignore_ascii_case("pre"));
        if !named && !font.unwrap_or(self.mono) {
            return false;
        }
        !self.holds_blocks(id)
            && (self.preserve_whitespace(el)
                || named
                    && (self.dom.elements_named(id, "br").next().is_some()
                        || self.dom.text_content(id).starts_with('\u{a0}')))
    }

    pub(super) fn font(&self, el: &Element) -> Option<bool> {
        el.attr("style")
            .and_then(|style| self.page.style.font_of(style))
            .or_else(|| {
                el.classes()
                    .filter_map(|class| self.page.style.class_font(el.name(), class))
                    .last()
            })
    }

    pub(super) fn flush(&mut self) {
        let text = self.inline.take();
        let mut start = 0;
        if !text.contains('`') && !text.contains("](") {
            for (at, _) in text.match_indices(['❍', '❏', '❑', '▪', '⁃', '◘']) {
                if text[..at].ends_with(char::is_whitespace) && bullet_item(&text[at..]).is_some() {
                    self.blocks.push(Block::Paragraph(escape_line_starts(
                        text[start..at].trim_end(),
                    )));
                    start = at;
                }
            }
        }
        if start < text.len() {
            self.blocks
                .push(Block::Paragraph(escape_line_starts(&text[start..])));
        }
    }

    pub(super) fn collect(&mut self, nodes: &[NodeId]) -> Vec<Block> {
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

    pub(super) fn inline_of(&mut self, id: NodeId) -> Inline {
        let outer = std::mem::take(&mut self.inline);
        self.flatten += 1;
        self.children(id);
        self.flatten -= 1;
        std::mem::replace(&mut self.inline, outer)
    }

    pub(super) fn container(&mut self, id: NodeId, font: Option<bool>) {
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

    pub(super) fn inline_element(&mut self, id: NodeId, font: Option<bool>) {
        if font == Some(true) && !self.mono {
            self.code_span(id);
            return;
        }
        let mono = font.unwrap_or(self.mono);
        let outer = std::mem::replace(&mut self.mono, mono);
        self.children(id);
        self.mono = outer;
    }

    pub(super) fn holds_blocks(&self, id: NodeId) -> bool {
        let dom = self.dom;
        dom.descendants(id)
            .any(|node| dom.element(node).is_some_and(|el| is_block(el.name())))
    }

    pub(super) fn heading(&mut self, id: NodeId, level: usize) {
        self.flush();
        let outer = std::mem::replace(&mut self.in_heading, true);
        let mut text = self.inline_of(id).take();
        self.in_heading = outer;
        if text.is_empty() {
            self.container(id, None);
        } else {
            if self.page.web_page {
                let href = self
                    .dom
                    .ancestors(id)
                    .filter_map(|node| self.dom.element(node))
                    .find(|el| el.name() == "a")
                    .and_then(|el| el.attr("href"));
                if let Some(Target::External(url)) = href.map(|href| self.target(href.trim())) {
                    text = format!("[{text}]({})", link_destination(&url));
                }
            }
            self.page.links.heading(self.dom, id, self.page.path, &text);
            self.blocks.push(Block::Heading { level, text });
        }
    }

    pub(super) fn preformatted(&mut self, id: NodeId, el: &Element) {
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

    pub(super) fn is_line_gutter(&self, id: NodeId, text: &str) -> bool {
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

    pub(super) fn code_language(&self, id: NodeId, el: &Element) -> Option<String> {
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

    pub(super) fn code_span(&mut self, id: NodeId) {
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

    fn code_image(&mut self, el: &Element) -> Option<String> {
        if let Some(alt) = el.attr("alt") {
            if alt.trim().is_empty() {
                return None;
            }
            if !placeholder_alt(alt) {
                return Some(alt.replace(['\r', '\n'], " "));
            }
        }
        let src = el.attr("src").unwrap_or_default().trim();
        if let Some(text) = (self.page.images)(src, ImageUse::Code) {
            return Some(text);
        }
        let name = resource_path("", src)
            .filter(|_| !is_inline_or_script(src))
            .and_then(|path| path.rsplit('/').next().map(sanitize_asset_name))
            .filter(|name| name.len() <= 96)
            .unwrap_or_else(|| "unknown".to_string());
        Some(format!("⟦image:{name}⟧"))
    }

    pub(super) fn code_text(&mut self, id: NodeId, preserve: bool) -> String {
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
                NodeData::Element(el) if self.callout_number(node, el).is_some() => {}
                NodeData::Element(el) if el.name() == "img" => {
                    if let Some(text) = self.code_image(el) {
                        if space && !out.is_empty() && !out.ends_with('\n') {
                            out.push(' ');
                        }
                        out.push_str(&text);
                        space = false;
                    }
                }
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

    fn callout_number(&self, id: NodeId, el: &Element) -> Option<&'d str> {
        if el.name() != "a" || !el.has_token("class", "co") || !el.attr("href")?.starts_with('#') {
            return None;
        }
        let [child] = self.dom.children(id) else {
            return None;
        };
        let image = self.dom.element(*child)?;
        let number = image.attr("alt")?.trim();
        (image.name() == "img" && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
            .then_some(number)
    }

    pub(super) fn anchor(&mut self, id: NodeId, el: &Element) {
        if let Some(number) = self.callout_number(id, el) {
            self.inline.push_text(number);
            return;
        }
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

    pub(super) fn target(&self, href: &str) -> Target {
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
        if let Some(base) = self.web_base.as_ref().filter(|_| !href.starts_with('#')) {
            return match base.join(href) {
                Ok(url) if matches!(url.scheme(), "http" | "https") => Target::External(url.into()),
                _ => Target::Nowhere,
            };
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
            format!("{document}#{}", percent_decode(fragment))
        })
    }

    pub(super) fn internal_link(&mut self, id: NodeId, el: &Element, key: &str) {
        let referenced_anchor = el
            .attr("id")
            .is_some_and(|anchor| self.page.notes.labels.contains_key(&self.key(anchor)));
        let earlier = self.page.notes.markers.get(key).copied();
        let back = earlier.is_some()
            || referenced_anchor
            || el
                .attr("role")
                .is_some_and(|role| role.trim() == "doc-backlink");
        if self.in_note && back {
            return;
        }
        if key.contains('#') && self.is_note_reference(id, el) {
            let label = earlier.unwrap_or_else(|| self.page.notes.label(key));
            self.mark_reference(id, el, label);
            self.inline.push_atom(&format!("[^{label}]"));
            return;
        }
        let dom = self.dom;
        let silent = !dom.text_content(id).chars().any(char::is_alphanumeric)
            && dom.elements_named(id, "img").next().is_none();
        if silent {
            return;
        }
        if self.in_heading || self.holds_blocks(id) || self.in_note || key == self.page.path {
            self.children(id);
        } else {
            let mut label = self.inline_of(id);
            if label.leading {
                self.inline.space();
            }
            let trailing = label.space;
            let text = label.take();
            if !text.is_empty() {
                self.inline.push_atom(&self.page.links.defer(key, text));
            }
            if trailing {
                self.inline.space();
            }
        }
    }

    pub(super) fn is_note_reference(&self, id: NodeId, el: &Element) -> bool {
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

    pub(super) fn mark_reference(&mut self, id: NodeId, el: &Element, label: usize) {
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
            self.page.notes.markers.entry(key).or_insert(label);
        }
    }

    pub(super) fn link(&mut self, id: NodeId, url: &str) {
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

    pub(super) fn emphasis(&mut self, id: NodeId, token: &'static str) {
        if self.in_heading {
            self.children(id);
            return;
        }
        self.inline.open(token);
        self.children(id);
        self.inline.close();
    }

    fn script(&mut self, id: NodeId, marker: char) {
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
            format!("{marker}{text}")
        } else {
            format!("{marker}({text})")
        };
        self.inline.push_atom(&atom);
    }

    pub(super) fn image(&mut self, src: Option<&str>, alt: Option<&str>) {
        if self.in_heading {
            return;
        }
        let Some(src) = src.map(str::trim).filter(|src| !src.is_empty()) else {
            return;
        };
        let raw_alt = alt.unwrap_or_default();
        let alt = raw_alt.replace(['[', ']'], " ");
        let alt = alt.split_whitespace().collect::<Vec<_>>().join(" ");
        let link = match (self.page.images)(src, ImageUse::Asset) {
            Some(link) => crate::extraction::asset_destination(&link),
            None if alt.is_empty() || is_inline_or_script(src) || placeholder_alt(raw_alt) => {
                return;
            }
            None => link_destination(src),
        };
        self.inline.push_atom(&format!("![{alt}]({link})"));
    }

    pub(super) fn svg_images(&mut self, id: NodeId) {
        let dom = self.dom;
        for image in dom.elements_named(id, "image") {
            if let Some(el) = dom.element(image) {
                self.image(el.attr("href"), None);
            }
        }
    }

    pub(super) fn math(&mut self, id: NodeId, el: &Element) {
        let dom = self.dom;
        let tex = el
            .attr("alttext")
            .filter(|tex| !tex.trim().is_empty())
            .map(str::to_string)
            .or_else(|| {
                dom.elements_named(id, "annotation")
                    .filter(|&node| {
                        dom.element(node)
                            .and_then(|annotation| annotation.attr("encoding"))
                            .is_some_and(|encoding| {
                                let kind = encoding.split(';').next().unwrap_or_default().trim();
                                kind.to_ascii_lowercase().ends_with("tex")
                            })
                    })
                    .map(|node| dom.text_content(node))
                    .find(|tex| !tex.trim().is_empty())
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

    pub(super) fn checkbox(&mut self, el: &Element) {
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

    pub(super) fn list(&mut self, id: NodeId, el: &Element, ordered: bool) {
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

    pub(super) fn definitions(&mut self, id: NodeId) {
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

    pub(super) fn table(&mut self, id: NodeId, el: &Element) {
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

    pub(super) fn grid(&mut self, rows: &[NodeId]) -> Vec<Vec<String>> {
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
                    Some(el) if is_ignored(el) => Inline::default(),
                    Some(el) => self.sized_as(el, |this| this.inline_of(cell)),
                    None => self.inline_of(cell),
                }
                .take();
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

    pub(super) fn quote(&mut self, id: NodeId) {
        self.flush();
        let dom = self.dom;
        let blocks = self.collect(dom.children(id));
        if !blocks.is_empty() {
            self.blocks.push(Block::Quote(blocks));
        }
    }

    pub(super) fn key(&self, fragment: &str) -> String {
        format!("{}#{fragment}", self.page.path)
    }

    pub(super) fn note_label(&mut self, id: NodeId, el: &Element) -> Option<usize> {
        let own = el
            .attr("id")
            .map(str::trim)
            .filter(|value| !value.is_empty());
        if is_note(el) {
            let referenced = own
                .into_iter()
                .chain(self.leading_ids(id, true))
                .map(|value| self.key(value))
                .find(|key| self.page.notes.labels.contains_key(key));
            let key = referenced.unwrap_or_else(|| {
                own.or_else(|| self.leading_ids(id, true).next())
                    .map_or_else(
                        || format!("{}##{id}", self.page.path),
                        |value| self.key(value),
                    )
            });
            return Some(self.page.notes.label(&key));
        }
        let label = own
            .into_iter()
            .chain(self.leading_ids(id, false))
            .find_map(|anchor| self.page.notes.labels.get(&self.key(anchor)).copied())?;
        let dom = self.dom;
        let holds_notes = dom
            .descendants(id)
            .any(|node| dom.element(node).is_some_and(is_note));
        (!holds_notes).then_some(label)
    }

    fn leading_ids(&self, id: NodeId, inside_note: bool) -> impl Iterator<Item = &'d str> + 'd {
        let dom = self.dom;
        dom.descendants(id)
            .take(LEADING_ID_NODES)
            .take_while(move |&node| {
                !matches!(dom.data(node), NodeData::Text(text) if !text.trim().is_empty())
            })
            .filter_map(move |node| dom.element(node))
            .take_while(move |el| inside_note || !is_block(el.name()))
            .filter_map(|el| el.attr("id").map(str::trim).filter(|value| !value.is_empty()))
    }

    pub(super) fn append_missing_notes(&mut self) {
        if self.page.notes.defined.len() == self.page.notes.labels.len() {
            return;
        }
        let dom = self.dom;
        for id in dom.descendants(dom.document()) {
            let Some(el) = dom.element(id).filter(|el| is_note(el) && !is_ignored(el)) else {
                continue;
            };
            let label = el
                .attr("id")
                .into_iter()
                .chain(self.leading_ids(id, true))
                .find_map(|anchor| self.page.notes.labels.get(&self.key(anchor)).copied());
            let Some(label) = label.filter(|n| !self.page.notes.defined.contains(n)) else {
                continue;
            };
            if dom
                .ancestors(id)
                .any(|p| dom.element(p).is_some_and(is_ignored))
            {
                continue;
            }
            if let Some(note) = self.note(id, label) {
                self.blocks.push(note);
            }
        }
    }

    pub(super) fn note(&mut self, id: NodeId, label: usize) -> Option<Block> {
        let outer = std::mem::replace(&mut self.in_note, true);
        let text = self.inline_of(id).take();
        self.in_note = outer;
        if text.is_empty() {
            return None;
        }
        self.page.notes.defined.insert(label);
        Some(Block::Note { label, text })
    }
}
