#[derive(Default)]
pub(super) struct Inline {
    pub(super) text: String,
    pub(super) space: bool,
    pub(super) leading: bool,
    pub(super) marks: Vec<Mark>,
    pub(super) code: Option<(usize, usize, String)>,
    pub(super) closed: Option<(&'static str, usize)>,
}

pub(super) struct Mark {
    pub(super) token: &'static str,
    pub(super) shown: bool,
}

impl Inline {
    pub(super) fn space(&mut self) {
        if self.text.is_empty() {
            self.leading = true;
        } else {
            self.space = true;
        }
    }

    pub(super) fn push_text(&mut self, raw: &str) {
        let mut chars = raw.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                ' ' | '\t' | '\n' | '\r' | '\u{c}' | '\u{a0}' => self.space(),
                '\u{ad}' | '\u{200b}' | '\u{2060}' | '\u{feff}' => {}
                _ => {
                    self.begin();
                    let previous = self.text.chars().next_back();
                    if needs_escape(ch, previous, chars.peek().copied()) {
                        self.text.push('\\');
                    }
                    self.text.push(ch);
                }
            }
        }
    }

    pub(super) fn push_atom(&mut self, atom: &str) {
        self.begin();
        self.text.push_str(atom);
    }

    pub(super) fn push_code(&mut self, content: &str) {
        if let Some((start, end, held)) = self.code.take()
            && !self.space
            && end == self.text.len()
            && self.marks.iter().all(|mark| mark.shown)
        {
            let joined = held + content;
            self.text.truncate(start);
            self.text.push_str(&code_span(&joined));
            self.code = Some((start, self.text.len(), joined));
            return;
        }
        self.begin();
        let start = self.text.len();
        self.text.push_str(&code_span(content));
        self.code = Some((start, self.text.len(), content.to_string()));
    }

    pub(super) fn open(&mut self, token: &'static str) {
        if let Some((closed, end)) = self.closed.take()
            && closed == token
            && end == self.text.len()
            && !self.space
        {
            self.text.truncate(end - token.len());
            self.marks.push(Mark { token, shown: true });
            return;
        }
        self.marks.push(Mark {
            token,
            shown: false,
        });
    }

    pub(super) fn close(&mut self) {
        let Some(mark) = self.marks.pop() else {
            return;
        };
        if !mark.shown {
            return;
        }
        let newline = self.text.ends_with('\n');
        if newline {
            self.text.pop();
        }
        self.text.push_str(mark.token);
        if newline {
            self.text.push('\n');
        } else {
            self.closed = Some((mark.token, self.text.len()));
        }
    }

    pub(super) fn line_break(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
        self.space = false;
    }

    pub(super) fn begin(&mut self) {
        if self.space && !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push(' ');
        }
        self.space = false;
        for mark in &mut self.marks {
            if !mark.shown {
                self.text.push_str(mark.token);
                mark.shown = true;
            }
        }
    }

    pub(super) fn take(&mut self) -> String {
        let end = self.text.trim_end().len();
        self.text.truncate(end);
        for mark in self.marks.iter_mut().rev() {
            if mark.shown {
                self.text.push_str(mark.token);
                mark.shown = false;
            }
        }
        self.space = false;
        self.leading = false;
        self.code = None;
        self.closed = None;
        std::mem::take(&mut self.text)
    }
}

pub(super) fn code_span(content: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for ch in content.chars() {
        run = if ch == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat(longest + 1);
    if content.starts_with('`') || content.ends_with('`') {
        format!("{fence} {content} {fence}")
    } else {
        format!("{fence}{content}{fence}")
    }
}

pub(super) fn needs_escape(ch: char, previous: Option<char>, next: Option<char>) -> bool {
    match ch {
        '\\' => next.is_none_or(|next| next.is_ascii_punctuation()),
        '`' => true,
        '*' => !(previous.is_none_or(char::is_whitespace) && next.is_some_and(char::is_whitespace)),
        '_' => {
            !(previous.is_some_and(char::is_alphanumeric)
                && next.is_some_and(char::is_alphanumeric))
        }
        '<' => {
            next.is_some_and(|next| next.is_ascii_alphabetic() || matches!(next, '/' | '!' | '?'))
        }
        '[' => next == Some('^'),
        ']' => next == Some('('),
        '~' => next == Some('~') || previous == Some('~'),
        _ => false,
    }
}

pub(super) fn escape_line_starts(text: &str) -> String {
    text.split('\n')
        .map(|line| match block_marker(line) {
            Some(at) => format!("{}\\{}", &line[..at], &line[at..]),
            None => line.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn block_marker(line: &str) -> Option<usize> {
    let first = line.chars().next()?;
    match first {
        '#' => {
            let hashes = line.chars().take_while(|&ch| ch == '#').count();
            let after = line[hashes..].chars().next();
            (hashes <= 6 && after.is_none_or(char::is_whitespace)).then_some(0)
        }
        '>' => Some(0),
        '-' | '+' | '*' => {
            let rest = &line[1..];
            let marker = rest.is_empty() || rest.starts_with([' ', '\t']);
            let rule = line.chars().all(|ch| ch == first || ch == ' ');
            (marker || rule).then_some(0)
        }
        '=' => line.chars().all(|ch| ch == '=' || ch == ' ').then_some(0),
        '0'..='9' => {
            let digits = line.chars().take_while(char::is_ascii_digit).count();
            let rest = &line[digits..];
            let marker =
                rest.starts_with(". ") || rest.starts_with(") ") || rest == "." || rest == ")";
            (digits <= 9 && marker).then_some(digits)
        }
        _ => None,
    }
}
