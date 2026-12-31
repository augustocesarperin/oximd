use super::Token;

const EXACT_DIGITS: usize = 15;
const GENERAL_DECIMALS: i32 = 9;
const LONGEST_NUMBER: i32 = 400;

/// The value in the fifteen decimal digits that Excel keeps: 0.digits × 10^point.
#[derive(Clone, Debug)]
pub(super) struct Decimal {
    digits: Vec<u8>,
    point: i32,
}

impl Decimal {
    pub(super) fn of(value: f64) -> Self {
        let text = format!("{:.*e}", EXACT_DIGITS - 1, value.abs());
        let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        let digits = mantissa
            .bytes()
            .filter(u8::is_ascii_digit)
            .map(|digit| digit - b'0')
            .collect();
        let decimal = Self {
            digits,
            point: exponent.parse::<i32>().unwrap_or(0) + 1,
        };
        decimal.trimmed()
    }

    fn trimmed(mut self) -> Self {
        while self.digits.last() == Some(&0) {
            self.digits.pop();
        }
        if self.digits.is_empty() {
            self.point = 0;
        }
        self
    }

    pub(super) fn shifted(mut self, by: i32) -> Self {
        if !self.digits.is_empty() {
            self.point += by;
        }
        self
    }

    fn is_zero(&self) -> bool {
        self.digits.is_empty()
    }

    fn rounded(mut self, decimals: i32) -> Self {
        let kept = self.point + decimals;
        if kept < 0 {
            self.digits.clear();
            return self.trimmed();
        }
        let kept = kept as usize;
        if kept >= self.digits.len() {
            return self;
        }
        let rounds_up = self.digits[kept] >= 5;
        self.digits.truncate(kept);
        if rounds_up {
            while self.digits.last() == Some(&9) {
                self.digits.pop();
            }
            match self.digits.last_mut() {
                Some(digit) => *digit += 1,
                None => {
                    self.digits.push(1);
                    self.point += 1;
                    if kept == 0 {
                        self.point = 1 - decimals;
                    }
                }
            }
        }
        self.trimmed()
    }

    fn integer(&self) -> String {
        let digit = |at: i32| self.digits.get(at as usize).copied().unwrap_or(0);
        let digits = (0..self.point.min(LONGEST_NUMBER)).map(|at| char::from(b'0' + digit(at)));
        digits.collect()
    }

    fn fraction(&self) -> String {
        let zeros = (-self.point).clamp(0, LONGEST_NUMBER) as usize;
        let from = self.point.max(0) as usize;
        let digits = self.digits.get(from..).unwrap_or_default();
        let digits = digits.iter().map(|&digit| char::from(b'0' + digit));
        let digits: String = digits.collect();
        if digits.is_empty() {
            digits
        } else {
            "0".repeat(zeros) + &digits
        }
    }
}

pub(super) fn general(value: f64) -> String {
    if !value.is_finite() {
        return "#NUM!".to_owned();
    }
    let sign = if value < 0.0 { "-" } else { "" };
    let decimal = Decimal::of(value);
    let is_whole = decimal.digits.len() as i32 <= decimal.point;
    let decimals = decimal.digits.len() as i32 - decimal.point;
    let plain = |decimal: Decimal| {
        let (integer, fraction) = (decimal.integer(), decimal.fraction());
        let integer = if integer.is_empty() { "0" } else { &integer };
        let point = if fraction.is_empty() { "" } else { "." };
        format!("{sign}{integer}{point}{fraction}")
    };
    match decimal.point {
        _ if decimal.is_zero() => "0".to_owned(),
        12..=15 if is_whole => plain(decimal),
        ..=0 if decimals <= GENERAL_DECIMALS => plain(decimal),
        -3..=0 => plain(decimal.rounded(GENERAL_DECIMALS)),
        1..=11 => {
            let decimals = (GENERAL_DECIMALS + 1 - decimal.point).max(0);
            plain(decimal.rounded(decimals))
        }
        _ => {
            let mut exponent = decimal.point - 1;
            let mantissa = decimal.shifted(-exponent).rounded(5);
            let mantissa = if mantissa.point > 1 {
                exponent += 1;
                mantissa.shifted(-1)
            } else {
                mantissa
            };
            let (first, rest) = (mantissa.integer(), mantissa.fraction());
            let point = if rest.is_empty() { "" } else { "." };
            let way = if exponent < 0 { '-' } else { '+' };
            format!("{sign}{first}{point}{rest}E{way}{:02}", exponent.abs())
        }
    }
}

struct Places<'t> {
    integer: &'t [Token],
    has_point: bool,
    fraction: &'t [Token],
}

impl<'t> Places<'t> {
    fn of(tokens: &'t [Token]) -> Self {
        let point = tokens.iter().position(|token| *token == Token::Point);
        Self {
            integer: &tokens[..point.unwrap_or(tokens.len())],
            has_point: point.is_some(),
            fraction: point.map_or(&[], |point| &tokens[point + 1..]),
        }
    }

    fn decimals(&self) -> i32 {
        count_digits(self.fraction) as i32
    }

    /// Commas after the last digit divide by a thousand, the others part the thousands.
    fn scale(&self) -> i32 {
        let after_last = |tokens: &[Token]| {
            let last = tokens.iter().rposition(is_digit).map_or(0, |last| last + 1);
            let commas = tokens[last..].iter();
            commas.filter(|token| **token == Token::Comma).count() as i32
        };
        3 * (after_last(self.integer) + after_last(self.fraction))
    }

    fn parts_thousands(&self) -> bool {
        let first = self.integer.iter().position(is_digit);
        let last = self.integer.iter().rposition(is_digit);
        let (Some(first), Some(last)) = (first, last) else {
            return false;
        };
        self.integer[first..last].contains(&Token::Comma)
    }
}

fn is_digit(token: &Token) -> bool {
    matches!(token, Token::Digit(_))
}

fn count_digits(tokens: &[Token]) -> usize {
    tokens.iter().filter(|token| is_digit(token)).count()
}

fn other(token: &Token) -> &str {
    match token {
        Token::Literal(text) => text,
        Token::Percent => "%",
        Token::Slash => "/",
        _ => "",
    }
}

pub(super) fn plain(tokens: &[Token], value: Decimal) -> String {
    let places = Places::of(tokens);
    let value = value.shifted(-places.scale()).rounded(places.decimals());
    let whole = value.integer();
    let mut out = integer(places.integer, &whole, places.parts_thousands());
    if count_digits(places.integer) == 0 && places.decimals() > 0 {
        out.push_str(&whole);
    }
    if places.has_point {
        out.push('.');
    }
    let digits: Vec<char> = value.fraction().chars().collect();
    let mut next = digits.iter();
    for token in places.fraction {
        match token {
            Token::Digit(place) => match next.next() {
                Some(digit) => out.push(*digit),
                None if *place == '0' => out.push('0'),
                None => {}
            },
            token => out.push_str(other(token)),
        }
    }
    out
}

fn integer(tokens: &[Token], digits: &str, parts_thousands: bool) -> String {
    let mut left: Vec<char> = digits.chars().collect();
    let mut places = count_digits(tokens);
    let mut written = 0;
    let mut out: Vec<String> = Vec::new();
    for token in tokens.iter().rev() {
        let Token::Digit(place) = token else {
            out.push(other(token).to_owned());
            continue;
        };
        places -= 1;
        let mut here = Vec::new();
        loop {
            let digit = left
                .pop()
                .or((*place == '0' && here.is_empty()).then_some('0'));
            let Some(digit) = digit else {
                break;
            };
            if parts_thousands && written > 0 && written % 3 == 0 {
                here.push(',');
            }
            here.push(digit);
            written += 1;
            if places > 0 || left.is_empty() {
                break;
            }
        }
        out.push(here.into_iter().rev().collect());
    }
    out.into_iter().rev().collect()
}

pub(super) fn scientific(tokens: &[Token], at: usize, value: f64) -> String {
    let (mantissa, power) = (&tokens[..at], &tokens[at + 1..]);
    let places = Places::of(mantissa);
    let step = count_digits(places.integer).max(1) as i32;
    let decimal = Decimal::of(value);
    let exponent_of = |point: i32| match step {
        1 => point - 1,
        step => (point - 1).div_euclid(step) * step,
    };
    let mut exponent = if decimal.is_zero() {
        0
    } else {
        exponent_of(decimal.point)
    };
    let mut shown = decimal
        .clone()
        .shifted(-exponent)
        .rounded(places.decimals());
    if shown.point > step {
        exponent += step;
        shown = decimal.shifted(-exponent).rounded(places.decimals());
    }
    let has_plus = matches!(tokens[at], Token::Exponent { has_plus: true });
    let sign = match exponent {
        ..0 => "-",
        _ if has_plus => "+",
        _ => "",
    };
    let digits = exponent.unsigned_abs().to_string();
    let power = match count_digits(power) {
        0 => digits,
        _ => integer(power, &digits, false),
    };
    format!("{}E{sign}{power}", plain(mantissa, shown))
}

pub(super) fn fraction(tokens: &[Token], slash: usize, value: f64) -> String {
    let above = tokens[..slash].iter().rposition(is_digit).unwrap_or(0);
    let is_gap = |token: &Token| !is_digit(token);
    let gap = tokens[..above].iter().rposition(is_gap);
    let has_whole = gap.is_some_and(|gap| tokens[..gap].iter().any(is_digit));
    let below = &tokens[slash + 1..];
    let fixed: String = below
        .iter()
        .map_while(|token| match token {
            Token::Literal(text) if text.chars().all(|ch| ch.is_ascii_digit()) => {
                Some(text.clone())
            }
            Token::Digit('0') => Some("0".to_owned()),
            _ => None,
        })
        .collect();
    let whole = if has_whole { value.trunc() } else { 0.0 };
    let rest = value - whole;
    let (above, below) = match fixed.parse::<u32>() {
        Ok(below) if below > 0 => ((rest * f64::from(below)).round() as u64, u64::from(below)),
        _ => {
            let places = count_digits(below).clamp(1, 6) as u32;
            nearest(rest, 10_u64.pow(places) - 1)
        }
    };
    let (whole, above) = if has_whole && above == below {
        (whole + 1.0, 0)
    } else {
        (whole, above)
    };
    match (whole == 0.0, above) {
        (true, 0) => "0".to_owned(),
        (false, 0) => format!("{whole:.0}"),
        (true, _) => format!("{above}/{below}"),
        (false, _) => format!("{whole:.0} {above}/{below}"),
    }
}

fn nearest(value: f64, most: u64) -> (u64, u64) {
    let (mut before, mut last) = ((0_u64, 1_u64), (1_u64, 0_u64));
    let mut rest = value;
    for _ in 0..32 {
        let part = rest.floor();
        if !(0.0..1e15).contains(&part) {
            break;
        }
        let part_whole = part as u64;
        let next = (
            part_whole.saturating_mul(last.0).saturating_add(before.0),
            part_whole.saturating_mul(last.1).saturating_add(before.1),
        );
        if next.1 > most {
            let fits = (most - before.1) / last.1.max(1);
            let partial = (
                fits.saturating_mul(last.0).saturating_add(before.0),
                fits.saturating_mul(last.1).saturating_add(before.1),
            );
            let miss = |(above, below): (u64, u64)| (above as f64 / below as f64 - value).abs();
            return if last.1 == 0 || miss(partial) < miss(last) {
                partial
            } else {
                last
            };
        }
        (before, last) = (last, next);
        if rest - part < 1e-10 {
            break;
        }
        rest = (rest - part).recip();
    }
    if last.1 == 0 { (0, 1) } else { last }
}
