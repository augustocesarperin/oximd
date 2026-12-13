use super::*;

const MIN_LINES: usize = 5;
const MIN_SIGN_SHARE: f64 = 0.08;
const SIGNS: &str = "{}[]()<>;=_/\\|&$#@*+^~%";

#[derive(Default)]
pub(crate) struct CodeStyles(HashMap<String, Lines>);

#[derive(Default)]
struct Lines {
    count: usize,
    chars: usize,
    signs: usize,
    linked: usize,
}

impl Lines {
    /// A name is no proof: titles, remarks and links to files are named code too.
    fn look_like_code(&self) -> bool {
        self.count >= MIN_LINES
            && self.linked * 2 < self.chars
            && self.signs as f64 >= MIN_SIGN_SHARE * self.chars as f64
    }
}

impl CodeStyles {
    pub(crate) fn read(&mut self, markup: &str) {
        if !names_a_block_code(markup) {
            return;
        }
        let dom = dom::parse(markup, true);
        for node in dom.descendants(dom.document()) {
            let styles = || dom.element(node).into_iter().flat_map(code_names);
            if styles().next().is_none() || holds_blocks(&dom, node) {
                continue;
            }
            let count = |text: String| text.chars().filter(|ch| !ch.is_whitespace()).count();
            let text = dom.text_content(node);
            let signs = text.chars().filter(|&ch| SIGNS.contains(ch)).count();
            let linked = dom
                .elements_named(node, "a")
                .filter(|&link| {
                    dom.element(link)
                        .is_some_and(|el| el.attr("href").is_some())
                })
                .map(|link| count(dom.text_content(link)))
                .sum::<usize>();
            let chars = count(text);
            if chars == 0 {
                continue;
            }
            for style in styles() {
                let lines = self.0.entry(style.to_string()).or_default();
                lines.count += 1;
                lines.chars += chars;
                lines.signs += signs;
                lines.linked += linked;
            }
        }
    }

    pub(super) fn hold(&self, el: &Element) -> bool {
        code_names(el).any(|style| self.0.get(style).is_some_and(Lines::look_like_code))
    }
}

fn code_names(el: &Element) -> impl Iterator<Item = &str> {
    let is_block = is_block(el.name()) && el.name() != "pre";
    el.classes().filter(move |_| is_block).filter_map(|class| {
        let at = class.to_ascii_lowercase().find("code")?;
        let number = class[at..].find(|ch: char| ch.is_ascii_digit());
        Some(&class[..number.map_or(class.len(), |digit| at + digit)])
    })
}

fn names_a_block_code(markup: &str) -> bool {
    markup.split('<').any(|tag| {
        let tag = tag.split('>').next().unwrap_or_default();
        let name = tag.split(char::is_whitespace).next().unwrap_or_default();
        is_block(name) && tag.to_ascii_lowercase().contains("code")
    })
}
