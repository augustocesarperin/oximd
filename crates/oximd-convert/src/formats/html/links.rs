use std::collections::VecDeque;

use super::*;

#[derive(Default)]
pub(crate) struct Links {
    pending: Vec<Pending>,
    ids: HashMap<String, VecDeque<Vec<String>>>,
}

enum Pending {
    Link { key: String, label: String },
    Reference { note: usize, printed: String },
}

impl Links {
    pub(super) fn heading(&mut self, dom: &Dom, id: NodeId, path: &str, text: &str) {
        let keys = std::iter::once(id)
            .chain(dom.elements_named(id, "a"))
            .filter_map(|node| dom.element(node)?.attr("id"))
            .map(|anchor| format!("{path}#{anchor}"))
            .collect();
        self.ids
            .entry(format!("{path}\0{text}"))
            .or_default()
            .push_back(keys);
    }

    pub(super) fn defer(&mut self, key: &str, label: String) -> String {
        let key = key.to_owned();
        self.settle_later(Pending::Link { key, label })
    }

    pub(super) fn defer_reference(&mut self, note: usize, printed: String) -> String {
        self.settle_later(Pending::Reference { note, printed })
    }

    /// Leaves a mark, made with the NUL that no HTML text can hold, for a link settled when the
    /// whole book is in order.
    fn settle_later(&mut self, pending: Pending) -> String {
        self.pending.push(pending);
        format!("\0{}\0", self.pending.len() - 1)
    }

    pub(crate) fn resolve(mut self, notes: &Notes, paths: &[String], chapters: &mut [Vec<Block>]) {
        if self.pending.is_empty() && notes.defined.is_empty() {
            return;
        }
        let mut settled: Vec<String> = self
            .pending
            .iter()
            .map(|pending| match pending {
                Pending::Reference { note, .. } if notes.defined.contains(note) => {
                    format!("[^{note}]")
                }
                Pending::Reference { printed, .. } => printed.clone(),
                Pending::Link { .. } => String::new(),
            })
            .collect();
        let mut targets = HashMap::new();
        let mut used = HashMap::new();
        for (path, chapter) in paths.iter().zip(chapters.iter()) {
            for block in chapter {
                let Block::Heading { text, .. } = block else {
                    continue;
                };
                let ids = self
                    .ids
                    .get_mut(&format!("{path}\0{text}"))
                    .and_then(VecDeque::pop_front);
                let Some(slug) = heading_slug(&filled(text, &settled), &mut used) else {
                    continue;
                };
                targets.entry(path.clone()).or_insert_with(|| slug.clone());
                for key in ids.into_iter().flatten() {
                    targets.entry(key).or_insert_with(|| slug.clone());
                }
            }
        }
        for (at, pending) in self.pending.into_iter().enumerate() {
            let Pending::Link { key, label } = pending else {
                continue;
            };
            let target = targets.get(&key).or_else(|| {
                let (path, fragment) = key.split_at(key.find('#').unwrap_or(key.len()));
                let stem = path.strip_suffix(".md")?;
                let mut matches = ["html", "xhtml", "htm"]
                    .into_iter()
                    .filter_map(|ext| targets.get(&format!("{stem}.{ext}{fragment}")));
                let found = matches.next()?;
                matches.next().is_none().then_some(found)
            });
            let label = filled(&label, &settled);
            settled[at] = match target {
                Some(slug) => format!("[{label}](#{slug})"),
                None => label,
            };
        }
        for chapter in chapters {
            resolve_blocks(chapter, &settled, notes);
        }
    }
}

fn heading_slug(text: &str, used: &mut HashMap<String, usize>) -> Option<String> {
    let text = text
        .strip_prefix('[')
        .and_then(|s| s.split_once("]("))
        .map_or(text, |(label, _)| label);
    let base: String = text
        .trim()
        .chars()
        .flat_map(char::to_lowercase)
        .filter_map(|ch| {
            if ch.is_whitespace() {
                Some('-')
            } else if ch.is_alphanumeric() || matches!(ch, '-' | '_') {
                Some(ch)
            } else {
                None
            }
        })
        .collect();
    if base.is_empty() {
        return None;
    }
    let mut suffix = used.get(&base).copied().unwrap_or(0);
    let mut candidate = base.clone();
    while used.contains_key(&candidate) {
        suffix += 1;
        candidate = format!("{base}-{suffix}");
    }
    used.insert(base, suffix);
    used.entry(candidate.clone()).or_default();
    Some(candidate)
}

fn filled(text: &str, settled: &[String]) -> String {
    let mut out = String::with_capacity(text.len());
    for (index, part) in text.split('\0').enumerate() {
        let replacement = if index % 2 == 1 {
            part.parse::<usize>().ok().and_then(|i| settled.get(i))
        } else {
            None
        };
        out.push_str(replacement.map_or(part, String::as_str));
    }
    out
}

fn resolve_blocks(blocks: &mut [Block], settled: &[String], notes: &Notes) {
    let resolve = |text: &mut String| {
        if text.contains('\0') {
            *text = filled(text, settled);
        }
    };
    for block in blocks {
        if let Block::Note { label, text } = block
            && !notes.marks.contains_key(label)
        {
            *block = Block::Paragraph(escape_line_starts(text));
        }
        match block {
            Block::Paragraph(text)
            | Block::Term(text)
            | Block::Note { text, .. }
            | Block::Heading { text, .. } => resolve(text),
            Block::Quote(children) | Block::Detail(children) => {
                resolve_blocks(children, settled, notes)
            }
            Block::List { items, .. } => items
                .iter_mut()
                .for_each(|item| resolve_blocks(item, settled, notes)),
            Block::Table(rows) => rows.iter_mut().flatten().for_each(resolve),
            Block::Code { .. } | Block::Rule => {}
        }
    }
}
