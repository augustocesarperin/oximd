use crate::ReadLine;

const TURKISH: &str = "ğĞıİ";
const ROMANIAN: &str = "ăĂţŢ";

pub(crate) fn settle(lines: &mut [ReadLine]) {
    let count = |letters: &str| {
        let words = lines.iter().flat_map(|line| &line.words);
        let signs = words.flat_map(|word| word.text.chars());
        signs.filter(|sign| letters.contains(*sign)).count()
    };
    if count(ROMANIAN) <= count(TURKISH) {
        return;
    }
    for word in lines.iter_mut().flat_map(|line| &mut line.words) {
        if word.text.contains(['ş', 'Ş', 'ţ', 'Ţ']) {
            word.text = word.text.chars().map(with_a_comma_below).collect();
        }
    }
}

fn with_a_comma_below(letter: char) -> char {
    match letter {
        'ş' => 'ș',
        'Ş' => 'Ș',
        'ţ' => 'ț',
        'Ţ' => 'Ț',
        _ => letter,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LineBox, ReadWord};

    fn settled(text: &str) -> String {
        let place = LineBox {
            center: (0.0, 0.0),
            along: (1.0, 0.0),
            length: 1.0,
            height: 1.0,
        };
        let words = text.split(' ').map(|word| ReadWord {
            text: word.to_string(),
            ..ReadWord::default()
        });
        let mut lines = [ReadLine {
            place,
            words: words.collect(),
            confidence: 1.0,
            code: false,
        }];
        settle(&mut lines);
        lines[0].text()
    }

    #[test]
    fn romanian_letters_have_a_comma_below_and_turkish_ones_a_hook() {
        assert_eq!(settled("Şi după aceea ţara"), "Și după aceea țara");
        assert_eq!(
            settled("Şimdi ağaç altında başka"),
            "Şimdi ağaç altında başka"
        );
        assert_eq!(settled("başka"), "başka");
    }
}
