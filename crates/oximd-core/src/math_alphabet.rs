#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MathAlphabet {
    DoubleStruck,
    Script,
    Fraktur,
}

struct Letters {
    alphabet: MathAlphabet,
    command: &'static str,
    upper: u32,
    lower: Option<u32>,
    holes: &'static [(char, char)],
}

const LETTERS: [Letters; 3] = [
    Letters {
        alphabet: MathAlphabet::DoubleStruck,
        command: "mathbb",
        upper: 0x1D538,
        lower: None,
        holes: &[
            ('C', 'ℂ'),
            ('H', 'ℍ'),
            ('N', 'ℕ'),
            ('P', 'ℙ'),
            ('Q', 'ℚ'),
            ('R', 'ℝ'),
            ('Z', 'ℤ'),
        ],
    },
    Letters {
        alphabet: MathAlphabet::Script,
        command: "mathcal",
        upper: 0x1D49C,
        lower: None,
        holes: &[
            ('B', 'ℬ'),
            ('E', 'ℰ'),
            ('F', 'ℱ'),
            ('H', 'ℋ'),
            ('I', 'ℐ'),
            ('L', 'ℒ'),
            ('M', 'ℳ'),
            ('R', 'ℛ'),
        ],
    },
    Letters {
        alphabet: MathAlphabet::Fraktur,
        command: "mathfrak",
        upper: 0x1D504,
        lower: Some(0x1D51E),
        holes: &[('C', 'ℭ'), ('H', 'ℌ'), ('I', 'ℑ'), ('R', 'ℜ'), ('Z', 'ℨ')],
    },
];

const STYLED_LETTERS_FIRST: u32 = 0x1D400;
const STYLED_LETTERS_LAST: u32 = 0x1D6A3;
const STYLED_DIGITS_FIRST: u32 = 0x1D7CE;
const STYLED_DIGITS_LAST: u32 = 0x1D7FF;
const DOUBLE_STRUCK_ZERO: u32 = 0x1D7D8;
const LETTERLIKE_SMALL_HOLES: [(char, char); 4] = [('h', 'ℎ'), ('e', 'ℯ'), ('g', 'ℊ'), ('o', 'ℴ')];

const FONT_FAMILIES: [(&str, MathAlphabet); 30] = [
    ("msbm", MathAlphabet::DoubleStruck),
    ("txsyb", MathAlphabet::DoubleStruck),
    ("txbsyb", MathAlphabet::DoubleStruck),
    ("txsym", MathAlphabet::DoubleStruck),
    ("txbsym", MathAlphabet::DoubleStruck),
    ("pxsyb", MathAlphabet::DoubleStruck),
    ("pxbsyb", MathAlphabet::DoubleStruck),
    ("dsrom", MathAlphabet::DoubleStruck),
    ("dsserif", MathAlphabet::DoubleStruck),
    ("bbm", MathAlphabet::DoubleStruck),
    ("bbold", MathAlphabet::DoubleStruck),
    ("pazomathblackboard", MathAlphabet::DoubleStruck),
    ("mt2hrb", MathAlphabet::DoubleStruck),
    ("cmsy", MathAlphabet::Script),
    ("cmbsy", MathAlphabet::Script),
    ("lmsy", MathAlphabet::Script),
    ("lmbsy", MathAlphabet::Script),
    ("lmmathsymbols", MathAlphabet::Script),
    ("txsy", MathAlphabet::Script),
    ("txbsy", MathAlphabet::Script),
    ("pxsy", MathAlphabet::Script),
    ("pxbsy", MathAlphabet::Script),
    ("rsfs", MathAlphabet::Script),
    ("eusm", MathAlphabet::Script),
    ("eusb", MathAlphabet::Script),
    ("dutchcal", MathAlphabet::Script),
    ("stixmathscript", MathAlphabet::Script),
    ("mt2ms", MathAlphabet::Script),
    ("eufm", MathAlphabet::Fraktur),
    ("eufb", MathAlphabet::Fraktur),
];
const RELATION_FONTS: [&str; 8] = [
    "txsya", "txsyc", "txbsya", "txbsyc", "pxsya", "pxsyc", "pxbsya", "pxbsyc",
];

impl MathAlphabet {
    pub fn of_font(bare_name: &str) -> Option<Self> {
        let is = |family: &&str| bare_name.starts_with(*family);
        if RELATION_FONTS.iter().any(is) {
            return None;
        }
        FONT_FAMILIES
            .iter()
            .find(|(family, _)| bare_name.starts_with(family))
            .map(|&(_, alphabet)| alphabet)
    }

    pub fn letter(self, ch: char) -> char {
        let Some(letters) = LETTERS.iter().find(|letters| letters.alphabet == self) else {
            return ch;
        };
        if let Some(&(_, hole)) = letters.holes.iter().find(|(plain, _)| *plain == ch) {
            return hole;
        }
        let first = match (ch, letters.lower) {
            ('0'..='9', _) if self == MathAlphabet::DoubleStruck => {
                DOUBLE_STRUCK_ZERO + (ch as u32 - '0' as u32)
            }
            ('A'..='Z', _) => letters.upper + (ch as u32 - 'A' as u32),
            ('a'..='z', Some(lower)) => lower + (ch as u32 - 'a' as u32),
            _ => return ch,
        };
        char::from_u32(first).unwrap_or(ch)
    }
}

pub fn unstyled_char(ch: char) -> char {
    let plain = match ch as u32 {
        code @ STYLED_LETTERS_FIRST..=STYLED_LETTERS_LAST => {
            let index = (code - STYLED_LETTERS_FIRST) % 52;
            let first = if index < 26 { 'A' } else { 'a' };
            char::from_u32(first as u32 + index % 26)
        }
        code @ STYLED_DIGITS_FIRST..=STYLED_DIGITS_LAST => {
            char::from_u32('0' as u32 + (code - STYLED_DIGITS_FIRST) % 10)
        }
        _ => LETTERS
            .iter()
            .flat_map(|letters| letters.holes)
            .chain(&LETTERLIKE_SMALL_HOLES)
            .find(|(_, hole)| *hole == ch)
            .map(|&(plain, _)| plain),
    };
    plain.unwrap_or(ch)
}

pub fn math_letter_latex(ch: char) -> Option<String> {
    if let Some(digit) = (ch as u32)
        .checked_sub(DOUBLE_STRUCK_ZERO)
        .filter(|&digit| digit < 10)
    {
        return Some(format!("\\mathbb{{{digit}}}"));
    }
    for letters in &LETTERS {
        if let Some(&(plain, _)) = letters.holes.iter().find(|(_, hole)| *hole == ch) {
            return Some(format!("\\{}{{{plain}}}", letters.command));
        }
        let ranges = [(letters.upper, 'A'), (letters.lower.unwrap_or(0), 'a')];
        for (start, first) in ranges.into_iter().filter(|(start, _)| *start > 0) {
            let offset = (ch as u32).wrapping_sub(start);
            if offset < 26 {
                let plain = char::from_u32(first as u32 + offset)?;
                return Some(format!("\\{}{{{plain}}}", letters.command));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_of_a_math_alphabet_font_take_their_unicode_forms() {
        assert_eq!(MathAlphabet::DoubleStruck.letter('R'), 'ℝ');
        assert_eq!(MathAlphabet::DoubleStruck.letter('A'), '𝔸');
        assert_eq!(MathAlphabet::DoubleStruck.letter('k'), 'k');
        assert_eq!(MathAlphabet::Script.letter('A'), '𝒜');
        assert_eq!(MathAlphabet::Script.letter('L'), 'ℒ');
        assert_eq!(MathAlphabet::Fraktur.letter('g'), '𝔤');
        assert_eq!(MathAlphabet::Fraktur.letter('H'), 'ℌ');
        assert_eq!(MathAlphabet::Script.letter('3'), '3');
        assert_eq!(MathAlphabet::DoubleStruck.letter('1'), '𝟙');
    }

    #[test]
    fn the_font_name_says_which_alphabet_it_draws() {
        assert_eq!(
            MathAlphabet::of_font("msbm10"),
            Some(MathAlphabet::DoubleStruck)
        );
        assert_eq!(MathAlphabet::of_font("cmsy7"), Some(MathAlphabet::Script));
        assert_eq!(MathAlphabet::of_font("eufm10"), Some(MathAlphabet::Fraktur));
        for script in [
            "lmmathsymbols10-regular",
            "txsys",
            "txsy",
            "txbsys",
            "eusm10",
        ] {
            assert_eq!(MathAlphabet::of_font(script), Some(MathAlphabet::Script));
        }
        for double_struck in [
            "txsyb",
            "txsym",
            "txbsym",
            "txbsyb",
            "pazomathblackboardbold",
            "bbold10",
        ] {
            assert_eq!(
                MathAlphabet::of_font(double_struck),
                Some(MathAlphabet::DoubleStruck)
            );
        }
        for relations in ["txsya", "txsyc", "txbsya"] {
            assert_eq!(MathAlphabet::of_font(relations), None);
        }
        assert_eq!(MathAlphabet::of_font("cmmi10"), None);
        assert_eq!(MathAlphabet::of_font("times-roman"), None);
    }

    #[test]
    fn every_letter_comes_back_as_its_latex_command() {
        for (alphabet, command) in [
            (MathAlphabet::DoubleStruck, "mathbb"),
            (MathAlphabet::Script, "mathcal"),
            (MathAlphabet::Fraktur, "mathfrak"),
        ] {
            for plain in 'A'..='Z' {
                assert_eq!(
                    math_letter_latex(alphabet.letter(plain)),
                    Some(format!("\\{command}{{{plain}}}"))
                );
            }
        }
        assert_eq!(
            math_letter_latex(MathAlphabet::Fraktur.letter('g')).as_deref(),
            Some("\\mathfrak{g}")
        );
        assert_eq!(math_letter_latex('𝟙').as_deref(), Some("\\mathbb{1}"));
        assert_eq!(math_letter_latex('x'), None);
        assert_eq!(math_letter_latex('ℓ'), None);
    }

    #[test]
    fn a_styled_letter_or_digit_has_a_plain_form() {
        for (styled, plain) in [
            ('ℂ', 'C'),
            ('𝔽', 'F'),
            ('ℳ', 'M'),
            ('𝑸', 'Q'),
            ('𝒛', 'z'),
            ('ℎ', 'h'),
            ('𝚣', 'z'),
            ('𝟎', '0'),
            ('𝟿', '9'),
            ('x', 'x'),
            ('θ', 'θ'),
            ('∈', '∈'),
        ] {
            assert_eq!(unstyled_char(styled), plain, "{styled}");
        }
        for alphabet in [
            MathAlphabet::DoubleStruck,
            MathAlphabet::Script,
            MathAlphabet::Fraktur,
        ] {
            for plain in ('A'..='Z').chain('a'..='z') {
                assert_eq!(unstyled_char(alphabet.letter(plain)), plain);
            }
        }
    }
}
