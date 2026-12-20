use super::*;

#[derive(Default)]
pub(super) struct CMap {
    pub(super) single: FxHashMap<u32, (usize, String)>,
    pub(super) ranges: Vec<CmapRange>,
}

pub(super) struct CmapRange {
    pub(super) order: usize,
    pub(super) lo: u32,
    pub(super) hi: u32,
    pub(super) dst: RangeDst,
}

pub(super) enum RangeDst {
    Base(Vec<u16>),
    List(Vec<String>),
}

impl CMap {
    pub(super) fn from_texts(texts: FxHashMap<u32, String>) -> Self {
        Self {
            single: texts
                .into_iter()
                .map(|(code, text)| (code, (0, text)))
                .collect(),
            ranges: Vec::new(),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.single.is_empty() && self.ranges.is_empty()
    }

    pub(super) fn texts(&self) -> FxHashMap<u32, String> {
        let mut texts: FxHashMap<u32, (usize, String)> = self
            .ranges
            .iter()
            .flat_map(|range| (range.lo..=range.hi).map(move |code| (code, range)))
            .take(TWO_BYTE_CODES)
            .filter_map(|(code, range)| Some((code, (range.order, range.text(code)?))))
            .collect();
        for (&code, (order, text)) in &self.single {
            if texts.get(&code).is_none_or(|(other, _)| other < order) {
                texts.insert(code, (*order, text.clone()));
            }
        }
        texts
            .into_iter()
            .map(|(code, (_, text))| (code, text))
            .filter(|(_, text)| !text.is_empty() && !text.contains('\u{FFFD}'))
            .collect()
    }

    pub(super) fn lookup(&self, code: u32) -> Option<String> {
        let single = self.single.get(&code);
        let range = self
            .ranges
            .iter()
            .rev()
            .find(|range| (range.lo..=range.hi).contains(&code));
        match (single, range) {
            (Some((order, text)), range) if range.is_none_or(|range| range.order < *order) => {
                Some(text.clone())
            }
            (_, Some(range)) => range.text(code),
            _ => None,
        }
    }
}

impl CmapRange {
    pub(super) fn text(&self, code: u32) -> Option<String> {
        let offset = code - self.lo;
        match &self.dst {
            RangeDst::Base(units) => {
                let mut units = units.clone();
                if let Some(last) = units.last_mut() {
                    *last = last.wrapping_add(offset as u16);
                }
                Some(String::from_utf16_lossy(&units))
            }
            RangeDst::List(list) => list.get(offset as usize).cloned(),
        }
    }
}

pub(super) const MAX_CMAP_BYTES: usize = 8 << 20;
const TWO_BYTE_CODES: usize = 1 << 16;
#[derive(Debug, PartialEq)]
pub(super) enum Tok<'a> {
    Hex(Vec<u8>),
    ArrStart,
    ArrEnd,
    Word(&'a [u8]),
}

pub(super) fn tokenize_cmap(bytes: &[u8]) -> Vec<Tok<'_>> {
    let mut toks = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match c {
            b'%' => {
                while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
                    i += 1;
                }
            }
            b'<' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'<' {
                    toks.push(Tok::Word(b"<<"));
                    i += 2;
                } else {
                    let mut hex = Vec::new();
                    i += 1;
                    while i < bytes.len() && bytes[i] != b'>' {
                        let h = bytes[i];
                        if h.is_ascii_hexdigit() {
                            hex.push(h);
                        }
                        i += 1;
                    }
                    i += 1;
                    toks.push(Tok::Hex(hex_to_bytes(&hex)));
                }
            }
            b'>' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'>' {
                    toks.push(Tok::Word(b">>"));
                    i += 2;
                } else {
                    i += 1;
                }
            }
            b'[' => {
                toks.push(Tok::ArrStart);
                i += 1;
            }
            b']' => {
                toks.push(Tok::ArrEnd);
                i += 1;
            }
            b')' => i += 1,
            b'(' => {
                let mut depth = 1;
                i += 1;
                while i < bytes.len() && depth > 0 {
                    match bytes[i] {
                        b'\\' => i += 1,
                        b'(' => depth += 1,
                        b')' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                }
            }
            b'/' => {
                let start = i;
                i += 1;
                while i < bytes.len() && !is_delim_or_ws(bytes[i]) {
                    i += 1;
                }
                toks.push(Tok::Word(&bytes[start..i]));
            }
            _ if c.is_ascii_whitespace() => i += 1,
            _ => {
                let start = i;
                while i < bytes.len() && !is_delim_or_ws(bytes[i]) {
                    i += 1;
                }
                toks.push(Tok::Word(&bytes[start..i]));
            }
        }
    }
    toks
}

pub(super) fn is_delim_or_ws(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b'<' | b'>' | b'[' | b']' | b'(' | b')' | b'/' | b'%')
}

pub(super) fn parse_cmap(bytes: &[u8]) -> CMap {
    let toks = tokenize_cmap(bytes);
    let mut single = FxHashMap::default();
    let mut ranges = Vec::new();
    let mut order = 0usize;
    let mut libertine_alt = false;
    let mut i = 0;
    while i < toks.len() {
        match &toks[i] {
            Tok::Word(b"/CMapName") => {
                libertine_alt = matches!(toks.get(i + 1), Some(Tok::Word(name))
                    if name.starts_with(b"/TeX-") && name.ends_with(b"-libertinealt-0"));
                i += 1;
            }
            Tok::Word(b"beginbfchar") => {
                i += 1;
                while i < toks.len() && toks[i] != Tok::Word(b"endbfchar") {
                    if let (Some(Tok::Hex(src)), Some(Tok::Hex(dst))) =
                        (toks.get(i), toks.get(i + 1))
                    {
                        order += 1;
                        single.insert(be_u32(src), (order, utf16be_string(dst)));
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
            }
            Tok::Word(b"beginbfrange") => {
                i += 1;
                while i < toks.len() && toks[i] != Tok::Word(b"endbfrange") {
                    let lo = match toks.get(i) {
                        Some(Tok::Hex(h)) => be_u32(h),
                        _ => {
                            i += 1;
                            continue;
                        }
                    };
                    let hi = match toks.get(i + 1) {
                        Some(Tok::Hex(h)) => be_u32(h),
                        _ => {
                            i += 1;
                            continue;
                        }
                    };
                    match toks.get(i + 2) {
                        Some(Tok::Hex(dst)) => {
                            order += 1;
                            ranges.push(CmapRange {
                                order,
                                lo,
                                hi,
                                dst: RangeDst::Base(utf16be_units(dst)),
                            });
                            i += 3;
                        }
                        Some(Tok::ArrStart) => {
                            let mut list = Vec::new();
                            let mut j = i + 3;
                            while j < toks.len() && toks[j] != Tok::ArrEnd {
                                if let Tok::Hex(h) = &toks[j] {
                                    list.push(utf16be_string(h));
                                }
                                j += 1;
                            }
                            order += 1;
                            ranges.push(CmapRange {
                                order,
                                lo,
                                hi,
                                dst: RangeDst::List(list),
                            });
                            i = j + 1;
                        }
                        _ => i += 2,
                    }
                }
            }
            _ => i += 1,
        }
    }
    let mut map = CMap { single, ranges };
    let g = u32::from(b'g');
    if libertine_alt && map.lookup(g).as_deref() == Some("д") {
        map.single.insert(g, (usize::MAX, "g".into()));
    }
    map
}

pub(super) fn hex_to_bytes(hex: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(hex.len() / 2 + 1);
    let mut i = 0;
    while i + 1 < hex.len() {
        let hi = hex_val(hex[i]);
        let lo = hex_val(hex[i + 1]);
        out.push((hi << 4) | lo);
        i += 2;
    }
    if i < hex.len() {
        out.push(hex_val(hex[i]) << 4);
    }
    out
}

pub(super) fn hex_val(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => 0,
    }
}

pub(super) fn be_u32(bytes: &[u8]) -> u32 {
    let mut v = 0u32;
    for &b in bytes.iter().take(4) {
        v = (v << 8) | b as u32;
    }
    v
}

pub(super) fn utf16be_units(bytes: &[u8]) -> Vec<u16> {
    bytes
        .chunks(2)
        .map(|c| ((c[0] as u16) << 8) | *c.get(1).unwrap_or(&0) as u16)
        .collect()
}

pub(super) fn utf16be_string(bytes: &[u8]) -> String {
    String::from_utf16_lossy(&utf16be_units(bytes))
}
