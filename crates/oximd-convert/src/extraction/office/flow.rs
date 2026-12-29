use std::collections::HashMap;

use oximd_markdown::Block;
use oximd_pdf::reads_as_a_sentence;

use super::listing::Listing;
use super::text::{Breaks, RichText};
use super::titles;
use crate::extraction::grid::{Cell, grid_of};
use crate::extraction::inline::{block_marker, code_span};

const LONGEST_TITLE: usize = 160;
const MOST_SENTENCES: f64 = 0.4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Role {
    #[default]
    Text,
    Title,
    Heading(usize),
    Contents,
    Quote,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LabelKind {
    Bullet,
    Number(u64),
    Letter,
    Address,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Label {
    pub(super) kind: LabelKind,
    pub(super) text: String,
}

#[derive(Default)]
pub(super) struct Paragraph {
    pub(super) role: Role,
    pub(super) style: Option<String>,
    pub(super) label: Option<Label>,
    pub(super) level: usize,
    pub(super) left: i32,
    pub(super) hanging: i32,
    pub(super) text: RichText,
    pub(super) is_set_as_code: bool,
    pub(super) is_bold: bool,
    pub(super) size: f32,
}

impl Paragraph {
    fn is_code(&self) -> bool {
        self.label.is_none()
            && self.role == Role::Text
            && self.text.is_text_only()
            && self.text.is_all(|look| look.code)
    }

    fn labelled(&self, breaks: Breaks) -> String {
        let text = self.text.markdown(breaks);
        match &self.label {
            Some(label) if label.kind == LabelKind::Bullet => with_sign(label, text),
            Some(label) if !label.text.is_empty() => format!("{} {text}", label.text),
            _ => text,
        }
    }

    fn take_typed_bullet(&mut self) {
        const TYPED: [char; 12] = [
            '-', '–', '•', '·', '▪', '●', '○', '◦', '‣', '⁃', '■', '\u{f0b7}',
        ];
        if self.label.is_some() || self.role != Role::Text {
            return;
        }
        let Some(sign) = self.text.take_first(|sign, next| {
            TYPED.contains(&sign) && (next == '\t' || next == ' ' && !matches!(sign, '-' | '–'))
        }) else {
            return;
        };
        self.label = Some(Label {
            kind: LabelKind::Bullet,
            text: sign.to_string(),
        });
        self.level = usize::try_from(self.left).unwrap_or(0);
    }

    fn first_line(&self) -> i32 {
        self.left.saturating_sub(self.hanging.max(0))
    }

    pub(super) fn is_a_title(&self) -> bool {
        matches!(self.role, Role::Title | Role::Heading(_)) && !self.text.is_blank()
    }

    fn reads_as_text(&self) -> bool {
        let text = self.text.plain();
        text.chars().count() > LONGEST_TITLE || reads_as_a_sentence(text.trim())
    }
}

/// A box to tick says something that a plain bullet does not.
fn with_sign(label: &Label, text: String) -> String {
    const BOXES_AND_TICKS: &str = "☐☑☒✓✔✕✖✗✘□❏❐❑❒◻🞎🞏🗸🗹🗷🗵🗶";
    if !label.text.is_empty() && BOXES_AND_TICKS.contains(&label.text) {
        format!("{} {text}", label.text)
    } else {
        text
    }
}

/// Numbers and dashes typed at the start of a line are already what Markdown makes of them.
fn with_plain_starts(text: &str) -> String {
    let lines = text.split('\n').map(|line| match block_marker(line) {
        Some(0) if !line.starts_with("- ") => format!("\\{line}"),
        _ => line.to_owned(),
    });
    lines.collect::<Vec<_>>().join("\n")
}

pub(super) enum Item {
    Paragraph(Paragraph),
    Block(Block),
}

struct OpenList {
    level: usize,
    left: i32,
    kind: LabelKind,
    start: u64,
    items: Vec<Vec<Block>>,
}

impl OpenList {
    fn takes(&self, label: &Label) -> bool {
        match (self.kind, label.kind) {
            (LabelKind::Number(_), LabelKind::Number(count)) => {
                self.start.checked_add(self.items.len() as u64) == Some(count)
            }
            (LabelKind::Bullet, LabelKind::Bullet) | (LabelKind::Letter, LabelKind::Letter) => true,
            _ => false,
        }
    }

    fn close(mut self, is_inner: bool) -> Vec<Block> {
        if self.kind == LabelKind::Letter && self.items.len() == 1 && !is_inner {
            return self.items.remove(0);
        }
        vec![Block::List {
            ordered: matches!(self.kind, LabelKind::Number(_)),
            start: self.start,
            items: self.items,
        }]
    }
}

#[derive(Default)]
struct Flow {
    out: Vec<Block>,
    lists: Vec<OpenList>,
    code: Listing,
    quote: Vec<Block>,
    notes: Vec<Block>,
    usual_left: i32,
}

pub(super) fn blocks_with_titles(mut items: Vec<Item>) -> Vec<Block> {
    demote_styles_that_set_text(&mut items);
    titles::find(&mut items);
    blocks_of(items)
}

pub(super) fn blocks_of(items: Vec<Item>) -> Vec<Block> {
    blocks_of_boxes(vec![items])
}

/// Text boxes follow one another like paragraphs, but a listing ends with its box, and a box that
/// holds one line of code is the label of a drawing.
pub(super) fn blocks_of_boxes(boxes: Vec<Vec<Item>>) -> Vec<Block> {
    let mut flow = Flow {
        usual_left: usual_left(boxes.iter().flatten()),
        ..Flow::default()
    };
    for items in boxes {
        let is_a_label = items.len() == 1;
        for item in items {
            match item {
                Item::Paragraph(paragraph) => flow.paragraph(paragraph),
                Item::Block(note @ Block::Note { .. }) => flow.notes.push(note),
                Item::Block(block) => {
                    flow.settle();
                    flow.out.push(block);
                }
            }
        }
        if let (Some(label), true) = (flow.code.only_line(), is_a_label) {
            flow.out.push(Block::Paragraph(code_span(label)));
            flow.code = Listing::default();
        }
        flow.close_code();
    }
    flow.settle();
    flow.out.append(&mut flow.notes);
    flow.out
}

fn usual_left<'i>(items: impl Iterator<Item = &'i Item>) -> i32 {
    let mut lefts: HashMap<i32, usize> = HashMap::new();
    let mut follows_a_list = false;
    for item in items {
        let Item::Paragraph(paragraph) = item else {
            follows_a_list = false;
            continue;
        };
        if paragraph.label.is_some() {
            follows_a_list = true;
        } else if !paragraph.text.is_blank() {
            if !follows_a_list && paragraph.role == Role::Text {
                *lefts.entry(paragraph.first_line()).or_default() += 1;
            }
            follows_a_list = false;
        }
    }
    let most = lefts
        .into_iter()
        .max_by_key(|&(left, count)| (count, -left));
    most.map_or(0, |(left, _)| left)
}

/// Contracts set whole clauses in heading styles to have them numbered.
fn demote_styles_that_set_text(items: &mut [Item]) {
    let mut tally: HashMap<(Option<String>, usize), (usize, usize)> = HashMap::new();
    for item in items.iter() {
        if let Item::Paragraph(paragraph) = item
            && let Role::Heading(level) = paragraph.role
            && !paragraph.text.is_blank()
            && !paragraph.text.plain().trim_end().ends_with(':')
        {
            let (all, sentences) = tally.entry((paragraph.style.clone(), level)).or_default();
            *all += 1;
            *sentences += usize::from(paragraph.reads_as_text());
        }
    }
    for item in items {
        if let Item::Paragraph(paragraph) = item
            && let Role::Heading(level) = paragraph.role
        {
            let set_so = tally.get(&(paragraph.style.clone(), level));
            let (all, sentences) = set_so.copied().unwrap_or_default();
            let sets_text = sentences as f64 > all as f64 * MOST_SENTENCES;
            if sets_text || paragraph.text.plain().chars().count() > LONGEST_TITLE {
                paragraph.role = Role::Text;
            }
        }
    }
}

impl Flow {
    fn paragraph(&mut self, mut paragraph: Paragraph) {
        if paragraph.text.is_blank() {
            if paragraph.is_set_as_code {
                self.code.add_blank_line();
            }
            return;
        }
        if paragraph.is_code() {
            self.close_lists(0);
            self.close_quote();
            let text = paragraph.text.plain();
            self.code
                .add_paragraph(&text, paragraph.left, paragraph.hanging);
            return;
        }
        self.close_code();
        paragraph.take_typed_bullet();
        if paragraph.role != Role::Quote {
            self.close_quote();
        }
        match paragraph.role {
            Role::Title => self.heading(1, paragraph),
            Role::Heading(level) => self.heading(level, paragraph),
            Role::Quote => {
                self.close_lists(0);
                let text = with_plain_starts(&paragraph.labelled(Breaks::Lines));
                self.quote.push(Block::Paragraph(text));
            }
            Role::Text | Role::Contents => self.text(paragraph),
        }
    }

    fn heading(&mut self, level: usize, mut paragraph: Paragraph) {
        self.settle();
        self.out.append(&mut self.notes);
        paragraph.text = paragraph.text.without_marks();
        let text = paragraph.labelled(Breaks::Spaces);
        self.out.push(Block::Heading { level, text });
    }

    fn text(&mut self, paragraph: Paragraph) {
        let text = Block::Paragraph(with_plain_starts(&paragraph.text.markdown(Breaks::Lines)));
        match &paragraph.label {
            None => self.unlabelled(paragraph.first_line(), text),
            Some(label) if label.kind == LabelKind::Address => {
                self.close_lists(0);
                let text = paragraph.labelled(Breaks::Lines);
                self.out.push(Block::Paragraph(text));
            }
            Some(label) => {
                let text = match label.kind {
                    LabelKind::Number(_) => text,
                    _ => Block::Paragraph(paragraph.labelled(Breaks::Lines)),
                };
                self.item(&paragraph, label, text);
            }
        }
    }

    fn unlabelled(&mut self, left: i32, text: Block) {
        let holds = |list: &OpenList| list.left > 0 && left >= list.left;
        let place = (left > self.usual_left)
            .then(|| self.lists.iter().rposition(holds))
            .flatten();
        match place {
            Some(place) => {
                self.close_lists(place + 1);
                self.last_item().push(text);
            }
            None => {
                self.close_lists(0);
                self.out.push(text);
            }
        }
    }

    fn item(&mut self, paragraph: &Paragraph, label: &Label, text: Block) {
        let deeper = |list: &OpenList| list.level > paragraph.level;
        let kept = self
            .lists
            .iter()
            .position(deeper)
            .unwrap_or(self.lists.len());
        self.close_lists(kept);
        let is_same_level = |list: &&mut OpenList| list.level == paragraph.level;
        if let Some(list) = self.lists.last_mut().filter(is_same_level) {
            if list.takes(label) {
                list.items.push(vec![text]);
                return;
            }
            self.close_lists(self.lists.len() - 1);
        }
        self.lists.push(OpenList {
            level: paragraph.level,
            left: paragraph.left,
            kind: label.kind,
            start: match label.kind {
                LabelKind::Number(count) => count,
                _ => 1,
            },
            items: vec![vec![text]],
        });
    }

    fn last_item(&mut self) -> &mut Vec<Block> {
        match self.lists.last_mut().and_then(|list| list.items.last_mut()) {
            Some(item) => item,
            None => &mut self.out,
        }
    }

    fn close_lists(&mut self, kept: usize) {
        while self.lists.len() > kept {
            if let Some(list) = self.lists.pop() {
                let blocks = list.close(!self.lists.is_empty());
                self.last_item().extend(blocks);
            }
        }
    }

    fn close_code(&mut self) {
        self.out.extend(std::mem::take(&mut self.code).block());
    }

    fn close_quote(&mut self) {
        if !self.quote.is_empty() {
            let quote = std::mem::take(&mut self.quote);
            self.out.push(Block::Quote(quote));
        }
    }

    fn settle(&mut self) {
        self.close_lists(0);
        self.close_code();
        self.close_quote();
    }
}

pub(super) fn table_items(rows: Vec<Vec<Cell>>) -> Vec<Item> {
    if let Some(grid) = grid_of(&rows).filter(|grid| grid.len() >= 2 && grid[0].len() >= 2) {
        return vec![Item::Block(Block::Table(grid))];
    }
    let texts = rows.into_iter().map(|row| {
        let texts = row.into_iter().map(|cell| cell.text);
        let texts = texts.filter(|text| !text.is_empty());
        texts.collect::<Vec<_>>().join(" ").replace("<br>", "\n")
    });
    let texts = texts.filter(|text| !text.is_empty());
    texts
        .map(|text| Item::Block(Block::Paragraph(text)))
        .collect()
}

pub(super) fn cell_text(items: Vec<Item>, is_head: bool) -> String {
    let parts = items.into_iter().map(|item| match item {
        Item::Paragraph(mut paragraph) => {
            if is_head {
                paragraph.text = paragraph.text.without_marks();
            }
            let text = paragraph.labelled(Breaks::Tags);
            match paragraph.label {
                Some(label) if label.kind == LabelKind::Bullet && !text.is_empty() => {
                    format!("- {text}")
                }
                _ => text,
            }
        }
        Item::Block(block) => one_line(&[block], "<br>"),
    });
    parts
        .filter(|text| !text.trim().is_empty())
        .collect::<Vec<_>>()
        .join("<br>")
}

pub(super) fn one_line(blocks: &[Block], between: &str) -> String {
    let parts = blocks.iter().map(|block| match block {
        Block::Code { text, .. } => {
            let lines = text.lines().filter(|line| !line.trim().is_empty());
            lines.map(code_span).collect::<Vec<_>>().join(between)
        }
        block => {
            let text = oximd_markdown::render_blocks(std::slice::from_ref(block));
            let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
            lines.collect::<Vec<_>>().join(between)
        }
    });
    parts
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(between)
}
