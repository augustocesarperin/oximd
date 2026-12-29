use std::rc::Rc;

#[derive(Default)]
pub(super) struct Field {
    code: String,
    shows_result: bool,
    pub(super) is_contents: bool,
    pub(super) link: Option<Rc<str>>,
}

impl Field {
    pub(super) fn simple(code: &str) -> Self {
        let mut field = Self {
            code: code.to_owned(),
            ..Self::default()
        };
        field.show_result();
        field
    }

    pub(super) fn add_code(&mut self, code: &str) {
        if !self.shows_result {
            self.code.push_str(code);
        }
    }

    pub(super) fn show_result(&mut self) {
        self.shows_result = true;
        let mut words = words(&self.code).into_iter();
        let name = words.next().unwrap_or_default().to_ascii_uppercase();
        match name.as_str() {
            "TOC" => self.is_contents = true,
            "HYPERLINK" => {
                let words: Vec<String> = words.collect();
                let place = words
                    .iter()
                    .position(|word| word == "\\l")
                    .and_then(|at| words.get(at + 1));
                let page = words.first().filter(|word| !word.starts_with('\\'));
                self.link = page.map(|page| match place {
                    Some(place) => Rc::from(format!("{page}#{place}")),
                    None => Rc::from(page.as_str()),
                });
            }
            _ => {}
        }
    }

    pub(super) fn is_silent(&self) -> bool {
        !self.shows_result || self.is_contents
    }
}

fn words(code: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut rest = code.trim_start();
    while let Some(first) = rest.chars().next() {
        let (word, after) = if matches!(first, '"' | '“' | '”') {
            let inner = &rest[first.len_utf8()..];
            inner.split_once(['"', '“', '”']).unwrap_or((inner, ""))
        } else {
            rest.split_once(char::is_whitespace).unwrap_or((rest, ""))
        };
        words.push(word.to_owned());
        rest = after.trim_start();
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_field_names_its_page_and_the_place_in_it() {
        let link = |code: &str| Field::simple(code).link.as_deref().map(str::to_owned);
        assert_eq!(
            link(r#" HYPERLINK "https://a.org/b c" \o "tip" "#).as_deref(),
            Some("https://a.org/b c")
        );
        assert_eq!(
            link(r#"HYPERLINK https://a.org \l "part""#).as_deref(),
            Some("https://a.org#part")
        );
        assert_eq!(link(r#"HYPERLINK \l "_Toc1""#), None);
        assert_eq!(link("REF _Ref1 \\h"), None);
    }

    #[test]
    fn the_code_of_a_field_is_silent_and_its_result_is_not_unless_it_is_the_contents() {
        let mut field = Field::default();
        assert!(field.is_silent());
        field.add_code(" PAGE ");
        field.show_result();
        assert!(!field.is_silent());
        assert!(Field::simple(" TOC \\o \"1-3\" ").is_silent());
    }
}
