use std::borrow::Cow;
use std::iter::Peekable;
use std::str::Chars;

mod dates;
mod numbers;

use dates::DatePart;
use numbers::{Decimal, general};

const LONGEST_CODE: usize = 255;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Compare {
    Less,
    LessOrEqual,
    Equal,
    Different,
    MoreOrEqual,
    More,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Literal(String),
    Digit(char),
    Point,
    Comma,
    Percent,
    Exponent { has_plus: bool },
    Slash,
    Text,
    General,
    Date(DatePart),
}

#[derive(Debug, Default)]
struct Section {
    condition: Option<(Compare, f64)>,
    language: u32,
    tokens: Vec<Token>,
}

#[derive(Debug)]
pub(super) struct Format {
    sections: Vec<Section>,
}

impl Format {
    pub(super) fn new(code: &str) -> Self {
        let is_too_long = code.chars().nth(LONGEST_CODE).is_some();
        let code = if is_too_long { "General" } else { code };
        let mut chars = code.chars().peekable();
        let mut sections = vec![Section::read(&mut chars)];
        while chars.next_if_eq(&';').is_some() {
            sections.push(Section::read(&mut chars));
        }
        Self { sections }
    }

    pub(super) fn is_date(&self) -> bool {
        self.sections[0].has_date()
    }

    pub(super) fn text<'t>(&self, text: &'t str) -> Cow<'t, str> {
        let last = &self.sections[self.sections.len() - 1];
        let has_place = last.is_for_texts();
        if !has_place && self.sections.len() < 4 || last.tokens == [Token::Text] {
            return text.into();
        }
        let pieces = last.tokens.iter().map(|token| match token {
            Token::Literal(literal) => literal.as_str(),
            Token::Text | Token::General => text,
            _ => "",
        });
        tidy(&pieces.collect::<String>()).into()
    }

    pub(super) fn number(&self, value: f64, starts_in_1904: bool) -> String {
        let Some((section, is_signed)) = self.section_for(value) else {
            return general(value);
        };
        if section.has_date() {
            let date = dates::written(&section.tokens, value, starts_in_1904, section.language);
            return date.map_or_else(|| general(value), |date| tidy(&date));
        }
        let text = section.number(value.abs());
        let is_signed = is_signed || section.is_general_without_a_sign();
        let sign = if is_signed && value < 0.0 { "-" } else { "" };
        tidy(&format!("{sign}{text}"))
    }

    fn section_for(&self, value: f64) -> Option<(&Section, bool)> {
        let has_one_for_texts = self.sections.last().is_some_and(Section::is_for_texts);
        let count = self.sections.len() - usize::from(has_one_for_texts);
        let numbers = &self.sections[..count.min(3)];
        if numbers.iter().any(|section| section.condition.is_some()) {
            let at = numbers.iter().position(|section| section.takes(value));
            let section = &numbers[at?];
            let covers_both_signs =
                section
                    .condition
                    .is_none_or(|(compare, limit)| match compare {
                        Compare::Less | Compare::LessOrEqual => limit > 0.0,
                        _ => limit < 0.0,
                    });
            return Some((section, covers_both_signs || at == Some(0)));
        }
        Some(match numbers {
            [_, negative, ..] if value < 0.0 => (negative, false),
            [_, _, zero] if value == 0.0 => (zero, false),
            [positive, ..] => (positive, true),
            [] => return None,
        })
    }
}

/// A date that the file leaves to the settings of each computer is written year first.
pub(super) fn date_of_the_machine(
    value: f64,
    starts_in_1904: bool,
    has_day: bool,
    has_time: bool,
) -> String {
    let date = dates::neutral(value, starts_in_1904, has_day, has_time);
    date.unwrap_or_else(|| general(value))
}

impl Section {
    fn read(chars: &mut Peekable<Chars<'_>>) -> Self {
        let mut section = Self::default();
        while let Some(ch) = chars.next_if(|&ch| ch != ';') {
            match ch {
                '"' => {
                    let text = chars.by_ref().take_while(|&ch| ch != '"').collect();
                    section.tokens.push(Token::Literal(text));
                }
                '\\' | '!' => section.tokens.extend(chars.next().map(literal)),
                '_' => {
                    chars.next();
                    section.tokens.push(literal(' '));
                }
                '*' => {
                    if chars.next() == Some(' ') {
                        section.tokens.push(literal(' '));
                    }
                }
                '[' => {
                    let inner: String = chars.by_ref().take_while(|&ch| ch != ']').collect();
                    section.bracket(&inner);
                }
                '0' | '#' | '?' => section.tokens.push(Token::Digit(ch)),
                '.' => section.tokens.push(Token::Point),
                ',' => section.tokens.push(Token::Comma),
                '%' => section.tokens.push(Token::Percent),
                '/' => section.tokens.push(Token::Slash),
                '@' => section.tokens.push(Token::Text),
                'E' | 'e' if matches!(chars.peek(), Some('+' | '-')) => {
                    let has_plus = chars.next() == Some('+');
                    section.tokens.push(Token::Exponent { has_plus });
                }
                'G' | 'g' if follows(chars, "eneral") => section.tokens.push(Token::General),
                'A' | 'a' if follows(chars, "m/pm") => {
                    section.tokens.push(Token::Date(DatePart::HalfOfDay(2)));
                }
                'A' | 'a' if follows(chars, "/p") => {
                    section.tokens.push(Token::Date(DatePart::HalfOfDay(1)));
                }
                'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' | 'e' | 'b' | 'B' => {
                    let mut count = 1;
                    while chars
                        .next_if(|next| next.eq_ignore_ascii_case(&ch))
                        .is_some()
                    {
                        count += 1;
                    }
                    let part = DatePart::of(ch.to_ascii_lowercase(), count);
                    section.tokens.push(Token::Date(part));
                }
                'g' => {}
                ch => section.tokens.push(literal(ch)),
            }
        }
        dates::tell_minutes_from_months(&mut section.tokens);
        dates::put_the_year_first(&mut section.tokens);
        section
    }

    fn bracket(&mut self, inner: &str) {
        if let Some(currency) = inner.strip_prefix('$') {
            let (sign, language) = currency.rsplit_once('-').unwrap_or((currency, ""));
            self.language = u32::from_str_radix(language, 16).unwrap_or(0) & 0xFFFF;
            self.tokens.push(Token::Literal(sign.to_owned()));
            return;
        }
        let letters = inner.to_ascii_lowercase();
        if let Some(letter @ ('h' | 'm' | 's')) = letters.chars().next()
            && letters.chars().all(|ch| ch == letter)
        {
            let part = DatePart::Elapsed(letter, letters.len());
            self.tokens.push(Token::Date(part));
            return;
        }
        let compare = [
            ("<=", Compare::LessOrEqual),
            (">=", Compare::MoreOrEqual),
            ("<>", Compare::Different),
            ("<", Compare::Less),
            (">", Compare::More),
            ("=", Compare::Equal),
        ];
        let condition = compare.into_iter().find_map(|(sign, compare)| {
            let limit = inner.strip_prefix(sign)?.trim().parse().ok()?;
            Some((compare, limit))
        });
        self.condition = condition.or(self.condition);
    }

    fn takes(&self, value: f64) -> bool {
        self.condition.is_none_or(|(compare, limit)| match compare {
            Compare::Less => value < limit,
            Compare::LessOrEqual => value <= limit,
            Compare::Equal => value == limit,
            Compare::Different => value != limit,
            Compare::MoreOrEqual => value >= limit,
            Compare::More => value > limit,
        })
    }

    fn is_for_texts(&self) -> bool {
        self.tokens.contains(&Token::Text)
    }

    fn is_general_without_a_sign(&self) -> bool {
        let is_a_sign =
            |token: &Token| matches!(token, Token::Literal(text) if text.contains(['-', '(']));
        self.tokens.contains(&Token::General) && !self.tokens.iter().any(is_a_sign)
    }

    fn has_date(&self) -> bool {
        self.tokens
            .iter()
            .any(|token| matches!(token, Token::Date(_)))
    }

    fn number(&self, value: f64) -> String {
        if self.tokens.contains(&Token::General) {
            let pieces = self.tokens.iter().map(|token| match token {
                Token::Literal(text) => text.clone(),
                Token::General => general(value),
                Token::Percent => "%".to_owned(),
                _ => String::new(),
            });
            return pieces.collect();
        }
        let slash = self.tokens.iter().position(|token| *token == Token::Slash);
        let is_digit = |token: &Token| matches!(token, Token::Digit(_));
        if let Some(slash) = slash
            && self.tokens[..slash].iter().any(is_digit)
        {
            return numbers::fraction(&self.tokens, slash, value);
        }
        let exponent = self
            .tokens
            .iter()
            .position(|token| matches!(token, Token::Exponent { .. }));
        match exponent {
            Some(exponent) => numbers::scientific(&self.tokens, exponent, value),
            None => {
                let percents = self.tokens.iter().filter(|token| **token == Token::Percent);
                let shift = 2 * percents.count() as i32;
                numbers::plain(&self.tokens, Decimal::of(value).shifted(shift))
            }
        }
    }
}

fn literal(ch: char) -> Token {
    Token::Literal(ch.to_string())
}

fn follows(chars: &mut Peekable<Chars<'_>>, word: &str) -> bool {
    let mut ahead = chars.clone();
    let is_there = word.chars().all(|ch| {
        ahead
            .next()
            .is_some_and(|next| next.eq_ignore_ascii_case(&ch))
    });
    if is_there {
        *chars = ahead;
    }
    is_there
}

fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(code: &str, value: f64) -> String {
        Format::new(code).number(value, false)
    }

    #[test]
    fn digits_and_separators_stand_where_the_format_puts_them() {
        for (code, value, expected) in [
            ("0", 1234.5, "1235"),
            ("0.00", 1.005, "1.01"),
            ("#,##0.00", 1234567.891, "1,234,567.89"),
            ("#,##0", -1234.0, "-1,234"),
            ("0,000", 5.0, "0,005"),
            ("#.##", 0.5, ".5"),
            ("0.0#", 2.0, "2.0"),
            ("000-00-0000", 123456789.0, "123-45-6789"),
            ("(###) ###-####", 5551234567.0, "(555) 123-4567"),
            ("0.0,,\" M\"", 12_345_678.0, "12.3 M"),
            ("00000", 42.0, "00042"),
            ("0", 1e20, "100000000000000000000"),
        ] {
            assert_eq!(shown(code, value), expected, "{code}");
        }
    }

    #[test]
    fn percent_powers_and_fractions() {
        for (code, value, expected) in [
            ("0%", 0.256, "26%"),
            ("0.0%", 0.0705, "7.1%"),
            ("0.00E+00", 12345.0, "1.23E+04"),
            ("0.00E+00", 0.00012, "1.20E-04"),
            ("##0.0E+0", 12345.0, "12.3E+3"),
            ("0E-0", 0.05, "5E-2"),
            ("# ?/?", 1.25, "1 1/4"),
            ("# ??/??", 0.333, "1/3"),
            ("# ?/8", 2.5, "2 4/8"),
            ("# ?/?", 3.0, "3"),
            ("?/?", 1.5, "3/2"),
        ] {
            assert_eq!(shown(code, value), expected, "{code}");
        }
    }

    #[test]
    fn a_section_is_chosen_by_the_sign_or_by_its_condition() {
        let accounting = "_($* #,##0.00_);_($* \\(#,##0.00\\);_($* \"-\"??_);_(@_)";
        assert_eq!(shown(accounting, 1234.5), "$ 1,234.50");
        assert_eq!(shown(accounting, -1234.5), "$ (1,234.50)");
        assert_eq!(shown(accounting, 0.0), "$ -");
        assert_eq!(Format::new(accounting).text("n/a"), "n/a");
        let sized = "[>=1000000]0.0,,\"M\";[>=1000]0.0,\"K\";0";
        assert_eq!(shown(sized, 2_500_000.0), "2.5M");
        assert_eq!(shown(sized, 1500.0), "1.5K");
        assert_eq!(shown(sized, -7.0), "-7");
        assert_eq!(shown("[Red]0;[Blue]-0", -3.0), "-3");
        assert_eq!(shown("@", -12.5), "-12.5");
        assert_eq!(shown("0.0;@", -12.5), "-12.5");
        assert_eq!(shown("0.0;\"none\";@", 0.0), "0.0");
        assert_eq!(shown("General;[Red]General", -25.0), "-25");
        assert_eq!(shown("General;(General)", -25.0), "(25)");
        assert_eq!(Format::new("0;0;0;General").text("n/a"), "n/a");
        assert_eq!(shown(";;;", 5.0), "");
        assert_eq!(Format::new(";;;").text("x"), "");
        assert_eq!(Format::new("\"Dept. \"@").text("Sales"), "Dept. Sales");
        assert_eq!(Format::new("0.00").text("Sales"), "Sales");
    }

    #[test]
    fn currencies_come_from_brackets_quotes_or_signs() {
        assert_eq!(shown("[$€-407] #,##0.00", 5.0), "€ 5.00");
        assert_eq!(shown("\"R$\" #,##0.00", 1234.5), "R$ 1,234.50");
        assert_eq!(shown("$#,##0", 99.6), "$100");
        assert_eq!(shown("General\" kg\"", 2.5), "2.5 kg");
    }

    #[test]
    fn a_number_without_a_format_is_written_as_the_cell_shows_it() {
        for (value, expected) in [
            (0.1 + 0.2, "0.3"),
            (1.0 / 3.0, "0.333333333"),
            (2.23606797749979, "2.236067977"),
            (1234567.891234, "1234567.891"),
            (-2.0, "-2"),
            (7891234567895.0, "7891234567895"),
            (0.00001234, "0.00001234"),
            (0.0000012345678, "1.23457E-06"),
            (0.0001234, "0.0001234"),
            (1.5e20, "1.5E+20"),
            (123456789012.5, "1.23457E+11"),
            (0.0, "0"),
        ] {
            assert_eq!(shown("General", value), expected);
        }
    }

    #[test]
    fn a_format_longer_than_excel_takes_is_none() {
        assert_eq!(shown(&"0".repeat(LONGEST_CODE), 7.0).len(), LONGEST_CODE);
        assert_eq!(shown(&"0".repeat(LONGEST_CODE + 1), 7.0), "7");
    }

    #[test]
    fn a_broken_format_never_panics() {
        for code in [
            "",
            "\"open",
            "[",
            "[$",
            "\\",
            "_",
            "*",
            "E+",
            "0E+",
            "/",
            "?/",
            "0/0",
            ";",
            ";;;;;",
            ".",
            ",",
            ",,,",
            "0,",
            "%%%%%%%%%%",
            "[>",
            "[h",
            "#/#/#",
            "@@",
            "é0ç",
            "0.0.0.0",
        ] {
            let format = Format::new(code);
            for value in [0.0, -1.5, 1e300, -1e-300, f64::MAX, f64::NAN, f64::INFINITY] {
                format.number(value, false);
            }
            format.text("x");
        }
    }
}
