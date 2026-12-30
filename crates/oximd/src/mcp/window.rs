const STRIDE: usize = 2048;

pub(super) struct WindowedText {
    text: String,
    chars: usize,
    checkpoints: Vec<usize>,
}

impl WindowedText {
    pub(super) fn new(text: String) -> Self {
        let mut checkpoints = Vec::new();
        let mut chars = text.len();
        if !text.is_ascii() {
            chars = 0;
            for (byte, _) in text.char_indices() {
                if chars.is_multiple_of(STRIDE) {
                    checkpoints.push(byte);
                }
                chars += 1;
            }
        }
        Self {
            text,
            chars,
            checkpoints,
        }
    }

    fn byte_at(&self, offset: usize) -> usize {
        if offset >= self.chars {
            return self.text.len();
        }
        if self.checkpoints.is_empty() {
            return offset;
        }
        let base = self.checkpoints[offset / STRIDE];
        let mut rest = self.text[base..].char_indices();
        rest.nth(offset % STRIDE)
            .map_or(self.text.len(), |(byte, _)| base + byte)
    }

    pub(super) fn window(&self, start: usize, max_chars: usize) -> String {
        let total = self.chars;
        let from = self.byte_at(start);
        let mut end = start.saturating_add(max_chars);
        if end >= total {
            return self.text[from..].to_owned();
        }
        let mut slice = &self.text[from..self.byte_at(end)];
        if let Some((paragraphs, _)) = slice.rsplit_once("\n\n") {
            let length = paragraphs.chars().count();
            if length >= max_chars.div_ceil(2) {
                slice = paragraphs;
                end = start + length;
            }
        }
        format!(
            "{slice}\n\n[oximd: characters {start} to {end} of {total}; call read_document with offset={end} for the rest]"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_address_characters_across_checkpoints() {
        for sample in ["abc", "é漢a🦀"] {
            let original = sample.repeat(STRIDE);
            let indexed = WindowedText::new(original.clone());
            for start in [0, STRIDE - 1, STRIDE, STRIDE + 1, 2 * STRIDE] {
                let expected = original.chars().skip(start).take(29).collect::<String>();
                let page = indexed.window(start, 29);
                assert!(page.starts_with(&expected));
                assert!(page.ends_with(&format!("offset={} for the rest]", start + 29)));
            }
            assert_eq!(indexed.window(usize::MAX, 29), "");
            assert_eq!(
                indexed.window(indexed.chars - 1, 29),
                original.chars().last().unwrap().to_string()
            );
        }
    }
}
