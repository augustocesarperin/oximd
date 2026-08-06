// Core 14 AFM widths: ISO 32000-1 9.6.2.2 lets these fonts omit /Widths

pub(crate) struct StandardMetrics {
    ascii: &'static [u16; 95],
    quote: u16,
    double_quote: u16,
    endash: u16,
    emdash: u16,
    pub(crate) average: f64,
}

impl StandardMetrics {
    pub(crate) fn is_fixed_pitch(&self) -> bool {
        self.ascii.iter().all(|&width| width == self.ascii[0])
    }

    pub(crate) fn width(&self, ch: char) -> Option<f64> {
        let ch = fold_latin1_letter(ch);
        let units = match ch {
            ' '..='~' => self.ascii[ch as usize - 0x20],
            '\u{a0}' => self.ascii[0],
            '\u{2018}' | '\u{2019}' | '\u{201a}' => self.quote,
            '\u{201c}' | '\u{201d}' | '\u{201e}' => self.double_quote,
            '\u{2013}' => self.endash,
            '\u{2014}' => self.emdash,
            '\u{2022}' => 350,
            '\u{2026}' => 1000,
            _ => return None,
        };
        Some(f64::from(units))
    }
}

pub(crate) fn standard_metrics(base_font: &str) -> Option<&'static StandardMetrics> {
    let bare = base_font
        .rsplit('+')
        .next()
        .unwrap_or(base_font)
        .to_ascii_lowercase();
    let bold = bare.contains("bold");
    let italic = bare.contains("italic") || bare.contains("oblique");
    if bare.contains("courier") {
        return Some(&COURIER);
    }
    if bare.contains("helvetica") || bare.contains("arial") {
        return Some(if bold { &HELVETICA_BOLD } else { &HELVETICA });
    }
    if bare.contains("times") {
        return Some(match (bold, italic) {
            (false, false) => &TIMES_ROMAN,
            (true, false) => &TIMES_BOLD,
            (false, true) => &TIMES_ITALIC,
            (true, true) => &TIMES_BOLD_ITALIC,
        });
    }
    None
}

fn fold_latin1_letter(ch: char) -> char {
    match ch {
        'À'..='Å' => 'A',
        'Ç' => 'C',
        'È'..='Ë' => 'E',
        'Ì'..='Ï' => 'I',
        'Ñ' => 'N',
        'Ò'..='Ö' | 'Ø' => 'O',
        'Ù'..='Ü' => 'U',
        'Ý' => 'Y',
        'à'..='å' => 'a',
        'ç' => 'c',
        'è'..='ë' => 'e',
        'ì'..='ï' => 'i',
        'ñ' => 'n',
        'ò'..='ö' | 'ø' => 'o',
        'ù'..='ü' => 'u',
        'ý' | 'ÿ' => 'y',
        other => other,
    }
}

static COURIER: StandardMetrics = StandardMetrics {
    ascii: &[600; 95],
    quote: 600,
    double_quote: 600,
    endash: 600,
    emdash: 600,
    average: 600.0,
};

#[rustfmt::skip]
static HELVETICA: StandardMetrics = StandardMetrics {
    ascii: &[
        // space ! " # $ % & ' ( ) * + , - . /
        278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278,
        // 0-9
        556, 556, 556, 556, 556, 556, 556, 556, 556, 556,
        // : ; < = > ? @
        278, 278, 584, 584, 584, 556, 1015,
        // A-Z
        667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833,
        722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611,
        // [ \ ] ^ _ `
        278, 278, 278, 469, 556, 333,
        // a-z
        556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833,
        556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500,
        // { | } ~
        334, 260, 334, 584,
    ],
    quote: 222,
    double_quote: 333,
    endash: 556,
    emdash: 1000,
    average: 556.0,
};

#[rustfmt::skip]
static HELVETICA_BOLD: StandardMetrics = StandardMetrics {
    ascii: &[
        278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278,
        556, 556, 556, 556, 556, 556, 556, 556, 556, 556,
        333, 333, 584, 584, 584, 611, 975,
        722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833,
        722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611,
        333, 278, 333, 584, 556, 333,
        556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889,
        611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500,
        389, 280, 389, 584,
    ],
    quote: 278,
    double_quote: 500,
    endash: 556,
    emdash: 1000,
    average: 580.0,
};

#[rustfmt::skip]
static TIMES_ROMAN: StandardMetrics = StandardMetrics {
    ascii: &[
        250, 333, 408, 500, 500, 833, 778, 180, 333, 333, 500, 564, 250, 333, 250, 278,
        500, 500, 500, 500, 500, 500, 500, 500, 500, 500,
        278, 278, 564, 564, 564, 444, 921,
        722, 667, 667, 722, 611, 556, 722, 722, 333, 389, 722, 611, 889,
        722, 722, 556, 722, 667, 556, 611, 722, 722, 944, 722, 722, 611,
        333, 278, 333, 469, 500, 333,
        444, 500, 444, 500, 444, 333, 500, 500, 278, 278, 500, 278, 778,
        500, 500, 500, 500, 333, 389, 278, 500, 500, 722, 500, 500, 444,
        480, 200, 480, 541,
    ],
    quote: 333,
    double_quote: 444,
    endash: 500,
    emdash: 1000,
    average: 500.0,
};

#[rustfmt::skip]
static TIMES_BOLD: StandardMetrics = StandardMetrics {
    ascii: &[
        250, 333, 555, 500, 500, 1000, 833, 278, 333, 333, 500, 570, 250, 333, 250, 278,
        500, 500, 500, 500, 500, 500, 500, 500, 500, 500,
        333, 333, 570, 570, 570, 500, 930,
        722, 667, 722, 722, 667, 611, 778, 778, 389, 500, 778, 667, 944,
        722, 778, 611, 778, 722, 556, 667, 722, 722, 1000, 722, 722, 667,
        333, 278, 333, 581, 500, 333,
        500, 556, 444, 556, 444, 333, 500, 556, 278, 333, 556, 278, 833,
        556, 500, 556, 556, 444, 389, 333, 556, 500, 722, 500, 500, 444,
        394, 220, 394, 520,
    ],
    quote: 333,
    double_quote: 500,
    endash: 500,
    emdash: 1000,
    average: 530.0,
};

#[rustfmt::skip]
static TIMES_ITALIC: StandardMetrics = StandardMetrics {
    ascii: &[
        250, 333, 420, 500, 500, 833, 778, 214, 333, 333, 500, 675, 250, 333, 250, 278,
        500, 500, 500, 500, 500, 500, 500, 500, 500, 500,
        333, 333, 675, 675, 675, 500, 920,
        611, 611, 667, 722, 611, 611, 722, 722, 333, 444, 667, 556, 833,
        667, 722, 611, 722, 611, 500, 556, 722, 611, 833, 611, 556, 556,
        389, 278, 389, 422, 500, 333,
        500, 500, 444, 500, 444, 278, 500, 500, 278, 278, 444, 278, 722,
        500, 500, 500, 500, 389, 389, 278, 500, 444, 667, 444, 444, 389,
        400, 275, 400, 541,
    ],
    quote: 333,
    double_quote: 556,
    endash: 500,
    emdash: 889,
    average: 490.0,
};

#[rustfmt::skip]
static TIMES_BOLD_ITALIC: StandardMetrics = StandardMetrics {
    ascii: &[
        250, 389, 555, 500, 500, 833, 778, 278, 333, 333, 500, 570, 250, 333, 250, 278,
        500, 500, 500, 500, 500, 500, 500, 500, 500, 500,
        333, 333, 570, 570, 570, 500, 832,
        667, 667, 667, 722, 667, 667, 722, 778, 389, 500, 667, 611, 889,
        722, 722, 611, 722, 667, 556, 611, 722, 667, 889, 667, 611, 611,
        333, 278, 333, 570, 500, 333,
        500, 500, 444, 500, 444, 333, 500, 556, 278, 278, 500, 278, 778,
        556, 500, 500, 500, 389, 389, 278, 556, 444, 667, 500, 444, 389,
        348, 220, 348, 570,
    ],
    quote: 333,
    double_quote: 500,
    endash: 500,
    emdash: 1000,
    average: 510.0,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_resolve_from_base_font_names() {
        assert!(std::ptr::eq(
            standard_metrics("Helvetica").unwrap(),
            &HELVETICA
        ));
        assert!(std::ptr::eq(
            standard_metrics("ABCDEF+Arial-BoldMT").unwrap(),
            &HELVETICA_BOLD
        ));
        assert!(std::ptr::eq(
            standard_metrics("Times-BoldItalic").unwrap(),
            &TIMES_BOLD_ITALIC
        ));
        assert!(std::ptr::eq(
            standard_metrics("Courier-Oblique").unwrap(),
            &COURIER
        ));
        assert!(standard_metrics("Symbol").is_none());
        assert!(standard_metrics("ZapfDingbats").is_none());
    }

    #[test]
    fn widths_cover_ascii_and_common_punctuation() {
        let helv = standard_metrics("Helvetica").unwrap();
        assert_eq!(helv.width('W'), Some(944.0));
        assert_eq!(helv.width('z'), Some(500.0));
        assert_eq!(helv.width('é'), helv.width('e'));
        assert_eq!(helv.width('\u{2014}'), Some(1000.0));
        assert_eq!(helv.width('\u{4e2d}'), None);
        assert_eq!(
            standard_metrics("Times-Roman").unwrap().width(' '),
            Some(250.0)
        );
    }
}
