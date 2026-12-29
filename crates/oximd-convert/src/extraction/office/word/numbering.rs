use std::collections::{HashMap, HashSet};

use oximd_pdf::symbol_font_char;

use super::styles::is_on;
use crate::extraction::office::counting::written;
use crate::extraction::office::flow::{Label, LabelKind};
use crate::extraction::office::xml::{Element, Tree};

const LEVELS: usize = 9;

#[derive(Clone, Debug)]
struct Level {
    start: u64,
    format: String,
    pattern: String,
    text: String,
    font: Option<String>,
    is_legal: bool,
    restarts_after: Option<usize>,
    style: Option<String>,
    left: Option<i32>,
}

impl Level {
    fn read(node: Element<'_>) -> Self {
        let value = |name: &str| node.child(name).and_then(|node| node.attr("w:val"));
        let format = node.child("w:numFmt");
        Self {
            start: value("w:start")
                .and_then(|start| start.parse().ok())
                .unwrap_or(1),
            format: value("w:numFmt").unwrap_or("decimal").to_owned(),
            pattern: format
                .and_then(|format| format.attr("w:format"))
                .unwrap_or_default()
                .to_owned(),
            text: value("w:lvlText").unwrap_or_default().to_owned(),
            font: node
                .down(&["w:rPr", "w:rFonts"])
                .and_then(|fonts| fonts.attr("w:ascii").or_else(|| fonts.attr("w:hAnsi")))
                .map(str::to_owned),
            is_legal: node.child("w:isLgl").is_some_and(is_on),
            restarts_after: value("w:lvlRestart").and_then(|level| level.parse().ok()),
            style: value("w:pStyle").map(str::to_owned),
            left: node
                .down(&["w:pPr", "w:ind"])
                .and_then(|indent| indent.attr("w:left").or_else(|| indent.attr("w:start")))
                .and_then(|left| left.parse().ok()),
        }
    }

    fn kind(&self, at: usize, count: u64) -> LabelKind {
        if self.format == "bullet" {
            return LabelKind::Bullet;
        }
        let own = format!("%{}", at + 1);
        let rest = self.text.strip_prefix(&own);
        if self.format == "decimal" && matches!(rest, Some("" | "." | ")")) {
            return LabelKind::Number(count);
        }
        let letters = self.text.chars().filter(|ch| ch.is_alphabetic()).count();
        let numbers = self.text.matches('%').count();
        if letters > 1 || numbers > 1 || !self.text.contains(&own) {
            LabelKind::Address
        } else {
            LabelKind::Letter
        }
    }

    fn label(&self, number: impl Fn(usize) -> String) -> String {
        if self.format == "bullet" {
            return self.bullet().map_or_else(String::new, String::from);
        }
        let mut text = String::new();
        let mut chars = self.text.chars().peekable();
        while let Some(ch) = chars.next() {
            let level = (ch == '%')
                .then(|| chars.next_if(|digit| ('1'..='9').contains(digit)))
                .flatten()
                .and_then(|digit| digit.to_digit(10));
            match level {
                Some(level) => text.push_str(&number(level as usize - 1)),
                None => text.push(ch),
            }
        }
        text.trim().to_owned()
    }

    fn bullet(&self) -> Option<char> {
        let sign = self.text.trim().chars().next()?;
        let font = self.font.as_deref().unwrap_or("Symbol");
        symbol_font_char(font, u32::from(sign)).or(Some(sign))
    }
}

#[derive(Default)]
struct List {
    kind: String,
    levels: Vec<Option<Level>>,
    starts_again: Vec<(usize, u64)>,
}

#[derive(Default)]
pub(super) struct Numbering {
    lists: HashMap<String, List>,
    counts: HashMap<String, [Option<u64>; LEVELS]>,
    begun: HashSet<String>,
}

impl Numbering {
    pub(super) fn read(tree: &Tree) -> Self {
        let root = tree.root();
        let mut kinds: HashMap<&str, Element<'_>> = HashMap::new();
        let mut of_style: HashMap<&str, &str> = HashMap::new();
        for node in root.all("w:abstractNum") {
            let Some(id) = node.attr("w:abstractNumId") else {
                continue;
            };
            kinds.insert(id, node);
            if let Some(style) = node
                .child("w:styleLink")
                .and_then(|link| link.attr("w:val"))
            {
                of_style.insert(style, id);
            }
        }
        let mut lists = HashMap::new();
        for node in root.all("w:num") {
            let kind = node
                .child("w:abstractNumId")
                .and_then(|kind| kind.attr("w:val"));
            let (Some(id), Some(mut kind)) = (node.attr("w:numId"), kind) else {
                continue;
            };
            if let Some(linked) = kinds
                .get(kind)
                .and_then(|kind| kind.child("w:numStyleLink")?.attr("w:val"))
                .and_then(|style| of_style.get(style))
            {
                kind = linked;
            }
            let mut list = List {
                kind: kind.to_owned(),
                levels: vec![None; LEVELS],
                starts_again: Vec::new(),
            };
            if let Some(kind) = kinds.get(kind) {
                kind.all("w:lvl").for_each(|level| list.set(level));
            }
            for node in node.all("w:lvlOverride") {
                if let Some(level) = node.child("w:lvl") {
                    list.set(level);
                }
                let start = node
                    .child("w:startOverride")
                    .and_then(|start| start.attr("w:val"));
                if let (Some(level), Some(start)) = (level_of(node), start) {
                    list.starts_again.push((level, start.parse().unwrap_or(1)));
                }
            }
            lists.insert(id.to_owned(), list);
        }
        Self {
            lists,
            ..Self::default()
        }
    }

    pub(super) fn level_of_style(&self, list: &str, style: &str) -> Option<usize> {
        let levels = &self.lists.get(list)?.levels;
        levels.iter().position(|level| {
            level
                .as_ref()
                .is_some_and(|level| level.style.as_deref() == Some(style))
        })
    }

    pub(super) fn left_of(&self, list: &str, level: usize) -> Option<i32> {
        self.lists.get(list)?.levels.get(level)?.as_ref()?.left
    }

    pub(super) fn next(&mut self, id: &str, at: usize) -> Option<Label> {
        let list = self.lists.get(id)?;
        let level = list.levels.get(at)?.as_ref()?;
        let counts = self.counts.entry(list.kind.clone()).or_default();
        if !list.starts_again.is_empty() && self.begun.insert(id.to_owned()) {
            for &(level, _) in &list.starts_again {
                counts[level] = None;
            }
        }
        let start = |at: usize| {
            let again = list.starts_again.iter().find(|&&(level, _)| level == at);
            let usual = list.levels[at].as_ref().map_or(1, |level| level.start);
            again.map_or(usual, |&(_, start)| start)
        };
        counts[at] = Some(counts[at].map_or_else(|| start(at), |count| count.saturating_add(1)));
        for (deeper, count) in counts.iter_mut().enumerate().skip(at + 1) {
            let restarts_after = list.levels[deeper]
                .as_ref()
                .and_then(|level| level.restarts_after)
                .unwrap_or(LEVELS);
            if at < restarts_after {
                *count = None;
            }
        }
        let number = |upper: usize| {
            let count = counts[upper].unwrap_or_else(|| start(upper));
            match list.levels[upper].as_ref().filter(|_| !level.is_legal) {
                Some(level) => written(count, &level.format, &level.pattern),
                None => count.to_string(),
            }
        };
        Some(Label {
            kind: level.kind(at, counts[at].unwrap_or(1)),
            text: level.label(number),
        })
    }
}

impl List {
    fn set(&mut self, node: Element<'_>) {
        if let Some(at) = level_of(node) {
            self.levels[at] = Some(Level::read(node));
        }
    }
}

fn level_of(node: Element<'_>) -> Option<usize> {
    let level: usize = node.attr("w:ilvl")?.parse().ok()?;
    (level < LEVELS).then_some(level)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(at: usize, format: &str, text: &str, more: &str) -> String {
        format!(
            "<w:lvl w:ilvl='{at}'><w:start w:val='1'/><w:numFmt w:val='{format}'/>{more}<w:lvlText w:val='{text}'/></w:lvl>"
        )
    }

    fn numbering(inner: &str) -> Numbering {
        let source = format!(
            "<w:numbering xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main'>{inner}</w:numbering>"
        );
        Numbering::read(&Tree::parse(source.as_bytes()).unwrap())
    }

    fn contract() -> Numbering {
        let levels = [
            level(0, "decimal", "%1.", ""),
            level(1, "decimal", "%1.%2.", ""),
            level(2, "lowerLetter", "(%3)", ""),
            level(3, "lowerRoman", "%4)", ""),
        ]
        .concat();
        numbering(&format!(
            "<w:abstractNum w:abstractNumId='5'>{levels}</w:abstractNum>
             <w:num w:numId='1'><w:abstractNumId w:val='5'/></w:num>
             <w:num w:numId='2'><w:abstractNumId w:val='5'/>
               <w:lvlOverride w:ilvl='0'><w:startOverride w:val='1'/></w:lvlOverride></w:num>"
        ))
    }

    fn label(kind: LabelKind, text: &str) -> Option<Label> {
        let text = text.to_owned();
        Some(Label { kind, text })
    }

    fn address(text: &str) -> Option<Label> {
        label(LabelKind::Address, text)
    }

    fn letter(text: &str) -> Option<Label> {
        label(LabelKind::Letter, text)
    }

    fn number(count: u64, text: &str) -> Option<Label> {
        label(LabelKind::Number(count), text)
    }

    #[test]
    fn the_levels_of_a_contract_count_as_word_shows_them() {
        let mut numbering = contract();
        assert_eq!(numbering.next("1", 0), number(1, "1."));
        assert_eq!(numbering.next("1", 1), address("1.1."));
        assert_eq!(numbering.next("1", 2), letter("(a)"));
        assert_eq!(numbering.next("1", 2), letter("(b)"));
        assert_eq!(numbering.next("1", 3), letter("i)"));
        assert_eq!(numbering.next("1", 1), address("1.2."));
        assert_eq!(numbering.next("1", 2), letter("(a)"));
        assert_eq!(numbering.next("1", 0), number(2, "2."));
        assert_eq!(numbering.next("1", 1), address("2.1."));
    }

    #[test]
    fn a_list_goes_on_where_its_kind_stopped_unless_told_to_start_again() {
        let mut numbering = contract();
        numbering.next("1", 0);
        numbering.next("1", 0);
        assert_eq!(numbering.next("2", 0), number(1, "1."));
        assert_eq!(numbering.next("2", 0), number(2, "2."));
        assert_eq!(numbering.next("9", 0), None);
    }

    #[test]
    fn a_level_that_never_restarts_keeps_counting() {
        let mut numbering = numbering(&format!(
            "<w:abstractNum w:abstractNumId='0'>{}{}</w:abstractNum>
             <w:num w:numId='1'><w:abstractNumId w:val='0'/></w:num>",
            level(0, "upperRoman", "Part %1", ""),
            level(1, "decimal", "Article %2", "<w:lvlRestart w:val='0'/>"),
        ));
        assert_eq!(numbering.next("1", 0), address("Part I"));
        assert_eq!(numbering.next("1", 1), address("Article 1"));
        assert_eq!(numbering.next("1", 0), address("Part II"));
        assert_eq!(numbering.next("1", 1), address("Article 2"));
    }

    #[test]
    fn legal_numbering_writes_the_upper_levels_in_digits() {
        let mut numbering = numbering(&format!(
            "<w:abstractNum w:abstractNumId='0'>{}{}</w:abstractNum>
             <w:num w:numId='1'><w:abstractNumId w:val='0'/></w:num>",
            level(0, "upperRoman", "%1.", ""),
            level(1, "decimal", "%1.%2", "<w:isLgl/>"),
        ));
        assert_eq!(numbering.next("1", 0), letter("I."));
        assert_eq!(numbering.next("1", 1), address("1.1"));
    }

    #[test]
    fn a_bullet_is_read_in_its_own_font() {
        let mut numbering = numbering(
            "<w:abstractNum w:abstractNumId='0'>
               <w:lvl w:ilvl='0'><w:numFmt w:val='bullet'/><w:lvlText w:val='&#xF0B7;'/>
                 <w:rPr><w:rFonts w:ascii='Symbol'/></w:rPr></w:lvl>
               <w:lvl w:ilvl='1'><w:numFmt w:val='bullet'/><w:lvlText w:val='&#xF0A8;'/>
                 <w:rPr><w:rFonts w:ascii='Wingdings'/></w:rPr></w:lvl>
             </w:abstractNum>
             <w:num w:numId='1'><w:abstractNumId w:val='0'/></w:num>",
        );
        assert_eq!(numbering.next("1", 0), label(LabelKind::Bullet, "•"));
        assert_eq!(numbering.next("1", 1), label(LabelKind::Bullet, "🞎"));
    }
}
