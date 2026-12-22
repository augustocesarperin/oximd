use super::*;

const PAGE_NAME_MAX_WORDS: usize = 3;
pub(super) const CHARACTER: i32 = 10;
const MAX_INDENT: usize = 80;
const SMALL_GRID: usize = 1 << 16;
const MAX_GRID_TO_CELLS: usize = 64;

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

pub(super) fn holds_blocks(dom: &Dom, id: NodeId) -> bool {
    dom.descendants(id)
        .any(|node| dom.element(node).is_some_and(|el| is_block(el.name())))
}

pub(super) fn is_ignored(dom: &Dom, id: NodeId) -> bool {
    dom.element(id).is_some_and(|el| {
        SKIPPED.contains(&el.name())
            || is_hidden(el)
            || has_role(el, "navigation")
            || is_page_mark(dom, id, el)
    })
}

/// A page mark holds the name of its page at most, though some books wrap a chapter in one.
fn is_page_mark(dom: &Dom, id: NodeId, el: &Element) -> bool {
    let marked = el.has_token("epub:type", "pagebreak") || has_role(el, "doc-pagebreak");
    let holds_a_title_or_picture = || {
        dom.descendants(id)
            .filter_map(|node| dom.element(node))
            .any(|el| matches!(el.name(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "img"))
    };
    marked
        && dom
            .text_content(id)
            .split_whitespace()
            .nth(PAGE_NAME_MAX_WORDS)
            .is_none()
        && !holds_a_title_or_picture()
}

fn has_role(el: &Element, role: &str) -> bool {
    el.attr("role").is_some_and(|value| value.trim() == role)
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
            .filter(|_| !is_ignored(dom, node))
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

pub(super) fn the_column_with_words(dom: &Dom, rows: &[Vec<NodeId>]) -> Option<usize> {
    let has_words = |cell: NodeId| {
        let text = dom.text_content(cell);
        text.contains(|ch: char| ch.is_alphabetic() || ch.is_ascii_digit())
            || dom.elements_named(cell, "img").next().is_some()
    };
    let mut columns = rows
        .iter()
        .flat_map(|cells| (0..cells.len()).filter(|&at| has_words(cells[at])));
    let first = columns.next()?;
    columns.all(|column| column == first).then_some(first)
}

pub(super) struct Cell {
    pub(super) text: String,
    pub(super) across: usize,
    pub(super) down: usize,
}

pub(super) fn grid_of(rows: &[Vec<Cell>]) -> Option<Vec<Vec<String>>> {
    let cells: usize = rows.iter().map(Vec::len).sum();
    let most = SMALL_GRID.max(cells * MAX_GRID_TO_CELLS);
    let mut grid: Vec<Vec<String>> = Vec::with_capacity(rows.len());
    let mut covered: Vec<usize> = Vec::new();
    for row in rows {
        let mut line: Vec<String> = Vec::new();
        for cell in row {
            while let Some(rows) = covered.get_mut(line.len()).filter(|rows| **rows > 0) {
                *rows -= 1;
                line.push(String::new());
            }
            let start = line.len();
            line.push(cell.text.clone());
            line.resize(start + cell.across, String::new());
            covered.resize(covered.len().max(line.len()), 0);
            covered[start..line.len()].fill(cell.down - 1);
            if covered.len() * rows.len() > most {
                return None;
            }
        }
        for rows in &mut covered[line.len()..] {
            *rows = rows.saturating_sub(1);
        }
        grid.push(line);
    }
    grid.retain(|line| line.iter().any(|text| !text.is_empty()));
    for line in &mut grid {
        line.resize(covered.len(), String::new());
    }
    let is_used: Vec<bool> = (0..covered.len())
        .map(|column| grid.iter().any(|line| !line[column].is_empty()))
        .collect();
    for line in &mut grid {
        let mut is_used = is_used.iter();
        line.retain(|_| is_used.next() == Some(&true));
    }
    Some(grid)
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
    let mut run: Vec<(i32, String)> = Vec::new();
    for block in blocks {
        match block {
            Block::Code {
                text,
                margin: Some(margin),
                ..
            } => run.push((margin, text)),
            other => {
                push_listings(&mut run, &mut out);
                out.push(other);
            }
        }
    }
    push_listings(&mut run, &mut out);
    out
}

fn push_listings(run: &mut Vec<(i32, String)>, out: &mut Vec<Block>) {
    let mut lines: Vec<(i32, String)> = Vec::new();
    for (margin, text) in run.drain(..) {
        if text.contains('\n') {
            push_listing(&set_in(&lines), out);
            lines.clear();
            push_listing(&text, out);
        } else {
            lines.push((margin, text));
        }
    }
    push_listing(&set_in(&lines), out);
}

fn set_in(lines: &[(i32, String)]) -> String {
    let margins = || {
        let filled = lines.iter().filter(|(_, text)| !text.is_empty());
        filled.map(|&(margin, _)| margin)
    };
    let least = margins().min().unwrap_or_default();
    let step = margins()
        .map(|margin| margin.saturating_sub(least))
        .filter(|&step| step >= CHARACTER)
        .min()
        .unwrap_or(CHARACTER);
    let level = (f64::from(step) / f64::from(CHARACTER)).round() as usize;
    let indent = |margin: i32| {
        let levels = f64::from(margin.saturating_sub(least)) / f64::from(step);
        (levels.round() as usize)
            .saturating_mul(level)
            .min(MAX_INDENT)
    };
    let lines = lines
        .iter()
        .map(|(margin, text)| " ".repeat(indent(*margin)) + text);
    lines.collect::<Vec<_>>().join("\n")
}

pub(super) fn push_listing(text: &str, out: &mut Vec<Block>) {
    let text = tidy_code(text);
    if !text.is_empty() {
        out.push(Block::Code {
            language: None,
            text,
            margin: Some(0),
        });
    }
}
