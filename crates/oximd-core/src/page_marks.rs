pub fn page_mark(page: usize) -> String {
    format!("<!-- page {page} -->")
}

pub fn marked_page(line: &str) -> Option<usize> {
    line.trim()
        .strip_prefix("<!-- page ")?
        .strip_suffix(" -->")?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_tells_its_page_and_other_lines_tell_none() {
        assert_eq!(marked_page(&page_mark(213)), Some(213));
        for line in ["page 213", "<!-- page -->", "<!-- page two -->", "---", ""] {
            assert_eq!(marked_page(line), None, "{line}");
        }
    }
}
