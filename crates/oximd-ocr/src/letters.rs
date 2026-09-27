use crate::ReadWord;

const KINDS: usize = 5;
const EASTERN_PAGE_SHARE: f32 = 0.2;
const RARE_PAGE_SHARE: f32 = 0.01;
const SURE: f32 = 0.9;
const CLOSE_SECOND: f32 = 0.02;
const MIN_WORD_LETTERS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Letter,
    Rare,
    Digit,
    Eastern,
    Other,
}

impl Kind {
    fn of(text: &str) -> Self {
        match text.chars().next() {
            Some(ch) if ch.is_ascii_digit() => Self::Digit,
            Some('\u{100}'..='\u{17f}') => Self::Rare,
            Some(ch) if ch >= '\u{2e80}' => Self::Eastern,
            Some(ch) if ch.is_alphabetic() => Self::Letter,
            _ => Self::Other,
        }
    }
}

pub(crate) struct Alphabet {
    letters: Vec<(&'static str, Kind)>,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Step {
    blank: f32,
    best: [(usize, f32); KINDS],
}

#[derive(Clone, Copy)]
pub(crate) struct Allowed {
    eastern: bool,
    rare: bool,
}

#[derive(Clone, Copy)]
struct Seen {
    class: usize,
    step: usize,
    score: f32,
}

impl Alphabet {
    pub(crate) fn new(list: &'static str) -> Self {
        let mut letters = vec![("", Kind::Other)];
        letters.extend(list.lines().map(|text| (text, Kind::of(text))));
        letters.push((" ", Kind::Other));
        Self { letters }
    }

    pub(crate) fn steps(&self, scores: &[f32], classes: usize) -> Vec<Step> {
        scores
            .chunks_exact(classes)
            .map(|scores| {
                let mut step = Step {
                    blank: scores[0],
                    ..Step::default()
                };
                for (class, (&score, (_, kind))) in
                    scores.iter().zip(&self.letters).enumerate().skip(1)
                {
                    let best = &mut step.best[*kind as usize];
                    if score > best.1 {
                        *best = (class, score);
                    }
                }
                step
            })
            .collect()
    }

    pub(crate) fn confidence(&self, steps: &[Step]) -> f32 {
        let seen = seen(steps, Allowed::EVERYTHING);
        seen.iter().map(|seen| seen.score).sum::<f32>() / seen.len().max(1) as f32
    }

    pub(crate) fn allowed_on_page(&self, lines: &[&[Step]]) -> Allowed {
        let mut counts = [0.0f32; KINDS];
        for seen in lines
            .iter()
            .flat_map(|steps| seen(steps, Allowed::EVERYTHING))
        {
            if seen.score >= SURE {
                counts[self.kind(seen) as usize] += 1.0;
            }
        }
        let count = |kind: Kind| counts[kind as usize];
        let letters = count(Kind::Letter) + count(Kind::Rare);
        Allowed {
            eastern: count(Kind::Eastern) > EASTERN_PAGE_SHARE * (letters + count(Kind::Eastern)),
            rare: count(Kind::Rare) > RARE_PAGE_SHARE * letters,
        }
    }

    pub(crate) fn words(
        &self,
        steps: &[Step],
        allowed: Allowed,
        step_length: f32,
        length: f32,
    ) -> Vec<ReadWord> {
        let mut seen = seen(steps, allowed);
        seen.split_mut(|seen| self.text(*seen).trim().is_empty())
            .filter_map(|word| {
                self.settle_digits(word, steps);
                let center = |seen: &Seen| (seen.step as f32 + 0.5) * step_length;
                let (first, last) = (center(word.first()?), center(word.last()?));
                let half = if word.len() > 1 {
                    (last - first) / (word.len() - 1) as f32 / 2.0
                } else {
                    step_length
                };
                Some(ReadWord {
                    text: word.iter().map(|&seen| self.text(seen)).collect(),
                    start: (first - half).max(0.0),
                    end: (last + half).min(length),
                })
            })
            .collect()
    }

    fn settle_digits(&self, word: &mut [Seen], steps: &[Step]) {
        let count = |kind: Kind| word.iter().filter(|&&seen| self.kind(seen) == kind).count();
        let letters = count(Kind::Letter) + count(Kind::Rare);
        let digits = count(Kind::Digit);
        let (odd, usual) = if letters >= MIN_WORD_LETTERS && letters > digits {
            (Kind::Digit, Kind::Letter)
        } else if digits >= MIN_WORD_LETTERS && digits > letters {
            (Kind::Letter, Kind::Digit)
        } else {
            return;
        };
        for seen in word {
            let (class, score) = steps[seen.step].best[usual as usize];
            if self.kind(*seen) == odd && score >= seen.score * CLOSE_SECOND {
                seen.class = class;
            }
        }
    }

    fn kind(&self, seen: Seen) -> Kind {
        self.letters[seen.class].1
    }

    fn text(&self, seen: Seen) -> &'static str {
        self.letters[seen.class].0
    }
}

impl Allowed {
    const EVERYTHING: Self = Self {
        eastern: true,
        rare: true,
    };

    fn best(self, step: &Step) -> (usize, f32) {
        [
            Kind::Letter,
            Kind::Rare,
            Kind::Digit,
            Kind::Eastern,
            Kind::Other,
        ]
        .into_iter()
        .filter(|&kind| match kind {
            Kind::Eastern => self.eastern,
            Kind::Rare => self.rare || step.best[kind as usize].1 >= SURE,
            _ => true,
        })
        .map(|kind| step.best[kind as usize])
        .fold((0, step.blank), |a, b| if b.1 > a.1 { b } else { a })
    }
}

fn seen(steps: &[Step], allowed: Allowed) -> Vec<Seen> {
    let mut found = Vec::new();
    let mut previous = 0;
    for (step, at) in steps.iter().enumerate() {
        let (class, score) = allowed.best(at);
        if class != 0 && class != previous {
            found.push(Seen { class, step, score });
        }
        previous = class;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "l\ne\nt\n1\n2\n0\nē\n对\nO\ni";

    fn line(alphabet: &Alphabet, text: &[&[(&str, f32)]]) -> Vec<Step> {
        let classes = alphabet.letters.len();
        let scores: Vec<f32> = text
            .iter()
            .flat_map(|options| {
                let mut scores = vec![0.0; classes];
                for &(letter, score) in *options {
                    let class = alphabet
                        .letters
                        .iter()
                        .position(|(text, _)| *text == letter);
                    scores[class.expect("letter")] = score;
                }
                scores
            })
            .collect();
        alphabet.steps(&scores, classes)
    }

    fn read(text: &[&[(&str, f32)]]) -> String {
        let alphabet = Alphabet::new(LIST);
        let steps = line(&alphabet, text);
        let allowed = alphabet.allowed_on_page(&[&steps]);
        let words = alphabet.words(&steps, allowed, 10.0, 1000.0);
        let texts: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
        texts.join(" ")
    }

    #[test]
    fn repeated_steps_are_one_letter_and_a_blank_between_them_makes_two() {
        let (l, e, gap, space) = ([("l", 0.9)], [("e", 0.9)], [("", 0.9)], [(" ", 0.9)]);

        assert_eq!(read(&[&l, &l, &gap, &l, &e, &space, &e]), "lle e");
    }

    #[test]
    fn a_digit_inside_a_word_is_the_letter_that_came_second() {
        let one = [("1", 0.8), ("l", 0.1)];
        let sure_one = [("1", 1.0), ("l", 0.001)];
        let oh = [("O", 0.6), ("0", 0.3)];
        let (e, t, two) = ([("e", 0.9)], [("t", 0.9)], [("2", 0.9)]);
        let (gap, zero) = ([("", 0.9)], [("0", 0.9)]);

        assert_eq!(read(&[&one, &e, &t, &gap, &t, &e]), "lette");
        assert_eq!(read(&[&t, &e, &t, &sure_one]), "tet1");
        assert_eq!(read(&[&two, &oh, &two, &zero]), "2020");
    }

    #[test]
    fn a_lone_chinese_sign_or_rare_accent_is_a_misread_letter() {
        let sign = [("对", 0.5), ("l", 0.2)];
        let accent = [("ē", 0.5), ("e", 0.3)];
        let (e, t) = ([("e", 0.95)], [("t", 0.95)]);
        let sure_sign = [("对", 0.95)];

        assert_eq!(read(&[&sign, &e, &t, &accent]), "lete");
        assert_eq!(read(&[&sure_sign, &t, &sign]), "对t对");
    }

    #[test]
    fn a_word_stands_where_its_letters_were_seen() {
        let alphabet = Alphabet::new(LIST);
        let (l, e, gap, space) = ([("l", 0.9)], [("e", 0.9)], [("", 0.9)], [(" ", 0.9)]);
        let steps = line(
            &alphabet,
            &[&gap, &gap, &l, &gap, &e, &space, &gap, &gap, &l],
        );

        let words = alphabet.words(&steps, Allowed::EVERYTHING, 10.0, 90.0);

        assert_eq!((words[0].start, words[0].end), (15.0, 55.0));
        assert_eq!((words[1].start, words[1].end), (75.0, 90.0));
    }
}
