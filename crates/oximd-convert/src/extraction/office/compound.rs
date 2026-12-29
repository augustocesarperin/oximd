pub(super) const SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const SECTORS_IN_THE_HEADER: usize = 109;
const LAST_SECTOR: u32 = 0xFFFF_FFF9;
const ENTRY: usize = 128;

pub(super) fn stream(file: &[u8], name: &str) -> Option<Vec<u8>> {
    if !file.starts_with(&SIGNATURE) {
        return None;
    }
    let side = |at: usize| 1_usize.checked_shl(u32::from(half(file, at)?));
    let size = side(30).filter(|size| (512..=4096).contains(size))?;
    let small = side(32).filter(|small| (16..=size).contains(small))?;
    let sectors = file.get(size..)?;
    let mut next = Vec::new();
    for at in 0..SECTORS_IN_THE_HEADER {
        let sector = word(file, 76 + 4 * at)?;
        if sector > LAST_SECTOR {
            break;
        }
        let start = (sector as usize).checked_mul(size)?;
        next.extend(words(sectors.get(start..start.checked_add(size)?)?));
    }
    let large = Chains {
        sectors,
        size,
        next,
    };
    let entries = large.read(word(file, 48)?);
    let written: Vec<u8> = name
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let entry = entries
        .as_chunks::<ENTRY>()
        .0
        .iter()
        .find(|entry| entry.starts_with(&written))?;
    let (first, length) = (word(entry, 116)?, word(entry, 120)?);
    let mut bytes = if length < word(file, 56)? {
        let inner = large.read(word(&entries, 116)?);
        let small = Chains {
            sectors: &inner,
            size: small,
            next: words(&large.read(word(file, 60)?)).collect(),
        };
        small.read(first)
    } else {
        large.read(first)
    };
    bytes.truncate(length as usize);
    Some(bytes)
}

struct Chains<'a> {
    sectors: &'a [u8],
    size: usize,
    next: Vec<u32>,
}

impl Chains<'_> {
    fn read(&self, first: u32) -> Vec<u8> {
        let mut out = Vec::new();
        let mut at = first as usize;
        for _ in 0..self.next.len() {
            let sector = self.sectors.get(at.saturating_mul(self.size)..);
            let (Some(sector), Some(&next)) = (sector, self.next.get(at)) else {
                break;
            };
            out.extend_from_slice(&sector[..sector.len().min(self.size)]);
            at = next as usize;
        }
        out
    }
}

fn half(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn words(bytes: &[u8]) -> impl Iterator<Item = u32> {
    let (words, _) = bytes.as_chunks();
    words.iter().map(|word| u32::from_le_bytes(*word))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const END: u32 = 0xFFFF_FFFE;
    const TABLE: u32 = 0xFFFF_FFFD;

    pub(in crate::extraction::office) fn with_stream(name: &str, content: &[u8]) -> Vec<u8> {
        let count = content.len().div_ceil(512).max(1) as u32;
        let mut file = vec![0; 512];
        file[..8].copy_from_slice(&SIGNATURE);
        file[30..32].copy_from_slice(&9_u16.to_le_bytes());
        file[32..34].copy_from_slice(&6_u16.to_le_bytes());
        for (at, value) in [(48, 1), (56, 4096), (60, 2), (76, 0), (80, u32::MAX)] {
            file[at..at + 4].copy_from_slice(&u32::to_le_bytes(value));
        }
        let mut sector = |values: Vec<u32>| {
            let start = file.len();
            file.extend(values.into_iter().flat_map(u32::to_le_bytes));
            file.resize(start + 512, 0xFF);
        };
        let chained = |first: u32, count: u32| (1..count).map(move |at| first + at).chain([END]);
        sector(
            [TABLE, END, END]
                .into_iter()
                .chain(chained(3, count))
                .collect(),
        );
        let directory = |name: &str, first: u32, length: usize| {
            let mut entry: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            entry.resize(116, 0);
            entry.extend(first.to_le_bytes());
            entry.extend((length as u32).to_le_bytes());
            entry.resize(ENTRY, 0);
            entry
        };
        file.extend(directory("Root Entry", 3, count as usize * 512));
        file.extend(directory(name, 0, content.len()));
        file.resize(512 * 3, 0);
        let small = content.len().div_ceil(64).max(1) as u32;
        file.extend(chained(0, small).flat_map(u32::to_le_bytes));
        file.resize(512 * 4, 0xFF);
        file.extend(content);
        file.resize(512 * (4 + count as usize), 0);
        file
    }

    #[test]
    fn a_stream_is_put_together_from_its_sectors() {
        let content: Vec<u8> = (0..=255).cycle().take(1300).collect();
        let file = with_stream("Equation Native", &content);
        assert_eq!(stream(&file, "Equation Native"), Some(content));
        assert_eq!(stream(&file, "Equation"), None);
    }

    #[test]
    fn a_damaged_file_is_no_reason_to_stop() {
        let file = with_stream("Equation Native", &[7; 200]);
        for length in 0..file.len() {
            let _ = stream(&file[..length], "Equation Native");
        }
        for at in 0..file.len() {
            let mut damaged = file.clone();
            damaged[at] ^= 0xFF;
            let _ = stream(&damaged, "Equation Native");
        }
        let mut endless = file;
        endless[512 + 4..512 + 8].copy_from_slice(&1_u32.to_le_bytes());
        assert!(stream(&endless, "Equation Native").is_some());
    }
}
