use std::collections::HashMap;
use std::io::Read;

use flate2::read::ZlibDecoder;

use super::bytes::{half, halves, word};

const STORE: u16 = 0xF001;
const GROUP: u16 = 0xF003;
const SHAPE: u16 = 0xF004;
const STORED: u16 = 0xF007;
const SETTINGS: [u16; 3] = [0xF00B, 0xF121, 0xF122];
const MOST_UNPACKED: u64 = 64 << 20;

pub(super) const PICTURE: u16 = 0x0104;
pub(super) const DESCRIPTION: u16 = 0x0381;
const VISIBILITY: u16 = 0x03BF;
const IS_HIDDEN: u32 = 0x2;

/// A record of a presentation, or of a drawing in any program of Office, before 2007.
#[derive(Clone, Copy)]
pub(super) struct Record<'b> {
    pub(super) kind: u16,
    pub(super) instance: u16,
    pub(super) data: &'b [u8],
    holds_records: bool,
}

pub(super) struct Records<'b>(pub(super) &'b [u8]);

impl<'b> Iterator for Records<'b> {
    type Item = Record<'b>;

    fn next(&mut self) -> Option<Record<'b>> {
        let (head, kind) = (half(self.0, 0)?, half(self.0, 2)?);
        let length = word(self.0, 4)? as usize;
        let data = &self.0[8..];
        let (data, rest) = data.split_at(length.min(data.len()));
        self.0 = rest;
        Some(Record {
            kind,
            instance: head >> 4,
            data,
            holds_records: head & 0xF == 0xF,
        })
    }
}

impl<'b> Record<'b> {
    pub(super) fn children(self) -> Records<'b> {
        Records(if self.holds_records { self.data } else { &[] })
    }

    pub(super) fn child(self, kind: u16) -> Option<Record<'b>> {
        self.children().find(|record| record.kind == kind)
    }

    pub(super) fn shapes(self) -> Vec<Record<'b>> {
        let mut shapes = Vec::new();
        let mut pending = vec![self];
        while let Some(record) = pending.pop() {
            match record.kind {
                SHAPE => shapes.push(record),
                GROUP => {
                    let first = pending.len();
                    pending.extend(record.children());
                    pending[first..].reverse();
                }
                _ => {}
            }
        }
        shapes
    }
}

pub(super) fn on_the_page<'b>(drawing: Record<'b>) -> Records<'b> {
    drawing.child(GROUP).map_or(Records(&[]), Record::children)
}

#[derive(Default)]
pub(super) struct Settings<'b> {
    values: HashMap<u16, u32>,
    long: HashMap<u16, &'b [u8]>,
}

impl<'b> Settings<'b> {
    pub(super) fn of(shape: Record<'b>) -> Self {
        let mut settings = Self::default();
        for table in shape
            .children()
            .filter(|record| SETTINGS.contains(&record.kind))
        {
            let count = usize::from(table.instance);
            let mut long = table.data.get(6 * count..).unwrap_or_default();
            for at in 0..count {
                let (Some(name), Some(value)) =
                    (half(table.data, 6 * at), word(table.data, 6 * at + 2))
                else {
                    break;
                };
                let (name, is_long) = (name & 0x3FFF, name & 0x8000 != 0);
                if is_long {
                    let (own, rest) = long.split_at(long.len().min(value as usize));
                    settings.long.insert(name, own);
                    long = rest;
                }
                settings.values.insert(name, value);
            }
        }
        settings
    }

    pub(super) fn value(&self, name: u16) -> Option<u32> {
        self.values.get(&name).copied()
    }

    pub(super) fn text(&self, name: u16) -> String {
        let units: Vec<u16> = halves(self.long.get(&name).copied().unwrap_or_default())
            .take_while(|&unit| unit != 0)
            .collect();
        String::from_utf16_lossy(&units)
    }

    pub(super) fn is_hidden(&self) -> bool {
        self.is_on(VISIBILITY, IS_HIDDEN)
    }

    /// The upper half of such a value tells which bits of its lower half are set at all.
    fn is_on(&self, name: u16, bit: u32) -> bool {
        self.value(name)
            .is_some_and(|value| value & bit != 0 && value & bit << 16 != 0)
    }
}

/// The pictures of a file. A shape names one by its place in this list, counted from one.
pub(super) struct Store<'b> {
    pictures: Vec<Record<'b>>,
}

impl<'b> Store<'b> {
    pub(super) fn of(group: Record<'b>) -> Self {
        let stored = group.child(STORE).map(Record::children);
        Self {
            pictures: stored.into_iter().flatten().collect(),
        }
    }

    pub(super) fn picture(&self, number: u32, elsewhere: &'b [u8]) -> Option<Record<'b>> {
        let stored = self.pictures.get((number as usize).checked_sub(1)?)?;
        stored_picture(*stored, elsewhere)
    }
}

/// A picture stands in its list itself or in another stream, at the place the list tells.
pub(super) fn stored_picture<'b>(stored: Record<'b>, elsewhere: &'b [u8]) -> Option<Record<'b>> {
    const HEAD: usize = 36;
    const PLACE: usize = 28;
    const NAME: usize = 33;
    let picture = if stored.kind == STORED {
        let name = usize::from(*stored.data.get(NAME)?);
        let here = stored.data.get(HEAD + name..).unwrap_or_default();
        let there = || elsewhere.get(word(stored.data, PLACE)? as usize..);
        Records(here).next().or_else(|| Records(there()?).next())?
    } else {
        stored
    };
    ending(picture).map(|_| picture)
}

pub(super) fn ending(picture: Record<'_>) -> Option<&'static str> {
    match picture.kind {
        0xF01A => Some("emf"),
        0xF01B => Some("wmf"),
        0xF01D | 0xF02A => Some("jpg"),
        0xF01E => Some("png"),
        0xF01F => Some("bmp"),
        0xF029 => Some("tiff"),
        _ => None,
    }
}

pub(super) fn picture_file(picture: Record<'_>) -> Option<Vec<u8>> {
    let ids = 16 * (1 + usize::from(picture.instance & 1));
    let data = picture.data.get(ids..)?;
    Some(match ending(picture)? {
        "emf" => drawn_picture(data)?,
        "wmf" => [placeable_head(data)?, drawn_picture(data)?].concat(),
        "bmp" => [bitmap_head(data.get(1..)?)?.as_slice(), &data[1..]].concat(),
        _ => data.get(1..)?.to_vec(),
    })
}

const DRAWN_HEAD: usize = 34;

fn drawn_picture(data: &[u8]) -> Option<Vec<u8>> {
    const IS_PLAIN: u8 = 0xFE;
    let content = data.get(DRAWN_HEAD..)?;
    if data[32] == IS_PLAIN {
        return Some(content.to_vec());
    }
    let mut bytes = Vec::new();
    let mut packed = ZlibDecoder::new(content).take(MOST_UNPACKED);
    packed.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// Programs know the size of a WMF picture only from this head, which Office leaves out.
fn placeable_head(data: &[u8]) -> Option<Vec<u8>> {
    const EMU_OF_AN_INCH: f64 = 914_400.0;
    const USUAL_UNITS: f64 = 1440.0;
    let number = |at: usize| Some(f64::from(word(data, at)? as i32));
    let sides = [number(4)?, number(8)?, number(12)?, number(16)?];
    let inches = number(20)? / EMU_OF_AN_INCH;
    let units =
        Some((sides[2] - sides[0]) / inches).filter(|units| (1.0..=65_535.0).contains(units));
    let mut head = vec![0xD7, 0xCD, 0xC6, 0x9A, 0, 0];
    head.extend(sides.iter().flat_map(|&side| (side as i16).to_le_bytes()));
    head.extend((units.unwrap_or(USUAL_UNITS) as u16).to_le_bytes());
    head.extend([0; 4]);
    let sum = halves(&head).fold(0, |sum, half| sum ^ half);
    head.extend(sum.to_le_bytes());
    Some(head)
}

fn bitmap_head(bitmap: &[u8]) -> Option<Vec<u8>> {
    const HEAD: u32 = 14;
    let (own, bits) = (word(bitmap, 0)?, half(bitmap, 14)?);
    let colors = match (word(bitmap, 32).filter(|_| own >= 40), bits) {
        (Some(colors @ 1..=256), _) => colors,
        (_, 1..=8) => 1 << bits,
        _ => 0,
    };
    let has_masks = own == 40 && word(bitmap, 16)? == 3;
    let start = HEAD + own.min(1 << 16) + 4 * colors + if has_masks { 12 } else { 0 };
    let mut head = b"BM".to_vec();
    head.extend((HEAD + bitmap.len() as u32).to_le_bytes());
    head.extend([0; 4]);
    head.extend(start.to_le_bytes());
    Some(head)
}

#[cfg(test)]
pub(super) mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::ZlibEncoder;

    use super::*;

    pub(in crate::extraction::office) fn record(kind: u16, instance: u16, data: &[u8]) -> Vec<u8> {
        written(instance << 4, kind, data)
    }

    pub(in crate::extraction::office) fn holder(
        kind: u16,
        instance: u16,
        inner: &[Vec<u8>],
    ) -> Vec<u8> {
        written(instance << 4 | 0xF, kind, &inner.concat())
    }

    fn written(head: u16, kind: u16, data: &[u8]) -> Vec<u8> {
        let length = data.len() as u32;
        [
            &head.to_le_bytes(),
            &kind.to_le_bytes(),
            &length.to_le_bytes()[..],
            data,
        ]
        .concat()
    }

    pub(in crate::extraction::office) fn settings(
        values: &[(u16, u32)],
        texts: &[(u16, &str)],
    ) -> Vec<u8> {
        let mut data: Vec<u8> = Vec::new();
        let mut long: Vec<u8> = Vec::new();
        for (name, value) in values {
            data.extend(name.to_le_bytes());
            data.extend(value.to_le_bytes());
        }
        for (name, text) in texts {
            let text: Vec<u8> = text
                .encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect();
            data.extend((name | 0x8000).to_le_bytes());
            data.extend((text.len() as u32).to_le_bytes());
            long.extend(text);
        }
        data.extend(long);
        record(SETTINGS[0], (values.len() + texts.len()) as u16, &data)
    }

    fn shape(name: u32) -> Vec<u8> {
        holder(SHAPE, 0, &[settings(&[(1, name)], &[])])
    }

    #[test]
    fn the_shapes_of_a_group_come_in_their_order() {
        let group = holder(
            GROUP,
            0,
            &[shape(1), holder(GROUP, 0, &[shape(2), shape(3)]), shape(4)],
        );
        let page = holder(0xF002, 0, &[record(0xF008, 0, &[0; 8]), group]);
        let page = Records(&page).next().unwrap();
        let names = |record: Record<'_>| -> Vec<u32> {
            let shapes = record.shapes().into_iter();
            shapes
                .filter_map(|shape| Settings::of(shape).value(1))
                .collect()
        };
        let found: Vec<Vec<u32>> = on_the_page(page).map(names).collect();
        assert_eq!(found, [vec![1], vec![2, 3], vec![4]]);
    }

    #[test]
    fn settings_are_numbers_texts_and_bits_with_a_second_bit_that_turns_them_on() {
        let shape = |bits: u32| {
            holder(
                SHAPE,
                0,
                &[settings(
                    &[(VISIBILITY, bits), (PICTURE, 7)],
                    &[(0x0380, "S1"), (DESCRIPTION, "A map")],
                )],
            )
        };
        let bytes = shape(0x2_0002);
        let settings = Settings::of(Records(&bytes).next().unwrap());
        assert!(settings.is_hidden());
        assert_eq!(settings.value(PICTURE), Some(7));
        assert_eq!(settings.text(DESCRIPTION), "A map");
        assert_eq!(settings.text(0x0382), "");
        let bytes = shape(2);
        assert!(!Settings::of(Records(&bytes).next().unwrap()).is_hidden());
    }

    #[test]
    fn a_picture_is_found_in_the_list_or_elsewhere_and_written_as_a_file() {
        let photo = record(0xF01E, 0x6E0, &[&[0; 16][..], &[0xFF], b"photo"].concat());
        let mut packed = ZlibEncoder::new(Vec::new(), Compression::fast());
        packed.write_all(b"drawing").unwrap();
        let drawing = [&[0; 32][..], &[0; 34], &packed.finish().unwrap()].concat();
        let elsewhere = [&[9; 5], record(0xF01A, 0x3D5, &drawing).as_slice()].concat();
        let stored = |place: u32, picture: &[u8]| {
            let mut head = [0; 36];
            head[28..32].copy_from_slice(&place.to_le_bytes());
            head[33] = 2;
            record(STORED, 0, &[&head[..], b"nm", picture].concat())
        };
        let store = holder(
            0xF000,
            0,
            &[holder(STORE, 2, &[stored(0, &photo), stored(5, &[])])],
        );
        let store = Store::of(Records(&store).next().unwrap());
        let file = |number| {
            let picture = store.picture(number, &elsewhere)?;
            Some((ending(picture)?, picture_file(picture)?))
        };
        assert_eq!(file(1), Some(("png", b"photo".to_vec())));
        assert_eq!(file(2), Some(("emf", b"drawing".to_vec())));
        assert_eq!(file(3), None);
        assert_eq!(file(0), None);
    }
}
