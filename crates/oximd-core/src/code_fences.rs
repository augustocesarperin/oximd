const MIN_FENCE_LEN: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FenceLine {
    Opening,
    Closing,
    Code,
    Text,
}

impl FenceLine {
    pub fn is_delimiter(self) -> bool {
        matches!(self, Self::Opening | Self::Closing)
    }

    pub fn is_code(self) -> bool {
        self != Self::Text
    }
}

#[derive(Debug, Default)]
pub struct CodeFences {
    open: Option<usize>,
}

impl CodeFences {
    pub fn classify(&mut self, line: &str) -> FenceLine {
        let run = backtick_run(line);
        match self.open {
            Some(open) if run >= open && is_bare_fence(line, run) => {
                self.open = None;
                FenceLine::Closing
            }
            Some(_) => FenceLine::Code,
            None if run >= MIN_FENCE_LEN => {
                self.open = Some(run);
                FenceLine::Opening
            }
            None => FenceLine::Text,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }
}

pub fn backtick_run(line: &str) -> usize {
    line.trim_start()
        .bytes()
        .take_while(|&byte| byte == b'`')
        .count()
}

fn is_bare_fence(line: &str, run: usize) -> bool {
    line.trim_start()[run..].trim().is_empty()
}

pub fn fence_enclosing<'a>(lines: impl IntoIterator<Item = &'a str>) -> String {
    let longest = lines
        .into_iter()
        .map(backtick_run)
        .filter(|&run| run >= MIN_FENCE_LEN)
        .max()
        .unwrap_or(0);
    "`".repeat((longest + 1).max(MIN_FENCE_LEN))
}

pub fn closing_fence(opening: &str) -> String {
    "`".repeat(backtick_run(opening).max(MIN_FENCE_LEN))
}

pub fn is_numbered_algorithm<'a>(lines: impl IntoIterator<Item = &'a str>) -> bool {
    let (mut count, mut assignments) = (0usize, 0);
    let mut last_numbered = false;
    for line in lines {
        last_numbered = false;
        if line.starts_with(char::is_whitespace) || line.starts_with("//") {
            continue;
        }
        let label = line.split_whitespace().next().unwrap_or_default();
        let digits = label.strip_suffix(':').unwrap_or(label);
        if digits.parse::<usize>().ok() != Some(count + 1) {
            return false;
        }
        count += 1;
        last_numbered = true;
        if line.contains(['←', '⟵', '≔']) || line.contains(":=") || line.contains("∶=") {
            assignments += 1;
        }
    }
    last_numbered && count >= 4 && assignments >= 2
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(markdown: &str) -> Vec<FenceLine> {
        let mut fences = CodeFences::default();
        markdown.lines().map(|line| fences.classify(line)).collect()
    }

    #[test]
    fn a_longer_fence_keeps_shorter_fences_as_code() {
        use FenceLine::*;
        assert_eq!(
            kinds("text\n````md\n```js\nx\n```\n````\nafter"),
            [Text, Opening, Code, Code, Code, Closing, Text]
        );
    }

    #[test]
    fn a_fence_with_an_info_string_does_not_close() {
        use FenceLine::*;
        assert_eq!(kinds("```\na\n```js\n```"), [Opening, Code, Code, Closing]);
    }

    #[test]
    fn the_enclosing_fence_outruns_fences_in_the_body() {
        assert_eq!(fence_enclosing(["let a = 1;"]), "```");
        assert_eq!(fence_enclosing(["```js", "x", "```"]), "````");
        assert_eq!(fence_enclosing(["a `` b"]), "```");
        assert_eq!(closing_fence("````rust"), "````");
    }
}
