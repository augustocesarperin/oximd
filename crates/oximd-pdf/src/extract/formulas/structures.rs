use super::accents::fold_accents;
use super::arrays::fold_arrays;
use super::bars::fold_bars;
use super::compose::is_word_letter;
use super::labels::fold_labels;
use super::signs::{
    centre_tall_signs, hang_roots, hang_tall_signs, join_arrows, join_bar_segments, join_dots,
    join_negations, join_pieces, level_tall_fences, settle_fences, shrink_fences,
};
use super::stretched::{fold_arrows_over, fold_braces, take_braces};
use super::*;

pub(super) fn fold(items: &mut Vec<Item>, mut bars: Vec<Bar>) {
    join_negations(items);
    join_pieces(items);
    join_bar_segments(items);
    join_dots(items);
    join_arrows(items);
    let braces = take_braces(items, &mut bars);
    hang_tall_signs(items);
    hang_roots(items, &bars);
    centre_tall_signs(items);
    shrink_fences(items);
    fold_accents(items);
    fold_arrows_over(items);
    fold_bars(items, bars);
    fold_braces(items, braces);
    fold_labels(items);
    fold_arrays(items);
    level_tall_fences(items);
    settle_fences(items);
}

pub(super) fn fold_apart(items: &mut Vec<Item>) -> bool {
    let labels = fold_labels(items);
    let arrays = fold_arrays(items);
    labels || arrays
}

pub(super) fn those_drawn_in(items: &[Item], made: &Item) -> Vec<usize> {
    let drawn: FxHashSet<usize> = made.glyphs.iter().copied().collect();
    (0..items.len())
        .filter(|&index| {
            items[index]
                .glyphs
                .iter()
                .any(|glyph| drawn.contains(glyph))
        })
        .collect()
}

pub(super) fn joined(
    items: &[Item],
    members: &[usize],
    (base, size): (f64, f64),
    tex: String,
    plain: String,
) -> Item {
    let (x0, x1) = extent(items, members);
    let (bottom, top) = height(items, members);
    Item {
        tex,
        plain,
        x0,
        x1,
        base,
        bottom,
        top,
        size,
        kind: Kind::Formula,
        math: true,
        bold: false,
        italic: false,
        mono: false,
        family: 0,
        smallest: members.iter().all(|&index| items[index].smallest),
        tall: false,
        glyphs: glyphs_of(items, members),
    }
}

pub(super) fn joined_rows(rows: &[impl AsRef<str>], end: &str) -> String {
    let mut tex = String::new();
    for (at, row) in rows.iter().map(AsRef::as_ref).enumerate() {
        if at > 0 {
            tex.push_str(end);
        }
        if at > 0 && row.starts_with(['*', '[']) {
            tex.push_str("{}");
        }
        tex.push_str(row);
    }
    tex
}

pub(super) fn remove(items: &mut Vec<Item>, consumed: &[usize]) {
    let mut gone = vec![false; items.len()];
    for &index in consumed {
        gone[index] = true;
    }
    let mut index = 0;
    items.retain(|_| {
        let keep = !gone[index];
        index += 1;
        keep
    });
}

const ROW_SLACK_EM: f64 = 0.03;

pub(super) fn rows_of(items: &[Item], wanted: impl Fn(&Item) -> bool) -> Vec<Vec<usize>> {
    let mut found: Vec<usize> = (0..items.len())
        .filter(|&index| wanted(&items[index]))
        .collect();
    found.sort_by(|&a, &b| items[b].base.total_cmp(&items[a].base));
    let level = |&a: &usize, &b: &usize| {
        items[a].base - items[b].base <= ROW_SLACK_EM * items[a].size.max(items[b].size)
    };
    found
        .chunk_by(level)
        .map(|row| {
            let mut row = row.to_vec();
            row.sort_by(|&a, &b| items[a].x0.total_cmp(&items[b].x0));
            row
        })
        .collect()
}

pub(super) fn extent(items: &[Item], members: &[usize]) -> (f64, f64) {
    members
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), &index| {
            (low.min(items[index].x0), high.max(items[index].x1))
        })
}

pub(super) fn height(items: &[Item], members: &[usize]) -> (f64, f64) {
    members
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), &index| {
            (low.min(items[index].bottom), high.max(items[index].top))
        })
}

pub(super) fn glyphs_of(items: &[Item], members: &[usize]) -> Vec<usize> {
    members
        .iter()
        .flat_map(|&index| items[index].glyphs.iter().copied())
        .collect()
}

pub(super) fn cloned(items: &[Item], members: &[usize]) -> Vec<Item> {
    members.iter().map(|&index| items[index].clone()).collect()
}

pub(super) fn tight(items: &[Item], members: &[usize], size: f64) -> bool {
    let mut spans: Vec<(f64, f64)> = members
        .iter()
        .map(|&index| (items[index].x0, items[index].x1))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut reach = f64::NEG_INFINITY;
    for (start, end) in spans {
        if reach.is_finite() && start - reach > size {
            return false;
        }
        reach = reach.max(end);
    }
    true
}

pub(super) fn wordy(items: &[Item], members: &[usize]) -> bool {
    words_of_the_text(items, members, 3) > 0
}

pub(super) fn words_of_the_text(items: &[Item], members: &[usize], min_letters: usize) -> usize {
    let mut letters: Vec<&Item> = members
        .iter()
        .map(|&index| &items[index])
        .filter(|item| is_word_letter(item))
        .collect();
    letters.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    letters
        .chunk_by(|before, letter| letter.x0 - before.x1 <= LETTER_GAP_EM * letter.size)
        .map(|word| {
            word.iter()
                .map(|letter| letter.plain.as_str())
                .collect::<String>()
        })
        .filter(|word| {
            word.chars().count() >= min_letters && !OPERATOR_NAMES.contains(&word.as_str())
        })
        .count()
}
