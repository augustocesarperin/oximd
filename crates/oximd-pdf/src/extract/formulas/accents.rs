use super::compose::{compose, is_word_letter};
use super::structures::{cloned, extent, joined, remove};
use super::*;

pub(super) fn fold_accents(items: &mut Vec<Item>) {
    let accents: Vec<usize> = (0..items.len())
        .filter(|&index| items[index].kind == Kind::Accent)
        .collect();
    let mut used = vec![false; items.len()];
    let mut made = Vec::new();
    let mut primes = Vec::new();
    for &mark in &accents {
        let accent = &items[mark];
        let size = accent.size;
        let under = |item: &Item| {
            item.kind != Kind::Accent
                && item.top <= accent.bottom + 0.3 * item.size
                && item.base >= accent.base - 0.7 * item.size
                && item.base <= accent.base + 0.1 * item.size
        };
        let is_wide = accent.tex.starts_with("\\wide");
        let nucleus: Vec<usize> = if is_wide {
            let inside: Vec<usize> = (0..items.len())
                .filter(|&index| {
                    let item = &items[index];
                    !used[index]
                        && index != mark
                        && under(item)
                        && item.center() >= accent.x0 - 0.1 * size
                        && item.center() <= accent.x1 + 0.1 * size
                })
                .collect();
            let Some(high) = inside
                .iter()
                .map(|&index| items[index].base)
                .reduce(f64::max)
            else {
                continue;
            };
            inside
                .into_iter()
                .filter(|&index| items[index].base >= high - 0.5 * items[index].size)
                .collect()
        } else {
            let centre = accent.center();
            (0..items.len())
                .filter(|&index| {
                    let item = &items[index];
                    !used[index]
                        && index != mark
                        && under(item)
                        && centre >= item.x0 - 0.15 * size
                        && centre <= item.x1 + 0.15 * size
                })
                .max_by(|&a, &b| items[a].top.total_cmp(&items[b].top))
                .into_iter()
                .collect()
        };
        let word = word_under(items, &nucleus, accent).filter(|_| is_wide);
        let mathematical = word.is_some()
            || nucleus
                .iter()
                .any(|&index| items[index].math || items[index].kind == Kind::Formula);
        let nucleus = word.unwrap_or(nucleus);
        if !mathematical && !(nucleus.len() == 1 && lone_letter(items, nucleus[0])) {
            if nucleus.is_empty() && is_a_prime(items, accent) {
                primes.push(mark);
            }
            continue;
        }
        let inner = compose(cloned(items, &nucleus));
        let level = accent.base - inner.base;
        let (tex, plain) =
            if accent.tex == "\\bar" && inner.tex == "h" && level.abs() <= 0.03 * size {
                ("\\hbar".to_string(), "\u{210F}".to_string())
            } else {
                (format!("{}{{{}}}", accent.tex, inner.tex), inner.plain)
            };
        let mut members = nucleus;
        members.push(mark);
        made.push(Item {
            top: accent.top,
            ..joined(items, &members, (inner.base, inner.size), tex, plain)
        });
        members.into_iter().for_each(|index| used[index] = true);
    }
    for mark in primes {
        let accent = &mut items[mark];
        accent.kind = Kind::Sign;
        accent.math = true;
        accent.tex = "'".to_string();
        accent.plain = "\u{2032}".to_string();
    }
    let consumed: Vec<usize> = (0..items.len()).filter(|&index| used[index]).collect();
    remove(items, &consumed);
    items.extend(made);
}

fn word_under(items: &[Item], letters: &[usize], accent: &Item) -> Option<Vec<usize>> {
    let first = &items[*letters.first()?];
    let goes_on = |word: &[usize], index: usize| {
        let (x0, x1) = extent(items, word);
        let letter = &items[index];
        let gap = (letter.x0 - x1).max(x0 - letter.x1) / first.size;
        !word.contains(&index)
            && is_word_letter(letter)
            && letter.size == first.size
            && letter.base == first.base
            && (-0.1..=LETTER_GAP_EM).contains(&gap)
    };
    if !letters.iter().all(|&index| is_word_letter(&items[index])) {
        return None;
    }
    let mut word = letters.to_vec();
    while let Some(next) = (0..items.len()).find(|&index| goes_on(&word, index)) {
        word.push(next);
    }
    let (x0, x1) = extent(items, &word);
    ((x0 + x1) / 2.0 - accent.center())
        .abs()
        .le(&(0.15 * accent.size))
        .then_some(word)
}

fn is_a_prime(items: &[Item], accent: &Item) -> bool {
    accent.tex == "\\acute"
        && items.iter().any(|item| {
            item.math
                && item.kind == Kind::Letter
                && (item.base - accent.base).abs() <= 0.05 * item.size
                && (accent.x0 - item.x1).abs() <= LETTER_GAP_EM * item.size
        })
}

fn lone_letter(items: &[Item], index: usize) -> bool {
    let letter = &items[index];
    matches!(letter.kind, Kind::Letter | Kind::Digit)
        && !items.iter().enumerate().any(|(other, item)| {
            other != index
                && item.kind == Kind::Letter
                && (item.base - letter.base).abs() <= 0.1 * letter.size
                && (item.size - letter.size).abs() <= 0.1 * letter.size
                && (item.x0 - letter.x1).abs().min((letter.x0 - item.x1).abs())
                    <= 0.05 * letter.size
        })
}
