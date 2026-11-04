use super::{SCRIPT_MAX_SIZE_RATIO, TextSpanOut, screen_down_bbox};
use oximd_core::{StructuredBlockRecord, StructuredLineRecord, StructuredSpanRecord, bbox_union};

pub(super) const MAX_LABELS: usize = 256;

struct Label {
    text: String,
    x: f64,
    y: f64,
    size: f64,
    vertical: bool,
}

impl Label {
    fn read(spans: &[TextSpanOut]) -> Option<Self> {
        let base = spans.first()?;
        let mut text = String::new();
        for glyph in spans {
            if glyph.invisible
                || glyph.mcid.is_some()
                || glyph.sideways != base.sideways
                || text.len() + glyph.text.len() > 512
            {
                return None;
            }
            let rise = glyph.y - base.y;
            if base.sideways.is_some() || rise.abs() <= 0.2 * base.size {
                text.push_str(&glyph.text);
            } else if rise > 0.0
                && rise <= base.size
                && glyph.size <= base.size * SCRIPT_MAX_SIZE_RATIO
            {
                for ch in glyph.text.chars() {
                    text.push(match ch {
                        '−' | '-' => '⁻',
                        '+' => '⁺',
                        _ => "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().nth(ch.to_digit(10)? as usize)?,
                    });
                }
            } else {
                return None;
            }
        }
        let text = text.trim();
        (!text.is_empty()).then(|| Self {
            text: text.into(),
            x: base.x,
            y: base.y,
            size: base.size,
            vertical: base.sideways.is_some(),
        })
    }

    fn numeric(&self) -> bool {
        self.text.contains(|c: char| c.is_ascii_digit())
            && self
                .text
                .chars()
                .all(|c| c.is_numeric() || ".,−-+⁻⁺%".contains(c))
    }

    fn axis(&self, ticks: &[Self]) -> String {
        let ticks = ticks
            .iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        format!("{}: {ticks}", self.text)
    }
}

pub(super) struct Plot {
    first: usize,
    last: usize,
    count: usize,
    size: f64,
    text: String,
}

/// Each BT … ET gives a label, even when its exponent uses a separate font and baseline.
/// Require both labelled axes and their geometry. Neither the font nor the producer's
/// order of drawing ticks is significant.
pub(super) fn identify(spans: &[TextSpanOut], start: usize, ends: &[usize]) -> Option<Plot> {
    if !(8..=MAX_LABELS).contains(&ends.len()) || *ends.last()? != spans.len() {
        return None;
    }
    let form = spans.get(start..)?;
    if !form.iter().any(|s| s.sideways.is_some()) {
        return None;
    }
    let mut labels = Vec::with_capacity(ends.len());
    let mut from = start;
    for &end in ends {
        if end != from {
            labels.push(Label::read(spans.get(from..end)?)?);
        }
        from = end;
    }
    let (mut ticks, names): (Vec<_>, Vec<_>) = labels.into_iter().partition(Label::numeric);
    if ticks.len() < 6 || ticks.iter().any(|t| t.vertical) {
        return None;
    }
    ticks.sort_by(|a, b| a.y.total_cmp(&b.y));
    let bottom = ticks[0].y;
    let em = ticks[0].size;
    let split = ticks.partition_point(|t| t.y - bottom < 0.3 * em);
    let (horizontal, vertical) = ticks.split_at_mut(split);
    if horizontal.len() < 3 || vertical.len() < 3 {
        return None;
    }
    horizontal.sort_by(|a, b| a.x.total_cmp(&b.x));
    let left = horizontal[0].x;
    if horizontal.windows(2).any(|t| t[1].x - t[0].x < em)
        || vertical.windows(2).any(|t| t[1].y - t[0].y < em)
        || vertical
            .iter()
            .any(|t| t.x >= left || (t.x - vertical[0].x).abs() > 1.5 * em)
    {
        return None;
    }
    let (mut x, mut y) = (None, None);
    let mut other = Vec::new();
    for name in names {
        if name.vertical {
            if name.x >= left || y.replace(name).is_some() {
                return None;
            }
        } else if name.y < bottom {
            if name.x < left || x.replace(name).is_some() {
                return None;
            }
        } else {
            other.push(name);
        }
    }
    let (x, y) = (x?, y?);
    if !x.text.contains(char::is_alphabetic) || !y.text.contains(char::is_alphabetic) {
        return None;
    }
    let mut parts = vec![x.axis(horizontal), y.axis(vertical)];
    let top = vertical.last()?.y;
    for label in other {
        if label.y > top + 0.5 * em && parts.len() == 2 {
            parts.insert(0, label.text);
        } else {
            parts.push(label.text);
        }
    }
    Some(Plot {
        first: form.first()?.seq,
        last: form.last()?.seq,
        count: form.len(),
        size: x.size,
        text: parts.join(" · "),
    })
}

pub(super) fn detach(
    spans: &mut Vec<TextSpanOut>,
    plots: Vec<Plot>,
    page_top: f64,
) -> Vec<StructuredBlockRecord> {
    let mut figures = Vec::new();
    for plot in plots.into_iter().rev() {
        let start = spans.partition_point(|s| s.seq < plot.first);
        let Some(group) = spans.get(start..start + plot.count) else {
            continue;
        };
        if group[0].seq != plot.first || group[plot.count - 1].seq != plot.last {
            continue;
        }
        let bbox = group
            .iter()
            .map(|s| screen_down_bbox(s, page_top))
            .reduce(bbox_union);
        let Plot { text, size, .. } = plot;
        figures.push(StructuredBlockRecord {
            raw_lines: vec![text.clone()],
            line_sizes: vec![size],
            lines: vec![StructuredLineRecord {
                text: text.clone(),
                spans: vec![StructuredSpanRecord {
                    text: text.clone(),
                    size,
                    bbox,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            text,
            bbox,
            semantic_role: Some(oximd_core::FIGURE_TEXT_ROLE.into()),
            ..Default::default()
        });
        spans.drain(start..start + plot.count);
    }
    figures
}

pub(super) fn insert(blocks: &mut Vec<StructuredBlockRecord>, figures: Vec<StructuredBlockRecord>) {
    if figures.is_empty() {
        return;
    }
    for figure in figures {
        let Some((left, _, right, bottom)) = figure.bbox else {
            continue;
        };
        let at = blocks
            .iter()
            .position(|block| {
                block
                    .bbox
                    .is_some_and(|b| b.1 >= bottom && b.0 < right && b.2 > left)
            })
            .unwrap_or(blocks.len());
        blocks.insert(at, figure);
    }
    for (i, block) in blocks.iter_mut().enumerate() {
        block.index = i;
    }
}
