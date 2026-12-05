use super::*;

pub(super) const MAX_FORM_DEPTH: usize = 8;
pub(super) const MAX_FORM_OPERATIONS: usize = 2_000_000;
pub(super) const INVISIBLE_RENDER_MODE: i32 = 3;
pub(super) const MIN_COLUMN_JUMP_EM: f64 = 2.0;
pub(super) const MAX_PLACED_IMAGES: usize = 256;
const TURNED_MIN_SLOPE: f64 = 0.99;
pub(super) const ACCENT_MAX_RISE_EM: f64 = 0.5;
pub(super) const OVERLAY_MAX_SHIFT_EM: f64 = 0.3;
pub(super) const NEGATION_SLASH: char = '\u{338}';
pub(super) const MAPS_TO: char = '\u{21A6}';

pub(super) const MIN_LEADER_GLYPHS: usize = 3;

pub(crate) fn clean_glyph_text(glyphs: &mut [(u32, String)]) {
    for (_, text) in glyphs.iter_mut() {
        if !text.is_empty() && text.chars().all(is_stray_control) {
            text.clear();
        }
        if text.contains(['\n', '\r']) {
            *text = text.replace(['\n', '\r'], " ");
        }
        if text.contains('\u{2011}') {
            *text = text.replace('\u{2011}', "-");
        }
    }
    let mut start = 0;
    while start < glyphs.len() {
        let code = glyphs[start].0;
        let run = glyphs[start..]
            .iter()
            .take_while(|(other, text)| *other == code && text == "\u{FFFD}")
            .count();
        if run >= MIN_LEADER_GLYPHS {
            glyphs[start..start + run]
                .iter_mut()
                .for_each(|(_, text)| text.clear());
        }
        start += run.max(1);
    }
}

pub(crate) fn without_textless_marks(text: &str) -> String {
    let chars: Vec<char> = text.chars().filter(|&ch| !is_stray_control(ch)).collect();
    chars
        .chunk_by(|a, b| a == b)
        .filter(|run| !(run[0] == '\u{FFFD}' && run.len() >= MIN_LEADER_GLYPHS))
        .flatten()
        .collect()
}

pub(super) fn is_stray_control(ch: char) -> bool {
    ch.is_ascii_control() && !ch.is_ascii_whitespace()
}

#[derive(Default)]
pub(super) struct GlyphLayout {
    pub(super) text: String,
    pub(super) advance: f64,
    leading_space: f64,
    pub(super) ink: Option<(f64, f64)>,
    pub(super) first_glyph_end: Option<f64>,
    pub(super) last_glyph_start: f64,
    pub(super) last_glyph_end: f64,
}

pub(super) struct DrawnGlyph {
    pub(super) ch: char,
    pub(super) start_x: f64,
    pub(super) end_x: f64,
    pub(super) y: f64,
    pub(super) size: f64,
    pub(super) math: bool,
}

impl DrawnGlyph {
    fn has_underscore_before(&self, previous: &DrawnGlyph, paths: &PathCollector) -> bool {
        let gap = self.start_x - previous.end_x;
        if gap < 0.25 * self.size || gap > 0.7 * self.size {
            return false;
        }
        let Some((y, left, right)) = paths.last_horizontal_stroke() else {
            return false;
        };
        let tolerance = 0.08 * self.size;
        (self.y - previous.y).abs() <= tolerance
            && (self.size - previous.size).abs() <= tolerance
            && (left - previous.end_x).abs() <= tolerance
            && (right - self.start_x).abs() <= tolerance
            && (self.y - 0.16 * self.size..=self.y + tolerance).contains(&y)
            && previous.ch.is_alphanumeric()
            && self.ch.is_alphanumeric()
    }

    pub(super) fn as_drawn_over(&self, sign: &DrawnGlyph) -> Option<String> {
        if self.ch == '/' && sign.ch == '0' {
            let center = |g: &DrawnGlyph| (g.start_x + g.end_x) / 2.0;
            let tolerance = 0.1 * self.size;
            return ((self.size - sign.size).abs() <= tolerance
                && (self.y - sign.y).abs() <= tolerance
                && (center(self) - center(sign)).abs() <= tolerance
                && self.end_x > self.start_x
                && sign.end_x > sign.start_x)
                .then(|| "∅".to_string());
        }
        let on_the_sign = (self.start_x - sign.start_x).abs() <= self.size * OVERLAY_MAX_SHIFT_EM
            && (self.y - sign.y).abs() <= self.size * ACCENT_MAX_RISE_EM;
        if !on_the_sign {
            return None;
        }
        if self.ch == '\u{337}' && self.end_x > sign.start_x && self.start_x < sign.end_x {
            return match sign.ch {
                'L' => Some("Ł".into()),
                'l' => Some("ł".into()),
                _ => None,
            };
        }
        overlaid(self.ch, sign.ch)
    }

    pub(super) fn as_accent_of(&self, letter: &DrawnGlyph) -> Option<String> {
        let mark = combining_mark(self.ch)?;
        let center = (self.start_x + self.end_x) / 2.0;
        let on_the_letter = (letter.start_x..letter.end_x).contains(&center)
            && (self.y - letter.y).abs() <= self.size * ACCENT_MAX_RISE_EM;
        if !on_the_letter || !letter.ch.is_alphabetic() {
            return None;
        }
        if letter.math {
            return matches!(
                mark,
                '\u{302}' | '\u{303}' | '\u{304}' | '\u{307}' | '\u{308}'
            )
            .then(|| format!("{}{mark}", letter.ch));
        }
        Some(accented(letter.ch, mark))
    }
}

pub(super) fn overlaid(mark: char, sign: char) -> Option<String> {
    match (mark, sign) {
        (NEGATION_SLASH, sign) if !sign.is_whitespace() => Some(accented(sign, NEGATION_SLASH)),
        (MAPS_TO, '\u{2192}') => Some(MAPS_TO.to_string()),
        _ => None,
    }
}

pub(super) fn join_signs_drawn_over(text: String) -> String {
    if !text.contains([NEGATION_SLASH, MAPS_TO]) {
        return text;
    }
    let mut joined = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match chars.peek().and_then(|&next| overlaid(ch, next)) {
            Some(sign) => {
                joined.push_str(&sign);
                chars.next();
            }
            None => joined.push(ch),
        }
    }
    joined
}

pub(super) fn combining_mark(accent: char) -> Option<char> {
    Some(match accent {
        '`' => '\u{300}',
        '\u{b4}' => '\u{301}',
        '^' | '\u{2c6}' => '\u{302}',
        '~' | '\u{2dc}' => '\u{303}',
        '\u{af}' => '\u{304}',
        '\u{2d8}' => '\u{306}',
        '\u{2d9}' => '\u{307}',
        '\u{a8}' => '\u{308}',
        '\u{2da}' => '\u{30a}',
        '\u{2dd}' => '\u{30b}',
        '\u{2c7}' => '\u{30c}',
        '\u{b8}' => '\u{327}',
        '\u{2db}' => '\u{328}',
        _ => return None,
    })
}

pub(super) fn accented(letter: char, mark: char) -> String {
    let dotted = match letter {
        '\u{131}' => 'i',
        '\u{237}' => 'j',
        other => other,
    };
    compose(dotted, mark).map_or_else(|| format!("{letter}{mark}"), String::from)
}

pub(super) struct Interpreter<'a> {
    pub(super) doc: &'a Document,
    pub(super) font_cache: &'a FontCache,
    pub(super) resources: Option<&'a lopdf::Dictionary>,
    pub(super) fonts: FontMaps,
    pub(super) font_name: Option<String>,
    pub(super) in_text: bool,
    pub(super) text_matrix: [f64; 6],
    pub(super) line_matrix: [f64; 6],
    pub(super) font_size: f64,
    pub(super) char_spacing: f64,
    pub(super) word_spacing: f64,
    pub(super) horizontal_scaling: f64,
    pub(super) leading: f64,
    pub(super) render_mode: i32,
    pub(super) rise: f64,
    pub(super) spans: Vec<TextSpanOut>,
    pub(super) plots: Vec<plots::Plot>,
    pub(super) graphics_stack: Vec<GraphicsState>,
    pub(super) ctm: [f64; 6],
    pub(super) marked_content: Vec<MarkedContent>,
    pub(super) last_glyph: Option<DrawnGlyph>,
    pub(super) span_seq: usize,
    pub(super) form_depth: usize,
    pub(super) active_forms: Vec<lopdf::ObjectId>,
    pub(super) form_operations: usize,
    pub(super) paths: PathCollector,
    pub(super) images_drawn: usize,
    pub(super) image_area: f64,
    pub(super) curves: usize,
    pub(super) placed_images: Vec<PlacedImage>,
    pub(super) vector_forms: Vec<Bbox>,
    pub(super) shows: usize,
    pub(super) invisible_shows: usize,
}

pub(super) struct GraphicsState {
    span_start: usize,
    stroke_start: usize,
    plots: usize,
    pub(super) ctm: [f64; 6],
    pub(super) font_name: Option<String>,
    pub(super) font_size: f64,
    pub(super) char_spacing: f64,
    pub(super) word_spacing: f64,
    pub(super) horizontal_scaling: f64,
    pub(super) leading: f64,
    pub(super) render_mode: i32,
    pub(super) rise: f64,
}

#[derive(Default)]
pub(super) struct MarkedContent {
    pub(super) actual_text: Option<String>,
    pub(super) consumed: bool,
    pub(super) mcid: Option<u32>,
}

impl<'a> Interpreter<'a> {
    pub(super) fn new(doc: &'a Document, page_id: ObjectId, font_cache: &'a FontCache) -> Self {
        Self {
            doc,
            font_cache,
            resources: page_resources(doc, page_id),
            fonts: FontMaps::from_page(doc, page_id, font_cache),
            font_name: None,
            in_text: false,
            text_matrix: IDENTITY,
            line_matrix: IDENTITY,
            font_size: 12.0,
            char_spacing: 0.0,
            word_spacing: 0.0,
            horizontal_scaling: 100.0,
            leading: 0.0,
            render_mode: 0,
            rise: 0.0,
            spans: Vec::new(),
            plots: Vec::new(),
            graphics_stack: Vec::new(),
            ctm: IDENTITY,
            marked_content: Vec::new(),
            last_glyph: None,
            span_seq: 0,
            form_depth: 0,
            active_forms: Vec::new(),
            form_operations: 0,
            paths: PathCollector::default(),
            images_drawn: 0,
            image_area: 0.0,
            curves: 0,
            placed_images: Vec::new(),
            vector_forms: Vec::new(),
            shows: 0,
            invisible_shows: 0,
        }
    }

    pub(super) fn save_graphics_state(&self) -> GraphicsState {
        GraphicsState {
            span_start: self.spans.len(),
            stroke_start: self.paths.stroke_count(),
            plots: self.plots.len(),
            ctm: self.ctm,
            font_name: self.font_name.clone(),
            font_size: self.font_size,
            char_spacing: self.char_spacing,
            word_spacing: self.word_spacing,
            horizontal_scaling: self.horizontal_scaling,
            leading: self.leading,
            render_mode: self.render_mode,
            rise: self.rise,
        }
    }

    pub(super) fn restore_graphics_state(&mut self, state: GraphicsState) {
        self.ctm = state.ctm;
        self.font_name = state.font_name;
        self.font_size = state.font_size;
        self.char_spacing = state.char_spacing;
        self.word_spacing = state.word_spacing;
        self.horizontal_scaling = state.horizontal_scaling;
        self.leading = state.leading;
        self.render_mode = state.render_mode;
        self.rise = state.rise;
    }

    pub(super) fn current_mcid(&self) -> Option<u32> {
        if self.form_depth != 0 {
            return None;
        }
        self.marked_content
            .iter()
            .rev()
            .find_map(|scope| scope.mcid)
    }

    pub(super) fn handle(&mut self, op: &Operation) -> Result<(), String> {
        match op.operator.as_str() {
            "q" => self.graphics_stack.push(self.save_graphics_state()),
            "Q" => {
                if let Some(m) = self.graphics_stack.pop() {
                    if self.form_depth == 0
                        && self.plots.len() == m.plots
                        && self.plots.len() < MAX_PLACED_IMAGES
                    {
                        self.plots.extend(plots::panel(
                            &self.spans[m.span_start..],
                            &self.paths,
                            m.stroke_start,
                        ));
                    }
                    self.restore_graphics_state(m);
                }
            }
            "cm" => {
                if let Some(m) = matrix_from_operands(&op.operands) {
                    self.ctm = multiply_matrix(self.ctm, m);
                }
            }
            "Do" => self.handle_do(&op.operands)?,
            "EI" => self.record_image(),
            "BT" => {
                self.in_text = true;
                self.text_matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
                self.line_matrix = self.text_matrix;
            }
            "ET" => {
                self.in_text = false;
            }
            "Tf" => {
                if op.operands.len() >= 2 {
                    if let Object::Name(name) = &op.operands[0] {
                        self.font_name = Some(String::from_utf8_lossy(name).into_owned());
                    }
                    if let Ok(size) = as_f64(&op.operands[1]) {
                        self.font_size = size.abs().max(0.1);
                    }
                }
            }
            "Tr" => {
                if let Some(v) = op.operands.first().and_then(|o| as_f64(o).ok()) {
                    self.render_mode = v as i32;
                }
            }
            "Tc" => {
                if let Some(v) = op.operands.first().and_then(|o| as_f64(o).ok()) {
                    self.char_spacing = v;
                }
            }
            "Tw" => {
                if let Some(v) = op.operands.first().and_then(|o| as_f64(o).ok()) {
                    self.word_spacing = v;
                }
            }
            "Tz" => {
                if let Some(v) = op.operands.first().and_then(|o| as_f64(o).ok()) {
                    self.horizontal_scaling = v;
                }
            }
            "TL" => {
                if let Some(v) = op.operands.first().and_then(|o| as_f64(o).ok()) {
                    self.leading = v;
                }
            }
            "Ts" => {
                if let Some(v) = op.operands.first().and_then(|o| as_f64(o).ok()) {
                    self.rise = v;
                }
            }
            "Tm" => {
                if let Some(m) = matrix_from_operands(&op.operands) {
                    self.text_matrix = m;
                    self.line_matrix = m;
                }
            }
            "Td" => {
                if op.operands.len() >= 2 {
                    let tx = as_f64(&op.operands[0]).unwrap_or(0.0);
                    let ty = as_f64(&op.operands[1]).unwrap_or(0.0);
                    self.text_matrix =
                        multiply_matrix(self.line_matrix, [1.0, 0.0, 0.0, 1.0, tx, ty]);
                    self.line_matrix = self.text_matrix;
                }
            }
            "TD" => {
                if op.operands.len() >= 2 {
                    let tx = as_f64(&op.operands[0]).unwrap_or(0.0);
                    let ty = as_f64(&op.operands[1]).unwrap_or(0.0);
                    self.leading = -ty;
                    self.text_matrix =
                        multiply_matrix(self.line_matrix, [1.0, 0.0, 0.0, 1.0, tx, ty]);
                    self.line_matrix = self.text_matrix;
                }
            }
            "T*" => {
                self.text_matrix =
                    multiply_matrix(self.line_matrix, [1.0, 0.0, 0.0, 1.0, 0.0, -self.leading]);
                self.line_matrix = self.text_matrix;
            }
            "Tj" | "'" | "\"" => {
                if op.operator == "\"" && op.operands.len() >= 3 {
                    self.word_spacing = as_f64(&op.operands[0])?;
                    self.char_spacing = as_f64(&op.operands[1])?;
                }
                if op.operator == "'" || op.operator == "\"" {
                    self.text_matrix =
                        multiply_matrix(self.line_matrix, [1.0, 0.0, 0.0, 1.0, 0.0, -self.leading]);
                    self.line_matrix = self.text_matrix;
                }
                if let Some(obj) = op.operands.last() {
                    self.show_text(obj, &[])?;
                }
            }
            "TJ" => {
                if let Some(Object::Array(items)) = op.operands.first() {
                    for (index, item) in items.iter().enumerate() {
                        match item {
                            Object::String(_, _) => self.show_text(item, &items[index + 1..])?,
                            Object::Integer(offset) => self.apply_tj_offset(*offset as f64),
                            Object::Real(offset) => self.apply_tj_offset(*offset),
                            _ => {}
                        }
                    }
                }
            }
            "BDC" | "BMC" => {
                self.capture_marked_content(&op.operands);
            }
            "m" | "l" | "c" | "v" | "y" | "re" | "h" => self.build_path(op),
            "S" => self.paths.stroke(),
            "B" | "B*" => self.paths.fill_and_stroke(),
            "s" => {
                self.paths.close();
                self.paths.stroke();
            }
            "b" | "b*" => {
                self.paths.close();
                self.paths.fill_and_stroke();
            }
            "f" | "F" | "f*" => self.paths.fill(),
            "n" => self.paths.discard(),
            "EMC" => {
                self.marked_content.pop();
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn build_path(&mut self, op: &Operation) {
        let numbers: Vec<f64> = op.operands.iter().filter_map(|o| as_f64(o).ok()).collect();
        let at = |index: usize| -> Option<(f64, f64)> {
            Some(transform_point(
                self.ctm,
                *numbers.get(index)?,
                *numbers.get(index + 1)?,
            ))
        };
        match op.operator.as_str() {
            "m" => at(0).into_iter().for_each(|p| self.paths.move_to(p)),
            "l" => at(0).into_iter().for_each(|p| self.paths.line_to(p)),
            "c" => {
                self.curves += 1;
                at(4).into_iter().for_each(|p| self.paths.curve_to(p));
            }
            "v" | "y" => {
                self.curves += 1;
                at(2).into_iter().for_each(|p| self.paths.curve_to(p));
            }
            "h" => self.paths.close(),
            "re" if numbers.len() >= 4 => {
                let (x, y, w, h) = (numbers[0], numbers[1], numbers[2], numbers[3]);
                let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
                    .map(|(px, py)| transform_point(self.ctm, px, py));
                self.paths.rectangle(corners);
            }
            _ => {}
        }
    }

    pub(super) fn text_is_slanted(&self) -> bool {
        let [a, b, c, d, ..] = multiply_matrix(self.ctm, self.text_matrix);
        let axes = a.hypot(b) * c.hypot(d);
        axes > 0.0 && (a * c + b * d).abs() / axes >= SLANT_MIN_COSINE
    }

    pub(super) fn rendered_font_size(&self, font: &str) -> f64 {
        let em = (self.font_size * self.fonts.em_scale(font)).abs();
        let rendering = multiply_matrix(self.ctm, self.text_matrix);
        let size = em * rendering[2].hypot(rendering[3]);
        if size.is_finite() && size > 0.0 {
            size
        } else {
            em
        }
    }

    pub(super) fn apply_tj_offset(&mut self, offset: f64) {
        let adj = -offset / 1000.0 * self.font_size * (self.horizontal_scaling / 100.0);
        self.text_matrix = multiply_matrix(self.text_matrix, [1.0, 0.0, 0.0, 1.0, adj, 0.0]);
    }

    pub(super) fn capture_marked_content(&mut self, operands: &[Object]) {
        let mut scope = MarkedContent::default();
        for op in operands {
            if let Object::Dictionary(dict) = op {
                if let Ok(Object::Integer(mcid)) = dict.get(b"MCID") {
                    scope.mcid = u32::try_from(*mcid).ok();
                }
                if let Ok(Object::String(bytes, _)) = dict.get(b"ActualText") {
                    let text = decode_pdf_text_string(self.doc, bytes);
                    scope.actual_text = Some(
                        without_textless_marks(&text)
                            .chars()
                            .map(|ch| {
                                if ch.is_whitespace() && ch != '\t' {
                                    ' '
                                } else {
                                    ch
                                }
                            })
                            .collect(),
                    );
                }
            }
        }
        self.marked_content.push(scope);
    }

    fn show_text(&mut self, obj: &Object, following: &[Object]) -> Result<(), String> {
        if !self.in_text {
            return Ok(());
        }
        let Object::String(raw, _) = obj else {
            return Ok(());
        };
        self.shows += 1;
        if self.draws_invisibly() {
            self.invisible_shows += 1;
        }
        let font = self.font_name.clone().unwrap_or_default();
        let mut glyphs = self.fonts.glyphs(&font, raw);
        clean_glyph_text(&mut glyphs);
        let draws_symbols = self.fonts.draws_symbols(&font);
        let actual_text = self
            .marked_content
            .iter_mut()
            .rev()
            .find(|scope| scope.actual_text.is_some())
            .filter(|scope| {
                !(draws_symbols
                    && scope
                        .actual_text
                        .as_deref()
                        .is_some_and(is_private_use_only))
            })
            .map(|scope| {
                if std::mem::replace(&mut scope.consumed, true) {
                    String::new()
                } else {
                    scope.actual_text.clone().unwrap_or_default()
                }
            });
        if actual_text.is_some() {
            self.show_glyphs(&font, &glyphs, actual_text);
            return Ok(());
        }
        if let (Some((code, glyph)), [offset, Object::String(next, _), ..]) =
            (glyphs.last_mut(), following)
        {
            if glyph == " " && !next.is_empty() && !self.draws_invisibly() {
                let units = self.fonts.advance_units(&font, *code);
                let width = units / 1000.0 * self.font_size;
                let back = as_f64(offset).unwrap_or_default() / 1000.0 * self.font_size;
                let net = width + self.glyph_spacing(&font, *code) - back;
                let em = self.font_size.abs() * self.fonts.em_scale(&font);
                if back > 0. && net.abs() <= Self::minimum_space_width(em, width) {
                    glyph.clear();
                }
            }
        }
        if self.sets_monospace(&font) {
            self.show_glyphs(&font, &glyphs, None);
            return Ok(());
        }
        let mut rest = glyphs.as_slice();
        while let Some((cell, blank)) = self.column_jump(&font, rest) {
            self.show_glyphs(&font, &rest[..cell], None);
            let jump = self.lay_out_glyphs(&font, &rest[cell..cell + blank]);
            self.text_matrix = translate_x(self.text_matrix, jump.advance);
            rest = &rest[cell + blank..];
        }
        self.show_glyphs(&font, rest, None);
        Ok(())
    }

    pub(super) fn column_jump(
        &self,
        font: &str,
        glyphs: &[(u32, String)],
    ) -> Option<(usize, usize)> {
        let min_blank = self.font_size.abs() * self.fonts.em_scale(font) * MIN_COLUMN_JUMP_EM;
        let mut ink_end = 0;
        let mut blank = 0.0;
        for (index, (code, glyph)) in glyphs.iter().enumerate() {
            if !glyph.chars().all(char::is_whitespace) {
                if ink_end > 0 && blank >= min_blank {
                    return Some((ink_end, index - ink_end));
                }
                ink_end = index + 1;
                blank = self.char_spacing;
            } else {
                let width = self.fonts.advance_units(font, *code) / 1000.0 * self.font_size;
                blank += width + self.glyph_spacing(font, *code);
            }
        }
        None
    }

    pub(super) fn glyph_spacing(&self, font: &str, code: u32) -> f64 {
        if code == 32 && self.fonts.applies_word_spacing(font) {
            self.char_spacing + self.word_spacing
        } else {
            self.char_spacing
        }
    }

    pub(super) fn show_glyphs(
        &mut self,
        font: &str,
        glyphs: &[(u32, String)],
        actual_text: Option<String>,
    ) {
        let (tx, ty) = transform_point(self.text_matrix, 0.0, self.rise);
        let (mut x, y) = transform_point(self.ctm, tx, ty);
        let size = self.rendered_font_size(font);
        let layout = self.lay_out_glyphs(font, glyphs);
        let start_matrix = self.text_matrix;
        self.text_matrix = translate_x(start_matrix, layout.advance);
        let has_replacement = actual_text.is_some();
        let mut text = actual_text.unwrap_or_else(|| join_signs_drawn_over(layout.text));
        if text.is_empty() {
            return;
        }
        let at_offset = |offset: f64| {
            let (tx, ty) = transform_point(translate_x(start_matrix, offset), 0.0, self.rise);
            transform_point(self.ctm, tx, ty)
        };
        let (end_x, end_y) = at_offset(layout.last_glyph_end);
        let (ink_x, ink_end_x) = layout
            .ink
            .map_or((x, x), |(from, to)| (at_offset(from).0, at_offset(to).0));
        let first_end_x = at_offset(layout.first_glyph_end.unwrap_or(layout.last_glyph_end)).0;
        let last_start_x = at_offset(layout.last_glyph_start).0;
        let style = self.fonts.style(font);
        let drawn = |ch: Option<char>, start_x: f64, end_x: f64| {
            ch.map(|ch| DrawnGlyph {
                ch,
                start_x,
                end_x,
                y,
                size,
                math: style.math,
            })
        };
        let leading_space = if layout.leading_space > 0. && !has_replacement {
            at_offset(layout.leading_space).0 - x
        } else {
            0.
        };
        if let Some(first) = drawn(text.chars().next(), x, first_end_x) {
            if self.join_drawn_marks(first, &mut text) {
                x = first_end_x;
            }
        }
        if text.is_empty() {
            return;
        }
        self.last_glyph = drawn(text.chars().next_back(), last_start_x, end_x);
        let seq = self.span_seq;
        self.span_seq += 1;
        self.spans.push(TextSpanOut {
            callout: matches!(text.trim().chars().next(), Some('❶'..='❿'))
                && self.fonts.draws_annotations(font),
            text,
            x,
            ink_x: ink_x.max(x),
            ink_end_x,
            leading_space,
            y,
            level: y,
            end_x,
            end_y,
            sideways: ((end_y - y).abs() > TURNED_MIN_SLOPE * (end_x - x).abs()).then_some(
                if end_y > y {
                    SidewaysText::RunsUp
                } else {
                    SidewaysText::RunsDown
                },
            ),
            size,
            bold: style.bold,
            italic: style.italic || self.text_is_slanted(),
            monospace: self.sets_monospace(font),
            math: style.math,
            family: style.family,
            unmapped_subset: if has_replacement {
                None
            } else {
                style.unmapped_subset
            },
            invisible: self.draws_invisibly(),
            mcid: self.current_mcid(),
            seq,
        });
    }

    pub(super) fn draws_invisibly(&self) -> bool {
        self.render_mode == INVISIBLE_RENDER_MODE
    }

    pub(super) fn sets_monospace(&self, font: &str) -> bool {
        !self.draws_invisibly() && self.fonts.style(font).monospace
    }

    fn join_drawn_marks(&mut self, first: DrawnGlyph, text: &mut String) -> bool {
        let (Some(previous), Some(before)) = (self.last_glyph.take(), self.spans.last_mut()) else {
            return false;
        };
        if first.has_underscore_before(&previous, &self.paths) {
            before.text.push('_');
            before.end_x = first.start_x;
            before.ink_end_x = first.start_x;
            return false;
        }
        if let Some(letter) = previous
            .as_drawn_over(&first)
            .or_else(|| previous.as_accent_of(&first))
        {
            before.text.pop();
            before.end_x = previous.start_x;
            before.ink_end_x = previous.start_x;
            if before.text.is_empty() {
                self.spans.pop();
            }
            text.replace_range(..first.ch.len_utf8(), &letter);
            return false;
        }
        let Some(letter) = first.as_accent_of(&previous) else {
            return false;
        };
        before.text.pop();
        before.text.push_str(&letter);
        text.remove(0);
        self.last_glyph = letter
            .chars()
            .next_back()
            .map(|ch| DrawnGlyph { ch, ..previous });
        true
    }

    fn minimum_space_width(em: f64, width: f64) -> f64 {
        (MIN_WORD_GAP_EM * em).min(width * MIN_DRAWN_SPACE_SHARE)
    }

    pub(super) fn lay_out_glyphs(&self, font: &str, glyphs: &[(u32, String)]) -> GlyphLayout {
        let scale = self.horizontal_scaling / 100.0;
        let em = self.font_size.abs() * self.fonts.em_scale(font);
        let spaces_are_columns = self.sets_monospace(font);
        let mut layout = GlyphLayout::default();
        let mut gap_after_previous = false;
        for (code, glyph) in glyphs {
            let width = self.fonts.advance_units(font, *code) / 1000.0 * self.font_size;
            let spacing = self.glyph_spacing(font, *code);
            let mut written = !glyph.is_empty();
            if glyph == " " {
                if layout.text.is_empty() && self.word_spacing > 0. {
                    layout.leading_space = (width + spacing) * scale;
                }
                written = width + spacing > Self::minimum_space_width(em, width);
                if written && (spaces_are_columns || !layout.text.ends_with(' ')) {
                    layout.text.push(' ');
                }
                gap_after_previous = false;
            } else if !glyph.is_empty() && glyph.chars().all(char::is_whitespace) {
                if !layout.text.ends_with(' ') {
                    layout.text.push(' ');
                }
                gap_after_previous = false;
            } else {
                if gap_after_previous && !layout.text.is_empty() && !layout.text.ends_with(' ') {
                    layout.text.push(' ');
                }
                layout.text.push_str(glyph);
                gap_after_previous = self.char_spacing >= WORD_GAP_EM * em;
            }
            if written {
                layout.last_glyph_start = layout.advance;
                layout.last_glyph_end = layout.advance + width * scale;
                layout.first_glyph_end.get_or_insert(layout.last_glyph_end);
            }
            if glyph.contains(|ch: char| !ch.is_whitespace()) {
                let (from, _) = layout.ink.unwrap_or((layout.advance, layout.advance));
                layout.ink = Some((from, layout.last_glyph_end));
            }
            layout.advance += (width + spacing) * scale;
        }
        layout
    }

    pub(super) fn record_image(&mut self) {
        self.images_drawn += 1;
        self.image_area += (self.ctm[0] * self.ctm[3] - self.ctm[1] * self.ctm[2]).abs();
    }

    pub(super) fn place_image(&mut self, object: ObjectId) {
        if self.placed_images.len() >= MAX_PLACED_IMAGES {
            return;
        }
        if let Some(bbox) = self.transformed_box([0., 0., 1., 1.]) {
            self.placed_images.push(PlacedImage { object, bbox });
        }
    }

    fn transformed_box(&self, [left, bottom, right, top]: [f64; 4]) -> Option<Bbox> {
        let corners = [(left, bottom), (right, bottom), (left, top), (right, top)]
            .map(|(x, y)| transform_point(self.ctm, x, y));
        if corners
            .iter()
            .any(|(x, y)| !x.is_finite() || !y.is_finite())
        {
            return None;
        }
        let bbox = corners.iter().fold(
            (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
            |(x0, y0, x1, y1), &(x, y)| (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
        );
        Some(bbox)
    }

    pub(super) fn handle_do(&mut self, operands: &[Object]) -> Result<(), String> {
        if self.form_depth >= MAX_FORM_DEPTH {
            return Ok(());
        }
        let Some(Object::Name(name)) = operands.first() else {
            return Ok(());
        };
        let Some((id, stream)) = self.xobject(name) else {
            return Ok(());
        };
        if id.is_some_and(|id| self.active_forms.contains(&id)) {
            return Ok(());
        }
        match stream.dict.get(b"Subtype") {
            Ok(Object::Name(n)) if n == b"Form" => {}
            Ok(Object::Name(n)) if n == b"Image" => {
                self.record_image();
                if let Some(id) = id {
                    self.place_image(id);
                }
                return Ok(());
            }
            _ => return Ok(()),
        }
        let data = crate::stream::decoded_stream_bytes(stream);
        let form = content_stream::decode(&data)?;
        let form_resources = stream
            .dict
            .get(b"Resources")
            .ok()
            .and_then(|o| resolve_dict(self.doc, o));
        let page_resources = self.resources;
        let page_fonts = form_resources
            .filter(|resources| resources.has(b"Font"))
            .map(|resources| {
                std::mem::replace(
                    &mut self.fonts,
                    FontMaps::from_resources(self.doc, resources, self.font_cache),
                )
            });
        self.resources = form_resources.or(page_resources);
        self.form_depth += 1;
        self.active_forms.extend(id);
        let marked = self.marked_content.len();
        let depth = self.graphics_stack.len();
        self.graphics_stack.push(self.save_graphics_state());
        if let Some(matrix) = stream
            .dict
            .get(b"Matrix")
            .ok()
            .and_then(|m| m.as_array().ok())
            .and_then(|m| matrix_from_operands(m))
        {
            self.ctm = multiply_matrix(self.ctm, matrix);
        }
        let region = (self.form_depth == 1 && self.vector_forms.len() < MAX_PLACED_IMAGES)
            .then(|| {
                stream
                    .dict
                    .get(b"BBox")
                    .ok()
                    .and_then(rect_from_object)
                    .and_then(|bounds| self.transformed_box(bounds))
            })
            .flatten();
        let graphics = self.paths.edge_count() + self.curves;
        let images = self.images_drawn;
        let start = self.spans.len();
        let mut ends = Vec::new();
        for op in &form.operations {
            if self.form_operations >= MAX_FORM_OPERATIONS {
                break;
            }
            self.form_operations += 1;
            let _ = self.handle(op);
            if self.form_depth == 1 && op.operator == "ET" && ends.len() <= plots::MAX_LABELS {
                ends.push(self.spans.len());
            }
        }
        let plot = plots::identify(&self.spans, start, &ends);
        if let Some(bbox) = region {
            if self.images_drawn == images
                && (plot.is_some() || self.paths.edge_count() + self.curves >= graphics + 8)
            {
                self.vector_forms.push(bbox);
            }
        }
        self.plots.extend(plot);
        self.marked_content.truncate(marked);
        self.graphics_stack.truncate(depth + 1);
        if let Some(state) = self.graphics_stack.pop() {
            self.restore_graphics_state(state);
        }
        self.form_depth -= 1;
        if id.is_some() {
            self.active_forms.pop();
        }
        self.resources = page_resources;
        if let Some(fonts) = page_fonts {
            self.fonts = fonts;
        }
        Ok(())
    }

    pub(super) fn xobject(
        &self,
        name: &[u8],
    ) -> Option<(Option<lopdf::ObjectId>, &'a lopdf::Stream)> {
        let xobjects = resolve_dict(self.doc, self.resources?.get(b"XObject").ok()?)?;
        match xobjects.get(name).ok()? {
            Object::Reference(id) => {
                Some((Some(*id), self.doc.get_object(*id).ok()?.as_stream().ok()?))
            }
            Object::Stream(stream) => Some((None, stream)),
            _ => None,
        }
    }
}

pub(super) const SLANT_MIN_COSINE: f64 = 0.15;
pub(super) fn matrix_from_operands(operands: &[Object]) -> Option<[f64; 6]> {
    if operands.len() < 6 {
        return None;
    }
    Some([
        as_f64(&operands[0]).ok()?,
        as_f64(&operands[1]).ok()?,
        as_f64(&operands[2]).ok()?,
        as_f64(&operands[3]).ok()?,
        as_f64(&operands[4]).ok()?,
        as_f64(&operands[5]).ok()?,
    ])
}

pub(super) fn multiply_matrix(a: [f64; 6], b: [f64; 6]) -> [f64; 6] {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

pub(super) fn translate_x(matrix: [f64; 6], dx: f64) -> [f64; 6] {
    multiply_matrix(matrix, [1.0, 0.0, 0.0, 1.0, dx, 0.0])
}

pub(super) fn transform_point(ctm: [f64; 6], x: f64, y: f64) -> (f64, f64) {
    (
        ctm[0] * x + ctm[2] * y + ctm[4],
        ctm[1] * x + ctm[3] * y + ctm[5],
    )
}

pub(super) fn is_private_use_only(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|ch| ('\u{E000}'..='\u{F8FF}').contains(&ch))
}
