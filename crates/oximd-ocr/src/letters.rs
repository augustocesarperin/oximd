use crate::ReadWord;

const KINDS: usize = 5;
const RARE_PAGE_SHARE: f32 = 0.01;
const SURE: f32 = 0.9;
const CLOSE_SECOND: f32 = 0.02;
const MIN_WORD_LETTERS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Letter,
    Rare,
    Greek,
    Digit,
    Other,
}

impl Kind {
    fn of(text: &str) -> Self {
        match text.chars().next() {
            Some(ch) if ch.is_ascii_digit() => Self::Digit,
            Some('\u{100}'..='\u{24f}' | '\u{1e00}'..='\u{1eff}') => Self::Rare,
            Some('\u{370}'..='\u{3ff}' | '\u{1f00}'..='\u{1fff}') => Self::Greek,
            Some(ch) if ch.is_alphabetic() => Self::Letter,
            _ => Self::Other,
        }
    }

    fn script(self) -> Option<Self> {
        match self {
            Self::Letter | Self::Rare => Some(Self::Letter),
            Self::Greek => Some(self),
            Self::Digit | Self::Other => None,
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
    rare: bool,
}

#[derive(Clone, Copy)]
struct Seen {
    class: usize,
    step: usize,
    score: f32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Sign {
    pub(crate) text: &'static str,
    pub(crate) center: f32,
    pub(crate) score: f32,
}

impl Alphabet {
    pub(crate) fn new(signs: impl IntoIterator<Item = &'static str>) -> Self {
        let letters = signs.into_iter().map(|text| (text, Kind::of(text)));
        Self {
            letters: letters.collect(),
        }
    }

    pub(crate) fn steps(&self, scores: &[f32], classes: usize) -> Vec<Step> {
        scores
            .chunks_exact(classes)
            .map(|scores| {
                let scores = likelihoods(scores);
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

    pub(crate) fn confidence(&self, steps: &[Step], allowed: Allowed) -> f32 {
        let seen = self.seen(steps, allowed);
        seen.iter().map(|seen| seen.score).sum::<f32>() / seen.len().max(1) as f32
    }

    pub(crate) fn allowed_on_page(&self, lines: &[&[Step]]) -> Allowed {
        let mut counts = [0.0f32; KINDS];
        for seen in lines
            .iter()
            .flat_map(|steps| self.seen(steps, Allowed::EVERYTHING))
        {
            if seen.score >= SURE {
                counts[self.kind(seen) as usize] += 1.0;
            }
        }
        let count = |kind: Kind| counts[kind as usize];
        let latin = count(Kind::Letter) + count(Kind::Rare);
        Allowed {
            rare: count(Kind::Rare) > RARE_PAGE_SHARE * latin,
        }
    }

    pub(crate) fn signs(
        &self,
        steps: &[Step],
        allowed: Allowed,
        step_length: f32,
        margin: f32,
    ) -> Vec<Sign> {
        let mut seen = self.seen(steps, allowed);
        for word in seen.split_mut(|seen| is_space(self.text(*seen))) {
            self.settle_digits(word, steps);
            for part in word.split_mut(|seen| self.kind(*seen).script().is_none()) {
                self.settle_script(part, steps, allowed);
            }
        }
        seen.into_iter()
            .map(|seen| Sign {
                text: self.text(seen),
                center: (seen.step as f32 + 0.5) * step_length - margin,
                score: seen.score,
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
            if self.kind(*seen) == odd {
                seen.settle_for(steps[seen.step].best[usual as usize]);
            }
        }
    }

    fn settle_script(&self, letters: &mut [Seen], steps: &[Step], allowed: Allowed) {
        let of = |script: Kind| {
            let alike = letters
                .iter()
                .filter(|&&seen| self.kind(seen).script() == Some(script));
            alike.count()
        };
        let Some(script) = [Kind::Letter, Kind::Greek]
            .into_iter()
            .find(|&script| of(script) >= MIN_WORD_LETTERS && 2 * of(script) > letters.len())
        else {
            return;
        };
        for seen in letters {
            if self.kind(*seen).script() == Some(script) {
                continue;
            }
            let best = &steps[seen.step].best;
            let (plain, rare) = (best[script as usize], best[Kind::Rare as usize]);
            let takes_rare = script == Kind::Letter && allowed.rare && rare.1 > plain.1;
            seen.settle_for(if takes_rare { rare } else { plain });
        }
    }

    fn seen(&self, steps: &[Step], allowed: Allowed) -> Vec<Seen> {
        let mut found = Vec::new();
        let mut previous = 0;
        for (step, at) in steps.iter().enumerate() {
            let (class, score) = allowed.best(at);
            let seen = Seen { class, step, score };
            if class != previous && !self.text(seen).is_empty() {
                found.push(seen);
            }
            previous = class;
        }
        found
    }

    fn kind(&self, seen: Seen) -> Kind {
        self.letters[seen.class].1
    }

    fn text(&self, seen: Seen) -> &'static str {
        self.letters[seen.class].0
    }
}

fn is_space(text: &str) -> bool {
    text.trim().is_empty()
}

impl Sign {
    pub(crate) fn new(text: &'static str, center: f32, score: f32) -> Self {
        Self {
            text,
            center,
            score,
        }
    }

    pub(crate) fn is_space(&self) -> bool {
        is_space(self.text)
    }

    pub(crate) fn as_typed(&self) -> Self {
        let text = match self.text.chars().next() {
            Some('\u{2018}' | '\u{2019}' | '\u{2032}' | '\u{b4}' | '\u{2c8}') => "'",
            Some('\u{201c}' | '\u{201d}' | '\u{2033}') => "\"",
            _ => self.text,
        };
        Self::new(text, self.center, self.score)
    }
}

pub(crate) fn words(signs: &[Sign], step_length: f32, length: f32) -> Vec<ReadWord> {
    signs
        .split(|sign| is_space(sign.text))
        .filter_map(|word| {
            let (first, last) = (word.first()?.center, word.last()?.center);
            let half = if word.len() > 1 {
                (last - first) / (word.len() - 1) as f32 / 2.0
            } else {
                step_length
            };
            Some(ReadWord {
                text: word.iter().map(|sign| sign.text).collect(),
                start: (first - half).max(0.0),
                end: (last + half).min(length),
            })
        })
        .collect()
}

impl Seen {
    fn settle_for(&mut self, (class, score): (usize, f32)) {
        if score >= self.score * CLOSE_SECOND {
            self.class = class;
        }
    }
}

impl Allowed {
    pub(crate) const EVERYTHING: Self = Self { rare: true };

    fn best(self, step: &Step) -> (usize, f32) {
        [
            Kind::Letter,
            Kind::Rare,
            Kind::Greek,
            Kind::Digit,
            Kind::Other,
        ]
        .into_iter()
        .filter(|&kind| match kind {
            Kind::Rare => self.rare || step.best[kind as usize].1 >= SURE,
            _ => true,
        })
        .map(|kind| step.best[kind as usize])
        .fold((0, step.blank), |a, b| if b.1 > a.1 { b } else { a })
    }
}

fn likelihoods(scores: &[f32]) -> Vec<f32> {
    let most = scores.iter().copied().fold(f32::MIN, f32::max);
    let mut shares: Vec<f32> = scores.iter().map(|score| (score - most).exp()).collect();
    let all: f32 = shares.iter().sum();
    shares.iter_mut().for_each(|share| *share /= all);
    shares
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIGNS: [&str; 14] = [
        "", "", " ", "l", "e", "t", "1", "2", "0", "ē", "O", "i", "ι", "α",
    ];

    fn line(alphabet: &Alphabet, text: &[&[(&str, f32)]]) -> Vec<Step> {
        let classes = alphabet.letters.len();
        let scores: Vec<f32> = text
            .iter()
            .flat_map(|options| {
                let mut scores = vec![-100.0; classes];
                for &(letter, score) in *options {
                    let class = alphabet
                        .letters
                        .iter()
                        .position(|(text, _)| *text == letter);
                    scores[class.expect("letter")] = score.ln();
                }
                scores
            })
            .collect();
        alphabet.steps(&scores, classes)
    }

    fn words_of(
        alphabet: &Alphabet,
        steps: &[Step],
        allowed: Allowed,
        margin: f32,
        length: f32,
    ) -> Vec<ReadWord> {
        let signs = alphabet.signs(steps, allowed, 10.0, margin);
        words(&signs, 10.0, length)
    }

    fn read(text: &[&[(&str, f32)]]) -> String {
        let alphabet = Alphabet::new(SIGNS);
        let steps = line(&alphabet, text);
        let allowed = alphabet.allowed_on_page(&[&steps]);
        let words = words_of(&alphabet, &steps, allowed, 0.0, 1000.0);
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
    fn a_lone_rare_accent_is_a_misread_letter() {
        let accent = [("ē", 0.5), ("e", 0.3)];
        let sure_accent = [("ē", 0.95)];
        let (l, t) = ([("l", 0.95)], [("t", 0.95)]);

        assert_eq!(read(&[&l, &t, &accent]), "lte");
        assert_eq!(read(&[&sure_accent, &t, &accent]), "ētē");
    }

    #[test]
    fn a_letter_of_another_script_in_a_word_is_the_one_that_looks_like_it() {
        let iota = [("ι", 0.6), ("i", 0.2)];
        let alpha = [("α", 0.9), ("O", 0.05)];
        let i = [("i", 0.6), ("ι", 0.3)];
        let (t, e, l) = ([("t", 0.9)], [("e", 0.9)], [("l", 0.9)]);
        let (space, gap) = ([(" ", 0.9)], [("", 0.9)]);

        assert_eq!(read(&[&t, &e, &iota, &l]), "teil");
        assert_eq!(read(&[&alpha, &l, &space, &t]), "αl t");
        assert_eq!(read(&[&alpha, &gap, &alpha, &gap, &alpha, &i]), "αααι");
    }

    #[test]
    fn a_word_stands_where_its_letters_were_seen() {
        let alphabet = Alphabet::new(SIGNS);
        let (l, e, gap, space) = ([("l", 0.9)], [("e", 0.9)], [("", 0.9)], [(" ", 0.9)]);
        let steps = line(
            &alphabet,
            &[&gap, &gap, &l, &gap, &e, &space, &gap, &gap, &l],
        );

        let words = words_of(&alphabet, &steps, Allowed::EVERYTHING, 0.0, 90.0);

        assert_eq!((words[0].start, words[0].end), (15.0, 55.0));
        assert_eq!((words[1].start, words[1].end), (75.0, 90.0));

        let words = words_of(&alphabet, &steps, Allowed::EVERYTHING, 5.0, 80.0);

        assert_eq!((words[0].start, words[0].end), (10.0, 50.0));
    }
}
