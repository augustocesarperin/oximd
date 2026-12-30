use image::RgbImage;

const MIN_LENGTH_SHARE: f32 = 0.02;
const MAX_THICKNESS_SHARE: f32 = 0.002;
const INK_CONTRAST: u16 = 60;

pub type Rule = (f32, f32, f32, f32);

pub(crate) struct Stroke {
    pub(crate) first: usize,
    pub(crate) last: usize,
    lane: usize,
    pub(crate) start: (usize, f32),
    pub(crate) end: (usize, f32),
    ink: usize,
}

impl Stroke {
    pub(crate) fn thickness(&self) -> f32 {
        self.ink as f32 / (self.last - self.first + 1) as f32
    }
}

pub(crate) struct Limits {
    pub(crate) min_length: usize,
    pub(crate) max_thickness: usize,
    pub(crate) max_break: usize,
    pub(crate) max_crossing: usize,
    pub(crate) contrast: u16,
    pub(crate) parts_close_lines: bool,
}

pub fn find_rules(image: &RgbImage) -> Vec<Rule> {
    let (width, height) = (image.width() as usize, image.height() as usize);
    let light: Vec<u8> = image
        .pixels()
        .map(|pixel| {
            ((u16::from(pixel[0]) + u16::from(pixel[1]) * 2 + u16::from(pixel[2])) / 4) as u8
        })
        .collect();
    let side = width.max(height) as f32;
    let max_thickness = (side * MAX_THICKNESS_SHARE).max(2.0).ceil() as usize;
    let limits = Limits {
        min_length: (side * MIN_LENGTH_SHARE).ceil() as usize,
        max_thickness,
        max_break: max_thickness * 3,
        max_crossing: 0,
        contrast: INK_CONTRAST,
        parts_close_lines: false,
    };
    let across = strokes(height, width, &limits, |lane, at| light[lane * width + at]);
    let down = strokes(width, height, &limits, |lane, at| light[at * width + lane]);
    let middle = |(at, lane): (usize, f32)| (at as f32 + 0.5, lane + 0.5);
    let across = across.into_iter().map(|stroke| {
        let ((x0, y0), (x1, y1)) = (middle(stroke.start), middle(stroke.end));
        (x0, y0, x1, y1)
    });
    let down = down.into_iter().map(|stroke| {
        let ((y0, x0), (y1, x1)) = (middle(stroke.start), middle(stroke.end));
        (x0, y0, x1, y1)
    });
    across.chain(down).collect()
}

pub(crate) fn strokes(
    lanes: usize,
    length: usize,
    limits: &Limits,
    light_at: impl Fn(usize, usize) -> u8,
) -> Vec<Stroke> {
    let &Limits {
        min_length,
        max_thickness,
        max_break,
        max_crossing,
        contrast,
        parts_close_lines,
    } = limits;
    let dark = |lane: usize, at: usize| {
        let light = u16::from(light_at(lane, at)) + contrast;
        let is_light = |lane: Option<usize>| {
            let beside = lane.filter(|&lane| lane < lanes);
            light <= beside.map_or(255, |lane| u16::from(light_at(lane, at)))
        };
        let reach = max_thickness + 1;
        if !parts_close_lines {
            return is_light(lane.checked_sub(reach)) && is_light(Some(lane + reach));
        }
        let above = (1..reach).find(|&step| is_light(lane.checked_sub(step)));
        let below = (1..reach).find(|&step| is_light(Some(lane + step)));
        above
            .zip(below)
            .is_some_and(|(above, below)| above + below <= reach)
    };
    let is_as_dark = |lane: usize, line: usize, at: usize| {
        u16::from(light_at(lane, at)) <= u16::from(light_at(lane, line)) + contrast / 2
    };
    let mut done = Vec::new();
    let mut open: Vec<Stroke> = Vec::new();
    for lane in 0..lanes {
        let mut at = 0;
        while at < length {
            if !dark(lane, at) {
                at += 1;
                continue;
            }
            let first = at;
            let mut last = at;
            let mut crossed = 0;
            while at < length && at - last <= max_break + crossed {
                if dark(lane, at) {
                    last = at;
                    crossed = 0;
                } else if crossed < max_crossing && is_as_dark(lane, last, at) {
                    crossed += 1;
                }
                at += 1;
            }
            if last - first + 1 < min_length {
                continue;
            }
            let touching = open
                .iter_mut()
                .find(|stroke| stroke.first <= last + 1 && first <= stroke.last + 1);
            match touching {
                Some(stroke) => {
                    if first < stroke.first {
                        stroke.start = (first, lane as f32);
                        stroke.first = first;
                    }
                    if last > stroke.last {
                        stroke.end = (last, lane as f32);
                        stroke.last = last;
                    }
                    stroke.lane = lane;
                    let width = last - first + 1;
                    let grey_seam_of_a_double_rule = lane > 0
                        && lane + 1 < lanes
                        && (first..=last)
                            .filter(|&x| {
                                let adjacent = light_at(lane - 1, x).max(light_at(lane + 1, x));
                                u16::from(light_at(lane, x)) >= u16::from(adjacent) + contrast
                            })
                            .count()
                            > width / 2;
                    if !grey_seam_of_a_double_rule {
                        stroke.ink += width;
                    }
                }
                None => open.push(Stroke {
                    first,
                    last,
                    lane,
                    start: (first, lane as f32),
                    end: (last, lane as f32),
                    ink: last - first + 1,
                }),
            }
        }
        let (kept, closed): (Vec<Stroke>, Vec<Stroke>) =
            open.into_iter().partition(|stroke| stroke.lane == lane);
        open = kept;
        done.extend(closed);
    }
    done.extend(open);
    done.retain(|stroke| stroke.ink <= (stroke.last - stroke.first + 1) * max_thickness);
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn sheet(ink: impl Fn(u32, u32) -> bool) -> RgbImage {
        RgbImage::from_fn(
            1000,
            1000,
            |x, y| Rgb([if ink(x, y) { 20 } else { 240 }; 3]),
        )
    }

    #[test]
    fn a_boxed_table_gives_its_lines_across_and_down() {
        let rules = find_rules(&sheet(|x, y| {
            let across = [200, 300].contains(&y) && (100..700).contains(&x);
            let down = [100, 400, 699].contains(&x) && (200..=300).contains(&y);
            across || down
        }));

        let across: Vec<f32> = rules.iter().filter(|r| r.1 == r.3).map(|r| r.1).collect();
        let down: Vec<f32> = rules.iter().filter(|r| r.0 == r.2).map(|r| r.0).collect();
        assert_eq!(across, [200.5, 300.5]);
        assert_eq!(down, [100.5, 400.5, 699.5]);
    }

    #[test]
    fn double_grid_rules_survive_a_single_antialiased_seam() {
        let table = RgbImage::from_fn(1800, 600, |x, y| {
            let offset = (x % 450).min(y % 100);
            Rgb([match offset {
                0 | 1 | 3 | 4 => 0,
                2 => 192,
                _ => 255,
            }; 3])
        });
        let rules = find_rules(&table);
        assert_eq!(rules.iter().filter(|r| r.2 - r.0 > 1700.0).count(), 6);
        assert_eq!(rules.iter().filter(|r| r.3 - r.1 > 500.0).count(), 4);
    }

    #[test]
    fn a_line_tilted_by_the_scanner_stays_one_line() {
        let rules = find_rules(&sheet(|x, y| {
            (100..900).contains(&x) && y == 500 + (x - 100) / 100
        }));

        assert_eq!(rules.len(), 1);
        assert_eq!((rules[0].0, rules[0].2), (100.5, 899.5));
        assert!(rules[0].3 - rules[0].1 >= 6.0);
    }

    #[test]
    fn letters_and_dark_blocks_are_no_lines() {
        let rules = find_rules(&sheet(|x, y| {
            let block = (100..500).contains(&x) && (100..200).contains(&y);
            let letter = (600..612).contains(&x) && (100..102).contains(&y);
            let thick_bar = (600..950).contains(&x) && (300..303).contains(&y);
            block || letter || thick_bar
        }));

        assert_eq!(rules, []);
    }
}
