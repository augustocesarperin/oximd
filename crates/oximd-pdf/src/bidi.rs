pub(crate) fn reads_right_to_left(text: &str) -> bool {
    let (rtl, ltr) =
        text.chars()
            .filter(|ch| ch.is_alphabetic())
            .fold((0usize, 0usize), |(rtl, ltr), ch| {
                if is_right_to_left(ch) {
                    (rtl + 1, ltr)
                } else {
                    (rtl, ltr + 1)
                }
            });
    rtl > ltr
}

pub(crate) fn in_reading_order<T: Copy>(visual: &[(char, T)]) -> Vec<(char, T)> {
    let mut runs: Vec<(bool, &[(char, T)])> = Vec::new();
    let mut start = 0;
    while start < visual.len() {
        let left_to_right = keeps_left_to_right(visual[start].0);
        let end = if left_to_right {
            left_to_right_run_end(visual, start)
        } else {
            visual[start..]
                .iter()
                .position(|&(ch, _)| keeps_left_to_right(ch))
                .map_or(visual.len(), |offset| start + offset)
        };
        runs.push((left_to_right, &visual[start..end]));
        start = end;
    }
    let mut logical = Vec::with_capacity(visual.len());
    for (left_to_right, run) in runs.into_iter().rev() {
        if left_to_right {
            logical.extend_from_slice(run);
        } else {
            logical.extend(run.iter().rev().copied());
        }
    }
    logical
}

fn left_to_right_run_end<T>(chars: &[(char, T)], start: usize) -> usize {
    let mut end = start + 1;
    for (offset, &(ch, _)) in chars[start..].iter().enumerate() {
        if is_right_to_left(ch) {
            break;
        }
        if keeps_left_to_right(ch) {
            end = start + offset + 1;
        }
    }
    end
}

fn keeps_left_to_right(ch: char) -> bool {
    ch.is_numeric() || (ch.is_alphabetic() && !is_right_to_left(ch))
}

fn is_right_to_left(ch: char) -> bool {
    !ch.is_numeric() && matches!(u32::from(ch), 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visual_to_logical(visual: &str) -> String {
        let marked: Vec<(char, ())> = visual.chars().map(|ch| (ch, ())).collect();
        in_reading_order(&marked)
            .into_iter()
            .map(|(ch, ())| ch)
            .collect()
    }

    #[test]
    fn arabic_drawn_left_to_right_reads_right_to_left() {
        assert_eq!(visual_to_logical("ةماعلا ةيعمجلا نإ"), "إن الجمعية العامة");
        assert_eq!(visual_to_logical("םולש"), "שלום");
    }

    #[test]
    fn numbers_and_latin_text_keep_their_order() {
        assert_eq!(visual_to_logical(":2015 ماع"), "عام 2015:");
        assert_eq!(visual_to_logical("٢٠١٥ ماع"), "عام ٢٠١٥");
        assert_eq!(visual_to_logical(")A/70/L.1( ةنجل"), "لجنة (A/70/L.1)");
        assert_eq!(visual_to_logical("New York ىف"), "فى New York");
        assert_eq!(visual_to_logical("10,000 ىلإ"), "إلى 10,000");
    }

    #[test]
    fn only_lines_mostly_in_a_right_to_left_script_are_reordered() {
        assert!(reads_right_to_left("ةماعلا ةيعمجلا نإ"));
        assert!(reads_right_to_left(":2015 ماع"));
        assert!(!reads_right_to_left("The word ماع means year"));
        assert!(!reads_right_to_left("2015"));
        assert!(!reads_right_to_left(""));
    }
}
