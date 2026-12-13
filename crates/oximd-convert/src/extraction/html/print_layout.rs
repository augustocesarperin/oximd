use super::*;
use oximd_markdown::{HYPHENS, Vocabulary};

pub(crate) fn is_print_export(dom: &Dom) -> bool {
    let Some(head) = dom.elements_named(dom.document(), "head").next() else {
        return false;
    };
    dom.elements_named(head, "meta").any(|id| {
        let tag = dom.element(id).unwrap();
        tag.attr("name")
            .is_some_and(|name| name.eq_ignore_ascii_case("generator"))
            && tag
                .attr("content")
                .and_then(|s| s.split_ascii_whitespace().next())
                .is_some_and(|name| name.eq_ignore_ascii_case("pdftohtml"))
    })
}

struct Line<'a> {
    id: NodeId,
    class: Option<&'a str>,
    text: String,
    bold: bool,
}

impl<'a> Line<'a> {
    fn from_node(c: &Converter<'a, '_>, id: NodeId) -> Option<Self> {
        let p = c.dom.element(id)?;
        if p.name() != "p"
            || is_ignored(c.dom, id)
            || is_note(p)
            || p.attr("style").is_some()
            || c.is_zero_size(p, false)
            || c.font(p) == Some(true)
        {
            return None;
        }
        let mut text = String::new();
        let mut bold = false;
        let mut anchored = false;
        for node in c.dom.descendants(id) {
            match c.dom.data(node) {
                NodeData::Text(t) => text.push_str(t),
                NodeData::Element(el)
                    if el.name() == "a"
                        && el.attr("id").is_some()
                        && c.dom.children(node).is_empty() =>
                {
                    anchored = true
                }
                NodeData::Element(el)
                    if matches!(el.name(), "b" | "strong" | "em" | "i")
                        && !is_ignored(c.dom, node)
                        && !c.is_zero_size(el, false)
                        && c.font(el) != Some(true) =>
                {
                    bold |= matches!(el.name(), "b" | "strong");
                }
                _ => return None,
            }
        }
        if anchored && !bold {
            return None;
        }
        (!text.trim().is_empty()).then_some(Self {
            id,
            class: p.attr("class"),
            text,
            bold,
        })
    }

    fn continues(&self, next: &Line) -> bool {
        let text = &self.text;
        !self.bold
            && !next.bold
            && text.split_whitespace().nth(5).is_some()
            && text.ends_with(|c: char| c.is_alphabetic() || c == ',' || HYPHENS.contains(&c))
            && next.text.trim_start().starts_with(char::is_lowercase)
            && !text.contains(['│', '|', '='])
            && !next.text.contains(['│', '|', '='])
    }
}

pub(super) fn walk(c: &mut Converter<'_, '_>, nodes: &[NodeId]) {
    let rows: Vec<_> = nodes
        .iter()
        .enumerate()
        .filter_map(|(index, &id)| {
            let paragraph = |node: &NodeId| c.dom.element(*node).is_some_and(|el| el.name() == "p");
            if matches!(c.dom.data(id),NodeData::Text(t) if t.trim().is_empty())
                && nodes[..index].last().is_some_and(paragraph)
                && nodes.get(index + 1).is_some_and(paragraph)
            {
                return None;
            }
            Some(Line::from_node(c, id).unwrap_or(Line {
                id,
                class: None,
                text: String::new(),
                bold: false,
            }))
        })
        .collect();
    let headings = print_headings(c.dom, &rows, c.page.contents);
    let mut words = None;
    for group in
        rows.chunk_by(|a, b| !a.text.is_empty() && !b.text.is_empty() && a.class == b.class)
    {
        let mut i = 0;
        while i < group.len() {
            if let Some(&(level, count)) = headings.get(&group[i].id) {
                c.flush();
                let text = group[i..i + count]
                    .iter()
                    .map(|line| line.text.trim())
                    .collect::<Vec<_>>()
                    .join(" ");
                c.blocks.push(Block::Heading { level, text });
                i += count;
                continue;
            }
            if group[i].text.trim() == "1" {
                if let Some((used, code)) = listing(&group[i..]) {
                    c.flush();
                    c.blocks.push(code);
                    i += used;
                    continue;
                }
            }
            let start = i;
            while i + 1 < group.len() && group[i].continues(&group[i + 1]) {
                if i == start {
                    c.flush();
                    c.children(group[i].id);
                }
                let prev = &group[i].text;
                i += 1;
                let next = group[i].text.trim_start();
                if prev.ends_with(HYPHENS) && !oximd_markdown::hyphen_hangs_before(next) {
                    let vocab = words.get_or_insert_with(|| {
                        Vocabulary::of_lines(rows.iter().map(|r| r.text.as_str()))
                    });
                    if c.inline.text.ends_with(HYPHENS) && vocab.confirms_join(prev, next) {
                        c.inline.text.pop();
                    }
                } else {
                    c.inline.space();
                }
                c.children(group[i].id);
            }
            if start == i {
                c.walk(group[i].id);
            } else {
                c.flush();
            }
            i += 1;
        }
    }
}

fn print_headings(
    dom: &Dom,
    rows: &[Line],
    contents: &[ContentsTitle],
) -> HashMap<NodeId, (usize, usize)> {
    let mut by_fragment = HashMap::<_, HashMap<_, _>>::new();
    for entry in contents.iter().filter(|e| !e.fragment.is_empty()) {
        by_fragment
            .entry(entry.fragment.as_str())
            .or_default()
            .entry(text_key(&entry.text))
            .or_insert(entry.level);
    }
    let mut found = HashMap::new();
    if by_fragment.is_empty() {
        return found;
    }
    let mut active = HashMap::new();
    let mut previous = HashMap::new();
    let mut first = 0;
    let mut marker = None;
    for (i, row) in rows.iter().enumerate() {
        if let Some(anchor) = std::iter::once(row.id)
            .chain(dom.elements_named(row.id, "a"))
            .filter_map(|node| dom.element(node)?.attr("id"))
            .find(|id| by_fragment.contains_key(id))
        {
            previous = active;
            active = by_fragment.remove(anchor).unwrap_or_default();
            first = i;
        }
        if dom
            .elements_named(row.id, "a")
            .any(|n| dom.element(n).is_some_and(|e| e.attr("id").is_some()))
        {
            marker = Some(i);
        }
        if !row.bold {
            continue;
        };
        let mut key = String::new();
        for (offset, part) in rows[i..].iter().take(3).enumerate() {
            if !part.bold || part.class != row.class || part.text.is_empty() {
                break;
            }
            if offset > 0 {
                key.push(' ');
            }
            key.push_str(&text_key(&part.text));
            let level = active
                .remove(&key)
                .or_else(|| (i <= first + 1).then(|| previous.remove(&key)).flatten())
                .or_else(|| {
                    let index = marker.filter(|&m| m + 1 == i)?;
                    let marker_text = dom.text_content(rows[index].id);
                    let prefix = marker_text.split_whitespace().last()?;
                    if !prefix
                        .chars()
                        .all(|c| c.is_ascii_digit() || "IVXLCDM".contains(c))
                    {
                        return None;
                    }
                    active.remove(&format!("{} {key}", prefix.to_ascii_lowercase()))
                });
            if let Some(level) = level {
                found.insert(row.id, (level, offset + 1));
                break;
            }
        }
    }
    found
}

fn number(line: &Line) -> Option<usize> {
    let text = line.text.trim();
    if line.bold || !matches!(text.as_bytes().first(), Some(b'1'..=b'9')) {
        return None;
    }
    text.parse().ok()
}

fn listing(rows: &[Line]) -> Option<(usize, Block)> {
    let mut text = String::new();
    let mut highlighted = false;
    let mut pos = 0;
    let mut expected = 1;
    while number(rows.get(pos)?) == Some(expected) {
        pos += 1;
        if expected > 1 {
            text.push('\n');
        }
        expected += 1;
        let start = pos;
        while let Some(row) = rows.get(pos) {
            if number(row) == Some(expected) {
                if text.is_empty() {
                    return None;
                }
                break;
            }
            let part = row.text.trim();
            if part.starts_with(is_bullet_glyph) || part.contains('│') {
                return None;
            }
            if pos != start {
                text.push(' ');
            }
            highlighted |= row.bold;
            text.push_str(part);
            pos += 1;
            if part.ends_with(';') {
                if rows.get(pos).and_then(number) == Some(expected) {
                    break;
                }
                if !highlighted || pos != start + 1 {
                    return None;
                }
                let language = oximd_markdown::code_language_tag(&text);
                if expected == 2 && language.is_none() {
                    return None;
                }
                return Some((
                    pos,
                    Block::Code {
                        language: language.map(str::to_owned),
                        text,
                        margin: None,
                    },
                ));
            }
            if pos - start >= 3 && rows.get(pos).and_then(number) != Some(expected) {
                return None;
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_spine_file_can_have_several_titles_on_the_same_page() {
        let dom = dom::parse(
            r#"<head><meta name="generator" content="pdftohtml"></head><body><p><b>Setup</b></p><p><a id="p2"></a>Part II</p><p><b>Setup</b></p><p><b>Tables</b></p><p><b>Unlisted</b></p><p><a id="p3"></a><b>Next</b></p></body>"#,
            false,
        );
        let contents = [
            ("p2", 1, "II Setup"),
            ("p2", 2, "Tables"),
            ("p3", 1, "Next"),
        ]
        .map(|(id, level, title)| ContentsTitle {
            fragment: id.into(),
            level,
            text: title.into(),
        });
        let mut notes = Notes::default();
        let mut links = Links::default();
        let style = Stylesheet::parse([]);
        let blocks = convert(
            &dom,
            body(&dom),
            Page {
                contents: &contents,
                style: &style,
                code_styles: &CodeStyles::default(),
                path: "chapter.html",
                web_page: false,
                notes: &mut notes,
                links: &mut links,
                images: &mut |_, _| None,
            },
        );
        let headings: Vec<_> = blocks
            .iter()
            .filter_map(|b| {
                if let Block::Heading { level, text } = b {
                    Some((*level, text.as_str()))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(headings, [(1, "Setup"), (2, "Tables"), (1, "Next")]);
    }

    fn convert_sample(body: &str, print: bool) -> String {
        let meta = if print {
            r#"<meta name="generator" content="pdftohtml 0.36"/>"#
        } else {
            ""
        };
        oximd_markdown::render_blocks(&page_blocks(
            &format!("<head>{meta}</head><body>{body}</body>"),
            false,
            "page.html",
            false,
            &mut |_, _| None,
        ))
    }

    #[test]
    fn only_rejoin_print_lines_preserving_markup_and_paragraph_ends() {
        let body = "<p>We can record the complete response in this document.</p><p>We should send a copy of the com-</p><p>plete response <em>now</em>. </p><p>other text.</p>";
        assert_eq!(
            convert_sample(body, true),
            "We can record the complete response in this document.\n\nWe should send a copy of the complete response *now*.\n\nother text."
        );
        assert!(convert_sample(body, false).contains("com-\n\nplete"));
    }

    #[test]
    fn single_number_needs_independent_evidence_of_code() {
        let input = "<p>1</p><p><b>SELECT </b>count(*) <b>FROM</b> logs;</p><p>1</p><p><b>First</b> example;</p>";
        assert_eq!(
            convert_sample(input, true),
            "```sql\nSELECT count(*) FROM logs;\n```\n\n1\n\n**First** example;"
        );
    }

    #[test]
    fn consume_only_the_gutter_of_a_complete_listing() {
        let body = "<p>1</p><p><b>SELECT</b> count(*)</p><p>2</p><p><b>FROM</b> messages;</p><p>Next example.</p><p>1</p><p>2</p><p>42</p>";
        assert_eq!(
            convert_sample(body, true),
            "```sql\nSELECT count(*)\nFROM messages;\n```\n\nNext example.\n\n1\n\n2\n\n42"
        );
        assert!(convert_sample(body, false).starts_with("1\n\n**SELECT**"));
    }
}
