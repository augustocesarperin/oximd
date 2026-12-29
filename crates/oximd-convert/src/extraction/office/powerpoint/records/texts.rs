use std::ops::Range;

use crate::extraction::office::art::Record;
use crate::extraction::office::bytes::{Numbers, halves, word};
use crate::extraction::office::xml::Writer;

const FONT_LIST: u16 = 0x07D5;
const TEXT_HEAD: u16 = 0x0F9F;
const WIDE_LETTERS: u16 = 0x0FA0;
const LOOKS: u16 = 0x0FA1;
const MASTER_LOOKS: u16 = 0x0FA3;
const RULER: u16 = 0x0FA6;
const NARROW_LETTERS: u16 = 0x0FA8;
const FONT: u16 = 0x0FB7;
const FIELDS: [u16; 6] = [0x0FD8, 0x0FF7, 0x0FF8, 0x0FF9, 0x0FFA, 0x1015];
const LINKED_LETTERS: u16 = 0x0FDF;
const LINK_OF_LETTERS: u16 = 0x0FF2;
const LINK_ATOM: u16 = 0x0FF3;

const PARAGRAPH_END: u16 = 0x0D;
const LEVELS: usize = 5;
const KINDS: usize = 9;
const OTHER: usize = 4;
const EMU_OF_A_UNIT: f64 = 914_400.0 / 576.0;

#[derive(Default)]
pub(super) struct Fonts(Vec<String>);

impl Fonts {
    pub(super) fn read(environment: Record<'_>) -> Self {
        const NAME: usize = 64;
        let list = environment.child(FONT_LIST);
        let fonts = list.into_iter().flat_map(Record::children);
        let name = |font: Record<'_>| {
            let name = font.data.get(..NAME).unwrap_or(font.data);
            let units: Vec<u16> = halves(name).take_while(|&unit| unit != 0).collect();
            String::from_utf16_lossy(&units)
        };
        Self(fonts.filter(|font| font.kind == FONT).map(name).collect())
    }

    fn name(&self, number: Option<u16>) -> Option<&String> {
        self.0.get(usize::from(number?))
    }
}

/// What a file says of a paragraph; what it does not say comes from the master.
#[derive(Clone, Copy, Default)]
struct ParagraphLook {
    has_bullet: Option<bool>,
    has_own_font: Option<bool>,
    sign: Option<u16>,
    font: Option<u16>,
    left: Option<i16>,
    first: Option<i16>,
}

impl ParagraphLook {
    fn read(numbers: &mut Numbers<'_>) -> Option<Self> {
        const WRAPS: u32 = 0xE_0000;
        let mask = numbers.word()?;
        let has = |bit: u32| mask >> bit & 1 != 0;
        let mut look = Self::default();
        if mask & 0xF != 0 {
            let flags = numbers.half()?;
            let flag = |bit: u32| has(bit).then_some(flags >> bit & 1 != 0);
            (look.has_bullet, look.has_own_font) = (flag(0), flag(1));
        }
        if has(7) {
            look.sign = numbers.half();
        }
        if has(4) {
            look.font = numbers.half();
        }
        let color = if has(5) { 4 } else { 0 };
        let halves = [6, 11, 12, 13, 14].iter().filter(|&&bit| has(bit));
        numbers.skip(color + 2 * halves.count())?;
        if has(8) {
            look.left = numbers.half().map(u16::cast_signed);
        }
        if has(10) {
            look.first = numbers.half().map(u16::cast_signed);
        }
        if has(15) {
            numbers.half()?;
        }
        if has(20) {
            let stops = usize::from(numbers.half()?);
            numbers.skip(4 * stops)?;
        }
        let halves = [has(16), mask & WRAPS != 0, has(21)];
        numbers.skip(2 * halves.iter().filter(|&&is_there| is_there).count())?;
        Some(look)
    }

    fn over(self, base: Self) -> Self {
        Self {
            has_bullet: self.has_bullet.or(base.has_bullet),
            has_own_font: self.has_own_font.or(base.has_own_font),
            sign: self.sign.or(base.sign),
            font: self.font.or(base.font),
            left: self.left.or(base.left),
            first: self.first.or(base.first),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct RunLook {
    is_bold: Option<bool>,
    is_italic: Option<bool>,
    font: Option<u16>,
    signs: Option<u16>,
    size: Option<u16>,
    raised: Option<i16>,
    numbering: usize,
}

impl RunLook {
    fn read(numbers: &mut Numbers<'_>) -> Option<Self> {
        let mask = numbers.word()?;
        let has = |bit: u32| mask >> bit & 1 != 0;
        let mut look = Self::default();
        if mask & 0xFFFF != 0 {
            let flags = numbers.half()?;
            let flag = |bit: u32| has(bit).then_some(flags >> bit & 1 != 0);
            (look.is_bold, look.is_italic) = (flag(0), flag(1));
            look.numbering = usize::from(flags >> 10 & 0xF);
        }
        let mut number = |bit: u32| {
            if has(bit) {
                numbers.half().map(Some)
            } else {
                Some(None)
            }
        };
        let font = number(16)?;
        number(21)?;
        look.font = number(22)?.or(font);
        look.signs = number(23)?;
        look.size = number(17)?;
        if has(18) {
            numbers.word()?;
        }
        if has(19) {
            look.raised = numbers.half().map(u16::cast_signed);
        }
        Some(look)
    }

    fn over(self, base: Self) -> Self {
        Self {
            is_bold: self.is_bold.or(base.is_bold),
            is_italic: self.is_italic.or(base.is_italic),
            font: self.font.or(base.font),
            signs: self.signs.or(base.signs),
            size: self.size.or(base.size),
            raised: self.raised.or(base.raised),
            numbering: self.numbering,
        }
    }
}

type Level = (ParagraphLook, RunLook);

#[derive(Clone, Default)]
pub(super) struct Styles([[Level; LEVELS]; KINDS]);

impl Styles {
    pub(super) fn usual(environment: Record<'_>) -> Self {
        let mut styles = Self::default();
        styles.add(environment);
        styles
    }

    pub(super) fn of_a_master(master: Record<'_>, usual: &Self) -> Self {
        let mut styles = usual.clone();
        styles.add(master);
        styles
    }

    fn add(&mut self, holder: Record<'_>) {
        const FIRST_THAT_NAMES_ITS_LEVEL: usize = 5;
        const BODY: usize = 1;
        const TITLES: [usize; 2] = [0, 6];
        let mut lists: Vec<Record<'_>> = holder
            .children()
            .filter(|record| record.kind == MASTER_LOOKS)
            .collect();
        lists.sort_by_key(|record| record.instance);
        for list in lists {
            let kind = usize::from(list.instance);
            if kind >= KINDS {
                continue;
            }
            let names_its_level = kind >= FIRST_THAT_NAMES_ITS_LEVEL;
            if names_its_level {
                let is_a_title = TITLES.contains(&kind);
                self.0[kind] = self.0[if is_a_title { TITLES[0] } else { BODY }];
            }
            let mut numbers = Numbers(list.data);
            let count = usize::from(numbers.half().unwrap_or_default());
            for at in 0..count.min(LEVELS) {
                if names_its_level {
                    numbers.half();
                }
                let own = ParagraphLook::read(&mut numbers).zip(RunLook::read(&mut numbers));
                let Some((paragraph, run)) = own else {
                    break;
                };
                let base = if names_its_level || at == 0 {
                    self.0[kind][at]
                } else {
                    self.0[kind][at - 1]
                };
                self.0[kind][at] = (paragraph.over(base.0), run.over(base.1));
            }
        }
    }

    fn level(&self, kind: u32, level: usize) -> Level {
        let kind = Some(kind as usize).filter(|&kind| kind < KINDS);
        self.0[kind.unwrap_or(OTHER)][level.min(LEVELS - 1)]
    }
}

#[derive(Clone, Copy)]
pub(super) struct Count(Option<(u16, u16)>);

pub(super) fn numbered_paragraphs(data: &[u8]) -> Vec<Count> {
    let mut numbers = Numbers(data);
    let mut counts = Vec::new();
    while let Some(count) = read_count(&mut numbers) {
        counts.push(count);
        if skip_the_rest(&mut numbers).is_none() {
            break;
        }
    }
    counts
}

fn read_count(numbers: &mut Numbers<'_>) -> Option<Count> {
    let mask = numbers.word()?;
    let has = |bit: u32| mask >> bit & 1 != 0;
    if has(23) {
        numbers.half()?;
    }
    let is_counted = has(25) && numbers.half()? != 0;
    let scheme = if has(24) {
        Some((numbers.half()?, numbers.half()?))
    } else {
        None
    };
    const USUAL: (u16, u16) = (3, 1);
    Some(Count(is_counted.then_some(scheme.unwrap_or(USUAL))))
}

fn skip_the_rest(numbers: &mut Numbers<'_>) -> Option<()> {
    let run = numbers.word()?;
    if run >> 20 & 1 != 0 {
        numbers.word()?;
    }
    let language = numbers.word()?;
    let halves = [0, 1, 2].iter().filter(|&&bit| language >> bit & 1 != 0);
    numbers.skip(2 * halves.count())?;
    if language >> 5 & 1 != 0 {
        numbers.word()?;
    }
    if language >> 6 & 1 != 0 {
        numbers.half()?;
    }
    if language >> 9 & 1 != 0 {
        let count = numbers.word()? as usize;
        numbers.skip(count.checked_mul(4)?)?;
    }
    Some(())
}

fn name_of(scheme: u16) -> &'static str {
    const NAMES: [&str; 16] = [
        "alphaLcPeriod",
        "alphaUcPeriod",
        "arabicParenR",
        "arabicPeriod",
        "romanLcParenBoth",
        "romanLcParenR",
        "romanLcPeriod",
        "romanUcPeriod",
        "alphaLcParenBoth",
        "alphaLcParenR",
        "alphaUcParenBoth",
        "alphaUcParenR",
        "arabicParenBoth",
        "arabicPlain",
        "romanUcParenBoth",
        "romanUcParenR",
    ];
    NAMES
        .get(usize::from(scheme))
        .copied()
        .unwrap_or("arabicPeriod")
}

#[derive(Default)]
pub(super) struct Text<'b> {
    pub(super) kind: u32,
    letters: Vec<u16>,
    looks: &'b [u8],
    ruler: &'b [u8],
    /// The letters that lead to an address, and the number of the address.
    pub(super) links: Vec<(Range<usize>, u32)>,
}

pub(super) fn texts<'b>(records: impl Iterator<Item = Record<'b>>) -> Vec<Text<'b>> {
    let mut texts: Vec<Text<'b>> = Vec::new();
    let mut target = None;
    for record in records {
        if record.kind == TEXT_HEAD {
            texts.push(Text {
                kind: word(record.data, 0).unwrap_or_default(),
                ..Text::default()
            });
            continue;
        }
        let Some(text) = texts.last_mut() else {
            continue;
        };
        match record.kind {
            WIDE_LETTERS => text.letters = halves(record.data).collect(),
            NARROW_LETTERS => {
                text.letters = record.data.iter().map(|&letter| letter.into()).collect();
            }
            LOOKS => text.looks = record.data,
            RULER => text.ruler = record.data,
            LINK_OF_LETTERS if record.instance == 0 => {
                let atom = record.child(LINK_ATOM);
                target = atom.and_then(|atom| word(atom.data, 4));
            }
            LINKED_LETTERS if record.instance == 0 => {
                let range = word(record.data, 0).zip(word(record.data, 4));
                if let (Some((from, to)), Some(target)) = (range, target.take()) {
                    text.links.push((from as usize..to as usize, target));
                }
            }
            kind if FIELDS.contains(&kind) => {
                let place = word(record.data, 0).map(|place| place as usize);
                if let Some(letter) = place.and_then(|place| text.letters.get_mut(place)) {
                    *letter = 0;
                }
            }
            _ => {}
        }
    }
    texts
}

struct Paragraph {
    end: usize,
    level: usize,
    look: ParagraphLook,
}

struct Run {
    end: usize,
    look: RunLook,
}

impl Text<'_> {
    pub(super) fn plain(words: &str) -> Self {
        let words = words.replace("\r\n", "\r").replace('\n', "\r");
        Self {
            kind: OTHER as u32,
            letters: words.encode_utf16().collect(),
            ..Self::default()
        }
    }

    /// The letters are counted with one more, the end of the last paragraph.
    fn looks(&self) -> (Vec<Paragraph>, Vec<Run>) {
        let count = self.letters.len() + 1;
        let mut numbers = Numbers(self.looks);
        let mut paragraphs = Vec::new();
        let mut end = 0;
        while end < count {
            let Some(length) = numbers.word().filter(|&length| length > 0) else {
                break;
            };
            let level = numbers.half().unwrap_or_default();
            let Some(look) = ParagraphLook::read(&mut numbers) else {
                break;
            };
            end += length as usize;
            paragraphs.push(Paragraph {
                end,
                level: level.into(),
                look,
            });
        }
        let mut runs = Vec::new();
        let mut end = 0;
        while end < count {
            let Some(length) = numbers.word().filter(|&length| length > 0) else {
                break;
            };
            let Some(look) = RunLook::read(&mut numbers) else {
                break;
            };
            end += length as usize;
            runs.push(Run { end, look });
        }
        (paragraphs, runs)
    }

    pub(super) fn write(
        &self,
        styles: &Styles,
        fonts: &Fonts,
        numbered: &[Count],
        links: &[(Range<usize>, String)],
        page: &mut Writer,
    ) {
        let (paragraphs, runs) = self.looks();
        let ruler = Ruler::read(self.ruler);
        let mut cuts: Vec<usize> = runs.iter().map(|run| run.end).collect();
        cuts.extend(links.iter().flat_map(|(range, _)| [range.start, range.end]));
        cuts.sort_unstable();
        cuts.dedup();
        let run_at = |place: usize| {
            let run = runs.get(runs.partition_point(|run| run.end <= place));
            run.map(|run| run.look).unwrap_or_default()
        };
        let mut start = 0;
        for letters in self.letters.split(|&letter| letter == PARAGRAPH_END) {
            let range = start..start + letters.len();
            start = range.end + 1;
            let own = paragraphs.partition_point(|paragraph| paragraph.end <= range.start);
            let own = paragraphs.get(own);
            let level = own.map_or(0, |paragraph| paragraph.level);
            let (inherited, letters_of_the_level) = styles.level(self.kind, level);
            let look = own.map(|paragraph| paragraph.look).unwrap_or_default();
            let look = look.over(ruler.at(level)).over(inherited);
            let count = numbered.get(run_at(range.start).numbering);
            page.open("a:p", &[]);
            write_paragraph(level, look, letters_of_the_level, count, fonts, page);
            let first = cuts.partition_point(|&cut| cut <= range.start);
            let inner = cuts[first..].iter().copied();
            let inner = inner.take_while(|&cut| cut < range.end);
            let mut from = range.start;
            for to in inner.chain([range.end]) {
                if from == to {
                    continue;
                }
                let link = links.partition_point(|(range, _)| range.start <= from);
                let link = link.checked_sub(1).map(|at| &links[at]);
                let link = link.filter(|(range, _)| range.contains(&from));
                let words = &self.letters[from..to];
                let look = run_at(from);
                write_run(words, look, link.map(|(_, id)| id), fonts, page);
                from = to;
            }
            page.close();
        }
    }
}

/// The margins of a box, for the program kept them apart from its paragraphs until 2007.
struct Ruler([ParagraphLook; LEVELS]);

impl Ruler {
    fn read(data: &[u8]) -> Self {
        let mut levels = [ParagraphLook::default(); LEVELS];
        let mut numbers = Numbers(data);
        let _ = Self::go_through(&mut numbers, &mut levels);
        Self(levels)
    }

    fn go_through(numbers: &mut Numbers<'_>, levels: &mut [ParagraphLook]) -> Option<()> {
        let mask = numbers.word()?;
        let has = |bit: usize| mask >> bit & 1 != 0;
        numbers.skip(2 * (usize::from(has(0)) + usize::from(has(1))))?;
        if has(2) {
            let stops = usize::from(numbers.half()?);
            numbers.skip(4 * stops)?;
        }
        for (at, level) in levels.iter_mut().enumerate() {
            if has(3 + at) {
                level.left = numbers.half().map(u16::cast_signed);
            }
            if has(8 + at) {
                level.first = numbers.half().map(u16::cast_signed);
            }
        }
        Some(())
    }

    fn at(&self, level: usize) -> ParagraphLook {
        self.0[level.min(LEVELS - 1)]
    }
}

fn write_paragraph(
    level: usize,
    look: ParagraphLook,
    letters: RunLook,
    count: Option<&Count>,
    fonts: &Fonts,
    page: &mut Writer,
) {
    let left = f64::from(look.left.unwrap_or_default());
    let indent = f64::from(look.first.unwrap_or_default()) - left;
    page.open(
        "a:pPr",
        &[
            ("lvl", &level),
            ("marL", &((left * EMU_OF_A_UNIT) as i32)),
            ("indent", &((indent * EMU_OF_A_UNIT) as i32)),
        ],
    );
    let counted = count.and_then(|count| count.0);
    if look.has_bullet != Some(true) {
        page.leaf("a:buNone", &[]);
    } else if let Some((scheme, start)) = counted {
        page.leaf(
            "a:buAutoNum",
            &[("type", &name_of(scheme)), ("startAt", &start)],
        );
    } else {
        let font = look.font.filter(|_| look.has_own_font != Some(false));
        if let Some(font) = fonts.name(font) {
            page.leaf("a:buFont", &[("typeface", font)]);
        }
        let sign = look.sign.and_then(|sign| char::from_u32(sign.into()));
        page.leaf("a:buChar", &[("char", &sign.unwrap_or('•'))]);
    }
    let is_bold = u8::from(letters.is_bold == Some(true));
    let size = u32::from(letters.size.unwrap_or(18)) * 100;
    page.open("a:defRPr", &[("b", &is_bold), ("sz", &size)]);
    if let Some(font) = fonts.name(letters.font) {
        page.leaf("a:latin", &[("typeface", font)]);
    }
    page.close();
    page.close();
}

fn write_run(
    letters: &[u16],
    look: RunLook,
    link: Option<&String>,
    fonts: &Fonts,
    page: &mut Writer,
) {
    let is_kept = |ch: &char| !ch.is_control() || matches!(ch, '\t' | '\u{b}');
    let words: String = char::decode_utf16(letters.iter().copied())
        .map(|ch| ch.unwrap_or(char::REPLACEMENT_CHARACTER))
        .filter(is_kept)
        .collect();
    page.open("a:r", &[]);
    let mut settings: Vec<(&str, &dyn std::fmt::Display)> = Vec::new();
    let is_bold = look.is_bold.map(u8::from);
    if let Some(is_bold) = &is_bold {
        settings.push(("b", is_bold));
    }
    let is_italic = u8::from(look.is_italic == Some(true));
    settings.push(("i", &is_italic));
    let size = look.size.map(|size| u32::from(size) * 100);
    if let Some(size) = &size {
        settings.push(("sz", size));
    }
    if let Some(raised) = &look.raised {
        settings.push(("baseline", raised));
    }
    page.open("a:rPr", &settings);
    if let Some(font) = fonts.name(look.font) {
        page.leaf("a:latin", &[("typeface", font)]);
    }
    if let Some(font) = fonts.name(look.signs) {
        page.leaf("a:sym", &[("typeface", font)]);
    }
    if let Some(link) = link {
        page.leaf("a:hlinkClick", &[("r:id", link)]);
    }
    page.close();
    page.open("a:t", &[]);
    page.text(&words);
    page.close();
    page.close();
}
