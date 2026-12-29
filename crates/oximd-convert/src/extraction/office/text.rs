use std::cmp::Reverse;
use std::rc::Rc;

use crate::extraction::inline::{Inline, link_destination, scripted};

const LONGEST_NUMBER: usize = 12;
type IsMarked = fn(&Look) -> bool;

const MARKS: [(IsMarked, &str); 3] = [
    (|look| look.bold, "**"),
    (|look| look.italic, "*"),
    (|look| look.strike, "~~"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Script {
    #[default]
    None,
    Above,
    Below,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Look {
    pub(super) bold: bool,
    pub(super) italic: bool,
    pub(super) strike: bool,
    pub(super) code: bool,
    pub(super) script: Script,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Breaks {
    Lines,
    Spaces,
    Tags,
}

#[derive(Clone, Debug)]
enum Piece {
    Text(String),
    Atom(String),
    Break,
}

#[derive(Clone, Debug)]
struct Run {
    piece: Piece,
    look: Look,
    link: Option<Rc<str>>,
}

#[derive(Clone, Default, Debug)]
pub(super) struct RichText {
    runs: Vec<Run>,
}

impl RichText {
    pub(super) fn push(&mut self, text: &str, look: Look, link: Option<&Rc<str>>) {
        if text.is_empty() {
            return;
        }
        if let Some(last) = self.runs.last_mut()
            && last.look == look
            && last.link.as_ref() == link
            && let Piece::Text(held) = &mut last.piece
        {
            held.push_str(text);
            return;
        }
        self.add(Piece::Text(text.to_owned()), look, link);
    }

    pub(super) fn push_lines(&mut self, text: &str, look: Look) {
        for (at, line) in text.split('\n').enumerate() {
            if at > 0 {
                self.break_line();
            }
            self.push(line, look, None);
        }
    }

    pub(super) fn lines(&self) -> Vec<Self> {
        let is_break = |run: &Run| matches!(run.piece, Piece::Break);
        let lines = self.runs.split(is_break);
        lines
            .map(|runs| Self {
                runs: runs.to_vec(),
            })
            .collect()
    }

    pub(super) fn push_atom(&mut self, markdown: String, look: Look, link: Option<&Rc<str>>) {
        self.add(Piece::Atom(markdown), look, link);
    }

    pub(super) fn push_formula(&mut self, tex: &str, is_alone: bool) {
        let formula = tex.trim();
        if formula.is_empty() {
            return;
        }
        if is_alone {
            self.break_line();
            self.push_atom(format!("$${formula}$$"), Look::default(), None);
            self.break_line();
            return;
        }
        if tex.starts_with(' ') || self.touches_a_formula() {
            self.push(" ", Look::default(), None);
        }
        self.push_atom(format!("${formula}$"), Look::default(), None);
        if tex.ends_with(' ') {
            self.push(" ", Look::default(), None);
        }
    }

    /// Markdown takes the dollar for the start of a formula only where a word has ended.
    fn touches_a_formula(&self) -> bool {
        match self.runs.last().map(|run| &run.piece) {
            Some(Piece::Text(text)) => text
                .ends_with(|ch: char| ch.is_alphanumeric() || matches!(ch, ',' | ';' | ':' | ')')),
            Some(Piece::Atom(_)) => true,
            Some(Piece::Break) | None => false,
        }
    }

    pub(super) fn set_apart_lone_formula(&mut self) {
        let mut written = self.runs.iter().filter(|run| !run.is_blank());
        let Some(Piece::Atom(formula)) = written.next().map(|run| &run.piece) else {
            return;
        };
        let formula = formula
            .strip_prefix('$')
            .and_then(|formula| formula.strip_suffix('$'))
            .filter(|formula| !formula.starts_with('$'));
        let rest: Option<String> = written
            .map(|run| match &run.piece {
                Piece::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        let (Some(formula), Some(rest)) = (formula, rest) else {
            return;
        };
        let number = rest
            .trim()
            .strip_prefix('(')
            .and_then(|rest| rest.strip_suffix(')'))
            .filter(|number| {
                number.len() <= LONGEST_NUMBER
                    && number.contains(|ch: char| ch.is_ascii_digit())
                    && !number.contains(['(', ')', '$', '{', '}', '\\'])
            });
        let tag = match number {
            Some(number) => format!("\\tag{{{number}}}"),
            None if rest.trim().is_empty() => String::new(),
            None => return,
        };
        let piece = Piece::Atom(format!("$${formula}{tag}$$"));
        self.runs = vec![Run {
            piece,
            look: Look::default(),
            link: None,
        }];
    }

    pub(super) fn break_line(&mut self) {
        self.add(Piece::Break, Look::default(), None);
    }

    fn add(&mut self, piece: Piece, look: Look, link: Option<&Rc<str>>) {
        let link = link.cloned();
        self.runs.push(Run { piece, look, link });
    }

    pub(super) fn is_blank(&self) -> bool {
        self.runs.iter().all(Run::is_blank)
    }

    pub(super) fn plain(&self) -> String {
        let pieces = self.runs.iter().map(|run| match &run.piece {
            Piece::Text(text) | Piece::Atom(text) => text.as_str(),
            Piece::Break => "\n",
        });
        pieces.collect()
    }

    pub(super) fn is_all(&self, test: impl Fn(&Look) -> bool) -> bool {
        let mut written = self.runs.iter().filter(|run| !run.is_blank()).peekable();
        written.peek().is_some() && written.all(|run| test(&run.look))
    }

    pub(super) fn is_text_only(&self) -> bool {
        self.runs
            .iter()
            .all(|run| !matches!(run.piece, Piece::Atom(_)))
    }

    pub(super) fn linked(mut self, url: &Rc<str>) -> Self {
        for run in &mut self.runs {
            run.link = Some(Rc::clone(url));
        }
        self
    }

    pub(super) fn in_bold(mut self) -> Self {
        for run in &mut self.runs {
            run.look.bold = true;
        }
        self
    }

    pub(super) fn without_marks(mut self) -> Self {
        for run in &mut self.runs {
            run.look.bold = false;
            run.look.italic = false;
        }
        self
    }

    pub(super) fn take_sign(&mut self, signs: [char; 2]) -> Option<char> {
        let first = self.runs.iter_mut().find(|run| !run.is_blank())?;
        let Piece::Text(text) = &mut first.piece else {
            return None;
        };
        let sign = text.chars().next().filter(|sign| signs.contains(sign))?;
        text.remove(0);
        Some(sign)
    }

    pub(super) fn take_first(&mut self, is_wanted: impl Fn(char, char) -> bool) -> Option<char> {
        let mut signs = self.runs.iter().flat_map(|run| {
            match &run.piece {
                Piece::Text(text) => text.as_str(),
                _ => "\n",
            }
            .chars()
        });
        let sign = signs.next()?;
        let next = signs.next()?;
        if !is_wanted(sign, next) {
            return None;
        }
        let mut taken = 0;
        for run in &mut self.runs {
            if let Piece::Text(text) = &mut run.piece {
                while taken < 2 && !text.is_empty() {
                    text.remove(0);
                    taken += 1;
                }
            }
        }
        Some(sign)
    }

    pub(super) fn markdown(&self, breaks: Breaks) -> String {
        let runs = tidied(&self.runs);
        let mut inline = Inline::default();
        for group in runs.chunk_by(|a, b| a.link == b.link) {
            match &group[0].link {
                Some(url) => write_link(&mut inline, group, url),
                None => write_runs(&mut inline, group),
            }
        }
        let text = inline.take();
        match breaks {
            Breaks::Lines => text,
            Breaks::Spaces => text.replace('\n', " ").replace("$$", "$"),
            Breaks::Tags => text.replace('\n', "<br>").replace("$$", "$"),
        }
    }
}

impl Run {
    fn is_blank(&self) -> bool {
        match &self.piece {
            Piece::Text(text) => text.chars().all(char::is_whitespace),
            Piece::Atom(_) => false,
            Piece::Break => true,
        }
    }
}

fn tidied(runs: &[Run]) -> Vec<Run> {
    let mut runs = with_whole_scripts(&with_joined_scripts(runs));
    let mut looks_after = vec![None; runs.len()];
    for at in (1..runs.len()).rev() {
        looks_after[at - 1] = match runs[at].is_blank() {
            true => looks_after[at],
            false => Some(runs[at].look),
        };
    }
    for at in 0..runs.len() {
        let is_script = runs[at].look.script != Script::None;
        if is_script || runs[at].is_blank() {
            let before = at.checked_sub(1).map(|at| runs[at].look);
            let around = shared(before, looks_after[at]);
            if is_script {
                runs[at].look.bold |= around.bold;
                runs[at].look.italic |= around.italic;
            } else {
                runs[at].look = around;
            }
        }
    }
    for (mark, _) in MARKS {
        for at in 1..runs.len() {
            let (left, right) = runs.split_at_mut(at);
            fit(&mut left[at - 1], &mut right[0], mark);
        }
    }
    runs.retain(|run| !matches!(&run.piece, Piece::Text(text) if text.is_empty()));
    runs
}

/// An exponent with an italic letter in it is still one exponent.
fn with_joined_scripts(runs: &[Run]) -> Vec<Run> {
    let mut joined: Vec<Run> = Vec::with_capacity(runs.len());
    for run in runs {
        if run.look.script != Script::None
            && let Some(last) = joined.last_mut()
            && last.look.script == run.look.script
            && last.link == run.link
            && let (Piece::Text(held), Piece::Text(text)) = (&mut last.piece, &run.piece)
        {
            held.push_str(text);
            last.look.bold &= run.look.bold;
            last.look.italic &= run.look.italic;
            last.look.strike &= run.look.strike;
            last.look.code &= run.look.code;
        } else {
            joined.push(run.clone());
        }
    }
    joined
}

/// What follows an index is often set as small as the index: "x_(1,)" is an index and a comma.
fn with_whole_scripts(runs: &[Run]) -> Vec<Run> {
    let mut whole = Vec::with_capacity(runs.len());
    for run in runs {
        let mut run = run.clone();
        let mut after = String::new();
        if run.look.script != Script::None
            && let Piece::Text(text) = &mut run.piece
        {
            let is_after = |ch: char| ch.is_whitespace() || matches!(ch, ',' | ';' | '.' | ':');
            after = text.split_off(text.trim_end_matches(is_after).len());
        }
        let rest = Run {
            piece: Piece::Text(after),
            look: Look {
                script: Script::None,
                ..run.look
            },
            link: run.link.clone(),
        };
        whole.extend(
            [run, rest]
                .into_iter()
                .filter(|run| !matches!(&run.piece, Piece::Text(text) if text.is_empty())),
        );
    }
    whole
}

fn shared(before: Option<Look>, after: Option<Look>) -> Look {
    let (Some(before), Some(after)) = (before, after) else {
        return Look::default();
    };
    Look {
        bold: before.bold && after.bold,
        italic: before.italic && after.italic,
        strike: before.strike && after.strike,
        ..Look::default()
    }
}

/// A mark must not stand between a sign and a letter: Markdown would print it.
fn fit(left: &mut Run, right: &mut Run, is_marked: IsMarked) {
    if is_marked(&left.look) == is_marked(&right.look) || left.link != right.link {
        return;
    }
    let (Piece::Text(before), Piece::Text(after)) = (&mut left.piece, &mut right.piece) else {
        return;
    };
    let is_letter = |ch: char| ch.is_alphanumeric();
    let is_sign = |ch: char| !ch.is_alphanumeric() && !ch.is_whitespace();
    if is_marked(&left.look) && after.starts_with(is_letter) {
        let kept = before.trim_end_matches(is_sign).len();
        after.insert_str(0, &before[kept..]);
        before.truncate(kept);
    } else if is_marked(&right.look) && before.ends_with(is_letter) {
        let kept = after.trim_start_matches(is_sign).len();
        let signs = after.len() - kept;
        before.push_str(&after[..signs]);
        after.replace_range(..signs, "");
    }
}

fn write_link(inline: &mut Inline, runs: &[Run], url: &str) {
    let mut label = Inline::default();
    write_runs(&mut label, runs);
    let (leading, trailing) = (label.leading, label.space);
    let label = label.take().replace('\n', " ");
    if leading {
        inline.space();
    }
    if label == url || url.strip_prefix("mailto:") == Some(label.as_str()) {
        inline.push_atom(&label);
    } else if !label.is_empty() {
        inline.push_atom(&format!("[{label}]({})", link_destination(url)));
    }
    if trailing {
        inline.space();
    }
}

fn write_runs(inline: &mut Inline, runs: &[Run]) {
    let mut open: Vec<usize> = Vec::new();
    for (at, run) in runs.iter().enumerate() {
        let is_wanted = |mark: usize| (MARKS[mark].0)(&run.look);
        if let Some(kept) = open.iter().position(|&mark| !is_wanted(mark)) {
            open.drain(kept..).for_each(|_| inline.close());
        }
        let mut missing: Vec<usize> = (0..MARKS.len())
            .filter(|mark| is_wanted(*mark) && !open.contains(mark))
            .collect();
        missing.sort_by_key(|&mark| {
            let marked = |run: &&Run| (MARKS[mark].0)(&run.look);
            Reverse(runs[at..].iter().take_while(marked).count())
        });
        for mark in missing {
            inline.open(MARKS[mark].1);
            open.push(mark);
        }
        write_piece(inline, run);
    }
    open.iter().for_each(|_| inline.close());
}

fn write_piece(inline: &mut Inline, run: &Run) {
    match &run.piece {
        Piece::Break => inline.line_break(),
        Piece::Atom(markdown) => inline.push_atom(markdown),
        Piece::Text(text) if run.look.code && !run.is_blank() => {
            if text.starts_with(char::is_whitespace) {
                inline.space();
            }
            inline.push_code(text.trim());
            if text.ends_with(char::is_whitespace) {
                inline.space();
            }
        }
        Piece::Text(text) if run.look.script != Script::None && !run.is_blank() => {
            let mut inner = Inline::default();
            inner.push_text(text.trim());
            let sign = if run.look.script == Script::Above {
                '^'
            } else {
                '_'
            };
            inline.push_atom(&scripted(&inner.take(), sign));
            if text.ends_with(char::is_whitespace) {
                inline.space();
            }
        }
        Piece::Text(text) => inline.push_text(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Look = Look {
        bold: false,
        italic: false,
        strike: false,
        code: false,
        script: Script::None,
    };
    const BOLD: Look = Look {
        bold: true,
        ..PLAIN
    };
    const ITALIC: Look = Look {
        italic: true,
        ..PLAIN
    };
    const BOTH: Look = Look {
        bold: true,
        italic: true,
        ..PLAIN
    };
    const CODE: Look = Look {
        code: true,
        ..PLAIN
    };

    fn written(runs: &[(&str, Look)]) -> String {
        let mut text = RichText::default();
        for (run, look) in runs {
            text.push(run, *look, None);
        }
        text.markdown(Breaks::Lines)
    }

    #[test]
    fn marks_hug_the_words_and_nest_the_longest_outside() {
        assert_eq!(
            written(&[("A ", PLAIN), ("bold ", BOLD), ("word", PLAIN)]),
            "A **bold** word"
        );
        assert_eq!(
            written(&[("a", BOLD), (" ", PLAIN), ("b", BOLD), (" c", PLAIN)]),
            "**a b** c"
        );
        assert_eq!(
            written(&[("one ", BOTH), ("two", ITALIC), (" three", PLAIN)]),
            "***one** two* three"
        );
        assert_eq!(
            written(&[("one ", BOLD), ("two", BOTH), (" three", BOLD)]),
            "**one *two* three**"
        );
    }

    #[test]
    fn an_index_takes_the_marks_around_it_and_leaves_the_comma_behind_it() {
        let below = |look: Look| Look {
            script: Script::Below,
            ..look
        };
        let runs = [
            ("R", ITALIC),
            ("1, ", below(PLAIN)),
            ("R", ITALIC),
            ("n", below(PLAIN)),
            (" = r", ITALIC),
        ];
        assert_eq!(written(&runs), "*R*_1, *R_n = r*");
        assert_eq!(
            written(&[("t", PLAIN), ("1,2", below(PLAIN)), ("[A]", PLAIN)]),
            "t_(1,2)[A]"
        );
    }

    #[test]
    fn an_exponent_set_in_several_looks_is_one_exponent() {
        let above = |look: Look| Look {
            script: Script::Above,
            ..look
        };
        let runs = [
            ("e", ITALIC),
            ("ln(", above(PLAIN)),
            ("n", above(ITALIC)),
            (")", above(PLAIN)),
            (" = ", PLAIN),
            ("n", ITALIC),
        ];
        assert_eq!(written(&runs), "*e*^(ln(n)) = *n*");
    }

    #[test]
    fn a_mark_never_stands_between_a_sign_and_a_letter() {
        assert_eq!(
            written(&[("Note:", BOLD), ("read it", PLAIN)]),
            "**Note**:read it"
        );
        assert_eq!(
            written(&[("see", PLAIN), ("(all)", BOLD), (" now", PLAIN)]),
            "see(**all)** now"
        );
        assert_eq!(
            written(&[("Note:", BOLD), (" read it", PLAIN)]),
            "**Note:** read it"
        );
        assert_eq!(written(&[("*", BOLD), ("a", PLAIN)]), r"\*a");
    }

    #[test]
    fn links_code_and_scripts_are_written_as_markdown() {
        let mut text = RichText::default();
        let url: Rc<str> = Rc::from("https://a.org/x (1)");
        text.push("See ", PLAIN, None);
        text.push("the ", PLAIN, Some(&url));
        text.push("site", BOLD, Some(&url));
        text.push(" and run ", PLAIN, None);
        text.push("ls -l", CODE, None);
        text.push(", m", PLAIN, None);
        text.push(
            "2",
            Look {
                script: Script::Above,
                ..PLAIN
            },
            None,
        );
        assert_eq!(
            text.markdown(Breaks::Lines),
            "See [the **site**](https://a.org/x%20%281%29) and run `ls -l`, m^2"
        );
        let mut bare = RichText::default();
        let url: Rc<str> = Rc::from("mailto:a@b.org");
        bare.push("a@b.org", PLAIN, Some(&url));
        assert_eq!(bare.markdown(Breaks::Lines), "a@b.org");
    }

    #[test]
    fn a_break_is_a_line_a_space_or_a_tag() {
        let mut text = RichText::default();
        text.push("one", PLAIN, None);
        text.break_line();
        text.push("two", PLAIN, None);
        assert_eq!(text.markdown(Breaks::Lines), "one\ntwo");
        assert_eq!(text.markdown(Breaks::Spaces), "one two");
        assert_eq!(text.markdown(Breaks::Tags), "one<br>two");
    }
}
