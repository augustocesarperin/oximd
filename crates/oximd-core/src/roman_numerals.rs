const DIGITS: [(u32, &str); 13] = [
    (1000, "m"),
    (900, "cm"),
    (500, "d"),
    (400, "cd"),
    (100, "c"),
    (90, "xc"),
    (50, "l"),
    (40, "xl"),
    (10, "x"),
    (9, "ix"),
    (5, "v"),
    (4, "iv"),
    (1, "i"),
];
const LARGEST: u32 = 3999;
const LONGEST: usize = "mmmdccclxxxviii".len();

pub fn roman_numeral_value(text: &str) -> Option<u32> {
    let small = text.to_ascii_lowercase();
    if text.len() > LONGEST || text != small && text != text.to_ascii_uppercase() {
        return None;
    }
    let mut value = 0;
    let mut rest = small.as_str();
    for (digit, letters) in DIGITS {
        while let Some(tail) = rest.strip_prefix(letters) {
            value += digit;
            rest = tail;
        }
    }
    let well_formed = rest.is_empty() && (1..=LARGEST).contains(&value) && written(value) == small;
    well_formed.then_some(value)
}

fn written(mut value: u32) -> String {
    let mut numeral = String::new();
    for (digit, letters) in DIGITS {
        while value >= digit {
            numeral.push_str(letters);
            value -= digit;
        }
    }
    numeral
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_well_formed_numeral_has_a_value() {
        for (text, value) in [
            ("xiv", 14),
            ("XCIX", 99),
            ("lxxxviii", 88),
            ("MCMXCIV", 1994),
        ] {
            assert_eq!(roman_numeral_value(text), Some(value), "{text}");
        }
    }

    #[test]
    fn other_words_made_of_the_same_letters_have_none() {
        for text in ["", "iiii", "Mix", "vivid", "civil", "ic", "xivth", "14"] {
            assert_eq!(roman_numeral_value(text), None, "{text}");
        }
        assert_eq!(roman_numeral_value(&"m".repeat(5_000_000)), None);
    }
}
