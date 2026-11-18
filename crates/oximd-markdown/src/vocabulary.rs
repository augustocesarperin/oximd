use std::collections::HashSet;

pub const HYPHENS: [char; 3] = ['-', '\u{2010}', '\u{AD}'];
const SOFT_HYPHEN: char = '\u{AD}';
const TIED_PRONOUNS: [&str; 7] = ["se", "lo", "la", "los", "las", "lhe", "lhes"];
const MIN_TIED_PRONOUNS: usize = 3;
const COMPOUND_PARTICLES: [&str; 6] = ["of", "in", "on", "up", "to", "by"];
pub(crate) const JOINING_WORDS: [&str; 10] =
    ["and", "or", "nor", "to", "e", "ou", "y", "o", "und", "et"];

#[derive(Default)]
pub struct Vocabulary {
    words: HashSet<String>,
    compounds: HashSet<String>,
    compound_parts: HashSet<String>,
    tied_pronouns: HashSet<String>,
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
        let camel_case = token
            .chars()
            .zip(token.chars().skip(1))
            .any(|(left, right)| left.is_lowercase() && right.is_uppercase());
        if camel_case || token.is_empty() {
            return;
        }
        if token.chars().all(char::is_alphabetic) {
            self.words.insert(token.to_lowercase());
            return;
        }
        let parts: Vec<String> = token.split(HYPHENS).map(str::to_lowercase).collect();
        let all_words = parts
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(char::is_alphabetic));
        if parts.len() < 2 || !all_words {
            return;
        }
        if let [verb, pronoun] = parts.as_slice() {
            if TIED_PRONOUNS.contains(&pronoun.as_str()) && verb.chars().count() >= 2 {
                self.tied_pronouns.insert(format!("{verb}-{pronoun}"));
            }
        }
        for pair in parts.windows(2) {
            self.compounds.insert(format!("{}-{}", pair[0], pair[1]));
        }
        self.compound_parts.extend(parts);
    }

    pub fn is_word(&self, word: &str) -> bool {
        self.words.contains(word) || self.compound_parts.contains(word)
    }

    pub fn confirms_join(&self, line: &str, next: &str) -> bool {
        line_end_break(line, next).is_some_and(|cut| cut.soft || self.writes_whole(&cut))
    }

    pub fn cut_word(&self, line: &str, next: &str) -> Option<CutWord> {
        let found = line_end_break(line, next)?;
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

    fn writes_whole(&self, found: &Break) -> bool {
        self.words
            .contains(&format!("{}{}", found.head, found.tail).to_lowercase())
    }

    fn keeps_hyphen(&self, found: &Break) -> bool {
        let (head, tail) = (found.head.to_lowercase(), found.tail.to_lowercase());
        if found.soft || self.writes_whole(found) {
            return false;
        }
        if self.compounds.contains(&format!("{head}-{tail}")) {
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
        let known_verb = head.chars().count() >= 3 && self.words.contains(head);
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

struct Break {
    head: String,
    tail: String,
    token: String,
    soft: bool,
    chained: bool,
}

fn line_end_break(line: &str, next: &str) -> Option<Break> {
    let line = line.trim_end();
    let hyphen = line.chars().next_back().filter(|ch| HYPHENS.contains(ch))?;
    let word = line[..line.len() - hyphen.len_utf8()]
        .rsplit(char::is_whitespace)
        .next()
        .unwrap_or_default()
        .trim_start_matches(|ch: char| !ch.is_alphanumeric());
    if !word
        .chars()
        .all(|ch| ch.is_alphabetic() || HYPHENS.contains(&ch))
    {
        return None;
    }
    let head = word.rsplit(HYPHENS).next().unwrap_or_default();
    let token = next.split_whitespace().next().unwrap_or_default();
    let tail: String = token.chars().take_while(|ch| ch.is_alphabetic()).collect();
    (head.chars().count() >= 2 && tail.chars().next().is_some_and(char::is_lowercase)).then(|| {
        Break {
            head: head.to_string(),
            tail,
            token: token.to_string(),
            soft: hyphen == SOFT_HYPHEN,
            chained: head.len() < word.len(),
        }
    })
}
