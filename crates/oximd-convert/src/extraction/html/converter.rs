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
    pub(super) repeated_mark: Option<NodeId>,
    pub(super) anchored_note: Option<usize>,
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
        if is_ignored(self.dom, id) || self.repeated_mark == Some(id) {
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
        if self.flatten == 0
            && is_block(name)
            && let Some(label) = self.note_label(id, el)
        {
            self.flush();
            match self.note(id, label) {
                Some(note) => self.blocks.push(note),
                None => self.anchored_note = Some(label),
            }
            return;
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
                    margin: Some(self.indent_of(el)),
                });
            }
            "span" if self.in_heading && !self.zero_size => {
                let gaps = self
                    .page
                    .style
                    .margins(name, el.classes(), el.attr("style"));
                if gaps.start > Some(0.0) {
                    self.inline.space();
                }
                self.inline_element(id, font);
                if gaps.end > Some(0.0) {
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
        !holds_blocks(self.dom, id)
            && (self.preserve_whitespace(el)
                || named
                    && (self.dom.elements_named(id, "br").next().is_some()
                        || self.dom.text_content(id).starts_with('\u{a0}')))
    }

    fn indent_of(&self, el: &Element) -> i32 {
        let style = &self.page.style;
        let margins = style.margins(el.name(), el.classes(), el.attr("style"));
        (margins.indent() * f64::from(CHARACTER)).round() as i32
    }

    pub(super) fn font(&self, el: &Element) -> Option<bool> {
        el.attr("style")
            .and_then(|style| self.page.style.font_of(style))
            .or_else(|| {
                el.classes()
                    .filter_map(|class| self.page.style.class_font(el.name(), class))
                    .last()
            })
            .or_else(|| self.page.code_styles.hold(el).then_some(true))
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
        if mono && !holds_blocks(self.dom, id) {
            let text = tidy_code(&self.code_text(id, false));
            let indent = self.dom.element(id).map(|el| self.indent_of(el));
            self.blocks.push(Block::Code {
                language: None,
                text,
                margin: Some(indent.unwrap_or_default()),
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
            margin: None,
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
        let dom = self.dom;
        let shown = dom.text_content(id);
        let shown = shown.trim();
        let is_reference = self.is_note_reference(id, el);
        if key.contains('#') && (is_reference || is_note_sign(shown)) {
            let label = earlier.unwrap_or_else(|| self.page.notes.label(key));
            self.mark_reference(id, el, label);
            let marks = &mut self.page.notes.marks;
            marks
                .entry(label)
                .or_insert_with(|| note_mark(shown).to_owned());
            let mut printed = self.inline_of(id).take();
            if is_reference && !printed.is_empty() && !printed.starts_with('^') {
                printed = scripted(&printed, '^');
            }
            let reference = self.page.links.defer_reference(label, printed);
            self.inline.push_atom(&reference);
            return;
        }
        let silent = !shown.chars().any(char::is_alphanumeric)
            && dom.elements_named(id, "img").next().is_none()
            && dom.elements_named(id, "code").next().is_none();
        if silent {
            return;
        }
        if self.in_heading || holds_blocks(self.dom, id) || self.in_note || key == self.page.path {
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
        if self.in_heading || holds_blocks(self.dom, id) {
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
        if !text.is_empty() {
            self.inline.push_atom(&scripted(&text, marker));
        }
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
                    if is_ignored(dom, child) {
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
        let mut note = None;
        for &child in dom.children(id) {
            let Some(el) = dom.element(child) else {
                continue;
            };
            if is_ignored(dom, child) {
                continue;
            }
            match el.name() {
                "dt" => {
                    note = self
                        .cited_label(child, el)
                        .filter(|&label| self.is_mark(child, label));
                    if note.is_some() {
                        continue;
                    }
                    let text = self.sized_as(el, |this| this.inline_of(child)).take();
                    if !text.is_empty() {
                        self.blocks.push(Block::Term(escape_line_starts(&text)));
                    }
                }
                "dd" => {
                    if let Some(label) = note.take() {
                        let text = self.note(child, label);
                        self.blocks.extend(text);
                        continue;
                    }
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
        if let Some(text) = self.code_rows(&rows) {
            self.blocks.push(Block::Code {
                language: None,
                text,
                margin: Some(0),
            });
            return;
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

    fn code_rows(&mut self, rows: &[NodeId]) -> Option<String> {
        let dom = self.dom;
        let cells_of = |&row: &NodeId| row_cells(dom, row).collect::<Vec<_>>();
        let rows: Vec<Vec<NodeId>> = rows.iter().map(cells_of).collect();
        let column = the_column_with_words(dom, &rows)?;
        let is_code = |cells: &Vec<NodeId>| {
            let cell = cells.get(column).copied();
            cell.filter(|&cell| !holds_blocks(dom, cell))
                .and_then(|cell| self.font(dom.element(cell)?))
                .unwrap_or(false)
        };
        if !rows.iter().all(is_code) {
            return None;
        }
        let mut lines = Vec::with_capacity(rows.len());
        for mut cells in rows {
            let code = cells.remove(column);
            let is_spaced = dom
                .element(code)
                .is_some_and(|el| self.preserve_whitespace(el));
            let is_one_line = !dom.text_content(code).contains('\n');
            let mut line = self.code_text(code, is_spaced || is_one_line);
            line.truncate(line.trim_end().len());
            for mark in cells {
                let mark = self.code_text(mark, false);
                if !line.is_empty() && !mark.trim().is_empty() {
                    line.push(' ');
                }
                line.push_str(mark.trim());
            }
            lines.push(line);
        }
        Some(tidy_code(&lines.join("\n")))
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
                    Some(_) if is_ignored(dom, cell) => Inline::default(),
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
        let anchored = self.anchored_note.take();
        let cited = self.cited_label(id, el);
        if is_note(el) {
            if self.is_list_of_notes(id, el) {
                return None;
            }
            return cited.or_else(|| {
                let key = own_id(el)
                    .or_else(|| self.leading_ids(id, true).next())
                    .map_or_else(
                        || format!("{}##{id}", self.page.path),
                        |anchor| self.key(anchor),
                    );
                Some(self.page.notes.label(&key))
            });
        }
        let dom = self.dom;
        let holds_notes = || {
            dom.descendants(id).any(|node| {
                dom.element(node)
                    .is_some_and(|el| is_note(el) && is_block(el.name()))
            })
        };
        cited
            .or_else(|| anchored.filter(|&label| self.mark_repeated_by(id, label).is_some()))
            .filter(|_| !holds_notes())
    }

    fn cited_label(&self, id: NodeId, el: &Element) -> Option<usize> {
        own_id(el)
            .into_iter()
            .chain(self.leading_ids(id, is_note(el)))
            .find_map(|anchor| self.page.notes.labels.get(&self.key(anchor)).copied())
    }

    fn is_list_of_notes(&self, id: NodeId, el: &Element) -> bool {
        let dom = self.dom;
        let cited_inside = dom
            .descendants(id)
            .filter_map(|node| own_id(dom.element(node)?))
            .filter(|anchor| self.page.notes.labels.contains_key(&self.key(anchor)))
            .count();
        cited_inside > usize::from(self.cited_label(id, el).is_some()) && holds_blocks(self.dom, id)
    }

    fn leading_ids(
        &self,
        id: NodeId,
        inside_note: bool,
    ) -> impl Iterator<Item = &'d str> + use<'d> {
        let dom = self.dom;
        dom.descendants(id)
            .take(LEADING_ID_NODES)
            .take_while(move |&node| !holds_words(dom, node))
            .filter_map(move |node| dom.element(node))
            .take_while(move |el| inside_note || !is_block(el.name()))
            .filter_map(own_id)
    }

    pub(super) fn append_missing_notes(&mut self) {
        if self.page.notes.defined.len() == self.page.notes.labels.len() {
            return;
        }
        let dom = self.dom;
        let mut notes = Vec::new();
        for id in dom.descendants(dom.document()) {
            match dom.element(id).filter(|el| is_note(el)) {
                Some(el) if self.is_list_of_notes(id, el) => notes.extend(dom.descendants(id)),
                Some(_) => notes.push(id),
                None => {}
            }
        }
        for id in notes {
            let label = dom
                .element(id)
                .filter(|_| !is_ignored(dom, id))
                .and_then(|el| self.cited_label(id, el))
                .filter(|label| !self.page.notes.defined.contains(label));
            let Some(label) = label else {
                continue;
            };
            if dom.ancestors(id).any(|outer| is_ignored(dom, outer)) {
                continue;
            }
            if let Some(note) = self.note(id, label) {
                self.blocks.push(note);
            }
        }
    }

    pub(super) fn note(&mut self, id: NodeId, label: usize) -> Option<Block> {
        self.repeated_mark = self.mark_repeated_by(id, label);
        let outer = std::mem::replace(&mut self.in_note, true);
        let mut text = self.inline_of(id).take();
        self.in_note = outer;
        if self.repeated_mark.take().is_some() {
            text = without_emptied_brackets(&text).to_owned();
        }
        if text.is_empty() {
            return None;
        }
        self.page.notes.defined.insert(label);
        Some(Block::Note { label, text })
    }

    fn mark_repeated_by(&self, id: NodeId, label: usize) -> Option<NodeId> {
        let dom = self.dom;
        if self.is_mark(id, label) {
            return None;
        }
        dom.descendants(id)
            .take_while(|&node| !holds_words(dom, node))
            .find(|&node| dom.element(node).is_some() && self.is_mark(node, label))
    }

    fn is_mark(&self, id: NodeId, label: usize) -> bool {
        let shown = self.page.notes.marks.get(&label);
        shown.is_some_and(|mark| !mark.is_empty() && note_mark(&self.dom.text_content(id)) == mark)
    }
}

fn scripted(text: &str, marker: char) -> String {
    let bare = text
        .chars()
        .all(|ch| ch.is_alphanumeric() || matches!(ch, '+' | '-' | '*'));
    if bare {
        format!("{marker}{text}")
    } else {
        format!("{marker}({text})")
    }
}

fn is_note_sign(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|ch| matches!(ch, '*' | '†' | '‡'))
}

fn note_mark(text: &str) -> &str {
    text.trim_matches(|ch: char| ch.is_whitespace() || "[]().:".contains(ch))
        .trim_start_matches('0')
}

fn own_id(el: &Element) -> Option<&str> {
    el.attr("id").map(str::trim).filter(|id| !id.is_empty())
}

fn holds_words(dom: &Dom, node: NodeId) -> bool {
    matches!(dom.data(node), NodeData::Text(text) if !note_mark(text).is_empty())
}

fn without_emptied_brackets(text: &str) -> &str {
    let rest = ["[]", "()", "]", ")"]
        .iter()
        .find_map(|signs| text.strip_prefix(signs))
        .unwrap_or(text);
    let rest = rest.strip_prefix(['.', ':']).unwrap_or(rest);
    if rest.starts_with(char::is_whitespace) {
        rest.trim_start()
    } else {
        text
    }
}
