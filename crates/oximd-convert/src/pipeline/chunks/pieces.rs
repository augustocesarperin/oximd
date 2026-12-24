use std::ops::Add;

use oximd_core::{BlockKind, MathKind, StructuredBlockOut, fence_enclosing, writes_without_spaces};
use oximd_markdown::render_markdown_table;

const LETTERS_PER_TOKEN: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct TextSize {
    words: usize,
    letters: usize,
}

impl TextSize {
    pub(super) fn of(text: &str) -> Self {
        let mut size = Self::default();
        let mut in_word = false;
        for ch in text.chars() {
            let visible = !ch.is_whitespace();
            size.words += usize::from(visible && !in_word);
            size.letters += match visible {
                true if writes_without_spaces(ch) => LETTERS_PER_TOKEN,
                true => 1,
                false => 0,
            };
            in_word = visible;
        }
        size
    }

    pub(super) fn tokens(self) -> usize {
        self.words.max(self.letters.div_ceil(LETTERS_PER_TOKEN))
    }
}

impl Add for TextSize {
    type Output = Self;

    fn add(self, next: Self) -> Self {
        Self {
            words: self.words + next.words,
            letters: self.letters + next.letters,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct TokenBudget(usize);

impl TokenBudget {
    pub(super) fn new(max_tokens: usize) -> Self {
        Self(if max_tokens == 0 {
            usize::MAX
        } else {
            max_tokens
        })
    }

    pub(super) fn admits(self, size: TextSize) -> bool {
        size.tokens() <= self.0
    }

    fn left_after(self, text: &str) -> Self {
        Self(self.0.saturating_sub(TextSize::of(text).tokens()))
    }
}

pub(super) fn text_pieces(block: &StructuredBlockOut, budget: TokenBudget) -> Vec<String> {
    let text = text_with_formulas(block);
    let fits = budget.admits(TextSize::of(&text));
    match block.kind {
        BlockKind::Code => code_pieces(&text, budget),
        BlockKind::Heading => {
            let level = block.heading_level.or(block.section_level).unwrap_or(2);
            vec![format!("{} {text}", "#".repeat(level.clamp(1, 6)))]
        }
        BlockKind::Caption if fits => vec![format!("*{}*", text.trim_matches('*').trim())],
        _ if fits => vec![text],
        BlockKind::List => trimmed(pack(text.split_inclusive('\n'), budget)),
        _ => trimmed(pack(
            sentences(&text).flat_map(|sentence| {
                let whole = budget.admits(TextSize::of(sentence));
                sentence.split_inclusive(move |ch: char| !whole && ch.is_whitespace())
            }),
            budget,
        )),
    }
}

pub(super) fn table_pieces(grid: &[Vec<String>], budget: TokenBudget) -> Vec<String> {
    let mut lines = render_markdown_table(grid);
    lines.retain(|line| !line.is_empty());
    let table = lines.join("\n");
    if lines.is_empty() {
        return Vec::new();
    }
    if lines.len() < 3 || budget.admits(TextSize::of(&table)) {
        return vec![table];
    }
    let header = lines[..2].join("\n");
    let rows: Vec<String> = lines[2..].iter().map(|row| format!("\n{row}")).collect();
    let room = budget.left_after(&header);
    pack(rows.iter().map(String::as_str), room)
        .into_iter()
        .map(|rows| format!("{header}{rows}"))
        .collect()
}

fn code_pieces(code: &str, budget: TokenBudget) -> Vec<String> {
    let fence = fence_enclosing(code.lines());
    let room = budget.left_after(&format!("{fence} {fence}"));
    pack(code.split_inclusive('\n'), room)
        .into_iter()
        .map(|part| format!("{fence}\n{}\n{fence}", part.trim_matches(['\r', '\n'])))
        .collect()
}

fn trimmed(parts: Vec<String>) -> Vec<String> {
    parts
        .iter()
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect()
}

fn pack<'a>(units: impl IntoIterator<Item = &'a str>, budget: TokenBudget) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut size = TextSize::default();
    for unit in units {
        let unit_size = TextSize::of(unit);
        match parts.last_mut() {
            Some(part) if budget.admits(size + unit_size) => {
                part.push_str(unit);
                size = size + unit_size;
            }
            _ => {
                parts.push(unit.to_owned());
                size = unit_size;
            }
        }
    }
    parts
}

fn sentences(text: &str) -> impl Iterator<Item = &str> {
    let mut after_a_stop = false;
    text.split_inclusive(move |ch: char| {
        let ends = matches!(ch, '。' | '！' | '？' | '；') || (after_a_stop && ch.is_whitespace());
        after_a_stop = matches!(ch, '.' | '!' | '?' | ';' | ':');
        ends
    })
}

fn text_with_formulas(block: &StructuredBlockOut) -> String {
    let text = match block.kind {
        BlockKind::Code => block.text.trim_end().trim_start_matches(['\r', '\n']),
        _ => block.text.trim(),
    };
    let lines = block.lines.iter().map(|line| line.text.as_str());
    let may_hold_formulas = match block.kind {
        BlockKind::Math => true,
        BlockKind::Paragraph | BlockKind::List => text.contains('⁄'),
        _ => false,
    };
    if !may_hold_formulas || !block.text.lines().eq(lines) {
        return text.to_owned();
    }
    let lines: Vec<String> = block
        .lines
        .iter()
        .map(|line| {
            let tex = line.math_tex.as_deref().map(str::trim).unwrap_or_default();
            match line.math_kind {
                Some(MathKind::Display) if !tex.is_empty() && !tex.starts_with('$') => {
                    format!("$${tex}$$")
                }
                Some(MathKind::Inline) if line.text.contains('⁄') && tex.contains("\\frac{") => {
                    tex.to_owned()
                }
                _ => line.text.clone(),
            }
        })
        .collect();
    lines.join("\n")
}
