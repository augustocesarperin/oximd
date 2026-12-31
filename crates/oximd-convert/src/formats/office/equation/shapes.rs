const FENCES: [(&str, &str); 9] = [
    ("⟨", "⟩"),
    ("(", ")"),
    ("{", "}"),
    ("[", "]"),
    ("|", "|"),
    ("‖", "‖"),
    ("⌊", "⌋"),
    ("⌈", "⌉"),
    ("⟦", "⟧"),
];
const ARROWS: [&str; 3] = ["←", "→", "↔"];
const SUMS: [&str; 5] = ["∑", "∏", "∐", "⋃", "⋂"];
const INTEGRALS: [[&str; 3]; 2] = [["∫", "∬", "∭"], ["∮", "∯", "∰"]];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shape {
    Fence(&'static str, &'static str),
    Root,
    Fraction {
        is_flat: bool,
    },
    Scripts {
        come_first: bool,
    },
    Line {
        is_above: bool,
        is_double: bool,
    },
    Arrow {
        sign: &'static str,
        above: Option<usize>,
        below: Option<usize>,
    },
    Operator(Option<&'static str>),
    Limits,
    Brace {
        is_above: bool,
    },
    Division,
    BraKet(&'static str, &'static str),
    Over(&'static str),
    Under(&'static str),
    Accent(char),
    Boxed,
    Plain,
}

impl Shape {
    /// The templates of versions 2 to 4, where each way to draw a sign has its own number.
    pub(super) fn of_version_3(selector: u8, variation: u16) -> Self {
        let at = usize::from(variation);
        let sides = |open, close| match variation {
            1 => (open, ""),
            2 => ("", close),
            _ => (open, close),
        };
        let integral = |signs: usize, is_closed: bool| {
            Self::Operator(Some(INTEGRALS[usize::from(is_closed)][signs - 1]))
        };
        match selector {
            0..=7 => {
                let (open, close) = FENCES[usize::from(selector)];
                let (open, close) = sides(open, close);
                Self::Fence(open, close)
            }
            8 => Self::Fence("[", "["),
            9 => Self::Fence("]", "]"),
            10 => Self::Fence("]", "["),
            11 => Self::Fence("[", ")"),
            12 => Self::Fence("(", "]"),
            13 => Self::Root,
            14 | 41 => Self::Fraction {
                is_flat: selector == 41,
            },
            15 | 44 => Self::Scripts {
                come_first: selector == 44,
            },
            16 | 17 => Self::Line {
                is_above: selector == 17,
                is_double: variation == 1,
            },
            18..=20 => Self::Arrow {
                sign: ARROWS[usize::from(selector - 18)],
                above: (variation == 0).then_some(0),
                below: (variation != 0).then_some(0),
            },
            21 => integral(1, variation > 2),
            22 => integral(2, variation > 1),
            23 => integral(3, variation > 1),
            24 => integral(1, variation == 2),
            25 => integral(2, variation == 0),
            26 => integral(3, variation == 0),
            27 | 28 => Self::Brace {
                is_above: selector == 27,
            },
            29..=38 => Self::Operator(Some(SUMS[usize::from(selector - 29) / 2])),
            39 => Self::Limits,
            40 => Self::Division,
            42 | 43 => Self::Operator(None),
            45 => {
                let (open, close) = sides("⟨", "⟩");
                Self::BraKet(open, close)
            }
            46 => ARROWS.get(at).map_or(Self::Plain, |sign| Self::Under(sign)),
            47 => ARROWS.get(at).map_or(Self::Plain, |sign| Self::Over(sign)),
            48 => Self::Over("⌢"),
            _ => Self::Plain,
        }
    }

    /// The templates of version 5, where each bit of the variation says one thing.
    pub(super) fn of_version_5(selector: u8, variation: u16) -> Self {
        let has = |bits: u16| variation & bits != 0;
        let left = |sign| if has(1) { sign } else { "" };
        let right = |sign| if has(2) { sign } else { "" };
        match selector {
            0..=8 => {
                let (open, close) = FENCES[usize::from(selector)];
                Self::Fence(left(open), right(close))
            }
            9 => {
                let sign = |bits: u16| ["(", ")", "[", "]"][usize::from(bits & 3)];
                Self::Fence(sign(variation), sign(variation >> 4))
            }
            10 => Self::Root,
            11 => Self::Fraction { is_flat: has(2) },
            12 | 13 => Self::Line {
                is_above: selector == 13,
                is_double: has(1),
            },
            14 => {
                let sign = match (has(3), has(0x10), has(0x20)) {
                    (true, ..) => "⇄",
                    (_, true, true) => "↔",
                    (_, true, false) => "←",
                    _ => "→",
                };
                Self::Arrow {
                    sign,
                    above: has(4).then_some(0),
                    below: has(8).then_some(usize::from(has(4))),
                }
            }
            15 => {
                let signs = usize::from(variation & 3).max(1);
                Self::Operator(Some(INTEGRALS[usize::from(has(0xC))][signs - 1]))
            }
            16..=20 => Self::Operator(Some(SUMS[usize::from(selector - 16)])),
            21 | 22 => Self::Operator(None),
            23 => Self::Limits,
            24 | 25 => Self::Brace { is_above: has(1) },
            26 => Self::Division,
            27..=29 => Self::Scripts { come_first: has(1) },
            30 => Self::BraKet(left("⟨"), right("⟩")),
            31 => {
                let sign = match (has(1), has(2), has(8)) {
                    (true, true, _) => "↔",
                    (true, false, false) => "←",
                    (true, false, true) => "↼",
                    (false, _, true) => "⇀",
                    _ => "→",
                };
                if has(4) {
                    Self::Under(sign)
                } else {
                    Self::Over(sign)
                }
            }
            32 => Self::Accent('\u{303}'),
            33 => Self::Accent('\u{302}'),
            34 => Self::Over("⌢"),
            37 => Self::Boxed,
            _ => Self::Plain,
        }
    }
}
