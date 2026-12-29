use super::*;

pub(super) const MAX_FORM_DEPTH: usize = 8;
pub(super) const MAX_FORM_OPERATIONS: usize = 2_000_000;
pub(super) const INVISIBLE_RENDER_MODE: i32 = 3;
pub(super) const MIN_COLUMN_JUMP_EM: f64 = 2.0;
const MIN_COLUMN_BLANK_EM: f64 = 0.6;
pub(super) const MAX_PLACED_IMAGES: usize = 256;
const MAX_MARKS: usize = 4_096;
const MAX_FORMULA_GLYPHS: usize = 20_000;
const TURNED_MIN_SLOPE: f64 = 0.99;
pub(super) const SLANT_MIN_COSINE: f64 = 0.15;
pub(super) const ACCENT_MAX_RISE_EM: f64 = 0.5;
pub(super) const OVERLAY_MAX_SHIFT_EM: f64 = 0.3;
const BULLET_TOLERANCE_EM: f64 = 0.1;
const LETTER_BOTTOM_EM: f64 = -0.2;
const LETTER_TOP_EM: f64 = 0.8;
pub(super) const NEGATION_SLASH: char = '\u{338}';
pub(super) const MAPS_TO: char = '\u{21A6}';
pub(super) const HOOKED_ARROW: char = '\u{21AA}';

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
    blanks: Vec<InnerBlank>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct InnerBlank {
    pub(super) next_byte: usize,
    pub(super) from: f64,
    pub(super) to: f64,
}

impl GlyphLayout {
    fn repeats_its_bullet(&self, glyph: &str, width: f64, tolerance: f64) -> bool {
        let last = (self.last_glyph_start, self.last_glyph_end);
        let next = (self.advance, self.advance + width);
        glyph.starts_with(is_list_marker_glyph)
            && self.text.ends_with(glyph)
            && print_one_bullet(last, next, tolerance)
    }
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
        let crosses_the_sign = self.end_x > sign.start_x && self.start_x < sign.end_x;
        if self.ch == '\u{337}' && crosses_the_sign {
            return match sign.ch {
                'L' => Some("Ł".into()),
                'l' => Some("ł".into()),
                _ => None,
            };
        }
        overlaid(self.ch, sign.ch)
    }

    fn as_rest_of_bullet(&self, bullet: &DrawnGlyph) -> Option<String> {
        let place = |glyph: &DrawnGlyph| (glyph.start_x, glyph.end_x);
        let tolerance = self.size * BULLET_TOLERANCE_EM;
        (is_list_marker_glyph(self.ch)
            && self.ch == bullet.ch
            && self.start_x >= bullet.start_x
            && (self.y - bullet.y).abs() <= tolerance
            && print_one_bullet(place(bullet), place(self), tolerance))
        .then(|| bullet.ch.to_string())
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

fn stands_between_numbers(before: &str, after: &str) -> bool {
    before
        .trim_end()
        .ends_with(|ch: char| ch.is_ascii_digit() || "%)*".contains(ch))
        && after.starts_with(|ch: char| ch.is_ascii_digit() || "-−.$€£".contains(ch))
}

/// Some files print a bullet twice, the second over the end of the first, and some call the
/// narrower blank after it a bullet too.
fn print_one_bullet(first: (f64, f64), second: (f64, f64), tolerance: f64) -> bool {
    let width = |(start, end): (f64, f64)| end - start;
    let gap = second.0 - first.1;
    gap < -tolerance || gap <= tolerance && width(second) < width(first) - tolerance
}

pub(super) fn overlaid(mark: char, sign: char) -> Option<String> {
    match (mark, sign) {
        (NEGATION_SLASH, sign) if !sign.is_whitespace() => Some(accented(sign, NEGATION_SLASH)),
        (MAPS_TO | HOOKED_ARROW, '\u{2192}') => Some(mark.to_string()),
        _ => None,
    }
}

pub(super) fn join_signs_drawn_over(text: String) -> String {
    if !text.contains([NEGATION_SLASH, MAPS_TO, HOOKED_ARROW]) {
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
    pub(super) in_text: bool,
    pub(super) text_matrix: [f64; 6],
    pub(super) line_matrix: [f64; 6],
    text: TextState,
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
    pub(super) marks: Vec<Mark>,
    pub(super) formula_glyphs: Vec<FormulaGlyph>,
    reads_formulas: bool,
    clip: Option<Bbox>,
    clip_is_a_box: bool,
    path_clips: bool,
    path_bends: Option<Bbox>,
    inks: Inks,
    canvas: Canvas,
    layers: Layers,
    layers_switched_off: usize,
    smallest_readable: f64,
    pub(super) hidden_text: Vec<String>,
}

pub(super) struct GraphicsState {
    span_start: usize,
    stroke_start: usize,
    plots: usize,
    ctm: [f64; 6],
    clip: Option<Bbox>,
    clip_is_a_box: bool,
    inks: Inks,
    text: TextState,
}

/// The text state parameters of ISO 32000-1, 9.3.1.
#[derive(Clone)]
struct TextState {
    font_name: Option<String>,
    font_size: f64,
    char_spacing: f64,
    word_spacing: f64,
    horizontal_scaling: f64,
    leading: f64,
    render_mode: i32,
    rise: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum PathPaint {
    Fill,
    Stroke,
    FillAndStroke,
}

#[derive(Default)]
pub(super) struct MarkedContent {
    pub(super) actual_text: Option<String>,
    pub(super) consumed: bool,
    pub(super) mcid: Option<u32>,
    is_switched_off: bool,
}

impl<'a> Interpreter<'a> {
    pub(super) fn new(doc: &'a Document, page_id: ObjectId, font_cache: &'a FontCache) -> Self {
        let fonts = FontMaps::from_page(doc, page_id, font_cache);
        Self {
            doc,
            font_cache,
            resources: page_resources(doc, page_id),
            reads_formulas: fonts.sets_math(),
            fonts,
            in_text: false,
            text_matrix: IDENTITY,
            line_matrix: IDENTITY,
            text: TextState {
                font_name: None,
                font_size: 12.0,
                char_spacing: 0.0,
                word_spacing: 0.0,
                horizontal_scaling: 100.0,
                leading: 0.0,
                render_mode: 0,
                rise: 0.0,
            },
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
            marks: Vec::new(),
            formula_glyphs: Vec::new(),
            clip: None,
            clip_is_a_box: true,
            path_clips: false,
            path_bends: None,
            inks: Inks::default(),
            canvas: Canvas::default(),
            layers: Layers::of(doc),
            layers_switched_off: 0,
            smallest_readable: smallest_readable_size(doc, page_id),
            hidden_text: Vec::new(),
        }
    }

    pub(super) fn save_graphics_state(&self) -> GraphicsState {
        GraphicsState {
            span_start: self.spans.len(),
            stroke_start: self.paths.stroke_count(),
            plots: self.plots.len(),
            ctm: self.ctm,
            clip: self.clip,
            clip_is_a_box: self.clip_is_a_box,
            inks: self.inks.clone(),
            text: self.text.clone(),
        }
    }

    pub(super) fn restore_graphics_state(&mut self, state: GraphicsState) {
        self.ctm = state.ctm;
        self.clip = state.clip;
        self.clip_is_a_box = state.clip_is_a_box;
        self.inks = state.inks;
        self.text = state.text;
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

    pub(super) fn handle(&mut self, op: &Operation) {
        let operator = match op.operator.as_str() {
            "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" if self.is_switched_off() => "n",
            "sh" | "EI" if self.is_switched_off() => return,
            operator => operator,
        };
        match operator {
            "S" | "s" => self.end_path(Some(PathPaint::Stroke)),
            "f" | "F" | "f*" => self.end_path(Some(PathPaint::Fill)),
            "B" | "B*" | "b" | "b*" => self.end_path(Some(PathPaint::FillAndStroke)),
            "n" => self.end_path(None),
            "W" | "W*" => self.path_clips = true,
            "sh" => {
                self.canvas.paint(self.clip.unwrap_or(EVERYWHERE), None);
                self.clip
                    .into_iter()
                    .for_each(|clip| self.mark(clip, MarkKind::Straight));
            }
            _ => {}
        }
        match operator {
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
            "Do" => self.draw_object(&op.operands),
            "EI" => self.record_image(),
            "BT" => {
                self.in_text = true;
                self.text_matrix = IDENTITY;
                self.line_matrix = IDENTITY;
            }
            "ET" => self.in_text = false,
            "Tf" => {
                if let [name, size, ..] = op.operands.as_slice() {
                    if let Object::Name(name) = name {
                        self.text.font_name = Some(String::from_utf8_lossy(name).into_owned());
                    }
                    if let Some(size) = as_f64(size) {
                        self.text.font_size = size.abs().max(0.1);
                    }
                }
            }
            "Tr" => {
                if let Some(mode) = first_number(op) {
                    self.text.render_mode = mode as i32;
                }
            }
            "Tc" => self.text.char_spacing = first_number(op).unwrap_or(self.text.char_spacing),
            "Tw" => self.text.word_spacing = first_number(op).unwrap_or(self.text.word_spacing),
            "Tz" => {
                self.text.horizontal_scaling =
                    first_number(op).unwrap_or(self.text.horizontal_scaling)
            }
            "TL" => self.text.leading = first_number(op).unwrap_or(self.text.leading),
            "Ts" => self.text.rise = first_number(op).unwrap_or(self.text.rise),
            "Tm" => {
                if let Some(m) = matrix_from_operands(&op.operands) {
                    self.text_matrix = m;
                    self.line_matrix = m;
                }
            }
            "Td" | "TD" => {
                if let [tx, ty, ..] = op.operands.as_slice() {
                    let ty = as_f64(ty).unwrap_or(0.0);
                    if op.operator == "TD" {
                        self.text.leading = -ty;
                    }
                    self.start_line(as_f64(tx).unwrap_or(0.0), ty);
                }
            }
            "T*" => self.start_line(0.0, -self.text.leading),
            "Tj" | "'" | "\"" => {
                if op.operator == "\""
                    && let [word_spacing, char_spacing, _, ..] = op.operands.as_slice()
                {
                    self.text.word_spacing = as_f64(word_spacing).unwrap_or(self.text.word_spacing);
                    self.text.char_spacing = as_f64(char_spacing).unwrap_or(self.text.char_spacing);
                }
                if op.operator != "Tj" {
                    self.start_line(0.0, -self.text.leading);
                }
                if let Some(text) = op.operands.last() {
                    self.show_text(text, &[]);
                }
            }
            "TJ" => {
                if let Some(Object::Array(items)) = op.operands.first() {
                    for (index, item) in items.iter().enumerate() {
                        match item {
                            Object::String(_, _) => self.show_text(item, &items[index + 1..]),
                            Object::Integer(offset) => self.apply_tj_offset(*offset as f64),
                            Object::Real(offset) => self.apply_tj_offset(*offset),
                            _ => {}
                        }
                    }
                }
            }
            "BDC" | "BMC" => self.capture_marked_content(&op.operands),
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
            "EMC" => self.leave_marked_content(),
            _ => self.inks.handle(op, self.doc, self.resources),
        }
    }

    fn is_switched_off(&self) -> bool {
        self.layers_switched_off > 0
    }

    fn leave_marked_content(&mut self) {
        if let Some(scope) = self.marked_content.pop() {
            self.layers_switched_off -= usize::from(scope.is_switched_off);
        }
    }

    fn layer_is_switched_off(&self, operands: &[Object]) -> bool {
        let [Object::Name(tag), Object::Name(name)] = operands else {
            return false;
        };
        tag == b"OC"
            && self
                .resources
                .and_then(|resources| dict_at(self.doc, resources, b"Properties"))
                .and_then(|properties| properties.get(name).ok())
                .is_some_and(|layer| self.layers.hide(self.doc, layer))
    }

    fn start_line(&mut self, x: f64, y: f64) {
        self.line_matrix = multiply_matrix(self.line_matrix, [1.0, 0.0, 0.0, 1.0, x, y]);
        self.text_matrix = self.line_matrix;
    }

    pub(super) fn build_path(&mut self, op: &Operation) {
        let numbers: Vec<f64> = op.operands.iter().filter_map(as_f64).collect();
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
            "c" => self.bend_path([at(0), at(2), at(4)]),
            "v" => self.bend_path([self.paths.last_point(), at(0), at(2)]),
            "y" => self.bend_path([at(0), at(2), at(2)]),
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

    fn bend_path(&mut self, points: [Option<(f64, f64)>; 3]) {
        self.curves += 1;
        let [Some(leaving), Some(arriving), Some(end)] = points else {
            return;
        };
        if let Some(start) = self.paths.last_point() {
            let bend = curve_extent([start, leaving, arriving, end]);
            self.path_bends = self.path_bends.into_iter().chain([bend]).reduce(bbox_union);
        }
        self.paths.curve_to(end);
    }

    pub(super) fn text_is_slanted(&self) -> bool {
        let [a, b, c, d, ..] = multiply_matrix(self.ctm, self.text_matrix);
        let axes = a.hypot(b) * c.hypot(d);
        axes > 0.0 && (a * c + b * d).abs() / axes >= SLANT_MIN_COSINE
    }

    pub(super) fn rendered_font_size(&self, font: &str) -> f64 {
        let em = (self.text.font_size * self.fonts.em_scale(font)).abs();
        let rendering = multiply_matrix(self.ctm, self.text_matrix);
        let size = em * rendering[2].hypot(rendering[3]);
        if size.is_finite() && size > 0.0 {
            size
        } else {
            em
        }
    }

    pub(super) fn apply_tj_offset(&mut self, offset: f64) {
        let adj = -offset / 1000.0 * self.text.font_size * (self.text.horizontal_scaling / 100.0);
        self.text_matrix = translate_x(self.text_matrix, adj);
    }

    pub(super) fn capture_marked_content(&mut self, operands: &[Object]) {
        let mut scope = MarkedContent {
            is_switched_off: self.layer_is_switched_off(operands),
            ..MarkedContent::default()
        };
        self.layers_switched_off += usize::from(scope.is_switched_off);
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

    fn show_text(&mut self, text: &Object, following: &[Object]) {
        let Object::String(raw, _) = text else {
            return;
        };
        if !self.in_text {
            return;
        }
        let font = self.text.font_name.clone().unwrap_or_default();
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
            return;
        }
        self.unprint_a_space_taken_back(&font, &mut glyphs, following);
        if self.sets_monospace(&font) {
            self.show_glyphs(&font, &glyphs, None);
            return;
        }
        let mut rest = glyphs.as_slice();
        while let Some((cell, blank)) = self.column_jump(&font, rest) {
            self.show_glyphs(&font, &rest[..cell], None);
            let jump = self.lay_out_glyphs(&font, &rest[cell..cell + blank]);
            self.text_matrix = translate_x(self.text_matrix, jump.advance);
            rest = &rest[cell + blank..];
        }
        self.show_glyphs(&font, rest, None);
    }

    fn unprint_a_space_taken_back(
        &self,
        font: &str,
        glyphs: &mut [(u32, String)],
        following: &[Object],
    ) {
        let (Some((code, glyph)), [offset, Object::String(next, _), ..]) =
            (glyphs.last_mut(), following)
        else {
            return;
        };
        if glyph != " " || next.is_empty() || self.draws_invisibly() {
            return;
        }
        let width = self.fonts.advance_units(font, *code) / 1000.0 * self.text.font_size;
        let back = as_f64(offset).unwrap_or_default() / 1000.0 * self.text.font_size;
        let net = width + self.glyph_spacing(font, *code) - back;
        let em = self.text.font_size.abs() * self.fonts.em_scale(font);
        if back > 0. && net.abs() <= Self::minimum_space_width(em, width) {
            glyph.clear();
        }
    }

    pub(super) fn column_jump(
        &self,
        font: &str,
        glyphs: &[(u32, String)],
    ) -> Option<(usize, usize)> {
        let min_blank = self.text.font_size.abs() * self.fonts.em_scale(font) * MIN_COLUMN_JUMP_EM;
        let mut ink_end = 0;
        let mut blank = 0.0;
        for (index, (code, glyph)) in glyphs.iter().enumerate() {
            if !glyph.chars().all(char::is_whitespace) {
                if ink_end > 0 && blank >= min_blank {
                    return Some((ink_end, index - ink_end));
                }
                ink_end = index + 1;
                blank = self.text.char_spacing;
            } else {
                let width = self.fonts.advance_units(font, *code) / 1000.0 * self.text.font_size;
                blank += width + self.glyph_spacing(font, *code);
            }
        }
        None
    }

    pub(super) fn glyph_spacing(&self, font: &str, code: u32) -> f64 {
        if code == 32 && self.fonts.applies_word_spacing(font) {
            self.text.char_spacing + self.text.word_spacing
        } else {
            self.text.char_spacing
        }
    }

    pub(super) fn show_glyphs(
        &mut self,
        font: &str,
        glyphs: &[(u32, String)],
        actual_text: Option<String>,
    ) {
        let (tx, ty) = transform_point(self.text_matrix, 0.0, self.text.rise);
        let (mut x, y) = transform_point(self.ctm, tx, ty);
        let size = self.rendered_font_size(font);
        let layout = self.lay_out_glyphs(font, glyphs);
        let start_matrix = self.text_matrix;
        self.text_matrix = translate_x(start_matrix, layout.advance);
        let clipped = self.clip_hides(font, start_matrix, (0.0, layout.last_glyph_end));
        let has_replacement = actual_text.is_some();
        let ink = layout
            .ink
            .or(has_replacement.then_some((0.0, layout.last_glyph_end)));
        let letters = ink.and_then(|ink| self.letters_area(font, start_matrix, ink));
        let length = layout.text.len();
        let mut text = actual_text.unwrap_or_else(|| join_signs_drawn_over(layout.text));
        if text.is_empty() {
            return;
        }
        let at_offset = |offset: f64| {
            let (tx, ty) = transform_point(translate_x(start_matrix, offset), 0.0, self.text.rise);
            transform_point(self.ctm, tx, ty)
        };
        let (end_x, end_y) = at_offset(layout.last_glyph_end);
        let (ink_x, ink_end_x) = layout
            .ink
            .map_or((x, x), |(from, to)| (at_offset(from).0, at_offset(to).0));
        let first_end_x = at_offset(layout.first_glyph_end.unwrap_or(layout.last_glyph_end)).0;
        let last_start_x = at_offset(layout.last_glyph_start).0;
        let mut blanks: Vec<InnerBlank> = layout
            .blanks
            .into_iter()
            .map(|blank| InnerBlank {
                from: at_offset(blank.from).0,
                to: at_offset(blank.to).0,
                ..blank
            })
            .collect();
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
        if let Some(first) = drawn(text.chars().next(), x, first_end_x)
            && self.join_drawn_marks(first, &mut text)
        {
            x = first_end_x;
        }
        if text.is_empty() {
            return;
        }
        self.last_glyph = drawn(text.chars().next_back(), last_start_x, end_x);
        if has_replacement || text.len() != length {
            blanks.clear();
        }
        let seq = self.span_seq;
        self.span_seq += 1;
        let look = self.look_of_letters(font, size);
        self.canvas.write(&text, letters, look);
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
            blanks,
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
            clipped,
            mcid: self.current_mcid(),
            seq,
            tex: None,
        });
        if !self.reads_formulas || self.formula_glyphs.len() >= MAX_FORMULA_GLYPHS {
            return;
        }
        if !has_replacement {
            self.record_formula_glyphs(font, glyphs, start_matrix, seq, (y, size));
        } else if let Some(span) = self.spans.last() {
            self.formula_glyphs.push(FormulaGlyph {
                seq,
                text: span.text.trim().to_string(),
                x0: x.min(end_x),
                x1: x.max(end_x),
                y,
                size,
                slanted: self.fonts.style(font).slanted,
                from_symbol: self.fonts.style(font).symbol,
                tall: glyphs
                    .first()
                    .filter(|_| glyphs.len() == 1)
                    .and_then(|&(code, _)| self.fonts.tall_shape(font, code)),
            });
        }
    }

    fn record_formula_glyphs(
        &mut self,
        font: &str,
        glyphs: &[(u32, String)],
        start: [f64; 6],
        seq: usize,
        (y, size): (f64, f64),
    ) {
        let scale = self.text.horizontal_scaling / 100.0;
        let at = |offset: f64| {
            let (tx, ty) = transform_point(translate_x(start, offset), 0.0, self.text.rise);
            transform_point(self.ctm, tx, ty).0
        };
        let style = self.fonts.style(font);
        let mut advance = 0.0;
        let mut drawn = Vec::with_capacity(glyphs.len());
        for (code, glyph) in glyphs {
            let width = self.fonts.advance_units(font, *code) / 1000.0 * self.text.font_size;
            let text = glyph.trim();
            if !text.is_empty() {
                let (from, to) = (at(advance), at(advance + width * scale));
                drawn.push(FormulaGlyph {
                    seq,
                    text: text.to_string(),
                    x0: from.min(to),
                    x1: from.max(to),
                    y,
                    size,
                    slanted: style.slanted,
                    from_symbol: style.symbol,
                    tall: self.fonts.tall_shape(font, *code),
                });
            }
            advance += (width + self.glyph_spacing(font, *code)) * scale;
        }
        self.formula_glyphs.extend(drawn);
        self.formula_glyphs.truncate(MAX_FORMULA_GLYPHS);
    }

    fn clip_hides(&self, font: &str, start: [f64; 6], ink: (f64, f64)) -> bool {
        let Some(clip) = self.clip.filter(|_| !self.draws_invisibly()) else {
            return false;
        };
        self.letters_area(font, start, ink)
            .is_some_and(|letters| bbox_intersection(letters, clip).is_none())
    }

    fn letters_area(&self, font: &str, start: [f64; 6], (from, to): (f64, f64)) -> Option<Bbox> {
        let em = self.text.font_size * self.fonts.em_scale(font);
        let [bottom, top] = [LETTER_BOTTOM_EM, LETTER_TOP_EM].map(|at| self.text.rise + em * at);
        box_under(multiply_matrix(self.ctm, start), [from, bottom, to, top])
    }

    fn look_of_letters(&self, font: &str, size: f64) -> Look {
        if self.is_switched_off() {
            return Look::Unseen;
        }
        if self.fonts.style(font).draws_its_own_glyphs {
            return Look::Unknown;
        }
        match self.inks.look(self.text.render_mode) {
            Look::Undrawn => Look::Undrawn,
            _ if size < self.smallest_readable => Look::Unseen,
            look => look,
        }
    }

    pub(super) fn hidden_letters(&self) -> Vec<bool> {
        let has_every_mark = self.marks.len() < MAX_MARKS;
        self.canvas
            .hidden_letters(has_every_mark.then_some(&self.marks))
    }

    pub(super) fn draws_invisibly(&self) -> bool {
        self.text.render_mode == INVISIBLE_RENDER_MODE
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
            .or_else(|| previous.as_rest_of_bullet(&first))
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
        let Some(letter) = first
            .as_accent_of(&previous)
            .or_else(|| first.as_rest_of_bullet(&previous))
        else {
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
        let scale = self.text.horizontal_scaling / 100.0;
        let em = self.text.font_size.abs() * self.fonts.em_scale(font);
        let spaces_are_columns = self.sets_monospace(font);
        let mut layout = GlyphLayout::default();
        let mut gap_after_previous = false;
        for (code, glyph) in glyphs {
            let width = self.fonts.advance_units(font, *code) / 1000.0 * self.text.font_size;
            let spacing = self.glyph_spacing(font, *code);
            let mut written = !glyph.is_empty();
            if glyph == " " {
                if layout.text.is_empty() && self.text.word_spacing > 0. {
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
            } else if layout.repeats_its_bullet(glyph, width * scale, em * BULLET_TOLERANCE_EM) {
                written = false;
            } else {
                if gap_after_previous && !layout.text.is_empty() && !layout.text.ends_with(' ') {
                    layout.text.push(' ');
                }
                if layout.text.ends_with(' ')
                    && !spaces_are_columns
                    && let Some((_, from)) = layout.ink
                    && (layout.advance - from >= MIN_COLUMN_BLANK_EM * em * scale
                        || stands_between_numbers(&layout.text, glyph))
                {
                    layout.blanks.push(InnerBlank {
                        next_byte: layout.text.len(),
                        from,
                        to: layout.advance,
                    });
                }
                layout.text.push_str(glyph);
                gap_after_previous = self.text.char_spacing >= WORD_GAP_EM * em;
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

    fn end_path(&mut self, paint: Option<PathPaint>) {
        let path = self.paths.extent();
        let bends = self.path_bends.take();
        let area = path.into_iter().chain(bends).reduce(bbox_union);
        let is_a_box = self.paths.is_one_box();
        if let (Some(paint), Some(area)) = (paint, area) {
            self.paint_path(paint, area, is_a_box);
        }
        let kind = if self.paths.take_oblique() {
            MarkKind::Oblique
        } else {
            MarkKind::Straight
        };
        if paint.is_some()
            && let Some(path) = path
        {
            self.mark(path, kind);
        }
        if std::mem::take(&mut self.path_clips)
            && let Some(area) = area
        {
            self.narrow_clip(area, is_a_box);
        }
    }

    fn paint_path(&mut self, paint: PathPaint, area: Bbox, is_a_box: bool) {
        if paint != PathPaint::Stroke
            && let Some(area) = self.shown(area)
        {
            let color = self.inks.covering_color();
            let is_plain = is_a_box && self.clip_is_a_box;
            self.canvas.paint(area, color.filter(|_| is_plain));
        }
        let [a, b, ..] = self.ctm;
        if paint != PathPaint::Fill
            && let Some(width) = self.inks.wide_stroke(a.hypot(b))
        {
            for (x0, y0, x1, y1) in self.paths.straight_runs() {
                let reach = width / 2.0;
                let run = (x0 - reach, y0 - reach, x1 + reach, y1 + reach);
                self.canvas.paint(run, None);
            }
        }
    }

    fn narrow_clip(&mut self, area: Bbox, is_a_box: bool) {
        self.clip = Some(self.shown(area).unwrap_or_default());
        self.clip_is_a_box &= is_a_box;
    }

    fn shown(&self, bbox: Bbox) -> Option<Bbox> {
        match self.clip {
            Some(clip) => bbox_intersection(bbox, clip),
            None => Some(bbox),
        }
    }

    fn mark(&mut self, bbox: Bbox, kind: MarkKind) {
        let Some(bbox) = self.shown(bbox) else {
            return;
        };
        let is_full = self.marks.len() == MAX_MARKS;
        match self.marks.last_mut() {
            Some(last) if is_full => last.bbox = bbox_union(last.bbox, bbox),
            _ => self.marks.push(Mark { bbox, kind }),
        }
    }

    pub(super) fn record_image(&mut self) {
        if let Some(bbox) = self.transformed_box([0., 0., 1., 1.]) {
            self.mark(bbox, MarkKind::Picture);
            self.canvas.paint(bbox, None);
        }
        self.images_drawn += 1;
        self.image_area += (self.ctm[0] * self.ctm[3] - self.ctm[1] * self.ctm[2]).abs();
    }

    pub(super) fn place_image(&mut self, object: ObjectId) {
        if self.placed_images.len() >= MAX_PLACED_IMAGES {
            return;
        }
        if let Some(bbox) = self.transformed_box([0., 0., 1., 1.]) {
            let [along, along_up, up_along, up, ..] = self.ctm;
            self.placed_images.push(PlacedImage {
                object,
                bbox,
                upright: along > along_up.abs() && up > up_along.abs(),
            });
        }
    }

    fn transformed_box(&self, area: [f64; 4]) -> Option<Bbox> {
        box_under(self.ctm, area)
    }

    fn draw_object(&mut self, operands: &[Object]) {
        let Some(Object::Name(name)) = operands.first() else {
            return;
        };
        let Some((id, stream)) = self.xobject(name) else {
            return;
        };
        if id.is_some_and(|id| self.active_forms.contains(&id)) {
            return;
        }
        if self.form_depth >= MAX_FORM_DEPTH {
            self.canvas.paint(EVERYWHERE, None);
            return;
        }
        let layer = stream.dict.get(b"OC").ok();
        let is_switched_off = layer.is_some_and(|layer| self.layers.hide(self.doc, layer));
        self.layers_switched_off += usize::from(is_switched_off);
        match name_at(self.doc, &stream.dict, b"Subtype") {
            Some(b"Form") => self.draw_form(id, stream),
            Some(b"Image") if !self.is_switched_off() => {
                self.record_image();
                if let Some(id) = id {
                    self.place_image(id);
                }
            }
            _ => {}
        }
        self.layers_switched_off -= usize::from(is_switched_off);
    }

    fn draw_form(&mut self, id: Option<ObjectId>, stream: &'a lopdf::Stream) {
        let data = decode_stream(self.doc, stream).bytes;
        let Ok(form) = content_stream::decode(&data) else {
            self.canvas.paint(EVERYWHERE, None);
            return;
        };
        let form_resources = dict_at(self.doc, &stream.dict, b"Resources");
        let page_resources = self.resources;
        let page_fonts = form_resources
            .filter(|resources| resources.has(b"Font"))
            .map(|resources| {
                std::mem::replace(
                    &mut self.fonts,
                    FontMaps::from_resources(self.doc, resources, self.font_cache),
                )
            });
        self.reads_formulas |= self.fonts.sets_math();
        self.resources = form_resources.or(page_resources);
        self.form_depth += 1;
        self.active_forms.extend(id);
        let marked = self.marked_content.len();
        let depth = self.graphics_stack.len();
        self.graphics_stack.push(self.save_graphics_state());
        if let Some(matrix) = numbers_at(self.doc, &stream.dict, b"Matrix") {
            self.ctm = multiply_matrix(self.ctm, matrix);
        }
        let bounds =
            numbers_at(self.doc, &stream.dict, b"BBox").and_then(|area| self.transformed_box(area));
        if let Some(bounds) = bounds {
            let [a, b, c, d, ..] = self.ctm;
            self.narrow_clip(bounds, a * b == 0.0 && c * d == 0.0);
        }
        let group = dict_at(self.doc, &stream.dict, b"Group");
        if group.is_some_and(|group| name_at(self.doc, group, b"S") == Some(b"Transparency")) {
            self.inks.enter_group();
        }
        let region =
            bounds.filter(|_| self.form_depth == 1 && self.vector_forms.len() < MAX_PLACED_IMAGES);
        let graphics = self.paths.edge_count() + self.curves;
        let images = self.images_drawn;
        let start = self.spans.len();
        let mut ends = Vec::new();
        for op in &form.operations {
            if self.form_operations >= MAX_FORM_OPERATIONS {
                self.canvas.paint(EVERYWHERE, None);
                break;
            }
            self.form_operations += 1;
            self.handle(op);
            if self.form_depth == 1 && op.operator == "ET" && ends.len() <= plots::MAX_LABELS {
                ends.push(self.spans.len());
            }
        }
        let plot = plots::identify(&self.spans, start, &ends);
        if let Some(bbox) = region
            && self.images_drawn == images
            && (plot.is_some() || self.paths.edge_count() + self.curves >= graphics + 8)
        {
            self.vector_forms.push(bbox);
        }
        self.plots.extend(plot);
        while self.marked_content.len() > marked {
            self.leave_marked_content();
        }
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
    }

    pub(super) fn xobject(
        &self,
        name: &[u8],
    ) -> Option<(Option<lopdf::ObjectId>, &'a lopdf::Stream)> {
        let xobjects = dict_at(self.doc, self.resources?, b"XObject")?;
        match xobjects.get(name).ok()? {
            Object::Reference(id) => {
                Some((Some(*id), self.doc.get_object(*id).ok()?.as_stream().ok()?))
            }
            Object::Stream(stream) => Some((None, stream)),
            _ => None,
        }
    }
}

fn box_under(matrix: [f64; 6], [left, bottom, right, top]: [f64; 4]) -> Option<Bbox> {
    let corners = [(left, bottom), (right, bottom), (left, top), (right, top)]
        .map(|(x, y)| transform_point(matrix, x, y));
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

fn first_number(op: &Operation) -> Option<f64> {
    op.operands.first().and_then(as_f64)
}

pub(super) fn matrix_from_operands(operands: &[Object]) -> Option<[f64; 6]> {
    let mut matrix = IDENTITY;
    for (number, operand) in matrix.iter_mut().zip(operands.get(..6)?) {
        *number = as_f64(operand)?;
    }
    Some(matrix)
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
