use std::collections::{HashMap, HashSet};

pub const HYPHENS: [char; 3] = ['-', '\u{2010}', '\u{AD}'];
const SOFT_HYPHEN: char = '\u{AD}';
const TYPOGRAPHIC_HYPHEN: char = '\u{2010}';
const TIED_PRONOUNS: [&str; 7] = ["se", "lo", "la", "los", "las", "lhe", "lhes"];
const MIN_TIED_PRONOUNS: usize = 3;
const COMPOUND_PARTICLES: [&str; 6] = ["of", "in", "on", "up", "to", "by"];
pub(crate) const JOINING_WORDS: [&str; 10] =
    ["and", "or", "nor", "to", "e", "ou", "y", "o", "und", "et"];

#[derive(Default)]
pub struct Vocabulary {
    words: HashMap<String, usize>,
    compounds: HashMap<String, usize>,
    compound_parts: HashSet<String>,
    tied_pronouns: HashSet<String>,
    code_names: HashSet<String>,
    typographic_hyphens: HyphenPlaces,
}

#[derive(Default)]
struct HyphenPlaces {
    inside_lines: usize,
    at_line_ends: usize,
}

impl Vocabulary {
    pub fn of_lines<'a>(lines: impl IntoIterator<Item = &'a str>) -> Self {
        let mut vocabulary = Self::default();
        let mut after_break = false;
        for line in lines {
            let tokens: Vec<&str> = line.split_whitespace().collect();
            if tokens.is_empty() {
                continue;
            }
            let ends_in_break = line.trim_end().ends_with(HYPHENS);
            let places = &mut vocabulary.typographic_hyphens;
            places.at_line_ends += usize::from(line.trim_end().ends_with(TYPOGRAPHIC_HYPHEN));
            places.inside_lines += line
                .split(TYPOGRAPHIC_HYPHEN)
                .skip(1)
                .filter(|rest| rest.starts_with(char::is_alphanumeric))
                .count();
            let last = tokens.len().saturating_sub(1);
            for (index, token) in tokens.iter().enumerate() {
                if (index == 0 && after_break) || (index == last && ends_in_break) {
                    continue;
                }
                vocabulary.add(token.trim_matches(|ch: char| !ch.is_alphanumeric()));
            }
            after_break = ends_in_break;
        }
        vocabulary
    }

    fn add(&mut self, token: &str) {
        let names = token
            .split(|ch| !is_name_char(ch))
            .filter(|name| is_camel_case(name) || name.contains('_'));
        self.code_names.extend(names.map(str::to_string));
        if is_camel_case(token) || token.is_empty() {
            return;
        }
        if token.chars().all(char::is_alphabetic) {
            *self.words.entry(token.to_lowercase()).or_default() += 1;
            return;
        }
        let parts: Vec<String> = token.split(HYPHENS).map(str::to_lowercase).collect();
        let hold_only = |belongs: fn(char) -> bool| {
            let mut parts = parts.iter();
            parts.all(|part| !part.is_empty() && part.chars().all(belongs))
        };
        if !hold_only(char::is_alphanumeric) {
            return;
        }
        for pair in parts.windows(2) {
            let compound = format!("{}-{}", pair[0], pair[1]);
            *self.compounds.entry(compound).or_default() += 1;
        }
        if !hold_only(char::is_alphabetic) {
            return;
        }
        if let [verb, pronoun] = parts.as_slice()
            && TIED_PRONOUNS.contains(&pronoun.as_str())
            && verb.chars().count() >= 2
        {
            self.tied_pronouns.insert(format!("{verb}-{pronoun}"));
        }
        self.compound_parts.extend(parts);
    }

    pub fn is_word(&self, word: &str) -> bool {
        self.words.contains_key(word) || self.compound_parts.contains(word)
    }

    pub fn confirms_join(&self, line: &str, next: &str) -> bool {
        self.line_end_break(line, next)
            .is_some_and(|cut| cut.soft || self.writes_whole(&cut))
    }

    pub fn cut_word(&self, line: &str, next: &str) -> Option<CutWord> {
        let Some(found) = self.line_end_break(line, next) else {
            return self.cut_compound(line, next);
        };
        let whole = found.soft || self.writes_whole(&found);
        if !whole && hyphen_hangs_before(next) {
            return None;
        }
        let keeps_hyphen = self.keeps_hyphen(&found);
        Some(CutWord {
            doubtful: !whole && !keeps_hyphen && self.is_word(&found.tail),
            rest: found.token,
            keeps_hyphen,
        })
    }

    fn cut_compound(&self, line: &str, next: &str) -> Option<CutWord> {
        let (word, hyphen) = last_word_and_hyphen(line)?;
        let rest = next.split_whitespace().next()?;
        let first = rest.chars().next().filter(|&ch| opens_a_word(ch))?;
        if !word.ends_with(char::is_alphanumeric) || hyphen_hangs_before(next) {
            return None;
        }
        let head = trailing(word, char::is_alphabetic);
        let is_syllable = head.chars().count() >= 2;
        let is_plain_word = is_syllable && head.chars().skip(1).all(char::is_lowercase);
        let is_soft = self.is_soft(hyphen);
        let is_whole = self.writes_joined(word, rest);
        let is_one_word = if is_whole || word.contains('/') || word.contains("www.") {
            true
        } else if is_soft {
            is_syllable && first.is_alphabetic()
        } else if first.is_lowercase() {
            !is_syllable || self.is_word(leading(rest, char::is_alphabetic))
        } else {
            let is_number = !rest.contains(|ch: char| ch.is_alphabetic() || HYPHENS.contains(&ch));
            let name = format!("{head}-{}", leading(rest, char::is_alphanumeric));
            !(is_number && is_plain_word)
                || word.contains(|ch: char| ch.is_ascii_digit())
                || self.compounds.contains_key(&name.to_lowercase())
        };
        is_one_word.then(|| CutWord {
            rest: rest.to_string(),
            keeps_hyphen: !is_soft && !is_whole,
            doubtful: false,
        })
    }

    fn writes_joined(&self, word: &str, rest: &str) -> bool {
        let head = trailing(word, char::is_alphabetic);
        let tail = leading(rest, char::is_alphabetic);
        let is_long = [head, tail].iter().all(|part| part.chars().count() >= 2);
        let in_capitals = [head, tail]
            .iter()
            .all(|part| part.chars().all(char::is_uppercase));
        let is_known_word = is_long
            && (in_capitals || tail.starts_with(char::is_lowercase))
            && self
                .words
                .contains_key(&format!("{head}{tail}").to_lowercase());
        let name = [trailing(word, is_name_char), leading(rest, is_name_char)].concat();
        let is_known_name = !tail.is_empty() && self.code_names.contains(&name);
        let has_typed_hyphen = self
            .compounds
            .contains_key(&format!("{head}-{tail}").to_lowercase());
        is_known_name && name.contains('_') || (is_known_word || is_known_name) && !has_typed_hyphen
    }

    fn is_soft(&self, hyphen: char) -> bool {
        let places = &self.typographic_hyphens;
        let only_cuts_words = places.at_line_ends > places.inside_lines * 10;
        hyphen == SOFT_HYPHEN
            || (hyphen == TYPOGRAPHIC_HYPHEN && only_cuts_words && !self.compounds.is_empty())
    }

    fn line_end_break(&self, line: &str, next: &str) -> Option<Break> {
        let (word, hyphen) = last_word_and_hyphen(line)?;
        let part = trailing(word, |ch| !matches!(ch, '\u{2014}' | '\u{2013}'))
            .trim_start_matches(|ch: char| !ch.is_alphanumeric());
        if !part
            .chars()
            .all(|ch| ch.is_alphabetic() || HYPHENS.contains(&ch))
        {
            return None;
        }
        let head = part.rsplit(HYPHENS).next().unwrap_or_default();
        let token = next.split_whitespace().next().unwrap_or_default();
        let tail = leading(token, char::is_alphabetic);
        (head.chars().count() >= 2 && tail.starts_with(char::is_lowercase)).then(|| Break {
            head: head.to_string(),
            tail: tail.to_string(),
            token: token.to_string(),
            soft: self.is_soft(hyphen),
            chained: head.len() < part.len(),
        })
    }

    fn writes_whole(&self, found: &Break) -> bool {
        let (head, tail) = (found.head.to_lowercase(), found.tail.to_lowercase());
        let hyphenated = self.compounds.get(&format!("{head}-{tail}"));
        self.words
            .get(&format!("{head}{tail}"))
            .is_some_and(|whole| hyphenated.is_none_or(|hyphenated| whole >= hyphenated))
    }

    fn keeps_hyphen(&self, found: &Break) -> bool {
        let (head, tail) = (found.head.to_lowercase(), found.tail.to_lowercase());
        if found.soft || self.writes_whole(found) {
            return false;
        }
        if self.compounds.contains_key(&format!("{head}-{tail}")) {
            return true;
        }
        let acronym = found.head.chars().count() >= 2 && found.head.chars().all(char::is_uppercase);
        let tail_word = (tail.chars().count() >= 3 && self.is_word(&tail))
            || COMPOUND_PARTICLES.contains(&tail.as_str());
        let both_words = self.is_word(&head) && tail_word;
        acronym
            || (both_words && (found.chained || head.chars().count() >= 3))
            || self.ties_a_pronoun(&head, &tail)
    }

    fn ties_a_pronoun(&self, head: &str, tail: &str) -> bool {
        let stressed_end = head.ends_with(['á', 'é', 'ê', 'í', 'ô']) && tail.starts_with('l');
        let known_verb = head.chars().count() >= 3 && self.words.contains_key(head);
        self.tied_pronouns.len() >= MIN_TIED_PRONOUNS
            && TIED_PRONOUNS.contains(&tail)
            && (stressed_end || known_verb)
    }
}

pub struct CutWord {
    pub rest: String,
    pub keeps_hyphen: bool,
    pub doubtful: bool,
}

/// Whether the hyphen that comes before `next` hangs, as in "pre- and post-war", and cuts no word.
pub fn hyphen_hangs_before(next: &str) -> bool {
    let mut words = next.split_whitespace();
    let joining = words.next().unwrap_or_default().to_lowercase();
    JOINING_WORDS.contains(&joining.as_str())
        && (joining != "to" || words.next().is_some_and(|word| word.contains(HYPHENS)))
}

/// Unlike `is_alphanumeric`, leaves out the raised figure that opens a note.
pub fn opens_a_word(ch: char) -> bool {
    ch.is_alphabetic() || ch.is_ascii_digit()
}

struct Break {
    head: String,
    tail: String,
    token: String,
    soft: bool,
    chained: bool,
}

fn last_word_and_hyphen(line: &str) -> Option<(&str, char)> {
    let line = line.trim_end();
    let hyphen = line.chars().next_back().filter(|ch| HYPHENS.contains(ch))?;
    let word = line[..line.len() - hyphen.len_utf8()]
        .rsplit(char::is_whitespace)
        .next()
        .unwrap_or_default();
    Some((word, hyphen))
}

fn leading(word: &str, belongs: fn(char) -> bool) -> &str {
    word.split(|ch| !belongs(ch)).next().unwrap_or_default()
}

fn trailing(word: &str, belongs: fn(char) -> bool) -> &str {
    word.rsplit(|ch| !belongs(ch)).next().unwrap_or_default()
}

fn is_name_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn is_camel_case(name: &str) -> bool {
    name.chars()
        .zip(name.chars().skip(1))
        .any(|(left, right)| left.is_lowercase() && right.is_uppercase())
}
