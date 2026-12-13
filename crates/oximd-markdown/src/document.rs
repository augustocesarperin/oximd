use oximd_core::fence_enclosing;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: usize,
        text: String,
    },
    Paragraph(String),
    Code {
        language: Option<String>,
        text: String,
        margin: Option<i32>,
    },
    List {
        ordered: bool,
        start: u64,
        items: Vec<Vec<Block>>,
    },
    Quote(Vec<Block>),
    Table(Vec<Vec<String>>),
    Term(String),
    Detail(Vec<Block>),
    Note {
        label: usize,
        text: String,
    },
    Rule,
}

pub fn render_blocks(blocks: &[Block]) -> String {
    let mut out = String::new();
    append_blocks(&mut out, blocks, false);
    out
}

pub fn append_blocks(out: &mut String, blocks: &[Block], compact: bool) {
    let mut previous: Option<&Block> = None;
    let mut defining = false;
    for block in blocks {
        let hung = defining
            && matches!(block, Block::Detail(inner) if matches!(inner.as_slice(), [Block::Paragraph(_)]));
        let text = match block {
            Block::Detail(inner) if hung => hang(&render_blocks(inner), ": "),
            _ => render_block(block),
        };
        if text.is_empty() {
            continue;
        }
        if !out.is_empty() {
            let tight = hung || previous.is_some_and(|prev| snug(prev, block, compact));
            out.push_str(if tight { "\n" } else { "\n\n" });
        }
        out.push_str(&text);
        defining = hung || matches!(block, Block::Term(_));
        previous = Some(block);
    }
}

fn snug(previous: &Block, next: &Block, compact: bool) -> bool {
    if compact
        && !matches!(next, Block::Heading { .. })
        && (matches!(previous, Block::Heading { .. } | Block::Code { .. })
            || matches!(next, Block::Code { .. }))
    {
        return true;
    }
    matches!(
        (previous, next),
        (Block::Term(_), Block::Term(_))
            | (Block::Note { .. }, Block::Note { .. })
            | (Block::Paragraph(_), Block::List { ordered: false, .. })
            | (Block::Paragraph(_), Block::List { start: 1, .. })
    )
}

fn render_block(block: &Block) -> String {
    match block {
        Block::Heading { level, text } => format!("{} {text}", "#".repeat((*level).clamp(1, 6))),
        Block::Paragraph(text) | Block::Term(text) => text.clone(),
        Block::Code { language, text, .. } => fence(language.as_deref(), text),
        Block::List {
            ordered,
            start,
            items,
        } => render_list(*ordered, *start, items),
        Block::Quote(blocks) => render_blocks(blocks)
            .lines()
            .map(|line| {
                if line.is_empty() {
                    ">".to_string()
                } else {
                    format!("> {line}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Block::Table(rows) => render_table(rows),
        Block::Detail(blocks) => render_blocks(blocks),
        Block::Note { label, text } => format!("[^{label}]: {text}"),
        Block::Rule => "---".to_string(),
    }
}

fn fence(language: Option<&str>, text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let fence = fence_enclosing(text.lines());
    format!("{fence}{}\n{text}\n{fence}", language.unwrap_or_default())
}

fn render_list(ordered: bool, start: u64, items: &[Vec<Block>]) -> String {
    let mut out = String::new();
    let mut loose = false;
    for (index, item) in items.iter().enumerate() {
        let body = render_blocks(item);
        if body.is_empty() {
            continue;
        }
        let marker = if ordered {
            format!("{}. ", start.saturating_add(index as u64))
        } else {
            "- ".to_string()
        };
        let roomy = body.contains("\n\n");
        if !out.is_empty() {
            out.push_str(if loose || roomy { "\n\n" } else { "\n" });
        }
        out.push_str(&hang(&body, &marker));
        loose = roomy;
    }
    out
}

fn hang(body: &str, marker: &str) -> String {
    let indent = " ".repeat(marker.len());
    body.lines()
        .enumerate()
        .map(|(index, line)| match (index, line.is_empty()) {
            (0, _) => format!("{marker}{line}"),
            (_, true) => String::new(),
            _ => format!("{indent}{line}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn render_table(rows: &[Vec<String>]) -> String {
    let mut lines = Vec::with_capacity(rows.len() + 1);
    for (index, row) in rows.iter().enumerate() {
        lines.push(table_line(row.iter().map(String::as_str)));
        if index == 0 {
            lines.push(table_line(row.iter().map(|_| "---")));
        }
    }
    lines.join("\n")
}

fn table_line<'a>(cells: impl Iterator<Item = &'a str>) -> String {
    let mut line = String::from("|");
    for cell in cells {
        line.push(' ');
        if !cell.is_empty() {
            for ch in cell.chars() {
                if ch == '|' {
                    line.push('\\');
                }
                line.push(ch);
            }
            line.push(' ');
        }
        line.push('|');
    }
    line
}
