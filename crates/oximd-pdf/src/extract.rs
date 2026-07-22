use lopdf::content::{Content, Operation};
use lopdf::{Document, Object, ObjectId};
use rayon::prelude::*;

use crate::structure::mcid_reading_order;
use crate::unicode::{
    FontMaps, decode_pdf_text_string, resolve_show_string, resolve_show_string_with_codes,
};

const PARALLEL_EXTRACT_MIN_PAGES: usize = 24;

pub fn extract_document_bundle(
    input_pdf: &str,
    pdf_password: Option<&str>,
    limit: usize,
) -> Result<Vec<Vec<oximd_core::StructuredBlockInput>>, String> {
    let doc = crate::load_document(input_pdf, pdf_password)?;
    let pages = doc.get_pages();
    let mut page_ids: Vec<(u32, ObjectId)> = pages.into_iter().collect();
    page_ids.sort_by_key(|(num, _)| *num);
    let limit = limit.min(page_ids.len());
    page_ids.truncate(limit);
    if page_ids.is_empty() {
        return Ok(Vec::new());
    }

    let workers = rayon::current_num_threads().clamp(1, 8);
    let mcid_order = mcid_reading_order(&doc);
    if page_ids.len() < PARALLEL_EXTRACT_MIN_PAGES || workers <= 1 {
        let mut out = Vec::with_capacity(page_ids.len());
        for (_, page_id) in page_ids {
            out.push(extract_page(
                &doc,
                page_id,
                mcid_order.as_ref().and_then(|order| order.get(&page_id)),
            )?);
        }
        return Ok(out);
    }

    let chunk_size = page_ids.len().div_ceil(workers);
    let ranges: Vec<(usize, usize)> = (0..page_ids.len())
        .step_by(chunk_size)
        .map(|start| (start, (start + chunk_size).min(page_ids.len())))
        .collect();
    let chunks: Vec<Result<Vec<Vec<oximd_core::StructuredBlockInput>>, String>> = ranges
        .into_par_iter()
        .map(|(start, end)| {
            let mut pages = Vec::with_capacity(end - start);
            for (_, page_id) in page_ids[start..end].iter().copied() {
                pages.push(extract_page(
                    &doc,
                    page_id,
                    mcid_order.as_ref().and_then(|order| order.get(&page_id)),
                )?);
            }
            Ok(pages)
        })
        .collect();

    let mut out = Vec::with_capacity(limit);
    for chunk in chunks {
        out.extend(chunk?);
    }
    Ok(out)
}

pub fn probe_page_signals(
    input_pdf: &str,
    pdf_password: Option<&str>,
    pages_to_check: usize,
) -> Result<Vec<PageExtractSignals>, String> {
    let doc = crate::load_document(input_pdf, pdf_password)?;
    let pages = doc.get_pages();
    let mut page_ids: Vec<(u32, ObjectId)> = pages.into_iter().collect();
    page_ids.sort_by_key(|(num, _)| *num);
    let limit = pages_to_check.min(page_ids.len()).max(1);
    let mut out = Vec::with_capacity(limit);
    for (_, page_id) in page_ids.into_iter().take(limit) {
        out.push(measure_page_signals(&doc, page_id)?);
    }
    Ok(out)
}

#[derive(Debug, Clone)]
pub struct PageExtractSignals {
    pub text_op_count: usize,
    pub image_op_count: usize,
    pub invisible_show_count: usize,
    pub show_count: usize,
    pub text_chars: usize,
    pub replacement_chars: usize,
}

impl PageExtractSignals {
    pub fn text_op_density(&self) -> f64 {
        let denom = (self.text_op_count + self.image_op_count).max(1) as f64;
        self.text_op_count as f64 / denom
    }

    pub fn invisible_text_ratio(&self) -> f64 {
        if self.show_count == 0 {
            return 0.0;
        }
        self.invisible_show_count as f64 / self.show_count as f64
    }

    pub fn replacement_char_ratio(&self) -> f64 {
        if self.text_chars == 0 {
            return 0.0;
        }
        self.replacement_chars as f64 / self.text_chars as f64
    }

    pub fn likely_needs_ocr(&self) -> bool {
        self.text_chars < 40
            || self.replacement_char_ratio() >= 0.20
            || (self.text_op_density() < 0.15 && self.image_op_count > 0)
    }
}

fn extract_page(
    doc: &Document,
    page_id: ObjectId,
    mcid_order: Option<&std::collections::BTreeMap<u32, usize>>,
) -> Result<Vec<oximd_core::StructuredBlockInput>, String> {
    let content_data = doc
        .get_page_content(page_id)
        .map_err(|err| err.to_string())?;
    let content = Content::decode(&content_data).map_err(|err| err.to_string())?;
    let fonts = FontMaps::from_page(doc, page_id)?;
    let mut interpreter = Interpreter {
        doc,
        page_id,
        fonts,
        font_name: None,
        in_text: false,
        text_matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        line_matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        font_size: 12.0,
        char_spacing: 0.0,
        word_spacing: 0.0,
        horizontal_scaling: 100.0,
        leading: 0.0,
        render_mode: 0,
        rise: 0.0,
        spans: Vec::new(),
        graphics_stack: Vec::new(),
        ctm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        marked_content: Vec::new(),
        span_seq: 0,
        form_depth: 0,
    };
    for op in content.operations {
        interpreter.handle(&op)?;
    }
    Ok(spans_to_blocks(&interpreter.spans, mcid_order))
}

fn measure_page_signals(doc: &Document, page_id: ObjectId) -> Result<PageExtractSignals, String> {
    let content_data = doc
        .get_page_content(page_id)
        .map_err(|err| err.to_string())?;
    let content = Content::decode(&content_data).map_err(|err| err.to_string())?;
    let fonts = FontMaps::from_page(doc, page_id)?;
    let mut text_op_count = 0usize;
    let mut image_op_count = 0usize;
    let mut invisible_show_count = 0usize;
    let mut show_count = 0usize;
    let mut text_chars = 0usize;
    let mut replacement_chars = 0usize;
    let mut font_name: Option<String> = None;
    let mut render_mode = 0i32;
    let mut in_text = false;
    for op in content.operations {
        match op.operator.as_str() {
            "BT" => {
                in_text = true;
                text_op_count += 1;
            }
            "ET" => {
                in_text = false;
                text_op_count += 1;
            }
            "Tf" | "Tm" | "Td" | "TD" | "T*" | "Tc" | "Tw" | "Tz" | "TL" => text_op_count += 1,
            "Tr" => {
                text_op_count += 1;
                if let Some(v) = op.operands.first().and_then(|o| as_f64(o).ok()) {
                    render_mode = v as i32;
                }
            }
            "Do" => image_op_count += 1,
            "Tj" | "'" | "\"" | "TJ" => {
                text_op_count += 1;
                show_count += 1;
                if render_mode == 3 {
                    invisible_show_count += 1;
                }
                if !in_text {
                    continue;
                }
                let font = font_name.as_deref().unwrap_or("");
                let texts = collect_show_texts(&op);
                for raw in texts {
                    let decoded = resolve_show_string(&fonts, font, &raw);
                    text_chars += decoded.chars().count();
                    replacement_chars += decoded.chars().filter(|ch| *ch == '\u{FFFD}').count();
                }
            }
            _ => {}
        }
        if op.operator == "Tf" {
            if let Some(Object::Name(name)) = op.operands.first() {
                font_name = Some(String::from_utf8_lossy(name).into_owned());
            }
        }
    }
    Ok(PageExtractSignals {
        text_op_count,
        image_op_count,
        invisible_show_count,
        show_count,
        text_chars,
        replacement_chars,
    })
}

fn collect_show_texts(op: &Operation) -> Vec<Vec<u8>> {
    match op.operator.as_str() {
        "TJ" => {
            if let Some(Object::Array(items)) = op.operands.first() {
                items
                    .iter()
                    .filter_map(|item| match item {
                        Object::String(bytes, _) => Some(bytes.clone()),
                        _ => None,
                    })
                    .collect()
            } else {
                Vec::new()
            }
        }
        _ => op
            .operands
            .last()
            .and_then(|obj| match obj {
                Object::String(bytes, _) => Some(vec![bytes.clone()]),
                _ => None,
            })
            .unwrap_or_default(),
    }
}

struct TextSpanOut {
    text: String,
    x: f64,
    y: f64,
    end_x: f64,
    size: f64,
    bold: bool,
    italic: bool,
    monospace: bool,
    mcid: Option<u32>,
    seq: usize,
}

struct Interpreter<'a> {
    doc: &'a Document,
    page_id: ObjectId,
    fonts: FontMaps,
    font_name: Option<String>,
    in_text: bool,
    text_matrix: [f64; 6],
    line_matrix: [f64; 6],
    font_size: f64,
    char_spacing: f64,
    word_spacing: f64,
    horizontal_scaling: f64,
    leading: f64,
    render_mode: i32,
    rise: f64,
    spans: Vec<TextSpanOut>,
    graphics_stack: Vec<GraphicsState>,
    ctm: [f64; 6],
    marked_content: Vec<MarkedContent>,
    span_seq: usize,
    form_depth: usize,
}

struct GraphicsState {
    ctm: [f64; 6],
    font_name: Option<String>,
    font_size: f64,
    char_spacing: f64,
    word_spacing: f64,
    horizontal_scaling: f64,
    leading: f64,
    render_mode: i32,
    rise: f64,
}

#[derive(Default)]
struct MarkedContent {
    actual_text: Option<String>,
    consumed: bool,
    mcid: Option<u32>,
}

impl<'a> Interpreter<'a> {
    fn save_graphics_state(&self) -> GraphicsState {
        GraphicsState {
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

    fn restore_graphics_state(&mut self, state: GraphicsState) {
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

    fn current_mcid(&self) -> Option<u32> {
        if self.form_depth != 0 {
            return None;
        }
        self.marked_content
            .iter()
            .rev()
            .find_map(|scope| scope.mcid)
    }

    fn handle(&mut self, op: &Operation) -> Result<(), String> {
        match op.operator.as_str() {
            "q" => self.graphics_stack.push(self.save_graphics_state()),
            "Q" => {
                if let Some(m) = self.graphics_stack.pop() {
                    self.restore_graphics_state(m);
                }
            }
            "cm" => {
                if let Some(m) = matrix_from_operands(&op.operands) {
                    self.ctm = multiply_matrix(self.ctm, m);
                }
            }
            "Do" => self.handle_do(&op.operands)?,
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
                    self.seal_previous_span_end();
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
                    self.seal_previous_span_end();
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
                    self.show_text(obj)?;
                }
            }
            "TJ" => {
                if let Some(Object::Array(items)) = op.operands.first() {
                    for item in items {
                        match item {
                            Object::String(_, _) => self.show_text(item)?,
                            Object::Integer(offset) => self.apply_tj_offset(*offset as f64),
                            Object::Real(offset) => self.apply_tj_offset(f64::from(*offset)),
                            _ => {}
                        }
                    }
                }
            }
            "BDC" | "BMC" => {
                self.capture_marked_content(&op.operands);
            }
            "EMC" => {
                self.marked_content.pop();
            }
            _ => {}
        }
        Ok(())
    }

    fn apply_tj_offset(&mut self, offset: f64) {
        let adj = -offset / 1000.0 * self.font_size * (self.horizontal_scaling / 100.0);
        if offset <= -200.0 {
            let (x, y) = transform_point(self.ctm, self.text_matrix[4], self.text_matrix[5]);
            self.push_span(" ".to_string(), x, y, x + self.font_size * 0.25);
        }
        self.text_matrix = multiply_matrix(self.text_matrix, [1.0, 0.0, 0.0, 1.0, adj, 0.0]);
    }

    fn capture_marked_content(&mut self, operands: &[Object]) {
        let mut scope = MarkedContent::default();
        for op in operands {
            if let Object::Dictionary(dict) = op {
                if let Ok(Object::Integer(mcid)) = dict.get(b"MCID") {
                    scope.mcid = u32::try_from(*mcid).ok();
                }
                if let Ok(Object::String(bytes, _)) = dict.get(b"ActualText") {
                    scope.actual_text = Some(decode_pdf_text_string(self.doc, bytes));
                }
            }
        }
        self.marked_content.push(scope);
    }

    fn show_text(&mut self, obj: &Object) -> Result<(), String> {
        if !self.in_text {
            return Ok(());
        }
        let Object::String(raw, _) = obj else {
            return Ok(());
        };
        let font = self.font_name.as_deref().unwrap_or("");
        let (decoded, codes) = resolve_show_string_with_codes(&self.fonts, font, raw);
        let text = if let Some(scope) = self
            .marked_content
            .iter_mut()
            .rev()
            .find(|scope| scope.actual_text.is_some())
        {
            if scope.consumed {
                String::new()
            } else {
                scope.consumed = true;
                scope.actual_text.clone().unwrap_or_default()
            }
        } else {
            decoded.clone()
        };
        let (tx, ty) = transform_point(self.text_matrix, 0.0, self.rise);
        let (x, y) = transform_point(self.ctm, tx, ty);
        let mut advance = if codes.is_empty() {
            estimate_advance(&decoded, self.font_size, self.horizontal_scaling)
        } else {
            codes.iter().fold(0.0, |acc, code| {
                acc + self.fonts.advance_units(font, *code) / 1000.0
                    * self.font_size
                    * (self.horizontal_scaling / 100.0)
            })
        };
        advance += (self.char_spacing * codes.len() as f64
            + self.word_spacing * self.fonts.word_space_count(font, raw) as f64)
            * (self.horizontal_scaling / 100.0);
        self.text_matrix = multiply_matrix(self.text_matrix, [1.0, 0.0, 0.0, 1.0, advance, 0.0]);
        if text.is_empty() {
            return Ok(());
        }
        let (tx, ty) = transform_point(self.text_matrix, 0.0, self.rise);
        let (end_x, _) = transform_point(self.ctm, tx, ty);
        let style = self.fonts.style(font);
        let seq = self.span_seq;
        self.span_seq += 1;
        self.spans.push(TextSpanOut {
            text,
            x,
            y,
            end_x,
            size: self.font_size,
            bold: style.bold,
            italic: style.italic,
            monospace: style.monospace,
            mcid: self.current_mcid(),
            seq,
        });
        Ok(())
    }

    fn handle_do(&mut self, operands: &[Object]) -> Result<(), String> {
        if self.form_depth >= 8 {
            return Ok(());
        }
        let Some(Object::Name(name)) = operands.first() else {
            return Ok(());
        };
        let page = self
            .doc
            .get_dictionary(self.page_id)
            .map_err(|err| err.to_string())?;
        let resources = match page.get(b"Resources") {
            Ok(Object::Dictionary(dict)) => dict.clone(),
            Ok(Object::Reference(id)) => self
                .doc
                .get_dictionary(*id)
                .map_err(|err| err.to_string())?
                .clone(),
            _ => return Ok(()),
        };
        let xobject = match resources.get(b"XObject") {
            Ok(Object::Dictionary(dict)) => dict.clone(),
            Ok(Object::Reference(id)) => self
                .doc
                .get_dictionary(*id)
                .map_err(|err| err.to_string())?
                .clone(),
            _ => return Ok(()),
        };
        let obj = match xobject.get(name.as_slice()) {
            Ok(Object::Reference(id)) => self.doc.get_object(*id).map_err(|err| err.to_string())?,
            Ok(other) => other,
            Err(_) => return Ok(()),
        };
        let Object::Stream(stream) = obj else {
            return Ok(());
        };
        let subtype = stream
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(|s| match s {
                Object::Name(n) => Some(String::from_utf8_lossy(n).into_owned()),
                _ => None,
            })
            .unwrap_or_default();
        if subtype != "Form" {
            return Ok(());
        }
        let data = stream
            .decompressed_content()
            .or_else(|_| Ok(stream.content.clone()))
            .map_err(|err: lopdf::Error| err.to_string())?;
        let content = Content::decode(&data).map_err(|err| err.to_string())?;
        self.form_depth += 1;
        self.graphics_stack.push(self.save_graphics_state());
        for nested in content.operations {
            self.handle(&nested)?;
        }
        if let Some(m) = self.graphics_stack.pop() {
            self.restore_graphics_state(m);
        }
        self.form_depth -= 1;
        Ok(())
    }

    fn seal_previous_span_end(&mut self) {
        let Some(last) = self.spans.last_mut() else {
            return;
        };
        let (nx, ny) = transform_point(self.ctm, self.text_matrix[4], self.text_matrix[5]);
        if (last.y - ny).abs() > last.size * 0.4 {
            return;
        }
        if nx + 0.01 < last.x {
            return;
        }
        last.end_x = nx;
    }

    fn push_span(&mut self, text: String, x: f64, y: f64, end_x: f64) {
        let seq = self.span_seq;
        self.span_seq += 1;
        self.spans.push(TextSpanOut {
            text,
            x,
            y,
            end_x,
            size: self.font_size,
            bold: false,
            italic: false,
            monospace: false,
            mcid: self.current_mcid(),
            seq,
        });
    }
}

fn spans_to_blocks(
    spans: &[TextSpanOut],
    mcid_order: Option<&std::collections::BTreeMap<u32, usize>>,
) -> Vec<oximd_core::StructuredBlockInput> {
    if spans.is_empty() {
        return Vec::new();
    }
    let mut ordered: Vec<&TextSpanOut> = spans.iter().collect();
    ordered.sort_by(|a, b| {
        if let Some(order) = mcid_order {
            let ao = a.mcid.and_then(|m| order.get(&m)).copied();
            let bo = b.mcid.and_then(|m| order.get(&m)).copied();
            match (ao, bo) {
                (Some(ai), Some(bi)) if ai != bi => return ai.cmp(&bi),
                (Some(_), None) => return std::cmp::Ordering::Less,
                (None, Some(_)) => return std::cmp::Ordering::Greater,
                _ => {}
            }
        }
        let y = compare_f64_desc(a.y, b.y);
        if y != std::cmp::Ordering::Equal {
            return y;
        }
        let x = compare_f64_asc(a.x, b.x);
        if x != std::cmp::Ordering::Equal {
            return x;
        }
        a.seq.cmp(&b.seq)
    });
    let mut lines: Vec<(f64, Vec<&TextSpanOut>)> = Vec::new();
    for span in ordered {
        if let Some((y, bucket)) = lines.last_mut() {
            if (span.y - *y).abs() <= span.size * 0.35 {
                bucket.push(span);
                continue;
            }
        }
        lines.push((span.y, vec![span]));
    }
    let mut blocks = Vec::new();
    let mut raw_lines = Vec::new();
    let mut line_sizes = Vec::new();
    let mut structured_lines = Vec::new();
    let mut block_text = String::new();
    let mut block_bbox: Option<(f64, f64, f64, f64)> = None;
    let mut prev_y: Option<f64> = None;
    for (y, mut line_spans) in lines {
        line_spans.sort_by(|a, b| {
            let x = compare_f64_asc(a.x, b.x);
            if x != std::cmp::Ordering::Equal {
                return x;
            }
            a.seq.cmp(&b.seq)
        });
        if let Some(prev) = prev_y {
            let gap = (prev - y).abs();
            let size = line_spans.first().map(|s| s.size).unwrap_or(12.0);
            if gap > size * 1.8 {
                flush_block(
                    &mut raw_lines,
                    &mut line_sizes,
                    &mut structured_lines,
                    &mut block_text,
                    &mut block_bbox,
                    &mut blocks,
                );
            }
        }
        prev_y = Some(y);
        let mut line_text = String::new();
        let mut line_span_records = Vec::new();
        let mut last_end: Option<f64> = None;
        let size = line_spans.first().map(|s| s.size).unwrap_or(12.0);
        for span in &line_spans {
            if let Some(end) = last_end {
                let gap = span.x - end;
                if should_insert_space(gap, size, &line_text, &span.text) {
                    line_text.push(' ');
                }
            }
            line_text.push_str(&span.text);
            last_end = Some(span.end_x.max(span.x));
            block_bbox = Some(match block_bbox {
                Some((x0, y0, x1, y1)) => (
                    x0.min(span.x),
                    y0.min(span.y),
                    x1.max(span.end_x),
                    y1.max(span.y + span.size),
                ),
                None => (span.x, span.y, span.end_x, span.y + span.size),
            });
            line_span_records.push(oximd_core::StructuredSpanRecord {
                text: span.text.clone(),
                size: span.size,
                bold: span.bold,
                italic: span.italic,
                is_monospace: span.monospace,
                bbox: Some((span.x, span.y, span.end_x, span.y + span.size)),
            });
        }
        if !block_text.is_empty() {
            block_text.push('\n');
        }
        block_text.push_str(&line_text);
        raw_lines.push(line_text.clone());
        line_sizes.push(size);
        let line_bbox = line_span_records
            .iter()
            .filter_map(|span| span.bbox)
            .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)));
        let collapsed_spans = collapse_render_spans(&line_text, size, line_bbox);
        structured_lines.push(oximd_core::StructuredLineRecord {
            text: line_text,
            spans: collapsed_spans,
            math_kind: None,
            math_tex: None,
        });
    }
    flush_block(
        &mut raw_lines,
        &mut line_sizes,
        &mut structured_lines,
        &mut block_text,
        &mut block_bbox,
        &mut blocks,
    );
    blocks
}

fn estimate_advance(text: &str, font_size: f64, horizontal_scaling: f64) -> f64 {
    let mut units = 0.0;
    for ch in text.chars() {
        units += match ch {
            'i' | 'l' | 'I' | 'j' | 't' | 'f' | 'r' | '.' | ',' | '\'' | '!' | '|' | ':' | ';' => {
                0.30
            }
            'm' | 'w' | 'M' | 'W' | '@' => 0.92,
            ' ' => 0.28,
            _ if ch.is_ascii_uppercase() => 0.72,
            _ if ch.is_ascii_digit() => 0.56,
            _ => 0.56,
        };
    }
    units * font_size * (horizontal_scaling / 100.0)
}

fn should_insert_space(gap_from_end: f64, size: f64, left: &str, right: &str) -> bool {
    if left.ends_with(' ') || right.starts_with(' ') {
        return false;
    }
    if left.ends_with('-') || right.starts_with('-') {
        return false;
    }
    if gap_from_end <= size * 0.08 {
        return false;
    }
    gap_from_end >= size * 0.22
}

fn collapse_render_spans(
    line_text: &str,
    size: f64,
    line_bbox: Option<(f64, f64, f64, f64)>,
) -> Vec<oximd_core::StructuredSpanRecord> {
    let mut spans = Vec::new();
    let mut cursor = 0usize;
    for token in line_text.split_inclusive(' ') {
        if token.is_empty() {
            continue;
        }
        let text = token.to_string();
        spans.push(oximd_core::StructuredSpanRecord {
            text,
            size,
            bold: false,
            italic: false,
            is_monospace: false,
            bbox: line_bbox.map(|(x0, y0, x1, y1)| {
                let width = (x1 - x0).max(1.0);
                let start = cursor as f64 / line_text.len().max(1) as f64;
                let end = (cursor + token.len()) as f64 / line_text.len().max(1) as f64;
                (x0 + width * start, y0, x0 + width * end, y1)
            }),
        });
        cursor += token.len();
    }
    if spans.is_empty() {
        spans.push(oximd_core::StructuredSpanRecord {
            text: line_text.to_string(),
            size,
            bold: false,
            italic: false,
            is_monospace: false,
            bbox: line_bbox,
        });
    }
    spans
}

fn flush_block(
    raw_lines: &mut Vec<String>,
    line_sizes: &mut Vec<f64>,
    structured_lines: &mut Vec<oximd_core::StructuredLineRecord>,
    block_text: &mut String,
    block_bbox: &mut Option<(f64, f64, f64, f64)>,
    blocks: &mut Vec<oximd_core::StructuredBlockInput>,
) {
    if raw_lines.is_empty() {
        return;
    }
    blocks.push(
        oximd_core::StructuredBlockRecord {
            index: blocks.len(),
            text: block_text.clone(),
            raw_lines: raw_lines.clone(),
            line_sizes: line_sizes.clone(),
            lines: structured_lines.clone(),
            bbox: *block_bbox,
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        }
        .to_wire(),
    );
    raw_lines.clear();
    line_sizes.clear();
    structured_lines.clear();
    block_text.clear();
    *block_bbox = None;
}

fn compare_f64_asc(a: f64, b: f64) -> std::cmp::Ordering {
    a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
}

fn compare_f64_desc(a: f64, b: f64) -> std::cmp::Ordering {
    b.partial_cmp(&a).unwrap_or(std::cmp::Ordering::Equal)
}

fn as_f64(obj: &Object) -> Result<f64, String> {
    match obj {
        Object::Integer(v) => Ok(*v as f64),
        Object::Real(v) => Ok(f64::from(*v)),
        _ => Err("not a number".to_string()),
    }
}

fn matrix_from_operands(operands: &[Object]) -> Option<[f64; 6]> {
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

fn multiply_matrix(a: [f64; 6], b: [f64; 6]) -> [f64; 6] {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

fn transform_point(ctm: [f64; 6], x: f64, y: f64) -> (f64, f64) {
    (
        ctm[0] * x + ctm[2] * y + ctm[4],
        ctm[1] * x + ctm[3] * y + ctm[5],
    )
}
