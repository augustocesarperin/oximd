use super::*;

pub(super) fn is_block(name: &str) -> bool {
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

pub(super) fn is_ignored(el: &Element) -> bool {
    let role = el.attr("role").map_or("", str::trim);
    SKIPPED.contains(&el.name())
        || is_hidden(el)
        || matches!(role, "navigation" | "doc-pagebreak")
        || el.has_token("epub:type", "pagebreak")
}

pub(super) fn is_hidden(el: &Element) -> bool {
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

pub(super) fn is_return_action(href: &str) -> bool {
    href.split_once('?').is_some_and(|(_, query)| {
        url::form_urlencoded::parse(query.as_bytes()).any(|(key, value)| {
            matches!(
                key.as_ref(),
                "return_to" | "return_url" | "returnUrl" | "redirect_to"
            ) && !value.is_empty()
        })
    })
}

pub(super) fn is_choice_menu(dom: &Dom, id: NodeId) -> bool {
    let mut choice = false;
    for node in dom.descendants(id) {
        let Some(el) = dom.element(node) else {
            continue;
        };
        match el.name() {
            "p" | "pre" | "article" | "section" | "table" | "blockquote" | "details" => {
                return false;
            }
            "a" | "button" => {
                if !matches!(el.attr("role"), Some("menuitemradio" | "menuitemcheckbox")) {
                    return false;
                }
                choice = true;
            }
            _ => {}
        }
    }
    choice
}

pub(super) fn is_note(el: &Element) -> bool {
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

pub(super) fn declared_language(el: &Element) -> Option<String> {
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

pub(super) fn language_name(raw: &str) -> Option<String> {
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

pub(super) fn table_rows(dom: &Dom, table: NodeId) -> Vec<NodeId> {
    let visible_name = |node| {
        dom.element(node)
            .filter(|el| !is_ignored(el))
            .map(Element::name)
    };
    let mut rows = Vec::new();
    for &child in dom.children(table) {
        match visible_name(child) {
            Some("tr") => rows.push(child),
            Some("thead" | "tbody" | "tfoot") => rows.extend(
                dom.children(child)
                    .iter()
                    .copied()
                    .filter(|&row| visible_name(row) == Some("tr")),
            ),
            _ => {}
        }
    }
    rows
}

pub(super) fn row_cells(dom: &Dom, row: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    dom.children(row).iter().copied().filter(|&cell| {
        dom.element(cell)
            .is_some_and(|el| matches!(el.name(), "td" | "th"))
    })
}

pub(super) fn tidy_grid(mut rows: Vec<Vec<String>>) -> Vec<Vec<String>> {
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

pub(super) fn tidy_code(text: &str) -> String {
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

pub(super) fn join_styled_code(blocks: Vec<Block>) -> Vec<Block> {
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

pub(super) fn push_listings(run: &mut Vec<String>, out: &mut Vec<Block>) {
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

pub(super) fn push_listing(text: &str, out: &mut Vec<Block>) {
    let text = tidy_code(text);
    if !text.is_empty() {
        out.push(Block::Code {
            language: None,
            text,
            styled: true,
        });
    }
}
