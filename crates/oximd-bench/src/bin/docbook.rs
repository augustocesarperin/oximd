use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::LazyLock;
use std::{fs, io, mem};

use clap::Parser;
use regex::Regex;

const SHORTEST_PARAGRAPH: usize = 8;

const LISTINGS: &str = "programlisting screen synopsis";
const TABLES: &str = "table informaltable";
const SECTIONS: &str =
    "part preface chapter appendix reference section sect1 sect2 sect3 sect4 sect5";
const NOT_RUNNING_TEXT: &str = "para xref link footnote programlisting screen synopsis \
    literallayout itemizedlist orderedlist variablelist simplelist table informaltable note tip \
    warning caution figure blockquote procedure";

#[derive(Parser)]
#[command(
    name = "docbook",
    about = "Compare Markdown made from a manual with the DocBook source it was printed from"
)]
struct Args {
    /// Leave out the listings with a longer line, which the page breaks in two
    #[arg(long, default_value_t = 75)]
    width: usize,
    /// Folder of the .sgml or .xml files
    source: PathBuf,
    #[arg(required = true)]
    markdown: Vec<PathBuf>,
}

#[derive(Default)]
struct Source {
    listings: Vec<Vec<String>>,
    paragraphs: Vec<String>,
    titles: Vec<String>,
}

#[derive(Default)]
struct Conversion {
    blocks: Vec<Vec<String>>,
    paragraphs: HashSet<String>,
    headings: HashMap<String, usize>,
}

struct Element<'a> {
    name: &'a str,
    start: usize,
    running_text: bool,
}

fn main() -> ExitCode {
    match run(&Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("[ERROR] {err}");
            ExitCode::from(2)
        }
    }
}

fn run(args: &Args) -> Result<(), String> {
    let mut source = Source::default();
    read_folder(&args.source, &mut source)
        .map_err(|err| format!("{}: {err}", args.source.display()))?;
    let fits = |line: &String| line.chars().count() <= args.width;
    source.listings.retain(|lines| lines.iter().all(fits));
    let wanted = [
        source.listings.len(),
        source.paragraphs.len(),
        source.titles.len(),
    ];
    let [listings, paragraphs, titles] = wanted;
    println!("{listings} listings, {paragraphs} paragraphs, {titles} titles in the source");
    for path in &args.markdown {
        let markdown =
            fs::read_to_string(path).map_err(|err| format!("{}: {err}", path.display()))?;
        let kept = source.kept_in(&Conversion::read(&markdown));
        let [listings, paragraphs, titles] =
            [0, 1, 2].map(|kind| 100.0 * kept[kind] as f64 / wanted[kind].max(1) as f64);
        println!(
            "{listings:.1}% of the listings, {paragraphs:.1}% of the paragraphs, \
             {titles:.1}% of the titles in {}",
            path.display()
        );
    }
    Ok(())
}

fn read_folder(folder: &Path, source: &mut Source) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            read_folder(&path, source)?;
        } else if path
            .extension()
            .is_some_and(|kind| kind == "sgml" || kind == "xml")
        {
            source.read(&fs::read_to_string(&path)?);
        }
    }
    Ok(())
}

impl Source {
    fn read(&mut self, sgml: &str) {
        let tokens = pattern(
            r"(?s)<!--.*?-->|<!\[CDATA\[(?<raw>.*?)\]\]>|<(?<end>/?)(?<name>\w+)[^>]*?(?<empty>/?)>|&(?<sign>\w+);",
        );
        let mut text = String::new();
        let mut open: Vec<Element> = Vec::new();
        let mut read = 0;
        for token in tokens.captures_iter(sgml) {
            let place = token.get_match();
            text.push_str(&sgml[read..place.start()]);
            read = place.end();
            if let Some(raw) = token.name("raw") {
                text.push_str(raw.as_str());
            } else if let Some(sign) = token.name("sign") {
                text.push_str(printed(sign.as_str()).unwrap_or(place.as_str()));
            } else if let Some(name) = token.name("name").map(|name| name.as_str()) {
                if !token["end"].is_empty() {
                    if let Some(at) = open.iter().rposition(|outer| outer.name == name) {
                        let element = open.swap_remove(at);
                        open.truncate(at);
                        self.close(&element, &open, &mut text);
                    }
                    continue;
                }
                if names(NOT_RUNNING_TEXT, name) {
                    open.iter_mut().for_each(|outer| outer.running_text = false);
                }
                text.push_str(match name {
                    "optional" => "[",
                    "quote" => "\"",
                    _ => "",
                });
                if token["empty"].is_empty() {
                    open.push(Element {
                        name,
                        start: text.len(),
                        running_text: true,
                    });
                }
            }
        }
    }

    fn close(&mut self, element: &Element, outer: &[Element], text: &mut String) {
        let inside = &text[element.start..];
        match element.name {
            "indexterm" => text.truncate(element.start),
            "optional" => text.push(']'),
            "quote" => text.push('"'),
            "title" if outer.last().is_some_and(|it| names(SECTIONS, it.name)) => {
                self.titles.push(words(inside));
            }
            "para" if element.running_text && !outer.iter().any(|it| names(TABLES, it.name)) => {
                let paragraph = words(inside);
                if paragraph.split(' ').count() >= SHORTEST_PARAGRAPH {
                    self.paragraphs.push(paragraph);
                }
            }
            name if names(LISTINGS, name) => {
                let lines = code_lines(inside.lines());
                if !lines.is_empty() {
                    self.listings.push(lines);
                }
            }
            _ => {}
        }
    }

    fn kept_in(&self, found: &Conversion) -> [usize; 3] {
        let mut starts: HashMap<&str, Vec<&[String]>> = HashMap::new();
        for block in &found.blocks {
            for (at, line) in block.iter().enumerate() {
                starts
                    .entry(line.trim_start())
                    .or_default()
                    .push(&block[at..]);
            }
        }
        let whole = |listing: &&Vec<String>| {
            starts
                .get(listing[0].trim_start())
                .is_some_and(|places| places.iter().any(|place| opens_with(place, listing)))
        };
        let mut titles: HashMap<&String, usize> = HashMap::new();
        for title in &self.titles {
            *titles.entry(title).or_default() += 1;
        }
        [
            self.listings.iter().filter(whole).count(),
            self.paragraphs
                .iter()
                .filter(|paragraph| found.paragraphs.contains(*paragraph))
                .count(),
            titles
                .iter()
                .map(|(title, count)| {
                    found
                        .headings
                        .get(*title)
                        .map_or(0, |found| *found.min(count))
                })
                .sum(),
        ]
    }
}

impl Conversion {
    fn read(markdown: &str) -> Self {
        let number =
            pattern(r"^\W*(?:(?:Chapter|Appendix|Part) )?[A-Z0-9]+(?:(?:\.\d+)*\.|(?:\.\d+)+)\s+");
        let list_mark = pattern(r"^\s*(?:[-*+•]|\d+[.)])\s+");
        let mut found = Self::default();
        let mut paragraph = String::new();
        let mut fence: Option<&str> = None;
        let mut code: Vec<&str> = Vec::new();
        for line in markdown.lines() {
            let mark = fence_mark(line);
            if let Some(opening) = fence {
                if mark.is_some_and(|mark| mark.starts_with(opening)) {
                    fence = None;
                    found.blocks.push(code_lines(code.drain(..)));
                } else {
                    code.push(line);
                }
                continue;
            }
            fence = mark;
            let title = line.trim_start_matches('#').strip_prefix(' ');
            let title = title.filter(|_| line.starts_with('#'));
            let item = list_mark.find(line);
            let apart = line.is_empty() || line.starts_with('|') || mark.is_some();
            if apart || title.is_some() || item.is_some() {
                found.paragraphs.insert(words(&mem::take(&mut paragraph)));
            }
            if let Some(title) = title {
                let title = words(title);
                let title = number.replace(&title, "").into_owned();
                *found.headings.entry(title).or_default() += 1;
            } else if !apart {
                paragraph.push(' ');
                paragraph.push_str(&line[item.map_or(0, |mark| mark.end())..]);
            }
        }
        found.paragraphs.insert(words(&paragraph));
        found
    }
}

fn pattern(regex: &str) -> Regex {
    Regex::new(regex).expect("the pattern is valid")
}

fn names(list: &str, name: &str) -> bool {
    list.split(' ').any(|it| it == name)
}

fn printed(sign: &str) -> Option<&'static str> {
    Some(match sign {
        "lt" => "<",
        "gt" => ">",
        "amp" => "&",
        "quot" => "\"",
        "nbsp" => " ",
        "zwsp" => "",
        "mdash" => "—",
        "ndash" => "–",
        "sect" => "§",
        _ => return None,
    })
}

fn fence_mark(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let sign = line
        .chars()
        .next()
        .filter(|sign| matches!(sign, '`' | '~'))?;
    let length = line.len() - line.trim_start_matches(sign).len();
    (length >= 3).then(|| &line[..length])
}

fn code_lines<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    lines
        .map(|line| line.trim_end().to_string())
        .filter(|line| !line.is_empty())
        .collect()
}

fn opens_with(place: &[String], listing: &[String]) -> bool {
    let indent = |line: &str| (line.len() - line.trim_start().len()).cast_signed();
    let moved = indent(&listing[0]) - indent(&place[0]);
    place.len() >= listing.len()
        && listing.iter().zip(place).all(|(wanted, line)| {
            wanted.trim_start() == line.trim_start() && indent(wanted) - indent(line) == moved
        })
}

fn words(text: &str) -> String {
    static LINK: LazyLock<Regex> = LazyLock::new(|| pattern(r"!?\[([^\]]*)\]\([^)]*\)"));
    let plain = LINK
        .replace_all(text, "$1")
        .replace(['“', '”'], "\"")
        .replace(['‘', '’'], "'")
        .replace(['*', '`', '\\', '_', '\u{ad}'], "");
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SGML: &str = r#"
<sect1 id="loops">
 <title>Loops</title>
 <!-- not printed -->
 <para>
  <indexterm><primary>loop</primary></indexterm>
  A <literal>LOOP</literal> runs until something ends it, or for ever:
<programlisting>
LOOP
    EXIT WHEN n &gt; 9;
END LOOP;
</programlisting>
 </para>
 <para>
  The statement after it runs only once the
  <quote>loop</quote> has come to its end.
 </para>
</sect1>"#;

    fn kept(markdown: &str) -> [usize; 3] {
        let mut source = Source::default();
        source.read(SGML);
        source.kept_in(&Conversion::read(markdown))
    }

    #[test]
    fn reads_the_source_as_the_page_prints_it() {
        let mut source = Source::default();
        source.read(SGML);
        assert_eq!(source.titles, ["Loops"]);
        assert_eq!(
            source.listings,
            [["LOOP", "    EXIT WHEN n > 9;", "END LOOP;"]]
        );
        assert_eq!(
            source.paragraphs,
            ["The statement after it runs only once the \"loop\" has come to its end."]
        );
    }

    #[test]
    fn reads_a_manual_written_in_xml() {
        let mut source = Source::default();
        source.read(
            "<section><title>Loops in Java</title>\n<programlisting language=\"java\"><![CDATA[\n\
             while (n < 9) {\n    n++; ]]><lineannotation>// one more</lineannotation><![CDATA[\n}\
             ]]></programlisting></section>",
        );
        let found = Conversion::read(
            "### 4.2 Loops in Java\n\n```java\nwhile (n < 9) {\n    n++; // one more\n}\n```\n",
        );
        assert_eq!(source.kept_in(&found), [1, 0, 1]);
    }

    #[test]
    fn a_title_counts_whatever_marks_its_number_has() {
        let mut source = Source::default();
        source.read("<sect1><title>The <literal>loop</literal> command</title></sect1>");
        for title in [
            "## 4.2. The `loop` command",
            "#### **4.2.** **The `loop` command**",
            "# 4.2 The loop command",
        ] {
            assert_eq!(
                source.kept_in(&Conversion::read(title)),
                [0, 0, 1],
                "{title}"
            );
        }
    }

    #[test]
    fn counts_what_came_out_whole() {
        let markdown = "## 4.2. Loops\n\n```sql\n  LOOP\n      EXIT WHEN n > 9;\n  END LOOP;\n```\n\n\
            The statement after it runs only once the “loop” has\ncome to its end.\n";
        assert_eq!(kept(markdown), [1, 1, 1]);
    }

    #[test]
    fn a_lost_indent_a_cut_paragraph_or_a_title_in_bold_does_not_count() {
        let markdown = "**Loops**\n\n```\nLOOP\nEXIT WHEN n > 9;\nEND LOOP;\n```\n\n\
            The statement after it runs only once the \"loop\"\n\nhas come to its end.\n";
        assert_eq!(kept(markdown), [0, 0, 0]);
    }
}
