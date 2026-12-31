use image::RgbImage;
use oximd_ocr::{LineBox, ReadLine};

struct Ink {
    x: f32,
    top: f32,
    width: f32,
    rows: Vec<u32>,
}

impl Ink {
    fn height(&self) -> f32 {
        self.rows.len() as f32
    }

    fn equals(&self) -> bool {
        self.width > self.height() * 1.2
            && self
                .rows
                .split(|w| *w == 0)
                .filter(|band| !band.is_empty())
                .count()
                == 2
    }

    fn bang(&self) -> bool {
        let h = self.rows.len();
        if h < 12 || self.width * 3. > self.height() {
            return false;
        }
        let thick = |segment: &[u32]| segment.iter().copied().max().unwrap_or(0);
        let neck = self.rows[h / 2..h * 4 / 5]
            .iter()
            .copied()
            .min()
            .unwrap_or(0);
        thick(&self.rows[..h / 2]) * 2 >= neck * 3 && thick(&self.rows[h * 4 / 5..]) * 2 >= neck * 3
    }

    fn bracket(&self) -> bool {
        let h = self.rows.len();
        if h < 12 || self.width * 2. > self.height() {
            return false;
        }
        let stem = self.rows[h / 3..2 * h / 3]
            .iter()
            .max()
            .copied()
            .unwrap_or(0);
        let cap = |rows: &[u32]| rows.iter().any(|&w| w * 2 >= stem * 3);
        stem > 0 && cap(&self.rows[..h / 4]) && cap(&self.rows[3 * h / 4..])
    }
}

fn marks(image: &RgbImage, line: LineBox, start: f32, end: f32) -> Vec<Ink> {
    let half = (line.height * 0.39).round() as i32;
    let mut rows = vec![0; (half * 2 + 1) as usize];
    let mut result = Vec::new();
    let mut first = None;
    let stop = end.ceil() as i32;
    for x in start.floor() as i32..=stop {
        let mut found = false;
        if x < stop {
            for (i, count) in rows.iter_mut().enumerate() {
                let (u, v) = line.at(x as f32, line.height / 2. + (i as i32 - half) as f32);
                if u >= 0.
                    && v >= 0.
                    && image
                        .get_pixel_checked(u as u32, v as u32)
                        .is_some_and(|p| p[1] < 128)
                {
                    *count += 1;
                    found = true;
                }
            }
        }
        if found {
            first.get_or_insert(x);
        } else if let Some(left) = first.take() {
            let top = rows.iter().position(|n| *n > 0).unwrap();
            let bottom = rows.iter().rposition(|n| *n > 0).unwrap();
            if bottom > top {
                result.push(Ink {
                    x: (left + x) as f32 / 2.,
                    top: top as f32 - half as f32,
                    width: (x - left) as f32,
                    rows: rows[top..=bottom].to_vec(),
                });
            }
            rows.fill(0);
        }
    }
    result
}

fn verify_operator(line: &mut ReadLine, image: &RgbImage) {
    let mut depth = 0i32;
    let mut previous = None;
    for word in &mut line.words {
        let mut ink = None;
        let mut open = None;
        let mut fixes = Vec::new();
        for (col, (at, ch)) in word.text.char_indices().enumerate() {
            match ch {
                '[' => open = Some(col),
                ']' => open = None,
                _ => {}
            }
            if matches!(ch, 'l' | 'I' | '1' | 'i')
                && word.text[at + 1..].starts_with('=')
                && (depth > 0 || open.is_some())
                && previous.is_some_and(|prev: char| {
                    prev.is_ascii_alphanumeric() || matches!(prev, ')' | ']' | '_')
                })
            {
                let glyphs =
                    ink.get_or_insert_with(|| marks(image, line.place, word.start, word.end));
                if glyphs.len() == word.text.chars().count() {
                    let (a, b) = (&glyphs[col], &glyphs[col + 1]);
                    let pitch = b.x - a.x;
                    if depth > 0
                        && (0.3..0.7).contains(&(pitch / line.place.height))
                        && a.width < 0.40 * pitch
                        && a.bang()
                        && b.equals()
                    {
                        fixes.push((at, "!"));
                    } else if let Some(i) = open {
                        let left = &glyphs[i];
                        let cell = (a.x - left.x) / (col - i) as f32;
                        if (0.3..0.7).contains(&(cell / line.place.height))
                            && (pitch / cell - 2.).abs() < 0.2
                            && (a.height() - left.height()).abs() < 0.2 * cell
                            && (a.top - left.top).abs() < 0.2 * cell
                            && left.bracket()
                            && a.bracket()
                            && b.equals()
                        {
                            fixes.push((at, "] "));
                            open = None;
                        }
                    }
                }
            }
            depth += i32::from(ch == '(') - i32::from(ch == ')');
            previous = Some(ch);
        }
        for (at, replacement) in fixes.into_iter().rev() {
            word.text.replace_range(at..at + 1, replacement);
        }
    }
}

// A tiny pair of quotes can be its own tilted detection. The empty cell
// between them must have twice the step from the second quote to the colon.
fn quoted_space(line: &mut ReadLine, image: &RgbImage) {
    let [word] = line.words.as_mut_slice() else {
        return;
    };
    let mut p = line.place;
    if word.text != "·:" || p.along.0 < 0.98 || !(18.0..=144.).contains(&p.height) {
        return;
    }
    p.along = (1., 0.);
    let glyphs = marks(image, p, word.start, word.end);
    let [a, b, colon] = glyphs.as_slice() else {
        return;
    };
    let pitch = colon.x - b.x;
    let quote = |g: &Ink| {
        g.width < 0.65 * pitch
            && (0.25..0.75).contains(&(g.height() / pitch))
            && g.top < colon.top
            && g.top + g.height() < colon.top + 0.45 * colon.height()
    };
    if (0.3..0.7).contains(&(pitch / p.height))
        && quote(a)
        && quote(b)
        && (a.top - b.top).abs() < 0.22 * pitch
        && ((b.x - a.x) / pitch - 2.).abs() < 0.2
        && colon.width < 0.5 * pitch
        && colon
            .rows
            .split(|n| *n == 0)
            .filter(|s| !s.is_empty())
            .count()
            == 2
    {
        word.text = "' ':".into();
    }
}

fn verify_escapes(line: &mut ReadLine, image: &RgbImage) {
    let p = line.place;
    for word in &mut line.words {
        let Some(literal) = word.text.strip_prefix('\\') else {
            continue;
        };
        let mut chars = literal.chars();
        if !matches!(
            chars.next(),
            Some('0' | 'n' | 'r' | 't' | 'b' | 'f' | 'v' | 'a')
        ) || !matches!(chars.next(), Some('′' | '’' | '\''))
        {
            continue;
        }
        let ink = marks(image, p, word.start - 0.58 * p.height, word.end);
        let [quote, slash, letter, close, ..] = ink.as_slice() else {
            continue;
        };
        let pitch = (close.x - quote.x) / 3.;
        if !(0.3..0.7).contains(&(pitch / p.height))
            || slash.height() < pitch * 0.8
            || letter.height() < pitch * 0.7
        {
            continue;
        }
        if let Some(text) = read_cells(&ink, pitch, &word.text) {
            word.start = quote.x - quote.width / 2.;
            word.text = text;
        }
    }
}

pub(super) fn verify(lines: &mut [ReadLine], image: &RgbImage) {
    for line in lines {
        quoted_space(line, image);
        let place = line.place;
        if place.along.0 < 0.99 || !(18.0..=144.0).contains(&place.height) {
            continue;
        }
        if line.words.iter().any(|w| w.text.contains('=')) {
            verify_operator(line, image);
        }
        verify_escapes(line, image);
        if line.words.iter().any(|w| w.text.contains('\\'))
            && line.words.iter().any(|w| w.text.contains("=="))
        {
            verify_comparisons(line, image);
        }
    }
}

// Recover quotes and vertical bars only when the printed cells fit the pitch measured from ==.
fn verify_comparisons(line: &mut ReadLine, image: &RgbImage) {
    let p = line.place;
    let Some(anchor) = line.words.iter().find(|w| w.text.starts_with("==")) else {
        return;
    };
    let ink = marks(image, p, anchor.start, anchor.end);
    let [a, b, ..] = ink.as_slice() else { return };
    let pitch = b.x - a.x;
    if !a.equals() || !b.equals() || !(0.3..0.7).contains(&(pitch / p.height)) {
        return;
    }
    for (index, word) in line.words.iter_mut().enumerate() {
        let head = index == 0 && matches!(word.text.as_str(), "11" | "1|" | "|1");
        if !head && (!word.text.contains('\\') || word.text.contains("'\\")) {
            continue;
        }
        let start = if head {
            word.start - 4. * pitch
        } else {
            word.start
        };
        let ink = marks(image, p, start, word.end);
        if let Some(text) = read_cells(&ink, pitch, &word.text) {
            word.start = start;
            word.text = text;
        }
    }
}

fn read_cells(ink: &[Ink], pitch: f32, word: &str) -> Option<String> {
    let quote = |m: &Ink| {
        m.top < -0.3 * pitch
            && m.top + m.height() < 0.18 * pitch
            && (0.25..0.75).contains(&(m.height() / pitch))
            && m.width < pitch * 0.65
    };
    let bar =
        |m: &Ink| m.width < pitch * 0.35 && m.height() > pitch && m.top + m.height() > pitch * 0.4;
    let mut letters = word.chars().peekable();
    let mut out = String::new();
    let mut quotes = 0;
    let mut bars = 0;
    for (i, m) in ink.iter().enumerate() {
        if i > 0 {
            let distance = (m.x - ink[i - 1].x) / pitch;
            if (distance - distance.round()).abs() > 0.25
                || !(1.0..=2.0).contains(&distance.round())
            {
                return None;
            }
            if distance.round() == 2. {
                out.push(' ');
            }
        }
        if quote(m) {
            if matches!(letters.peek(), Some('\'' | '′' | '’')) {
                letters.next();
            }
            out.push('\'');
            quotes += 1;
        } else if bar(m) && matches!(letters.peek(), Some('1' | '|')) {
            letters.next();
            out.push('|');
            bars += 1;
        } else {
            out.push(letters.next()?);
        }
    }
    (letters.next().is_none()
        && quotes == 2
        && (bars == 0 || bars == 2 && out.contains("||"))
        && (out.contains("' '") || out.contains("'\\")))
    .then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    use oximd_ocr::ReadWord;

    #[test]
    fn both_quotes_and_both_strokes_have_to_be_printed() {
        let mark = |x, top, width, rows| Ink {
            x,
            top,
            width,
            rows: vec![1; rows],
        };
        let mut ink = [
            mark(10., -14., 7., 10),
            mark(50., -14., 7., 10),
            mark(90., -12., 4., 25),
            mark(110., -12., 4., 25),
        ];
        assert_eq!(read_cells(&ink, 20., "11").as_deref(), Some("' ' ||"));
        assert_eq!(read_cells(&ink[1..], 20., "11"), None);
        ink[2].width = 12.;
        assert_eq!(read_cells(&ink, 20., "11"), None);
    }

    #[test]
    fn an_exclamation_mark_read_as_a_letter_is_put_right() {
        let mut page = RgbImage::from_pixel(240, 50, image::Rgb([255; 3]));
        let stem_and_dot = [(60..64, 10..26), (60..64, 30..36)];
        let bars = [(76..92, 20..22), (76..92, 27..29)];
        for (columns, rows) in stem_and_dot.into_iter().chain(bars) {
            for x in columns {
                rows.clone()
                    .for_each(|y| page.put_pixel(x, y, image::Rgb([0; 3])));
            }
        }
        for sign in ["l=", "I=", "1=", "i="] {
            let word = |(text, start, end): (&str, f32, f32)| ReadWord {
                text: text.into(),
                start,
                end,
            };
            let words = [("(c", 0.0, 40.0), (sign, 55.0, 100.0), ("b)", 110.0, 150.0)];
            let mut lines = [ReadLine {
                place: LineBox {
                    center: (120.0, 25.0),
                    along: (1.0, 0.0),
                    length: 240.0,
                    height: 45.0,
                },
                words: words.map(word).into(),
                confidence: 0.9,
                code: true,
            }];

            verify(&mut lines, &page);

            assert_eq!(lines[0].text(), "(c != b)");
        }
    }

    #[test]
    fn a_vertical_stem_alone_does_not_make_an_exclamation_mark() {
        let mut mark = Ink {
            x: 0.,
            top: 0.,
            width: 4.,
            rows: vec![4; 20],
        };
        assert!(!mark.bang());
        assert!(!mark.bracket());
        mark.rows[..2].fill(7);
        mark.rows[18..].fill(7);
        assert!(mark.bracket());
        mark.rows.fill(4);
        mark.rows[12..15].fill(0);
        assert!(mark.bang());
    }
}
