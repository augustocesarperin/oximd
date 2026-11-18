use oximd_ocr::{LineBox, ReadLine};

const UNCERTAIN: f32 = 0.8;

fn compact(line: &ReadLine) -> impl DoubleEndedIterator<Item = u8> + '_ {
    line.words.iter().flat_map(|w| w.text.bytes())
}

fn target(line: &ReadLine) -> Option<u8> {
    if line.words.first()?.text.is_empty() {
        return None;
    }
    let mut chars = compact(line);
    let name = chars.next()?;
    (chars.next()? == b'=' && !matches!(chars.next()?, b'=' | b';') && chars.next_back()? == b';')
        .then_some(name)
}

fn aligned(a: LineBox, b: LineBox) -> bool {
    let start = |p: LineBox| p.at(0., p.height / 2.);
    let (x, y) = start(a);
    let (u, v) = start(b);
    a.along.0 > 0.98
        && b.along.0 > 0.98
        && (x - u).abs() < a.height * 0.5
        && (a.height * 0.5..a.height * 4.).contains(&(y - v).abs())
}

// Two tighter crops must agree with an aligned assignment and change only its target.
pub(super) fn recheck(lines: &mut [ReadLine], mut read: impl FnMut(LineBox) -> Option<ReadLine>) {
    for i in 0..lines.len() {
        let line = &lines[i];
        if line.confidence >= UNCERTAIN || !target(line).is_some_and(|c| c.is_ascii_digit()) {
            continue;
        }
        let peers = &lines[i.saturating_sub(4)..(i + 5).min(lines.len())];
        let mut names = peers
            .iter()
            .filter(|p| p.confidence >= UNCERTAIN && aligned(line.place, p.place))
            .filter_map(target)
            .filter(u8::is_ascii_alphabetic);
        let Some(name) = names.next() else { continue };
        if names.any(|other| other != name) {
            continue;
        }
        let confirmed = [0.9, 0.8].into_iter().all(|scale| {
            let place = LineBox {
                height: line.place.height * scale,
                ..line.place
            };
            read(place).is_some_and(|retry| {
                retry.confidence > line.confidence
                    && target(&retry) == Some(name)
                    && compact(&retry).skip(1).eq(compact(line).skip(1))
            })
        });
        if confirmed {
            lines[i].words[0]
                .text
                .replace_range(..1, &char::from(name).to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_ocr::ReadWord;

    fn line(text: &str, y: f32, confidence: f32) -> ReadLine {
        ReadLine {
            place: LineBox {
                center: (45., y),
                along: (1., 0.),
                length: 80.,
                height: 12.,
            },
            words: text
                .split_whitespace()
                .map(|s| ReadWord {
                    text: s.into(),
                    start: 0.,
                    end: 10.,
                })
                .collect(),
            confidence,
        }
    }

    #[test]
    fn both_readings_and_the_peer_must_agree() {
        let check = |retry: &str| {
            let mut lines = [line("i = 1;", 10., 0.94), line("1 = 2;", 34., 0.67)];
            let mut reads = ["i=2;", retry].into_iter();
            recheck(&mut lines, |_| Some(line(reads.next()?, 34., 0.93)));
            lines[1].text()
        };
        assert_eq!(check("i= 2;"), "i = 2;");
        for retry in ["1=2;", "j=2;", "i=3;"] {
            assert_eq!(check(retry), "1 = 2;");
        }
    }

    #[test]
    fn a_number_alone_or_in_a_comparison_needs_no_second_pass() {
        let mut lines = [
            line("1 = 2;", 10., 0.65),
            line("i=1;", 100., 0.95),
            line("1 == 2;", 110., 0.60),
            line("1 = 2;", 120., 0.98),
        ];
        recheck(&mut lines, |_| panic!("not an uncertain assignment"));
    }
}
