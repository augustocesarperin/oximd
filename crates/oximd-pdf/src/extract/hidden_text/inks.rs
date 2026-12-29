use super::*;
use crate::objects::f64_at;

const BLACK: Rgb = [0.0; 3];
const OPAQUE: f64 = 0.99;
const WIDE_STROKE: f64 = 3.0;

#[derive(Clone, Copy, PartialEq)]
enum ColorSpace {
    Gray,
    Rgb,
    Cmyk,
    Tints,
    Other,
}

impl ColorSpace {
    fn of(doc: &Document, resources: Option<&lopdf::Dictionary>, name: &[u8]) -> Self {
        let named = resources
            .and_then(|resources| dict_at(doc, resources, b"ColorSpace"))
            .and_then(|spaces| spaces.get(name).ok())
            .map(|space| resolve(doc, space));
        match named {
            Some(Object::Array(space)) => {
                let family = space.first().map(|family| resolve(doc, family));
                match family.and_then(|family| family.as_name().ok()) {
                    Some(b"ICCBased") => Self::of_profile(doc, space.get(1)),
                    Some(family) => Self::of_family(family),
                    None => Self::Other,
                }
            }
            Some(Object::Name(family)) => Self::of_family(family),
            Some(_) => Self::Other,
            None => Self::of_family(name),
        }
    }

    fn of_family(name: &[u8]) -> Self {
        match name {
            b"DeviceGray" | b"CalGray" => Self::Gray,
            b"DeviceRGB" | b"CalRGB" => Self::Rgb,
            b"DeviceCMYK" => Self::Cmyk,
            b"Separation" | b"DeviceN" => Self::Tints,
            _ => Self::Other,
        }
    }

    fn of_profile(doc: &Document, profile: Option<&Object>) -> Self {
        let profile = profile.and_then(|profile| resolve(doc, profile).as_stream().ok());
        match profile.and_then(|profile| i64_at(doc, &profile.dict, b"N")) {
            Some(1) => Self::Gray,
            Some(3) => Self::Rgb,
            Some(4) => Self::Cmyk,
            _ => Self::Other,
        }
    }

    fn color(self, operands: &[Object]) -> Option<Rgb> {
        let parts: Vec<f64> = operands.iter().map(as_f64).collect::<Option<_>>()?;
        let color = match (self, parts.as_slice()) {
            (Self::Gray, &[gray]) => [gray; 3],
            (Self::Rgb, &[red, green, blue]) => [red, green, blue],
            (Self::Cmyk, &[cyan, magenta, yellow, black]) => {
                [cyan, magenta, yellow].map(|ink| (1.0 - ink) * (1.0 - black))
            }
            (Self::Tints, tints) if !tints.is_empty() && tints.iter().all(|&tint| tint == 0.0) => {
                PAPER
            }
            _ => return None,
        };
        Some(color.map(|part| part.clamp(0.0, 1.0)))
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Ink {
    space: ColorSpace,
    color: Option<Rgb>,
    alpha: f64,
}

impl Ink {
    const BLACK: Self = Self {
        space: ColorSpace::Gray,
        color: Some(BLACK),
        alpha: 1.0,
    };

    fn set(&mut self, space: ColorSpace, operands: &[Object]) {
        self.space = space;
        self.color = space.color(operands);
    }

    fn change_space(&mut self, space: ColorSpace) {
        self.space = space;
        self.color = match space {
            ColorSpace::Gray | ColorSpace::Rgb | ColorSpace::Cmyk => Some(BLACK),
            ColorSpace::Tints | ColorSpace::Other => None,
        };
    }
}

#[derive(Clone)]
pub(in crate::extract) struct Inks {
    fill: Ink,
    stroke: Ink,
    line_width: f64,
    blends: bool,
    is_masked: bool,
    group_alpha: f64,
    group_blends: bool,
}

impl Default for Inks {
    fn default() -> Self {
        Self {
            fill: Ink::BLACK,
            stroke: Ink::BLACK,
            line_width: 1.0,
            blends: false,
            is_masked: false,
            group_alpha: 1.0,
            group_blends: false,
        }
    }
}

impl Inks {
    pub(in crate::extract) fn handle(
        &mut self,
        op: &Operation,
        doc: &Document,
        resources: Option<&lopdf::Dictionary>,
    ) {
        let operator = op.operator.as_str();
        let ink = match operator {
            "G" | "RG" | "K" | "CS" | "SC" | "SCN" => &mut self.stroke,
            _ => &mut self.fill,
        };
        match (operator, op.operands.as_slice()) {
            ("g" | "G", gray) => ink.set(ColorSpace::Gray, gray),
            ("rg" | "RG", color) => ink.set(ColorSpace::Rgb, color),
            ("k" | "K", color) => ink.set(ColorSpace::Cmyk, color),
            ("sc" | "scn" | "SC" | "SCN", color) => ink.set(ink.space, color),
            ("cs" | "CS", [Object::Name(name)]) => {
                ink.change_space(ColorSpace::of(doc, resources, name));
            }
            ("w", [width]) => self.line_width = as_f64(width).unwrap_or(self.line_width),
            ("gs", [Object::Name(name)]) => {
                let states = resources.and_then(|all| dict_at(doc, all, b"ExtGState"));
                if let Some(state) = states.and_then(|states| dict_at(doc, states, name)) {
                    self.apply(doc, state);
                }
            }
            _ => {}
        }
    }

    fn apply(&mut self, doc: &Document, state: &lopdf::Dictionary) {
        let number = |key: &[u8]| f64_at(doc, state, key);
        self.fill.alpha = number(b"ca").unwrap_or(self.fill.alpha);
        self.stroke.alpha = number(b"CA").unwrap_or(self.stroke.alpha);
        self.line_width = number(b"LW").unwrap_or(self.line_width);
        if let Ok(mode) = state.get(b"BM") {
            let mode = match resolve(doc, mode) {
                Object::Array(modes) => modes.first().map(|mode| resolve(doc, mode)),
                mode => Some(mode),
            };
            let mode = mode.and_then(|mode| mode.as_name().ok());
            self.blends = !matches!(mode, Some(b"Normal" | b"Compatible"));
        }
        if let Ok(mask) = state.get(b"SMask") {
            self.is_masked = resolve(doc, mask).as_name().ok() != Some(b"None");
        }
    }

    pub(in crate::extract) fn enter_group(&mut self) {
        self.group_alpha *= self.fill.alpha;
        self.group_blends |= self.blends || self.is_masked;
        self.fill.alpha = 1.0;
        self.stroke.alpha = 1.0;
        self.blends = false;
        self.is_masked = false;
    }

    fn mixes(&self) -> bool {
        self.blends || self.is_masked || self.group_blends
    }

    pub(in crate::extract) fn covering_color(&self) -> Option<Rgb> {
        let is_opaque = self.fill.alpha * self.group_alpha >= OPAQUE;
        self.fill.color.filter(|_| is_opaque && !self.mixes())
    }

    pub(in crate::extract) fn wide_stroke(&self, scale: f64) -> Option<f64> {
        Some(self.line_width * scale).filter(|width| *width >= WIDE_STROKE)
    }

    pub(in crate::extract) fn look(&self, render_mode: i32) -> Look {
        let ink = match render_mode {
            0 | 4 => self.fill,
            1 | 5 => self.stroke,
            2 | 6 if self.fill == self.stroke => self.fill,
            INVISIBLE_RENDER_MODE => return Look::Undrawn,
            _ => return Look::Unknown,
        };
        let alpha = ink.alpha * self.group_alpha;
        match ink.color {
            _ if alpha <= SAME_COLOR => Look::Undrawn,
            Some(color) if !self.mixes() => Look::Drawn { color, alpha },
            _ => Look::Unknown,
        }
    }
}
