/// Cells from a corner to the other, counted from one; whole rows and columns have no end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Area {
    pub(super) top: u32,
    pub(super) left: u32,
    pub(super) bottom: u32,
    pub(super) right: u32,
}

impl Area {
    pub(super) fn parse(reference: &str) -> Option<Self> {
        let (first, last) = reference.split_once(':').unwrap_or((reference, reference));
        let (first, last) = (corner(first)?, corner(last)?);
        let area = Self {
            top: first.0.unwrap_or(1),
            left: first.1.unwrap_or(1),
            bottom: last.0.unwrap_or(u32::MAX),
            right: last.1.unwrap_or(u32::MAX),
        };
        (area.top <= area.bottom && area.left <= area.right).then_some(area)
    }

    pub(super) fn list(references: &str) -> impl Iterator<Item = Self> + '_ {
        references.split_ascii_whitespace().filter_map(Self::parse)
    }

    pub(super) fn holds(&self, row: u32, column: u32) -> bool {
        self.holds_row(row) && (self.left..=self.right).contains(&column)
    }

    pub(super) fn holds_row(&self, row: u32) -> bool {
        (self.top..=self.bottom).contains(&row)
    }
}

pub(super) fn corner(reference: &str) -> Option<(Option<u32>, Option<u32>)> {
    let mut row: Option<u32> = None;
    let mut column: Option<u32> = None;
    for sign in reference.trim().bytes() {
        match sign {
            b'$' => {}
            b'A'..=b'Z' | b'a'..=b'z' if row.is_none() => {
                let letter = u32::from(sign.to_ascii_uppercase() - b'A') + 1;
                column = Some(column.unwrap_or(0).checked_mul(26)?.checked_add(letter)?);
            }
            b'0'..=b'9' => {
                let digit = u32::from(sign - b'0');
                row = Some(row.unwrap_or(0).checked_mul(10)?.checked_add(digit)?);
            }
            _ => return None,
        }
    }
    (row.is_some() || column.is_some()).then_some((row, column))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_names_a_cell_a_block_or_whole_rows_and_columns() {
        let area = |top, left, bottom, right| {
            Some(Area {
                top,
                left,
                bottom,
                right,
            })
        };
        assert_eq!(Area::parse("B7"), area(7, 2, 7, 2));
        assert_eq!(Area::parse("$A$1:AB12"), area(1, 1, 12, 28));
        assert_eq!(Area::parse("C:D"), area(1, 3, u32::MAX, 4));
        assert_eq!(Area::parse("2:3"), area(2, 1, 3, u32::MAX));
        for wrong in ["", "A1:", "Sheet!A1", "7B", "B9:A1", "ZZZZZZZZZZZZ1"] {
            assert_eq!(Area::parse(wrong), None, "{wrong}");
        }
        assert_eq!(Area::list("A1 B2:C3 ?").count(), 2);
        assert!(Area::parse("B2:C3").unwrap().holds(3, 2));
    }
}
