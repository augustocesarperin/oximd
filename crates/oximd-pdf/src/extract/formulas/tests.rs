mod brackets;
mod fractions;
mod layout;
mod limits;
mod prose;
mod scripts;
mod signs;

use super::rules::Wall;
use super::*;

#[derive(Default)]
struct Page {
    spans: Vec<TextSpanOut>,
    glyphs: Vec<FormulaGlyph>,
    bars: Vec<Bar>,
    walls: Vec<Wall>,
}

impl Page {
    fn set(&mut self, text: &str, x: f64, y: f64, size: f64, math: bool) -> f64 {
        let mut at = x;
        let mut places = Vec::new();
        for ch in text.chars() {
            places.push((ch, at, at + 0.5 * size));
            at += 0.5 * size;
        }
        self.place(text, &places, y, size, math);
        at
    }

    fn place(&mut self, text: &str, places: &[(char, f64, f64)], y: f64, size: f64, math: bool) {
        let seq = self.spans.len();
        for &(ch, x0, x1) in places.iter().filter(|(ch, _, _)| !ch.is_whitespace()) {
            self.glyphs.push(FormulaGlyph {
                seq,
                text: ch.to_string(),
                x0,
                x1,
                y,
                size,
                slanted: false,
                from_symbol: false,
                tall: None,
            });
        }
        self.spans.push(TextSpanOut {
            text: text.to_string(),
            x: places[0].1,
            ink_x: places[0].1,
            ink_end_x: places[places.len() - 1].2,
            leading_space: 0.0,
            y,
            level: y,
            end_x: places[places.len() - 1].2,
            end_y: y,
            sideways: None,
            callout: false,
            size,
            bold: false,
            italic: false,
            monospace: false,
            math,
            family: 0,
            unmapped_subset: None,
            invisible: false,
            clipped: false,
            mcid: None,
            seq,
            tex: None,
            blanks: Vec::new(),
        });
    }

    fn tall(&mut self, ch: char, (x0, x1): (f64, f64), y: f64, shape: TallShape) {
        self.place(&ch.to_string(), &[(ch, x0, x1)], y, 10.0, true);
        if let Some(glyph) = self.glyphs.last_mut() {
            glyph.tall = Some(shape);
        }
    }

    fn signs(&mut self, y: f64, size: f64, places: &[(char, f64, f64)]) {
        for &place in places {
            self.place(&place.0.to_string(), &[place], y, size, true);
        }
    }

    fn style(&mut self, style: impl Fn(&mut TextSpanOut)) {
        self.spans.last_mut().into_iter().for_each(style);
    }

    fn italic(&mut self, text: &str, x: f64, y: f64, size: f64) -> f64 {
        let end = self.set(text, x, y, size, false);
        self.style(|span| span.italic = true);
        end
    }

    fn bar(&mut self, x0: f64, x1: f64, y: f64) {
        self.bars.push(Bar {
            x0,
            x1,
            y,
            is_seen: false,
        });
    }

    fn wall(&mut self, x: f64, y0: f64, y1: f64) {
        self.walls.push(Wall { x, y0, y1 });
    }

    fn frame(&mut self, (x0, x1): (f64, f64), (y0, y1): (f64, f64)) {
        self.bar(x0, x1, y0);
        self.bar(x0, x1, y1);
        self.wall(x0, y0, y1);
        self.wall(x1, y0, y1);
    }

    fn whole(&mut self, text: &str, x0: f64, x1: f64, y: f64, size: f64) {
        self.place("x", &[('x', x0, x1)], y, size, false);
        if let (Some(glyph), Some(span)) = (self.glyphs.last_mut(), self.spans.last_mut()) {
            glyph.text = text.to_string();
            span.text = text.to_string();
        }
    }

    fn read(mut self) -> Vec<TextSpanOut> {
        let rules = Rules::new(self.bars, self.walls);
        read_formulas(&mut self.spans, &self.glyphs, &rules);
        self.spans
    }

    fn texts(self) -> Vec<String> {
        self.read()
            .into_iter()
            .filter(|span| span.tex.is_some())
            .map(|span| span.text)
            .collect()
    }

    fn formulas(self) -> Vec<String> {
        self.read()
            .into_iter()
            .filter_map(|span| span.tex)
            .collect()
    }
}

fn delimiter(ch: char, bottom: i16) -> TallShape {
    TallShape {
        top: 40,
        bottom,
        sign: TallSign::Delimiter(ch),
    }
}
