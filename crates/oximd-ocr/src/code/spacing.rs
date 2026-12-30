const NARROW_LETTERS: &str = "iljtfrI.,;:'|!()[]{}";
const WIDE_LETTERS: &str = "mwMW%@&";
const MIN_PAIRS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spacing {
    pub(super) step: f32,
    pub(super) unevenness: Option<f32>,
}

impl Spacing {
    pub(crate) fn of(letters: &[(&str, f32)]) -> Option<Self> {
        let (mut gaps, mut plain, mut telling) = (Vec::new(), Vec::new(), Vec::new());
        for &[(a, at), (b, next)] in letters.array_windows() {
            if a.trim().is_empty() || b.trim().is_empty() {
                continue;
            }
            let gap = next - at;
            let widths = (width(a), width(b));
            gaps.push(gap);
            if widths == (0.0, 0.0) {
                plain.push(gap);
            } else if widths.0 + widths.1 != 0.0 {
                telling.push((gap, widths.0 + widths.1));
            }
        }
        if plain.len() < MIN_PAIRS || telling.len() < MIN_PAIRS {
            return Some(Self {
                step: middle(gaps)?,
                unevenness: None,
            });
        }
        let step = middle(plain)?;
        let stretched = telling
            .iter()
            .map(|(gap, width)| width * (gap / step - 1.0));
        let weight = telling.iter().map(|(_, width)| width * width);
        Some(Self {
            step,
            unevenness: Some(stretched.sum::<f32>() / weight.sum::<f32>()),
        })
    }
}

fn width(letter: &str) -> f32 {
    if NARROW_LETTERS.contains(letter) {
        -1.0
    } else if WIDE_LETTERS.contains(letter) {
        1.0
    } else {
        0.0
    }
}

pub(super) fn middle(mut values: Vec<f32>) -> Option<f32> {
    let at = values.len() / 2;
    (!values.is_empty()).then(|| *values.select_nth_unstable_by(at, f32::total_cmp).1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_of_one_width_stand_evenly_and_others_do_not() {
        let spacing = |widths: fn(&str) -> f32| {
            let mut end = 0.0;
            let letters = "the house on the hill was seldom warm in winter"
                .split("")
                .filter(|text| !text.is_empty());
            let line = letters.map(|text| {
                let width = widths(text);
                end += width;
                (text, end - width / 2.0)
            });
            Spacing::of(&line.collect::<Vec<_>>()).expect("pairs of letters")
        };

        let code = spacing(|_| 10.0);
        let book = spacing(|text| match text {
            "i" | "l" | "t" => 5.0,
            "m" | "w" => 15.0,
            _ => 10.0,
        });

        assert_eq!((code.step, code.unevenness), (10.0, Some(0.0)));
        assert_eq!(book.step, 10.0);
        assert!(book.unevenness > Some(0.2));
    }

    #[test]
    fn a_few_letters_tell_only_how_far_apart_they_stand() {
        let short = Spacing::of(&[("i", 5.0), ("f", 15.0)]).expect("a pair of letters");

        assert_eq!((short.step, short.unevenness), (10.0, None));
        assert_eq!(Spacing::of(&[("{", 5.0)]), None);
    }
}
