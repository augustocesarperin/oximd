use oximd_markdown::Block;

use super::flow::Item;

#[derive(Default)]
pub(super) struct Listing {
    lines: Vec<Line>,
    blank_lines: usize,
}

#[derive(Clone, Default)]
struct Line {
    left: i32,
    hanging: Option<i32>,
    text: String,
}

impl Listing {
    pub(super) fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub(super) fn add_blank_line(&mut self) {
        self.blank_lines += usize::from(!self.is_empty());
    }

    pub(super) fn add_paragraph(&mut self, text: &str, left: i32, hanging: i32) {
        let blank_lines = std::mem::take(&mut self.blank_lines);
        self.lines
            .extend(std::iter::repeat_n(Line::default(), blank_lines));
        self.lines
            .extend(text.lines().enumerate().map(|(at, line)| Line {
                left,
                hanging: (at == 0).then_some(hanging),
                text: line.trim_end().to_owned(),
            }));
    }

    pub(super) fn only_line(&self) -> Option<&str> {
        match self.lines.as_slice() {
            [line] => Some(line.text.trim()),
            _ => None,
        }
    }

    pub(super) fn block(self) -> Option<Block> {
        let text = self.finished();
        (!text.is_empty()).then_some(Block::Code {
            language: None,
            text,
            margin: None,
        })
    }

    fn finished(self) -> String {
        const TAB: &str = "    ";
        let tabs = self.tabs_before();
        let is_set_in = tabs.iter().any(|&tabs| tabs > 0);
        let lines = self.lines.into_iter().zip(tabs).map(|(line, tabs)| {
            if !is_set_in {
                return line.text;
            }
            let text = line.text.trim_start_matches('\t');
            let typed = line.text.len() - text.len();
            format!("{}{text}", TAB.repeat(tabs + typed))
        });
        lines.collect::<Vec<_>>().join("\n")
    }

    /// At the start of a line the tab key often moves its margin and writes no tab.
    fn tabs_before(&self) -> Vec<usize> {
        const TAB_STOP: i32 = 720;
        const SLACK: i32 = 20;
        const MOST_TABS: i32 = 15;
        let written = || self.lines.iter().filter(|line| !line.text.is_empty());
        let mut hangings = written().filter_map(|line| line.hanging);
        let first = hangings.next().unwrap_or_default();
        let is_the_same = hangings.all(|hanging| hanging == first);
        let of_the_style = if is_the_same { first } else { 0 };
        let start = |line: &Line| {
            let own = line.hanging.unwrap_or(of_the_style);
            line.left.saturating_sub(own.saturating_sub(of_the_style))
        };
        let least = written().map(start).min().unwrap_or_default();
        let tabs = |line: &Line| {
            let margin = start(line).saturating_sub(least);
            let tabs = margin.saturating_add(TAB_STOP / 2) / TAB_STOP;
            let is_whole = (margin - tabs * TAB_STOP).abs() <= tabs * SLACK;
            if is_whole { tabs.min(MOST_TABS) } else { 0 }
        };
        let tabs = self.lines.iter().map(|line| match line.text.as_str() {
            "" => 0,
            _ => tabs(line) as usize,
        });
        tabs.collect()
    }
}

/// Google Docs writes one sign before a block of code and another one behind it.
pub(super) fn gather_code_blocks(items: &mut Vec<Item>) {
    const BEGINS: char = '\u{ec03}';
    const ENDS: char = '\u{ec02}';
    let mut begun = None;
    for mut item in std::mem::take(items) {
        let sign = match &mut item {
            Item::Paragraph(paragraph) => paragraph.text.take_sign([BEGINS, ENDS]),
            Item::Block(_) => None,
        };
        if sign == Some(BEGINS) {
            begun = Some(items.len());
        } else if let (Some(first), Some(_)) = (begun, sign) {
            begun = None;
            let inside = items.split_off(first);
            items.extend(as_one_listing(inside));
        }
        items.push(item);
    }
}

fn as_one_listing(items: Vec<Item>) -> Vec<Item> {
    let mut listing = Listing::default();
    let mut others = Vec::new();
    for item in items {
        match item {
            Item::Paragraph(line) if line.text.is_blank() => listing.add_blank_line(),
            Item::Paragraph(line) => {
                listing.add_paragraph(&line.text.plain(), line.left, line.hanging);
            }
            Item::Block(_) => others.push(item),
        }
    }
    let listing = listing.block().map(Item::Block);
    listing.into_iter().chain(others).collect()
}
