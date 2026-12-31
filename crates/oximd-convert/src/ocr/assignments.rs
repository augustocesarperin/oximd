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
        if let Some((from, to)) = verify_case(lines, i, &mut read) {
            for word in &mut lines[i].words {
                word.text = word.text.replace(from, &to.to_string());
            }
        }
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

fn names(line: &ReadLine) -> impl Iterator<Item = char> + '_ {
    line.words.iter().flat_map(|w| {
        w.text
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|s| s.len() == 1)
            .filter_map(|s| s.chars().next().filter(char::is_ascii_alphabetic))
    })
}

fn verify_case(
    lines: &[ReadLine],
    i: usize,
    read: &mut impl FnMut(LineBox) -> Option<ReadLine>,
) -> Option<(char, char)> {
    let line = &lines[i];
    let statement = |l: &ReadLine| {
        l.place.along.0 > 0.98
            && l.words.last().is_some_and(|w| w.text.ends_with(';'))
            && !l
                .words
                .iter()
                .any(|w| w.text.contains(['\'', '"', '/', '\\']))
    };
    if line.confidence >= 0.9 || !statement(line) {
        return None;
    }
    let peers = &lines[i.saturating_sub(6)..(i + 7).min(lines.len())];
    let other = peers.iter().filter(|p| {
        p.confidence >= 0.9
            && statement(p)
            && (line.place.center.1 - p.place.center.1).abs() < line.place.height * 6.
            && (line.place.center.0 - p.place.center.0).abs()
                < (line.place.length + p.place.length) * 0.5
    });
    let mut observed = [false; 128];
    for name in other.flat_map(names) {
        observed[name as usize] = true;
    }
    let (from, to) = names(line).find_map(|name| {
        let other = if name.is_ascii_uppercase() {
            name.to_ascii_lowercase()
        } else {
            name.to_ascii_uppercase()
        };
        (!observed[name as usize] && observed[other as usize]).then_some((name, other))
    })?;
    if names(line).any(|name| name == to)
        || names(line).filter(|&name| name == from).count()
            != compact(line).filter(|&c| c == from as u8).count()
    {
        return None;
    }
    for scale in [0.85, 0.75] {
        let retry = read(LineBox {
            height: line.place.height * scale,
            ..line.place
        })?;
        let expected = compact(line).map(|c| if c == from as u8 { to as u8 } else { c });
        if retry.confidence < 0.85
            || retry.confidence <= line.confidence
            || !compact(&retry).eq(expected)
        {
            return None;
        }
    }
    Some((from, to))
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
            code: false,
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
    fn case_changes_only_for_isolated_names_confirmed_by_pixels_and_a_peer() {
        let check = |before: &str, second: &str, peer: &str| {
            let mut lines = [line(before, 10., 0.82), line(peer, 34., 0.96)];
            let mut retries = [before.to_ascii_lowercase(), second.into()].into_iter();
            recheck(&mut lines, |_| Some(line(&retries.next()?, 10., 0.92)));
            lines[0].text()
        };
        assert_eq!(check("X = X*2;", "x=x*2;", "use(x);"), "x = x*2;");
        assert_eq!(check("int k,X;", "int k,x;", "use(x);"), "int k,x;");
        for (before, retry, peer) in [
            ("X = X*2;", "x=x+2;", "use(x);"),
            ("X = X*2;", "X=X*2;", "use(x);"),
            ("X = X*2;", "x=x*2;", "use(X);"),
            ("X = X*2;", "x=x*2;", "use(x,X);"),
            ("X = 1;", "x=1;", "use(xyz);"),
            ("X = 1;", "x=1;", "use(x_1);"),
            ("X = 'X';", "x='x';", "use(x);"),
        ] {
            assert_eq!(check(before, retry, peer), before);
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
