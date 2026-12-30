use super::spacing::middle;
use crate::letters::Sign;

const ASIDE: f32 = 0.5;
const OTHER_SIGN: f32 = 1.0;
const MISSING: f32 = 0.7;
const SURE: f32 = 0.9;
const DOUBTFUL: f32 = 0.5;
const STROKES: &str = "lIi1|";
const ESCAPES: &str = "0abfnrtv\\";

#[derive(Clone, Copy)]
enum Pair {
    Both(usize, usize),
    First(usize),
    Second(usize),
}

impl Pair {
    fn of_first(self, first: &[Sign]) -> Option<Sign> {
        match self {
            Self::Both(at, _) | Self::First(at) => Some(first[at]),
            Self::Second(_) => None,
        }
    }

    fn of_second(self, second: &[Sign]) -> Option<Sign> {
        match self {
            Self::Both(_, at) | Self::Second(at) => Some(second[at]),
            Self::First(_) => None,
        }
    }
}

pub(crate) fn settled(first: &[Sign], second: &[Sign]) -> Vec<Sign> {
    let typed = |signs: &[Sign]| signs.iter().map(Sign::as_typed).collect::<Vec<_>>();
    let (mut spaces, first): (Vec<Sign>, Vec<Sign>) =
        typed(first).into_iter().partition(Sign::is_space);
    let mut second = typed(second);
    second.retain(|sign| !sign.is_space());
    let steps = first.array_windows().map(|[a, b]| b.center - a.center);
    let step = middle(steps.collect()).unwrap_or(f32::INFINITY);
    let in_one_place = |a: &Sign, b: &Sign| (a.center - b.center).abs() < step / 2.0;
    second.dedup_by(|b, a| a.text == b.text && in_one_place(a, b));
    let pairs = pairs(&first, &second, step);
    let agree = |pair: &Pair| matches!(*pair, Pair::Both(a, b) if first[a].text == second[b].text);
    let mut signs = Vec::with_capacity(first.len() + spaces.len());
    for run in pairs.chunk_by(|a, b| agree(a) == agree(b)) {
        let one_to_one = run.iter().all(|pair| matches!(pair, Pair::Both(..)));
        for part in run.chunks(if one_to_one { 1 } else { run.len() }) {
            let ones: Vec<Sign> = part
                .iter()
                .filter_map(|pair| pair.of_first(&first))
                .collect();
            let others = part.iter().filter_map(|pair| pair.of_second(&second));
            let others: Vec<Sign> = others.collect();
            if !is_better(&others, &ones) {
                signs.extend(ones);
                continue;
            }
            let is_new = |sign: &&Sign| !ones.iter().any(|one| in_one_place(one, sign));
            for new in others.iter().filter(is_new) {
                spaces.retain(|space| !in_one_place(new, space));
            }
            signs.extend(others);
        }
    }
    quote_escapes(&mut signs, step);
    signs.extend(spaces);
    signs.sort_by(|a, b| a.center.total_cmp(&b.center));
    signs
}

fn quote_escapes(signs: &mut Vec<Sign>, step: f32) {
    let mut missing = Vec::new();
    let mut in_a_string = false;
    for at in 1..signs.len() {
        let (slash, letter) = (signs[at - 1], signs[at]);
        let (before, after) = (at.checked_sub(2), Some(at + 1));
        let is_escaped = before.is_some_and(|before| signs[before].text == "\\");
        in_a_string ^= slash.text == "\"" && !is_escaped;
        if in_a_string || slash.text != "\\" || !ESCAPES.contains(letter.text) {
            continue;
        }
        let is_quoted = |side: Option<usize>| {
            let sign = side.and_then(|side| signs.get(side));
            sign.is_some_and(|sign| sign.text == "'")
        };
        let (side, escape, way) = match (is_quoted(before), is_quoted(after)) {
            (false, true) => (before, slash, -step),
            (true, false) => (after, letter, step),
            _ => continue,
        };
        let is_there = |sign: &&mut Sign| {
            sign.score < SURE && (sign.center - escape.center - way).abs() < step / 2.0
        };
        let misread = side.and_then(|side| signs.get_mut(side)).filter(is_there);
        match misread {
            Some(sign) => sign.text = "'",
            None => missing.push(Sign::new("'", escape.center + way / 2.0, escape.score)),
        }
    }
    signs.extend(missing);
}

fn is_better(others: &[Sign], ones: &[Sign]) -> bool {
    match (ones, others) {
        ([], _) => certainty(others) >= SURE,
        (_, []) => certainty(ones) < DOUBTFUL,
        ([one], [other]) if one.text == "!" && STROKES.contains(other.text) => false,
        (_, [other]) if other.text == "\\" => true,
        _ => certainty(others) > certainty(ones),
    }
}

pub(crate) fn certainty(signs: &[Sign]) -> f32 {
    let scores: f32 = signs.iter().map(|sign| sign.score).sum();
    scores / signs.len().max(1) as f32
}

fn pairs(first: &[Sign], second: &[Sign], step: f32) -> Vec<Pair> {
    let columns = second.len() + 1;
    let mut ways: Vec<(f32, Option<Pair>)> = Vec::with_capacity((first.len() + 1) * columns);
    for i in 0..=first.len() {
        for j in 0..=second.len() {
            let cost = |i: usize, j: usize| ways[i * columns + j].0;
            let both = (i > 0 && j > 0).then(|| {
                let (a, b) = (&first[i - 1], &second[j - 1]);
                let other = if a.text == b.text { 0.0 } else { OTHER_SIGN };
                let aside = ASIDE * (a.center - b.center).abs() / step;
                (cost(i - 1, j - 1) + other + aside, Pair::Both(i - 1, j - 1))
            });
            let only_first = (i > 0).then(|| (cost(i - 1, j) + MISSING, Pair::First(i - 1)));
            let only_second = (j > 0).then(|| (cost(i, j - 1) + MISSING, Pair::Second(j - 1)));
            let way = [both, only_first, only_second]
                .into_iter()
                .flatten()
                .min_by(|a, b| a.0.total_cmp(&b.0));
            ways.push(way.map_or((0.0, None), |(cost, pair)| (cost, Some(pair))));
        }
    }
    let mut found = Vec::new();
    let (mut i, mut j) = (first.len(), second.len());
    while let Some(pair) = ways[i * columns + j].1 {
        i -= usize::from(!matches!(pair, Pair::Second(_)));
        j -= usize::from(!matches!(pair, Pair::First(_)));
        found.push(pair);
    }
    found.reverse();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &'static str, doubtful: &str) -> Vec<Sign> {
        let signs = text.char_indices().zip(0u8..);
        signs
            .map(|((at, ch), place)| {
                let score = if doubtful.contains(ch) { 0.4 } else { 0.95 };
                let center = f32::from(place) * 10.0;
                Sign::new(&text[at..at + ch.len_utf8()], center, score)
            })
            .collect()
    }

    fn text(signs: &[Sign]) -> String {
        signs.iter().map(|sign| sign.text).collect()
    }

    #[test]
    fn each_sign_comes_from_the_reading_that_is_surer_of_it() {
        let first = read("value  = N0°;", "N°");
        let mut second = read("va1ue  =’\\0’;", "1");
        for sign in &mut second[8..] {
            sign.center -= 2.0;
        }

        assert_eq!(text(&settled(&first, &second)), "value  ='\\0';");
    }

    #[test]
    fn a_sign_that_only_one_reading_saw_stays_when_it_is_sure() {
        let first = read("char  next[];", "");
        let second = read("char *next[]|;", "|");

        assert_eq!(text(&settled(&first, &second)), "char *next[];");
    }

    #[test]
    fn an_exclamation_mark_is_no_stroke_and_a_backslash_no_letter() {
        let first = read("a != 'N0'", "!");
        let mut second = read("a l= '\\0'", "");
        second[6].score = 0.4;

        assert_eq!(text(&settled(&first, &second)), "a != '\\0'");
    }

    #[test]
    fn an_escaped_letter_with_one_quote_beside_it_has_two() {
        let alone = |line: &'static str| text(&settled(&read(line, ""), &[]));

        assert_eq!(alone(r"if (c == \n')"), r"if (c == '\n')");
        assert_eq!(alone(r"s[i] = '\0;"), r"s[i] = '\0';");
        assert_eq!(alone(r#"print("\"it\n's")"#), r#"print("\"it\n's")"#);
        assert_eq!(alone(r"text.split(/\n/)"), r"text.split(/\n/)");
        let misread = settled(&read(r"s = (\0'", "("), &[]);
        assert_eq!(text(&misread), r"s = '\0'");
    }

    #[test]
    fn a_quote_seen_as_two_kinds_of_quotes_is_one() {
        let mut second = read("c == '\\n′’;", "");
        for sign in &mut second[9..] {
            sign.center -= 7.0;
        }

        assert_eq!(
            text(&settled(&read("c == *Nn²;", "*²"), &second)),
            r"c == '\n';"
        );
    }

    #[test]
    fn a_line_only_one_reading_saw_stays_when_it_is_sure() {
        assert_eq!(text(&settled(&read("i = 1;", "1"), &[])), "i = 1;");
        assert_eq!(text(&settled(&read("-", "-"), &[])), "");
        assert_eq!(text(&settled(&[], &read("}", ""))), "}");
        assert_eq!(text(&settled(&[], &read("3", "3"))), "");
    }
}
