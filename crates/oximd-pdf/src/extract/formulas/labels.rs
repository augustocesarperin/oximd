use oximd_core::is_relation;

use super::compose::{compose, is_word_letter};
use super::scripts::is_script_of;
use super::stretched::{Brace, brace_of};
use super::structures::{cloned, extent, height, joined, joined_rows, remove, rows_of, wordy};
use super::*;

const LIMIT_WORDS: [&str; 10] = [
    "lim", "liminf", "limsup", "max", "min", "sup", "inf", "det", "gcd", "Pr",
];
const LABEL_MAX_RATIO: f64 = 0.85;
const LABEL_REACH_EM: f64 = 8.0;
const LABEL_MAX_GAP_EM: f64 = 1.2;
const LABEL_JOIN_GAP_EM: f64 = 0.4;
const LABEL_EDGE_GAP_EM: f64 = 0.15;
const INTEGRAL_SLANT_EM: f64 = 0.444;

#[derive(Clone, Copy, PartialEq)]
enum HostKind {
    Operator,
    Integral,
    LimitWord,
    Word,
    Letter,
    Relation,
    Arrow,
    Overbrace,
    Underbrace,
}

struct Host {
    members: Vec<usize>,
    kind: HostKind,
    is_whole: bool,
    tex: String,
    x0: f64,
    x1: f64,
    bottom: f64,
    top: f64,
    size: f64,
}

impl Host {
    fn of(items: &[Item], members: &[usize], kind: HostKind, tex: String) -> Self {
        let (x0, x1) = extent(items, members);
        let (bottom, top) = height(items, members);
        Host {
            members: members.to_vec(),
            kind,
            is_whole: false,
            tex,
            x0,
            x1,
            bottom,
            top,
            size: items[members[0]].size,
        }
    }

    fn clearance(&self) -> (f64, f64) {
        match self.kind {
            HostKind::Operator | HostKind::Overbrace | HostKind::Underbrace => (-0.15, 0.9),
            HostKind::Integral => (0.0, 0.8),
            HostKind::LimitWord => (-0.15, 0.6),
            HostKind::Word => (0.0, 0.5),
            HostKind::Letter | HostKind::Relation | HostKind::Arrow => (-0.05, 0.45),
        }
    }

    fn is_centred_within(&self) -> f64 {
        match self.kind {
            HostKind::Operator | HostKind::Overbrace | HostKind::Underbrace => 0.35,
            HostKind::Integral | HostKind::LimitWord => 0.15,
            HostKind::Arrow => 0.25,
            HostKind::Word | HostKind::Letter | HostKind::Relation => 0.1,
        }
    }

    fn takes_a_label(&self, above: bool) -> bool {
        match self.kind {
            HostKind::Letter | HostKind::Overbrace => above,
            HostKind::Word | HostKind::Underbrace => !above,
            _ => true,
        }
    }

    fn gap_to(&self, items: &[Item], label: &[usize], above: bool) -> f64 {
        let (bottom, top) = height(items, label);
        if above {
            bottom - self.top
        } else {
            self.bottom - top
        }
    }

    fn stands_nearer_to(&self, items: &[Item], label: &[usize], above: bool, gap: f64) -> bool {
        let (x0, x1) = extent(items, label);
        let off = ((x0 + x1) - (self.x0 + self.x1)).abs() / 2.0;
        matches!(
            self.kind,
            HostKind::Operator | HostKind::LimitWord | HostKind::Overbrace | HostKind::Underbrace
        ) && self.takes_a_label(above)
            && off <= self.is_centred_within() * self.size
            && (self.clearance().0 * self.size..gap).contains(&self.gap_to(items, label, above))
    }

    fn is_of_another(
        &self,
        items: &[Item],
        label: &[usize],
        above: bool,
        gap: f64,
        hosts: &[Host],
    ) -> bool {
        let first = &items[label[0]];
        hosts.iter().any(|other| {
            other.stands_nearer_to(items, label, !above, gap)
                || self.kind == HostKind::Integral
                    && other.kind == HostKind::Integral
                    && other.members != self.members
                    && is_script_of(first, &items[other.members[0]])
        })
    }

    fn script_reach(&self, above: bool) -> ScriptReach {
        let stands_alone = matches!(self.kind, HostKind::Operator | HostKind::Integral);
        ScriptReach {
            drop: if stands_alone { 0.4 } else { 0.5 },
            rise: if stands_alone || above { 0.5 } else { 0.62 },
        }
    }

    fn take_label(
        &self,
        items: &[Item],
        near: &mut Vec<usize>,
        above: bool,
        hosts: &[Host],
    ) -> Option<Vec<Vec<usize>>> {
        if !self.takes_a_label(above) {
            return None;
        }
        let em = self.size;
        let (closest, farthest) = self.clearance();
        let is_clear = |item: &Item| {
            let gap = if above {
                item.bottom - self.top
            } else {
                self.bottom - item.top
            };
            (closest..=farthest).contains(&(gap / em))
        };
        let slant = if above && self.kind == HostKind::Integral {
            INTEGRAL_SLANT_EM * em
        } else {
            0.0
        };
        let centre = (self.x0 + self.x1) / 2.0 + slant;
        let row = centred_row(
            items,
            near,
            centre,
            self.is_centred_within() * em,
            em,
            &is_clear,
        )?;
        if self.kind == HostKind::Word
            && (wordy(items, &row) || !row.iter().any(|&index| items[index].math))
        {
            return None;
        }
        let is_a_script =
            |row: &[usize]| is_a_script(items, &self.members, row, self.script_reach(above));
        let gap = self.gap_to(items, &row, above);
        if is_a_script(&row) || self.is_of_another(items, &row, above, gap, hosts) {
            return None;
        }
        near.retain(|index| !row.contains(index));
        let mut rows = vec![row];
        while !above && rows.len() < 4 {
            let last = &rows[rows.len() - 1];
            let above_it = &items[last[0]];
            let is_next = |item: &Item| {
                let drop = (above_it.base - item.base) / above_it.size;
                (0.8..=1.8).contains(&drop) && (item.size - above_it.size).abs() <= 0.05 * item.size
            };
            let Some(next) = centred_row(items, near, centre, 0.1 * em, em, &is_next) else {
                break;
            };
            let gap = height(items, last).0 - height(items, &next).1;
            if is_a_script(&next) || self.is_of_another(items, &next, above, gap, hosts) {
                break;
            }
            near.retain(|index| !next.contains(index));
            rows.push(next);
        }
        Some(rows)
    }
}

struct ScriptReach {
    drop: f64,
    rise: f64,
}

fn is_a_script(items: &[Item], host: &[usize], label: &[usize], reach: ScriptReach) -> bool {
    let (x0, x1) = extent(items, label);
    let (base, size) = (items[label[0]].base, items[label[0]].size);
    let depth = base - height(items, label).0;
    items.iter().enumerate().any(|(index, item)| {
        let rise = (base - item.base) / item.size;
        let is_glued = (x0 - item.x1).abs() <= 0.2 * item.size;
        let is_in_reach = if rise > 0.0 {
            rise <= reach.rise || is_glued && rise <= depth / item.size + 0.45
        } else {
            -rise < reach.drop
        };
        item.size >= 1.1 * size
            && item.x1 >= x0 - 0.3 * item.size
            && item.x0 <= x1 + 0.3 * item.size
            && is_in_reach
            && !host.contains(&index)
            && !label.contains(&index)
    })
}

fn centred_row(
    items: &[Item],
    near: &[usize],
    centre: f64,
    slack: f64,
    em: f64,
    is_clear: &dyn Fn(&Item) -> bool,
) -> Option<Vec<usize>> {
    let off = |index: usize| (items[index].center() - centre).abs();
    let anchor = near
        .iter()
        .copied()
        .filter(|&index| off(index) <= 1.5 * em && is_clear(&items[index]))
        .max_by(|&a, &b| {
            let (small, large) = (&items[a], &items[b]);
            small
                .size
                .total_cmp(&large.size)
                .then(off(b).total_cmp(&off(a)))
        })?;
    let (base, size) = (items[anchor].base, items[anchor].size);
    let row: Vec<usize> = near
        .iter()
        .copied()
        .filter(|&index| (-0.45..=0.6).contains(&((items[index].base - base) / size)))
        .collect();
    let at = row.iter().position(|&index| index == anchor)?;
    let mut gaps = vec![f64::INFINITY];
    let mut reach = items[row[0]].x1;
    for &index in &row[1..] {
        gaps.push((items[index].x0 - reach) / size);
        reach = reach.max(items[index].x1);
    }
    gaps.push(f64::INFINITY);
    let stretch = |gap: f64| {
        let from = (0..at)
            .rev()
            .take_while(|&from| gaps[from + 1] <= gap)
            .last();
        let to = (at + 1..row.len()).take_while(|&to| gaps[to] <= gap).last();
        (from.unwrap_or(at), to.unwrap_or(at))
    };
    let (from_least, to_most) = stretch(LABEL_MAX_GAP_EM);
    let off_centre = |from: usize, to: usize| {
        let (x0, x1) = extent(items, &row[from..=to]);
        ((x0 + x1) / 2.0 - centre).abs()
    };
    let mut best: Option<(f64, usize, usize)> = None;
    for from in from_least..=at {
        for to in at..=to_most {
            let edge = gaps[from].min(gaps[to + 1]);
            if edge >= LABEL_EDGE_GAP_EM
                && off_centre(from, to) <= slack.min(0.1 * em)
                && best
                    .is_none_or(|(other, a, b)| edge > other || edge == other && to - from > b - a)
            {
                best = Some((edge, from, to));
            }
        }
    }
    if let Some((_, from, to)) = best {
        return Some(row[from..=to].to_vec());
    }
    let (from, to) = stretch(LABEL_JOIN_GAP_EM);
    (off_centre(from, to) <= slack).then(|| row[from..=to].to_vec())
}

fn hosts(items: &[Item]) -> Vec<Host> {
    let mut hosts = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let kind = match item.kind {
            Kind::Operator => HostKind::Operator,
            Kind::Integral if item.tall => HostKind::Integral,
            Kind::Sign if is_stretched(item) => HostKind::Arrow,
            Kind::Sign if is_relation(item.first_char()) => HostKind::Relation,
            Kind::Formula => match brace_of(item) {
                Some(Brace::Over) => HostKind::Overbrace,
                Some(Brace::Under) => HostKind::Underbrace,
                None => continue,
            },
            _ => continue,
        };
        hosts.push(Host::of(items, &[index], kind, item.tex.clone()));
    }
    for sign in items
        .iter()
        .filter(|item| item.math && item.kind == Kind::Sign)
    {
        let under = items.iter().position(|letter| {
            letter.math
                && letter.kind == Kind::Letter
                && sign.size <= LABEL_MAX_RATIO * letter.size
                && (sign.center() - letter.center()).abs() <= 0.1 * letter.size
                && (0.4..=1.0).contains(&((sign.base - letter.base) / letter.size))
        });
        if let Some(letter) = under {
            let tex = items[letter].tex.clone();
            hosts.push(Host::of(items, &[letter], HostKind::Letter, tex));
        }
    }
    let joins = |&a: &usize, &b: &usize| {
        let (letter, next) = (&items[a], &items[b]);
        letter.size == next.size
            && letter.bold == next.bold
            && (-0.1..=LETTER_GAP_EM).contains(&((next.x0 - letter.x1) / letter.size))
    };
    for row in rows_of(items, |item| is_word_letter(item) && !item.mono) {
        for (word, text) in words_of(items, &row, joins) {
            if text == "lim"
                && let Some((arrow, tex)) = arrow_under(items, word)
            {
                let members = [word, &[arrow]].concat();
                hosts.push(Host {
                    is_whole: true,
                    ..Host::of(items, &members, HostKind::LimitWord, tex.to_string())
                });
                continue;
            }
            if LIMIT_WORDS.contains(&text.as_str()) {
                hosts.push(Host::of(
                    items,
                    word,
                    HostKind::LimitWord,
                    format!("\\{text}"),
                ));
                continue;
            }
            if let Some(name @ ("max" | "min")) = text.strip_prefix("arg") {
                let both = format!("\\arg\\{name}");
                hosts.push(Host::of(items, word, HostKind::Word, both));
                if let Some(second) = after_the_letters(items, word, 3) {
                    let tex = format!("\\{name}");
                    hosts.push(Host::of(items, second, HostKind::LimitWord, tex));
                }
                continue;
            }
            let style = if items[word[0]].bold {
                "mathbf"
            } else {
                "mathrm"
            };
            hosts.push(Host::of(
                items,
                word,
                HostKind::Word,
                format!("\\{style}{{{text}}}"),
            ));
        }
    }
    hosts
}

fn after_the_letters<'a>(items: &[Item], word: &'a [usize], count: usize) -> Option<&'a [usize]> {
    let mut letters = 0;
    let at = word.iter().position(|&index| {
        let is_after = letters == count;
        letters += items[index].plain.chars().count();
        is_after
    })?;
    Some(&word[at..])
}

fn arrow_under(items: &[Item], word: &[usize]) -> Option<(usize, &'static str)> {
    let (x0, x1) = extent(items, word);
    let first = &items[word[0]];
    let em = first.size;
    let is_under = |item: &Item| {
        (item.center() - (x0 + x1) / 2.0).abs() <= 0.3 * em
            && item.width() >= 0.6 * (x1 - x0)
            && (0.3..=0.8).contains(&((first.base - item.base) / em))
    };
    items.iter().enumerate().find_map(|(index, item)| {
        let tex = match item.first_char() {
            '\u{2192}' | '\u{27F6}' => "\\varinjlim",
            '\u{2190}' | '\u{27F5}' => "\\varprojlim",
            _ => return None,
        };
        is_under(item).then_some((index, tex))
    })
}

fn words_of<'a>(
    items: &[Item],
    row: &'a [usize],
    joins: impl Fn(&usize, &usize) -> bool,
) -> Vec<(&'a [usize], String)> {
    let mut words: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let mut start = 0;
    for word in row.chunk_by(joins) {
        let end = start + word.len();
        let text: String = word
            .iter()
            .map(|&index| items[index].plain.as_str())
            .collect();
        match words.last_mut() {
            Some((last, name))
                if is_one_name(name, &text)
                    && items[word[0]].x0 - items[row[last.end - 1]].x1
                        <= THIN_SPACE_EM * items[word[0]].size =>
            {
                last.end = end;
                name.push_str(&text);
            }
            _ => words.push((start..end, text)),
        }
        start = end;
    }
    words
        .into_iter()
        .filter(|(_, text)| text.chars().nth(1).is_some())
        .map(|(word, text)| (&row[word], text))
        .collect()
}

fn is_one_name(first: &str, second: &str) -> bool {
    matches!(
        (first, second),
        ("arg", "max" | "min") | ("lim", "sup" | "inf")
    )
}

fn is_stretched(item: &Item) -> bool {
    matches!(item.tex.as_str(), "\\xrightarrow" | "\\xleftarrow")
}

pub(super) fn fold_labels(items: &mut Vec<Item>) -> bool {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| items[a].x0.total_cmp(&items[b].x0));
    let mut used = vec![false; items.len()];
    let mut made = Vec::new();
    let hosts = hosts(items);
    for host in &hosts {
        if host.members.iter().any(|&index| used[index]) {
            continue;
        }
        let em = host.size;
        let from = order.partition_point(|&index| items[index].x0 < host.x0 - LABEL_REACH_EM * em);
        let to = order.partition_point(|&index| items[index].x0 <= host.x1 + LABEL_REACH_EM * em);
        let mut near: Vec<usize> = order[from..to]
            .iter()
            .copied()
            .filter(|&index| {
                let item = &items[index];
                !used[index]
                    && item.size <= LABEL_MAX_RATIO * em
                    && (item.base - host.bottom).abs() <= 6.0 * em
                    && !host.members.contains(&index)
            })
            .collect();
        let under = host.take_label(items, &mut near, false, &hosts);
        let over = host.take_label(items, &mut near, true, &hosts);
        if under.is_none() && over.is_none() && !host.is_whole {
            continue;
        }
        let read = |label: &Option<Vec<Vec<usize>>>| {
            label.as_ref().map(|rows| {
                let rows: Vec<_> = rows.iter().map(|row| compose(cloned(items, row))).collect();
                let plain: Vec<&str> = rows.iter().map(|row| row.plain.as_str()).collect();
                let tex: Vec<&str> = rows.iter().map(|row| row.tex.as_str()).collect();
                let tex = match tex[..] {
                    [only] => only.to_string(),
                    _ => format!("\\substack{{{}}}", joined_rows(&tex, "\\\\")),
                };
                (tex, plain.join(" "))
            })
        };
        let (below, above) = (read(&under), read(&over));
        let mut plain: String = host
            .members
            .iter()
            .map(|&index| items[index].plain.as_str())
            .collect();
        for (_, label) in below.iter().chain(&above) {
            plain.push_str(label);
        }
        let tex = labelled(host, below.map(|(tex, _)| tex), above.map(|(tex, _)| tex));
        let labels = [under, over].into_iter().flatten().flatten().flatten();
        let members: Vec<usize> = host.members.iter().copied().chain(labels).collect();
        let is_sign = matches!(host.kind, HostKind::Relation | HostKind::Arrow);
        let place = (items[host.members[0]].base, em);
        made.push(Item {
            kind: if is_sign { Kind::Sign } else { Kind::Formula },
            ..joined(items, &members, place, tex, plain)
        });
        members.into_iter().for_each(|index| used[index] = true);
    }
    let consumed: Vec<usize> = (0..items.len()).filter(|&index| used[index]).collect();
    remove(items, &consumed);
    items.extend(made);
    for arrow in items.iter_mut().filter(|item| is_stretched(item)) {
        arrow.tex = tex_of(&arrow.plain);
    }
    !consumed.is_empty()
}

fn labelled(host: &Host, below: Option<String>, above: Option<String>) -> String {
    let script = |mark: char, label: Option<String>| {
        label.map_or_else(String::new, |label| format!("{mark}{{{label}}}"))
    };
    match host.kind {
        HostKind::Operator | HostKind::LimitWord | HostKind::Overbrace | HostKind::Underbrace => {
            format!("{}{}{}", host.tex, script('_', below), script('^', above))
        }
        HostKind::Integral => {
            format!(
                "{}\\limits{}{}",
                host.tex,
                script('_', below),
                script('^', above)
            )
        }
        HostKind::Arrow => {
            let below = below.map_or_else(String::new, |label| format!("[{label}]"));
            format!("{}{below}{{{}}}", host.tex, above.unwrap_or_default())
        }
        HostKind::Word | HostKind::Letter | HostKind::Relation => {
            let mut tex = host.tex.clone();
            if let Some(label) = above {
                tex = format!("\\overset{{{label}}}{{{tex}}}");
            }
            if let Some(label) = below {
                tex = format!("\\underset{{{label}}}{{{tex}}}");
            }
            tex
        }
    }
}
