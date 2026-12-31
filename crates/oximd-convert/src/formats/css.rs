use std::collections::{HashMap, HashSet};

use oximd_pdf::is_monospace_font_name;

const MAX_NESTING: usize = 8;

#[derive(Clone, Default)]
pub(crate) struct Stylesheet {
    classes: HashMap<String, HashMap<String, Style>>,
    monospace_faces: HashSet<String>,
}

#[derive(Clone, Default)]
struct Style {
    mono: Option<bool>,
    size: Option<FontSize>,
    preserve: Option<bool>,
    margins: Margins,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FontSize {
    Zero,
    Sized,
    Relative,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct Margins {
    pub start: Option<f64>,
    pub end: Option<f64>,
    padding: Option<f64>,
    first_line: Option<f64>,
}

impl Margins {
    pub(crate) fn indent(&self) -> f64 {
        [self.start, self.padding, self.first_line]
            .into_iter()
            .flatten()
            .sum()
    }

    fn apply(&mut self, other: Self) {
        self.start = other.start.or(self.start);
        self.end = other.end.or(self.end);
        self.padding = other.padding.or(self.padding);
        self.first_line = other.first_line.or(self.first_line);
    }

    fn parse(declarations: &str) -> Self {
        let mut gaps = Self::default();
        for (name, value) in declarations.split(';').filter_map(|s| s.split_once(':')) {
            let value = value.trim().to_ascii_lowercase();
            let mut parts = value
                .trim_end_matches("!important")
                .split_ascii_whitespace();
            let Some(first) = parts.next() else { continue };
            let mut right_and_left = || {
                let right = parts.next().unwrap_or(first);
                (right, parts.nth(1).unwrap_or(right))
            };
            match name.trim().to_ascii_lowercase().as_str() {
                "margin-left" | "margin-inline-start" => gaps.start = Some(in_characters(first)),
                "margin-right" | "margin-inline-end" => gaps.end = Some(in_characters(first)),
                "margin-inline" => {
                    gaps.start = Some(in_characters(first));
                    gaps.end = Some(in_characters(parts.next().unwrap_or(first)));
                }
                "margin" => {
                    let (right, left) = right_and_left();
                    gaps.end = Some(in_characters(right));
                    gaps.start = Some(in_characters(left));
                }
                "padding-left" | "padding-inline-start" => {
                    gaps.padding = Some(in_characters(first));
                }
                "padding" => gaps.padding = Some(in_characters(right_and_left().1)),
                "text-indent" => gaps.first_line = Some(in_characters(first)),
                _ => {}
            }
        }
        gaps
    }
}

fn in_characters(value: &str) -> f64 {
    let unit = value
        .find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | '+' | '-'))
        .unwrap_or(value.len());
    let characters = match &value[unit..] {
        "em" | "rem" => 2.0,
        "ex" | "ch" | "%" => 1.0,
        "px" => 1.0 / 8.0,
        "pt" => 1.0 / 6.0,
        "in" => 12.0,
        "cm" => 12.0 / 2.54,
        "mm" => 12.0 / 25.4,
        _ => return 0.0,
    };
    value[..unit].parse::<f64>().map_or(0.0, |n| n * characters)
}

impl Stylesheet {
    pub(crate) fn parse<'a>(sources: impl IntoIterator<Item = &'a str>) -> Self {
        let mut sheet = Self::default();
        sheet.extend(sources);
        sheet
    }

    fn extend<'a>(&mut self, sources: impl IntoIterator<Item = &'a str>) {
        let sources: Vec<String> = sources.into_iter().map(strip_comments).collect();
        let mut rules = Vec::new();
        for source in &sources {
            collect_rules(source, 0, &mut rules);
        }
        for (prelude, block) in &rules {
            if prelude.eq_ignore_ascii_case("@font-face") {
                self.add_face(block);
            }
        }
        for (prelude, block) in &rules {
            if prelude.starts_with('@') {
                continue;
            }
            let monospace = self.font_of(block);
            let size = font_size_of(block);
            let preserve = preserves_space(block);
            let margins = Margins::parse(block);
            if monospace.is_none()
                && size.is_none()
                && preserve.is_none()
                && margins == Margins::default()
            {
                continue;
            }
            for (tag, class) in prelude.split(',').filter_map(subject_class) {
                let style = self
                    .classes
                    .entry(class.to_string())
                    .or_default()
                    .entry(tag.to_ascii_lowercase())
                    .or_default();
                style.mono = monospace.or(style.mono);
                style.size = size.or(style.size);
                style.preserve = preserve.or(style.preserve);
                style.margins.apply(margins);
            }
        }
    }

    fn property<T>(&self, tag: &str, class: &str, read: fn(&Style) -> Option<T>) -> Option<T> {
        let by_tag = self.classes.get(class)?;
        by_tag
            .get(tag)
            .and_then(read)
            .or_else(|| by_tag.get("").and_then(read))
    }

    pub(crate) fn class_size(&self, tag: &str, class: &str) -> Option<FontSize> {
        self.property(tag, class, |s| s.size)
    }

    pub(crate) fn class_font(&self, tag: &str, class: &str) -> Option<bool> {
        self.property(tag, class, |s| s.mono)
    }

    pub(crate) fn class_preserves_space(&self, tag: &str, class: &str) -> Option<bool> {
        self.property(tag, class, |s| s.preserve)
    }

    pub(crate) fn margins<'a>(
        &self,
        tag: &str,
        classes: impl Iterator<Item = &'a str>,
        style: Option<&str>,
    ) -> Margins {
        let mut margins = Margins::default();
        for rules in classes.filter_map(|class| self.classes.get(class)) {
            for rule in ["", tag].iter().filter_map(|&name| rules.get(name)) {
                margins.apply(rule.margins);
            }
        }
        if let Some(style) = style {
            margins.apply(Margins::parse(style));
        }
        margins
    }

    pub(crate) fn font_of(&self, declarations: &str) -> Option<bool> {
        let value = declarations.rsplit(';').find_map(|declaration| {
            let (property, value) = declaration.split_once(':')?;
            let property = property.trim().to_ascii_lowercase();
            (property == "font-family" || property == "font").then_some(value)
        })?;
        let families: Vec<String> = value
            .split(',')
            .map(|family| {
                family
                    .trim()
                    .trim_matches(['"', '\''])
                    .trim()
                    .to_ascii_lowercase()
            })
            .filter(|family| !family.is_empty())
            .collect();
        let unset = |family: &String| {
            matches!(family.as_str(), "inherit" | "initial" | "unset" | "revert")
                || family.starts_with("var(")
        };
        if families.is_empty() || families.iter().all(unset) {
            return None;
        }
        Some(
            families.iter().any(|family| {
                is_monospace_font_name(family) || self.monospace_faces.contains(family)
            }),
        )
    }

    fn add_face(&mut self, block: &str) {
        let mut family = None;
        let mut source = String::new();
        for declaration in block.split(';') {
            let Some((property, value)) = declaration.split_once(':') else {
                continue;
            };
            match property.trim().to_ascii_lowercase().as_str() {
                "font-family" => {
                    family = Some(
                        value
                            .trim()
                            .trim_matches(['"', '\''])
                            .trim()
                            .to_ascii_lowercase(),
                    )
                }
                "src" => source.push_str(value),
                _ => {}
            }
        }
        if let Some(family) = family.filter(|_| is_monospace_font_name(&source)) {
            self.monospace_faces.insert(family);
        }
    }
}

pub(crate) fn preserves_space(declarations: &str) -> Option<bool> {
    declarations.rsplit(';').find_map(|declaration| {
        let (key, value) = declaration.split_once(':')?;
        if !key.trim().eq_ignore_ascii_case("white-space") {
            return None;
        }
        match value
            .trim()
            .trim_end_matches("!important")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "pre" | "pre-wrap" | "break-spaces" => Some(true),
            "normal" | "nowrap" | "pre-line" => Some(false),
            _ => None,
        }
    })
}

pub(crate) fn font_size_of(declarations: &str) -> Option<FontSize> {
    let value = declarations.rsplit(';').find_map(|declaration| {
        let (property, value) = declaration.split_once(':')?;
        property
            .trim()
            .eq_ignore_ascii_case("font-size")
            .then_some(value)
    })?;
    let value = value.trim().to_ascii_lowercase();
    let value = value.trim_end_matches("!important").trim();
    if matches!(value, "" | "inherit" | "unset" | "revert" | "revert-layer") {
        return None;
    }
    if matches!(value, "smaller" | "larger") {
        return Some(FontSize::Relative);
    }
    let number_end = value
        .find(|ch: char| !(ch.is_ascii_digit() || matches!(ch, '.' | '+' | '-')))
        .unwrap_or(value.len());
    let Ok(number) = value[..number_end].parse::<f64>() else {
        return Some(FontSize::Sized);
    };
    Some(if number == 0.0 {
        FontSize::Zero
    } else if matches!(
        &value[number_end..],
        "em" | "%" | "ex" | "ch" | "cap" | "ic" | "lh"
    ) {
        FontSize::Relative
    } else {
        FontSize::Sized
    })
}

pub(super) fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = rest[start + 2..]
            .find("*/")
            .map_or("", |end| &rest[start + 2 + end + 2..]);
    }
    out.push_str(rest);
    out.replace("<!--", " ").replace("-->", " ")
}

fn collect_rules<'a>(css: &'a str, nesting: usize, rules: &mut Vec<(&'a str, &'a str)>) {
    let mut rest = css;
    while let Some(open) = rest.find('{') {
        let Some(close) = matching_brace(rest, open) else {
            break;
        };
        let prelude = rest[..open].rsplit([';', '}']).next().unwrap_or("").trim();
        let block = &rest[open + 1..close];
        let grouping = prelude.strip_prefix('@').is_some_and(|rule| {
            ["media", "supports", "layer", "container", "document"]
                .iter()
                .any(|name| rule.starts_with(name))
        });
        if grouping {
            if nesting < MAX_NESTING {
                collect_rules(block, nesting + 1, rules);
            }
        } else {
            rules.push((prelude, block));
        }
        rest = &rest[close + 1..];
    }
}

fn matching_brace(css: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, ch) in css[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

fn subject_class(selector: &str) -> Option<(&str, &str)> {
    let subject = selector
        .trim()
        .rsplit(|ch: char| ch.is_whitespace() || matches!(ch, '>' | '+' | '~'))
        .find(|part| !part.is_empty())?;
    let generated = subject.contains("::")
        || [
            ":before",
            ":after",
            ":first-letter",
            ":first-line",
            ":marker",
        ]
        .iter()
        .any(|pseudo| subject.contains(pseudo));
    if generated {
        return None;
    }
    let compound = subject.split([':', '[']).next()?;
    let mut classes = compound
        .split('.')
        .skip(1)
        .map(|class| class.split('#').next().unwrap_or(class));
    let class = classes.next().filter(|class| !class.is_empty())?;
    let tag = compound.split_once('.')?.0.split('#').next()?;
    classes
        .next()
        .is_none()
        .then_some((tag.trim_matches('*'), class))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_that_pick_a_monospace_face_are_known() {
        let sheet = Stylesheet::parse([r#"
            /* listings */
            p.programs { font-family: "CourierNew"; font-size: 0.8em }
            .pre { font-family: Courier New, monospace }
            div.box > span.literal { font: 0.9em/1.2 "Ubuntu Mono", monospace }
            .indent { font-family: Georgia, serif }
            p { font-family: "Courier New" }
            .code::before { font-family: monospace }
            .note.code { font-family: monospace }
            @media screen { .listing { font-family: Menlo } }
        "#]);
        assert_eq!(sheet.class_font("p", "programs"), Some(true));
        assert_eq!(sheet.class_font("div", "programs"), None);
        assert_eq!(sheet.class_font("p", "pre"), Some(true));
        assert_eq!(sheet.class_font("span", "literal"), Some(true));
        assert_eq!(sheet.class_font("p", "listing"), Some(true));
        assert_eq!(sheet.class_font("p", "indent"), Some(false));
        assert_eq!(sheet.class_font("p", "code"), None);
        assert_eq!(sheet.class_font("p", "note"), None);
    }

    #[test]
    fn an_embedded_face_is_judged_by_its_font_file() {
        let sheet = Stylesheet::parse([
            r#"@font-face { font-family: "Code"; src: url(../fonts/SourceCodePro-Regular.otf) }"#,
            ".sample { font-family: Code, serif }",
        ]);
        assert_eq!(sheet.class_font("p", "sample"), Some(true));
        assert_eq!(sheet.font_of("font-family: inherit"), None);
        assert_eq!(sheet.font_of("color: red; font-family: 'Code'"), Some(true));
    }
}
