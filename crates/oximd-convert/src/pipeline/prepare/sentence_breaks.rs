use oximd_core::{is_full_stop, trim_closing_marks};

const HYPHENS: [char; 3] = ['-', '\u{2010}', '\u{ad}'];
const OPENING_MARKS: [char; 8] = ['(', '[', '{', '"', '\'', '\u{201c}', '\u{2018}', '\u{ab}'];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SentenceBreak {
    RunsOn,
    Closed,
    Unclear,
}

pub(crate) fn sentence_break(above: &str, below: &str) -> SentenceBreak {
    let last = trim_closing_marks(above).chars().next_back();
    let first = below
        .trim_start()
        .trim_start_matches(OPENING_MARKS)
        .chars()
        .next();
    let (Some(last), Some(first)) = (last, first) else {
        return SentenceBreak::Unclear;
    };
    let is_closed = is_full_stop(last);
    let runs_on = closes_a_bracket_of(above, below)
        || HYPHENS.contains(&last)
        || matches!(last, ',' | ';') && first.is_alphanumeric()
        || first.is_lowercase() && !is_closed && last != ':';
    if runs_on {
        SentenceBreak::RunsOn
    } else if is_closed && !first.is_lowercase() {
        SentenceBreak::Closed
    } else {
        SentenceBreak::Unclear
    }
}

fn closes_a_bracket_of(above: &str, below: &str) -> bool {
    let mut open = Vec::new();
    for ch in above.chars() {
        match ch {
            '(' => open.push(')'),
            '[' => open.push(']'),
            _ if open.last() == Some(&ch) => {
                open.pop();
            }
            _ => {}
        }
    }
    let mut opened_below = 0;
    let closed = below.chars().find(|ch| match ch {
        '(' | '[' => {
            opened_below += 1;
            false
        }
        ')' | ']' if opened_below > 0 => {
            opened_below -= 1;
            false
        }
        _ => matches!(ch, ')' | ']'),
    });
    closed.is_some() && closed == open.last().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    use super::SentenceBreak::{Closed, RunsOn, Unclear};

    #[test]
    fn a_sentence_runs_on_after_a_cut_word_a_comma_or_no_mark_at_all() {
        for (above, below) in [
            ("the memory of the ma-", "chine is read"),
            ("the river, the lake,", "Vienna and the sea"),
            ("the river, the lake;", "3 more of them"),
            ("where the text goes", "on without a mark"),
            ("where the text goes", "(on without a mark)"),
            ("the \u{201c}river\u{201d}", "goes on"),
        ] {
            assert_eq!(sentence_break(above, below), RunsOn, "{above} / {below}");
        }
    }

    #[test]
    fn a_sentence_runs_on_where_a_bracket_opened_above_is_closed() {
        for (above, below) in [
            ("the river (as told by Smith", "1982) and the sea"),
            ("the river [f(x) of Smith et al.", "1982], and the sea"),
        ] {
            assert_eq!(sentence_break(above, below), RunsOn, "{above} / {below}");
        }
        for (above, below) in [
            ("the river (as told by Smith", "Another one (1982)"),
            ("the river (as told by Smith)", "1982) and the sea"),
            ("the river (as told by Smith", "1982] and the sea"),
        ] {
            assert_eq!(sentence_break(above, below), Unclear, "{above} / {below}");
        }
    }

    #[test]
    fn a_sentence_is_closed_by_a_full_stop_before_anything_but_a_small_letter() {
        for (above, below) in [
            ("It ends here.", "Another one opens"),
            ("Does it end (here?)", "\u{201c}Another one opens"),
            ("It ends here.\u{201d}", "3 more of them"),
        ] {
            assert_eq!(sentence_break(above, below), Closed, "{above} / {below}");
        }
    }

    #[test]
    fn the_words_say_nothing_of_a_capital_after_a_word_or_of_a_colon() {
        for (above, below) in [
            ("as told by Mr. John", "Smith of London"),
            ("as follows:", "the river"),
            ("as told by Smith et al.", "in the report"),
            ("", "the river"),
            ("the river", ""),
        ] {
            assert_eq!(sentence_break(above, below), Unclear, "{above} / {below}");
        }
    }
}
