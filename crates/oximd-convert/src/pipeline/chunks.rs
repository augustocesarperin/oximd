use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::LazyLock;

use oximd_core::{
    AuditSeverity, BlockKind, CHUNKS_SCHEMA_VERSION, ChunkDocumentOut, ChunkKind, ChunkOut,
    ChunkPageBox, StructuredBlockOut, StructuredDocumentOut, bbox_union,
};
use regex::Regex;

mod pieces;
#[cfg(test)]
mod tests;

use self::pieces::{TextSize, TokenBudget, table_pieces, text_pieces};

const OVER_BUDGET: &str = "chunk_over_budget";
const MIN_PROSE_CHUNK_TOKENS: usize = 100;
const MIN_CODE_CHUNK_TOKENS: usize = 48;
const CHUNK_SEPARATOR: &str = "\n\n";

struct Chunk {
    kind: ChunkKind,
    heading_path: Vec<String>,
    page_start: usize,
    page_end: usize,
    block_ids: Vec<String>,
    text: String,
    size: TextSize,
}

impl Chunk {
    fn of(block: &StructuredBlockOut, kind: ChunkKind, text: String) -> Self {
        let mut chunk = Self {
            kind,
            heading_path: block.section_path.clone().unwrap_or_default(),
            page_start: block.page,
            page_end: block.page,
            block_ids: vec![block.id.clone()],
            size: TextSize::of(&text),
            text,
        };
        for source in &block.continuation_sources {
            chunk.page_start = chunk.page_start.min(source.page);
            chunk.page_end = chunk.page_end.max(source.page);
            chunk.block_ids.push(source.block_id.clone());
        }
        chunk
    }

    fn absorb(&mut self, guest: Chunk, side: Side) {
        let host_ids = std::mem::take(&mut self.block_ids);
        let (first_ids, second_ids) = match side {
            Side::Before => {
                self.text = format!("{}{CHUNK_SEPARATOR}{}", guest.text, self.text);
                (guest.block_ids, host_ids)
            }
            Side::After => {
                self.text.push_str(CHUNK_SEPARATOR);
                self.text.push_str(&guest.text);
                (host_ids, guest.block_ids)
            }
        };
        if self.kind == ChunkKind::Caption {
            self.kind = guest.kind;
        }
        self.block_ids = first_ids;
        for id in second_ids {
            if !self.block_ids.contains(&id) {
                self.block_ids.push(id);
            }
        }
        self.page_start = self.page_start.min(guest.page_start);
        self.page_end = self.page_end.max(guest.page_end);
        self.size = self.size + guest.size;
    }
}

#[derive(Clone, Copy)]
enum Side {
    Before,
    After,
}

pub(in crate::pipeline) fn build_chunks(
    document: &StructuredDocumentOut,
    max_tokens: usize,
) -> ChunkDocumentOut {
    let budget = TokenBudget::new(max_tokens);
    let mut chunks = Vec::new();
    let mut run: Vec<Chunk> = Vec::new();
    let mut open_table: Option<OpenTable> = None;

    for block in document.pages.iter().flat_map(|page| &page.blocks) {
        if should_skip(block) {
            continue;
        }
        let table = block.table.as_ref().filter(|table| !table.grid.is_empty());
        if let Some(table) = table {
            chunks.extend(pack_run(std::mem::take(&mut run), budget));
            let grid = match open_table.take().and_then(|open| open.header_for(block)) {
                Some(header) => with_header(&table.grid, header),
                None => table.grid.clone(),
            };
            let pieces = table_pieces(&grid, budget).into_iter();
            chunks.extend(pieces.map(|text| Chunk::of(block, ChunkKind::Table, text)));
            open_table = OpenTable::after(block, grid);
            continue;
        }
        if block.kind != BlockKind::Footnote {
            open_table = None;
        }
        for text in text_pieces(block, budget) {
            let piece = Chunk::of(block, kind_of(block), text);
            if run.last().is_some_and(|last| !continues_run(last, &piece)) {
                chunks.extend(pack_run(std::mem::take(&mut run), budget));
            }
            run.push(piece);
        }
    }
    chunks.extend(pack_run(run, budget));

    chunks = merge_peers(carry_lone_headings(chunks, budget), budget);
    loop {
        let before = chunks.len();
        chunks = fold_small(chunks, budget, is_undersized_prose, |host| {
            host.kind == ChunkKind::SectionText
        });
        chunks = fold_small(chunks, budget, is_foldable_satellite, is_fold_host);
        if chunks.len() == before {
            break;
        }
    }
    ChunkDocumentOut {
        schema_version: CHUNKS_SCHEMA_VERSION.to_string(),
        page_count: document.metadata.page_count,
        chunks: with_sources(document, merge_peers(chunks, budget), budget),
    }
}

fn kind_of(block: &StructuredBlockOut) -> ChunkKind {
    match block.kind {
        BlockKind::Code => ChunkKind::Code,
        BlockKind::List => ChunkKind::List,
        BlockKind::Caption => ChunkKind::Caption,
        BlockKind::Footnote => ChunkKind::Footnote,
        _ => ChunkKind::SectionText,
    }
}

const CONTINUED_TABLE_MIN_OVERLAP: f64 = 0.8;

struct OpenTable {
    header: Vec<String>,
    page: usize,
    span: (f64, f64),
    figure_columns: Vec<bool>,
}

impl OpenTable {
    fn after(block: &StructuredBlockOut, mut grid: Vec<Vec<String>>) -> Option<Self> {
        let span = horizontal_span(block)?;
        if grid.is_empty() {
            return None;
        }
        let header = grid.remove(0);
        let figure_columns = (0..header.len())
            .map(|column| {
                let cells: Vec<&str> = grid
                    .iter()
                    .filter_map(|row| row.get(column).map(|cell| cell.trim()))
                    .filter(|cell| !cell.is_empty())
                    .collect();
                cells.iter().filter(|cell| holds_a_figure(cell)).count() * 2 > cells.len()
            })
            .collect();
        Some(Self {
            header,
            page: block.page,
            span,
            figure_columns,
        })
    }

    fn header_for(self, block: &StructuredBlockOut) -> Option<Vec<String>> {
        let first = block.table.as_ref()?.grid.first()?;
        let aligned = horizontal_span(block).is_some_and(|(left, right)| {
            let overlap = right.min(self.span.1) - left.max(self.span.0);
            let wider = (right - left).max(self.span.1 - self.span.0);
            wider > 0.0 && overlap >= wider * CONTINUED_TABLE_MIN_OVERLAP
        });
        let opens_a_new_table = self.figure_columns.contains(&true) && self.reads_as_header(first);
        (block.page == self.page + 1
            && first.len() == self.header.len()
            && aligned
            && !opens_a_new_table
            && self.reads_as_header(&self.header))
        .then_some(self.header)
    }

    fn reads_as_header(&self, row: &[String]) -> bool {
        row.iter()
            .zip(&self.figure_columns)
            .filter(|(_, figures)| **figures)
            .all(|(cell, _)| !holds_a_figure(cell))
    }
}

fn horizontal_span(block: &StructuredBlockOut) -> Option<(f64, f64)> {
    match block.bbox.as_deref()? {
        &[left, _, right, _] if right > left => Some((left, right)),
        _ => None,
    }
}

fn holds_a_figure(cell: &str) -> bool {
    cell.chars().any(|ch| ch.is_ascii_digit())
}

fn with_header(grid: &[Vec<String>], header: Vec<String>) -> Vec<Vec<String>> {
    let normalized = |row: &[String]| -> Vec<String> {
        row.iter()
            .map(|cell| cell.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect()
    };
    if grid
        .first()
        .is_some_and(|first| normalized(first) == normalized(&header))
    {
        return grid.to_vec();
    }
    std::iter::once(header)
        .chain(grid.iter().cloned())
        .collect()
}

fn continues_run(last: &Chunk, next: &Chunk) -> bool {
    last.kind == next.kind
        && last.heading_path == next.heading_path
        && next.page_start <= last.page_end + 1
}

fn pack_run(run: Vec<Chunk>, budget: TokenBudget) -> impl Iterator<Item = Chunk> {
    let mut groups: Vec<Vec<Chunk>> = Vec::new();
    for piece in run {
        match groups.last_mut() {
            Some(group) if budget.admits(size_of(group) + piece.size) => group.push(piece),
            _ => groups.push(vec![piece]),
        }
    }
    balance_last_group(&mut groups, budget);
    groups.into_iter().filter_map(|group| {
        group.into_iter().reduce(|mut chunk, piece| {
            chunk.absorb(piece, Side::After);
            chunk
        })
    })
}

fn balance_last_group(groups: &mut [Vec<Chunk>], budget: TokenBudget) {
    let [.., previous, last] = groups else {
        return;
    };
    while size_of(last).tokens() < MIN_PROSE_CHUNK_TOKENS && previous.len() > 1 {
        let (kept, moved) = previous.split_at(previous.len() - 1);
        let grown = size_of(moved) + size_of(last);
        if !budget.admits(grown) || size_of(kept).tokens() < grown.tokens() {
            break;
        }
        if let Some(piece) = previous.pop() {
            last.insert(0, piece);
        }
    }
}

fn size_of(group: &[Chunk]) -> TextSize {
    group
        .iter()
        .fold(TextSize::default(), |size, piece| size + piece.size)
}

fn should_skip(block: &StructuredBlockOut) -> bool {
    let has_table = block
        .table
        .as_ref()
        .is_some_and(|table| !table.grid.is_empty());
    let text = block.text.trim();
    block.kind == BlockKind::Furniture
        || (text.is_empty() && !has_table)
        || (block.kind != BlockKind::Code && reads_as_contents_entries(text))
}

const MIN_LEADER_DOTS: usize = 4;
const MIN_LEADER_DOTS_AFTER_A_NUMBER: usize = 6;
const MAX_WORDS_PER_CONTENTS_ENTRY: usize = 14;
const MIN_ENTRIES_RUN_TOGETHER: usize = 3;

static LEADER_TO_PAGE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)((?:[.\x{2026}][ \x{a0}]*){2,})(?:\d{1,4}|[ivxlc]{1,7})\b([ \x{a0}]*$)?")
        .expect("valid contents leader regex")
});

fn reads_as_contents_entries(text: &str) -> bool {
    let mut entries = 0;
    let mut ends_a_line = false;
    for found in LEADER_TO_PAGE_RE.captures_iter(text) {
        let leader = &found[1];
        let dots: usize = leader
            .chars()
            .map(|ch| match ch {
                '.' => 1,
                '\u{2026}' => 3,
                _ => 0,
            })
            .sum();
        let before = text[..found.get(1).map_or(0, |leader| leader.start())].trim_end();
        let needed = if before.ends_with(|ch: char| ch.is_ascii_digit()) {
            MIN_LEADER_DOTS_AFTER_A_NUMBER
        } else {
            MIN_LEADER_DOTS
        };
        if dots >= needed {
            entries += 1;
            ends_a_line |= found.get(2).is_some();
        }
    }
    let words = text
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .count();
    (ends_a_line || entries >= MIN_ENTRIES_RUN_TOGETHER)
        && words <= entries * MAX_WORDS_PER_CONTENTS_ENTRY
}

fn merge_peers(chunks: Vec<Chunk>, budget: TokenBudget) -> Vec<Chunk> {
    let mut merged: Vec<Chunk> = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        match merged.last_mut() {
            Some(previous)
                if previous.kind == chunk.kind
                    && previous.heading_path == chunk.heading_path
                    && previous.page_end + 1 >= chunk.page_start
                    && budget.admits(previous.size + chunk.size) =>
            {
                previous.absorb(chunk, Side::After);
            }
            _ => merged.push(chunk),
        }
    }
    merged
}

fn fold_small(
    chunks: Vec<Chunk>,
    budget: TokenBudget,
    is_small: fn(&Chunk) -> bool,
    is_host: fn(&Chunk) -> bool,
) -> Vec<Chunk> {
    let mut folded: Vec<Chunk> = Vec::with_capacity(chunks.len());
    let mut pending = chunks.into_iter().peekable();
    while let Some(chunk) = pending.next() {
        if !is_small(&chunk) {
            folded.push(chunk);
            continue;
        }
        if let Some(mut next) = pending
            .next_if(|next| is_host(next) && hosts(next, &chunk) && can_fold(&chunk, next, budget))
        {
            next.absorb(chunk, Side::Before);
            folded.push(next);
            continue;
        }
        match folded.last_mut() {
            Some(previous)
                if is_host(previous)
                    && hosts(previous, &chunk)
                    && can_fold(previous, &chunk, budget) =>
            {
                previous.absorb(chunk, Side::After);
            }
            _ => folded.push(chunk),
        }
    }
    folded
}

fn hosts(host: &Chunk, guest: &Chunk) -> bool {
    !(host.kind == ChunkKind::Code
        && matches!(guest.kind, ChunkKind::SectionText | ChunkKind::List))
}

fn carry_lone_headings(chunks: Vec<Chunk>, budget: TokenBudget) -> Vec<Chunk> {
    let mut carried: Vec<Chunk> = Vec::with_capacity(chunks.len());
    let mut pending: Option<Chunk> = None;
    for mut chunk in chunks {
        let lone = holds_only_headings(&chunk);
        if let Some(previous) = pending.take() {
            if chunk.kind != ChunkKind::Table
                && previous.page_end + 2 >= chunk.page_start
                && budget.admits(previous.size + chunk.size)
            {
                chunk.absorb(previous, Side::Before);
            } else {
                carried.push(previous);
            }
        }
        if lone {
            pending = Some(chunk);
        } else {
            carried.push(chunk);
        }
    }
    carried.extend(pending);
    carried
}

fn holds_only_headings(chunk: &Chunk) -> bool {
    chunk.kind == ChunkKind::SectionText
        && chunk.text.split(CHUNK_SEPARATOR).all(|part| {
            let title = part.trim_start_matches('#').trim();
            part.starts_with('#') && chunk.heading_path.iter().any(|heading| heading == title)
        })
}

fn can_fold(first: &Chunk, second: &Chunk, budget: TokenBudget) -> bool {
    first.page_end + 2 >= second.page_start
        && second.heading_path.starts_with(&first.heading_path)
        && budget.admits(first.size + second.size)
}

fn is_undersized_prose(chunk: &Chunk) -> bool {
    matches!(chunk.kind, ChunkKind::SectionText | ChunkKind::List)
        && chunk.size.tokens() < MIN_PROSE_CHUNK_TOKENS
}

fn is_foldable_satellite(chunk: &Chunk) -> bool {
    match chunk.kind {
        ChunkKind::Caption | ChunkKind::Footnote => true,
        ChunkKind::Code => chunk.size.tokens() < MIN_CODE_CHUNK_TOKENS,
        ChunkKind::SectionText | ChunkKind::List => is_undersized_prose(chunk),
        ChunkKind::Table => false,
    }
}

fn is_fold_host(chunk: &Chunk) -> bool {
    matches!(
        chunk.kind,
        ChunkKind::SectionText | ChunkKind::List | ChunkKind::Code | ChunkKind::Caption
    )
}

fn with_sources(
    document: &StructuredDocumentOut,
    chunks: Vec<Chunk>,
    budget: TokenBudget,
) -> Vec<ChunkOut> {
    let mut images: HashMap<&str, Vec<&str>> = HashMap::new();
    for image in document.pages.iter().flat_map(|page| &page.images) {
        if let Some(caption) = image.caption_id.as_deref() {
            images.entry(caption).or_default().push(&image.path);
        }
    }
    let blocks: HashMap<&str, &StructuredBlockOut> = document
        .pages
        .iter()
        .flat_map(|page| &page.blocks)
        .map(|block| (block.id.as_str(), block))
        .collect();
    chunks
        .into_iter()
        .enumerate()
        .map(|(index, chunk)| {
            let mut boxes = BTreeMap::new();
            let mut image_paths: Vec<String> = Vec::new();
            for id in chunk.block_ids.iter().map(String::as_str) {
                for path in images.get(id).into_iter().flatten() {
                    if !image_paths.iter().any(|known| known == path) {
                        image_paths.push((*path).to_owned());
                    }
                }
                if let Some(block) = blocks.get(id)
                    && let Some(&[x0, y0, x1, y1]) = block.bbox.as_deref()
                {
                    boxes
                        .entry(block.page)
                        .and_modify(|known| *known = bbox_union(*known, (x0, y0, x1, y1)))
                        .or_insert((x0, y0, x1, y1));
                }
            }
            let mut warnings = page_warnings(document, chunk.page_start, chunk.page_end);
            if !budget.admits(chunk.size) {
                warnings.push(OVER_BUDGET.to_owned());
            }
            ChunkOut {
                chunk_id: format!("chunk-{:04}", index + 1),
                kind: chunk.kind,
                heading_path: chunk.heading_path,
                page_start: chunk.page_start,
                page_end: chunk.page_end,
                token_estimate: chunk.size.tokens(),
                text: chunk.text,
                block_ids: chunk.block_ids,
                page_bboxes: boxes
                    .into_iter()
                    .map(|(page, bbox)| ChunkPageBox { page, bbox })
                    .collect(),
                image_paths,
                warnings,
            }
        })
        .collect()
}

fn page_warnings(document: &StructuredDocumentOut, first: usize, last: usize) -> Vec<String> {
    let pages = &document.metadata.audit.pages;
    let start = pages.partition_point(|page| page.page < first);
    let codes: BTreeSet<&str> = pages[start..]
        .iter()
        .take_while(|page| page.page <= last)
        .flat_map(|page| &page.warnings)
        .filter(|warning| warning.severity != AuditSeverity::Info)
        .map(|warning| warning.code.as_str())
        .collect();
    codes.into_iter().map(str::to_owned).collect()
}
