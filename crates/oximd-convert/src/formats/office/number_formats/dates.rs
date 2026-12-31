use super::Token;

const SECONDS_OF_A_DAY: f64 = 86_400.0;
const LAST_DAY: f64 = 2_958_465.0;
const DAYS_TO_1970: i64 = 25_569;
const DAYS_BETWEEN_THE_STARTS: f64 = 1462.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DatePart {
    Year(usize),
    Month(usize),
    Day(usize),
    Hour(usize),
    Minute(usize),
    Second(usize),
    HalfOfDay(usize),
    Elapsed(char, usize),
}

impl DatePart {
    pub(super) fn of(letter: char, count: usize) -> Self {
        match letter {
            'y' | 'b' => Self::Year(count),
            'e' => Self::Year(4),
            'm' => Self::Month(count),
            'd' => Self::Day(count),
            'h' => Self::Hour(count),
            _ => Self::Second(count),
        }
    }
}

/// The letter m writes minutes after an hour or before a second, and months elsewhere.
pub(super) fn tell_minutes_from_months(tokens: &mut [Token]) {
    let parts: Vec<(usize, DatePart)> = tokens
        .iter()
        .enumerate()
        .filter_map(|(at, token)| match token {
            Token::Date(part) if !matches!(part, DatePart::HalfOfDay(_)) => Some((at, *part)),
            _ => None,
        })
        .collect();
    for (place, &(at, part)) in parts.iter().enumerate() {
        let DatePart::Month(count @ 1..=2) = part else {
            continue;
        };
        let before = place.checked_sub(1).map(|place| parts[place].1);
        let after = parts.get(place + 1).map(|part| part.1);
        let follows_an_hour = matches!(before, Some(DatePart::Hour(_) | DatePart::Elapsed('h', _)));
        let leads_a_second = matches!(after, Some(DatePart::Second(_) | DatePart::Elapsed('s', _)));
        if follows_an_hour || leads_a_second {
            tokens[at] = Token::Date(DatePart::Minute(count));
        }
    }
}

/// In "05/03/26" nobody can tell the day from the month: a date in digits is written 2026-03-05.
pub(super) fn put_the_year_first(tokens: &mut Vec<Token>) {
    let place = |is_wanted: fn(&DatePart) -> bool| {
        let mut places = tokens
            .iter()
            .enumerate()
            .filter_map(|(at, token)| match token {
                Token::Date(part) if is_wanted(part) => Some(at),
                _ => None,
            });
        places.next().filter(|_| places.next().is_none())
    };
    let (Some(day), Some(month), Some(year)) = (
        place(|part| matches!(part, DatePart::Day(1 | 2))),
        place(|part| matches!(part, DatePart::Month(1 | 2))),
        place(|part| matches!(part, DatePart::Year(_))),
    ) else {
        return;
    };
    let (first, last) = (day.min(month).min(year), day.max(month).max(year));
    let parts = tokens[first..=last]
        .iter()
        .filter(|token| matches!(token, Token::Date(_)));
    if first == year || parts.count() != 3 {
        return;
    }
    let dash = || Token::Literal("-".to_owned());
    let date = [
        Token::Date(DatePart::Year(4)),
        dash(),
        Token::Date(DatePart::Month(2)),
        dash(),
        Token::Date(DatePart::Day(2)),
    ];
    tokens.splice(first..=last, date);
}

pub(super) struct Moment {
    pub(super) year: i64,
    pub(super) month: usize,
    pub(super) day: i64,
    pub(super) weekday: usize,
    pub(super) seconds: i64,
    elapsed: i64,
}

pub(super) fn moment(value: f64, starts_in_1904: bool, places: usize) -> Option<(Moment, f64)> {
    let start = if starts_in_1904 {
        DAYS_BETWEEN_THE_STARTS
    } else {
        0.0
    };
    let value = value + start;
    if !(0.0..LAST_DAY + 1.0).contains(&value) {
        return None;
    }
    let step = 10_f64.powi(places.min(3) as i32);
    let ticks = (value.fract() * SECONDS_OF_A_DAY * step).round();
    let mut day = value.trunc() as i64;
    let mut seconds = (ticks / step).floor();
    let part_of_second = ticks / step - seconds;
    if seconds >= SECONDS_OF_A_DAY {
        seconds -= SECONDS_OF_A_DAY;
        day += 1;
    }
    let (year, month, date) = match day {
        0 => (1900, 1, 0),
        60 => (1900, 2, 29),
        1..60 => civil(day + 1 - DAYS_TO_1970),
        _ => civil(day - DAYS_TO_1970),
    };
    let moment = Moment {
        year,
        month,
        day: date,
        weekday: (day - 1).rem_euclid(7) as usize,
        seconds: seconds as i64,
        elapsed: (day - start as i64) * SECONDS_OF_A_DAY as i64 + seconds as i64,
    };
    Some((moment, part_of_second))
}

fn civil(days: i64) -> (i64, usize, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month as usize, day)
}

pub(super) fn written(
    tokens: &[Token],
    value: f64,
    starts_in_1904: bool,
    language: u32,
) -> Option<String> {
    let places = places_after_seconds(tokens);
    let (moment, part_of_second) = moment(value, starts_in_1904, places)?;
    let names = Names::of(language);
    let has_half = tokens
        .iter()
        .any(|token| matches!(token, Token::Date(DatePart::HalfOfDay(_))));
    let (hour, minute, second) = (
        moment.seconds / 3600,
        moment.seconds / 60 % 60,
        moment.seconds % 60,
    );
    let mut out = String::new();
    let mut tokens = tokens.iter().peekable();
    while let Some(token) = tokens.next() {
        let part = match token {
            Token::Date(part) => *part,
            Token::Literal(text) => {
                out.push_str(text);
                continue;
            }
            Token::Point => {
                let mut zeros = 0;
                while tokens
                    .next_if(|token| matches!(token, Token::Digit(_)))
                    .is_some()
                {
                    zeros += 1;
                }
                out.push('.');
                if zeros > 0 {
                    let scale = 10_f64.powi(zeros.min(3) as i32);
                    let digits = (part_of_second * scale).round() as i64;
                    out.push_str(&format!("{digits:0width$}", width = zeros.min(3)));
                }
                continue;
            }
            Token::Comma => {
                out.push(',');
                continue;
            }
            Token::Slash => {
                out.push('/');
                continue;
            }
            Token::Digit(digit) => {
                out.push(*digit);
                continue;
            }
            _ => continue,
        };
        let number = |value: i64, count: usize| match count {
            1 => value.to_string(),
            _ => format!("{value:02}"),
        };
        let text = match part {
            DatePart::Year(1 | 2) => format!("{:02}", moment.year.rem_euclid(100)),
            DatePart::Year(_) => moment.year.to_string(),
            DatePart::Month(count @ 1..=2) => number(moment.month as i64, count),
            DatePart::Month(3) => names.short_month(moment.month),
            DatePart::Month(5) => names.month(moment.month).chars().take(1).collect(),
            DatePart::Month(_) => names.month(moment.month).to_owned(),
            DatePart::Day(count @ 1..=2) => number(moment.day, count),
            DatePart::Day(3) => names.short_day(moment.weekday),
            DatePart::Day(_) => names.days[moment.weekday].to_owned(),
            DatePart::Hour(count) if has_half => number((hour + 11) % 12 + 1, count),
            DatePart::Hour(count) => number(hour, count),
            DatePart::Minute(count) => number(minute, count),
            DatePart::Second(count) => number(second, count),
            DatePart::HalfOfDay(count) => {
                let half = if hour < 12 { "AM" } else { "PM" };
                half[..count.min(2)].to_owned()
            }
            DatePart::Elapsed(unit, count) => {
                let seconds = moment.elapsed;
                let units = match unit {
                    'h' => seconds / 3600,
                    'm' => seconds / 60,
                    _ => seconds,
                };
                number(units, count)
            }
        };
        out.push_str(&text);
    }
    Some(out)
}

fn places_after_seconds(tokens: &[Token]) -> usize {
    let point = tokens.iter().position(|token| *token == Token::Point);
    point.map_or(0, |point| {
        let zeros = tokens[point + 1..].iter();
        zeros
            .take_while(|token| matches!(token, Token::Digit(_)))
            .count()
    })
}

pub(super) fn neutral(
    value: f64,
    starts_in_1904: bool,
    has_day: bool,
    has_time: bool,
) -> Option<String> {
    let (moment, _) = moment(value, starts_in_1904, 0)?;
    let day = format!("{:04}-{:02}-{:02}", moment.year, moment.month, moment.day);
    let time = format!(
        "{:02}:{:02}",
        moment.seconds / 3600,
        moment.seconds / 60 % 60
    );
    Some(match (has_day, has_time) {
        (true, true) => format!("{day} {time}"),
        (false, _) => time,
        _ => day,
    })
}

struct Names {
    language: u32,
    months: [&'static str; 12],
    days: [&'static str; 7],
}

const ENGLISH: Names = Names {
    language: 0x09,
    months: [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    days: [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ],
};

const OTHERS: [Names; 5] = [
    Names {
        language: 0x16,
        months: [
            "janeiro",
            "fevereiro",
            "março",
            "abril",
            "maio",
            "junho",
            "julho",
            "agosto",
            "setembro",
            "outubro",
            "novembro",
            "dezembro",
        ],
        days: [
            "domingo",
            "segunda-feira",
            "terça-feira",
            "quarta-feira",
            "quinta-feira",
            "sexta-feira",
            "sábado",
        ],
    },
    Names {
        language: 0x0A,
        months: [
            "enero",
            "febrero",
            "marzo",
            "abril",
            "mayo",
            "junio",
            "julio",
            "agosto",
            "septiembre",
            "octubre",
            "noviembre",
            "diciembre",
        ],
        days: [
            "domingo",
            "lunes",
            "martes",
            "miércoles",
            "jueves",
            "viernes",
            "sábado",
        ],
    },
    Names {
        language: 0x0C,
        months: [
            "janvier",
            "février",
            "mars",
            "avril",
            "mai",
            "juin",
            "juillet",
            "août",
            "septembre",
            "octobre",
            "novembre",
            "décembre",
        ],
        days: [
            "dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi",
        ],
    },
    Names {
        language: 0x07,
        months: [
            "Januar",
            "Februar",
            "März",
            "April",
            "Mai",
            "Juni",
            "Juli",
            "August",
            "September",
            "Oktober",
            "November",
            "Dezember",
        ],
        days: [
            "Sonntag",
            "Montag",
            "Dienstag",
            "Mittwoch",
            "Donnerstag",
            "Freitag",
            "Samstag",
        ],
    },
    Names {
        language: 0x10,
        months: [
            "gennaio",
            "febbraio",
            "marzo",
            "aprile",
            "maggio",
            "giugno",
            "luglio",
            "agosto",
            "settembre",
            "ottobre",
            "novembre",
            "dicembre",
        ],
        days: [
            "domenica",
            "lunedì",
            "martedì",
            "mercoledì",
            "giovedì",
            "venerdì",
            "sabato",
        ],
    },
];

impl Names {
    fn of(language: u32) -> &'static Self {
        const PRIMARY: u32 = 0x3FF;
        OTHERS
            .iter()
            .find(|names| names.language == language & PRIMARY)
            .unwrap_or(&ENGLISH)
    }

    fn month(&self, month: usize) -> &'static str {
        self.months[(month - 1) % 12]
    }

    fn short_month(&self, month: usize) -> String {
        self.month(month).chars().take(3).collect()
    }

    fn short_day(&self, day: usize) -> String {
        self.days[day].chars().take(3).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::Format;
    use super::*;

    const LAST_TUESDAY_OF_2026: f64 = 46385.0;

    fn shown(code: &str, value: f64) -> String {
        Format::new(code).number(value, false)
    }

    #[test]
    fn dates_and_times_follow_their_format() {
        for (code, value, expected) in [
            ("m/d/yyyy", LAST_TUESDAY_OF_2026, "2026-12-29"),
            ("dd/mm/yy h:mm", 46385.75, "2026-12-29 18:00"),
            ("yyyy/m/d", LAST_TUESDAY_OF_2026, "2026/12/29"),
            ("dd/mm", LAST_TUESDAY_OF_2026, "29/12"),
            (
                "dddd, d mmmm yyyy",
                LAST_TUESDAY_OF_2026,
                "Tuesday, 29 December 2026",
            ),
            ("[$-416]mmm/yy", LAST_TUESDAY_OF_2026, "dez/26"),
            (
                "[$-416]d\" de \"mmmm\" de \"yyyy",
                LAST_TUESDAY_OF_2026,
                "29 de dezembro de 2026",
            ),
            ("mmmmm", LAST_TUESDAY_OF_2026, "D"),
            ("yyyy-mm-dd hh:mm", 46385.75, "2026-12-29 18:00"),
            ("h:mm AM/PM", 0.75, "6:00 PM"),
            ("h AM/PM", 0.0, "12 AM"),
            ("[h]:mm", 1.5, "36:00"),
            ("[mm]:ss", 0.0625, "90:00"),
            ("mm:ss.0", 0.0005, "00:43.2"),
            ("h:mm:ss", 0.999_999_9, "0:00:00"),
            ("[h]:mm:ss;@", 2.999_999_999, "72:00:00"),
        ] {
            assert_eq!(shown(code, value), expected, "{code}");
        }
    }

    #[test]
    fn the_first_days_follow_the_calendar_of_excel() {
        assert_eq!(shown("yyyy-mm-dd", 1.0), "1900-01-01");
        assert_eq!(shown("yyyy-mm-dd", 59.0), "1900-02-28");
        assert_eq!(shown("yyyy-mm-dd", 60.0), "1900-02-29");
        assert_eq!(shown("yyyy-mm-dd", 61.0), "1900-03-01");
        assert_eq!(shown("yyyy-mm-dd", 2_958_465.0), "9999-12-31");
        assert_eq!(Format::new("yyyy-mm-dd").number(0.0, true), "1904-01-01");
        assert_eq!(shown("yyyy-mm-dd", -1.0), "-1");
        assert_eq!(shown("yyyy-mm-dd", 1e9), "1000000000");
    }

    #[test]
    fn a_date_of_the_machine_is_written_year_first() {
        let shown = |day, time| neutral(46385.75, false, day, time).unwrap();
        assert_eq!(shown(true, false), "2026-12-29");
        assert_eq!(shown(true, true), "2026-12-29 18:00");
        assert_eq!(shown(false, true), "18:00");
    }
}
