const LONGEST_ZEROS: usize = 9;

pub(super) fn written(count: u64, format: &str, pattern: &str) -> String {
    const CIRCLED: &str = "①②③④⑤⑥⑦⑧⑨⑩⑪⑫⑬⑭⑮⑯⑰⑱⑲⑳";
    let of_a_row = |row: &str| {
        let row: Vec<char> = row.chars().collect();
        let at = count.checked_sub(1)?;
        let sign = row[(at % row.len() as u64) as usize];
        let times = (at / row.len() as u64) as usize + 1;
        Some(sign.to_string().repeat(times.min(8)))
    };
    let letters = match format {
        "upperLetter" => of_a_row("ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
        "lowerLetter" => of_a_row("abcdefghijklmnopqrstuvwxyz"),
        "russianUpper" => of_a_row("АБВГДЕЖЗИКЛМНОПРСТУФХЦЧШЩЭЮЯ"),
        "russianLower" => of_a_row("абвгдежзиклмнопрстуфхцчшщэюя"),
        "ganada" => of_a_row("가나다라마바사아자차카타파하"),
        "aiueo" | "aiueoFullWidth" => of_a_row(
            "アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヲン",
        ),
        "ideographTraditional" => of_a_row("甲乙丙丁戊己庚辛壬癸"),
        "ideographZodiac" => of_a_row("子丑寅卯辰巳午未申酉戌亥"),
        "hebrew1" | "hebrew2" => of_a_row("אבגדהוזחטיכלמנסעפצקרשת"),
        "chicago" => of_a_row("*†‡§"),
        "decimalEnclosedCircle" | "decimalEnclosedCircleChinese" if count <= 20 => {
            of_a_row(CIRCLED)
        }
        _ => None,
    };
    if let Some(letters) = letters {
        return letters;
    }
    match format {
        "none" => String::new(),
        "upperRoman" => roman(count).unwrap_or_else(|| count.to_string()),
        "lowerRoman" => roman(count).map_or_else(|| count.to_string(), |text| text.to_lowercase()),
        "decimalZero" => format!("{count:02}"),
        "ordinal" => format!("{count}{}", ending(count)),
        "numberInDash" => format!("- {count} -"),
        "custom" => {
            let first = pattern.split(',').next().unwrap_or_default().trim();
            format!(
                "{count:0width$}",
                width = first.chars().count().min(LONGEST_ZEROS)
            )
        }
        "chineseCounting"
        | "chineseCountingThousand"
        | "japaneseCounting"
        | "taiwaneseCounting"
        | "taiwaneseCountingThousand"
        | "ideographDigital" => han(count).unwrap_or_else(|| count.to_string()),
        _ => count.to_string(),
    }
}

fn ending(count: u64) -> &'static str {
    match (count % 100, count % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    }
}

fn roman(count: u64) -> Option<String> {
    const SIGNS: [(u64, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    if !(1..=9999).contains(&count) {
        return None;
    }
    let mut left = count;
    let mut out = String::new();
    for (value, sign) in SIGNS {
        while left >= value {
            out.push_str(sign);
            left -= value;
        }
    }
    Some(out)
}

fn han(count: u64) -> Option<String> {
    const DIGITS: [&str; 10] = ["", "一", "二", "三", "四", "五", "六", "七", "八", "九"];
    let digit = |at: u64| DIGITS[at as usize];
    match count {
        1..=9 => Some(digit(count).to_owned()),
        10..=19 => Some(format!("十{}", digit(count - 10))),
        20..=99 => Some(format!("{}十{}", digit(count / 10), digit(count % 10))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_in_the_format_of_the_level() {
        let cases = [
            (4, "upperRoman", "IV"),
            (1999, "lowerRoman", "mcmxcix"),
            (27, "upperLetter", "AA"),
            (28, "lowerLetter", "bb"),
            (7, "decimalZero", "07"),
            (22, "ordinal", "22nd"),
            (12, "ordinal", "12th"),
            (3, "decimalEnclosedCircle", "③"),
            (21, "chineseCountingThousand", "二十一"),
            (2, "russianLower", "б"),
            (5, "unheard", "5"),
            (0, "upperLetter", "0"),
        ];
        for (count, format, expected) in cases {
            assert_eq!(written(count, format, ""), expected, "{format}");
        }
        assert_eq!(written(7, "custom", "001, 002, 003, ..."), "007");
    }
}
