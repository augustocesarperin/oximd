use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::iter;
use std::path::{Component, Path};

use oximd_convert::Error;
use oximd_core::{full_path, plain_letters};

use crate::document::tokens_in;
use crate::index::Text;
use crate::search::is_a_copy;

const MARK: &str = "<!-- written by oximd --skill, which replaces it -->";
const OUTSIDE: &str = "in no folder";
const MAX_DESCRIPTION_CHARS: usize = 1000;
const MAX_NAME_CHARS: usize = 64;
const MAX_LIST_BYTES: usize = 24_000;

pub(super) struct Skill {
    pub(super) texts: usize,
    files: Vec<(String, String)>,
}

struct Subject<'a> {
    folder: &'a str,
    texts: Vec<&'a Text>,
    copies: usize,
}

fn subjects_of(texts: &[Text]) -> Vec<Subject<'_>> {
    let mut subjects: BTreeMap<&str, Vec<&Text>> = BTreeMap::new();
    for text in texts {
        let mut parts = Path::new(&text.version.name).components();
        let first = match (parts.next(), parts.next()) {
            (Some(Component::Normal(folder)), Some(_)) => folder.to_str(),
            _ => None,
        };
        subjects
            .entry(first.unwrap_or_default())
            .or_default()
            .push(text);
    }
    let subjects = subjects.into_iter().map(|(folder, texts)| {
        let is_the_best = |&(at, text): &(usize, &&Text)| {
            let others = texts.iter().enumerate().filter(|&(other, _)| other != at);
            let mut copies = others.filter(|(_, other)| is_a_copy(text, other));
            copies.all(|(other, copy)| (text.titles(), other) > (copy.titles(), at))
        };
        let best: Vec<&Text> = texts
            .iter()
            .enumerate()
            .filter(is_the_best)
            .map(|(_, text)| *text)
            .collect();
        Subject {
            folder,
            copies: texts.len() - best.len(),
            texts: best,
        }
    });
    subjects.collect()
}

pub(super) fn count_of(texts: usize) -> String {
    match texts {
        1 => "1 text".to_owned(),
        _ => format!("{texts} texts"),
    }
}

fn readable(name: &str) -> String {
    let number = name.len()
        - name
            .trim_start_matches(|ch: char| ch.is_ascii_digit())
            .len();
    let name = name[number..]
        .strip_prefix(['_', '-', ' ', '.'])
        .filter(|rest| number > 0 && !rest.is_empty())
        .unwrap_or(name);
    let words: Vec<&str> = name
        .split(['_', '-', ' '])
        .filter(|word| !word.is_empty())
        .collect();
    let name = words.join(" ");
    if name.chars().any(char::is_lowercase) {
        name
    } else {
        name.to_lowercase()
    }
}

fn slug(name: &str) -> String {
    let letters = name.split(|ch: char| !ch.is_alphanumeric());
    let words: Vec<String> = letters
        .map(plain_letters)
        .filter(|word| !word.is_empty())
        .collect();
    words.join("-")
}

fn name_of(skill: &Path) -> String {
    let name = skill.file_name().unwrap_or_default().to_string_lossy();
    let mut name = slug(&name);
    name.retain(|ch| ch.is_ascii_alphanumeric() || ch == '-');
    name.truncate(MAX_NAME_CHARS);
    let name = name.trim_matches('-');
    if name.is_empty() { "library" } else { name }.to_owned()
}

fn description(subjects: &[&Subject]) -> String {
    let mut description = "Finds, reads and quotes what the user's own library of books and \
                           documents on this computer says, with the page of each fact. Use it \
                           whenever a question touches one of its subjects, even when the user \
                           does not name the library. "
        .to_owned();
    let count = subjects.iter().map(|subject| subject.texts.len()).sum();
    description.push_str(&count_of(count));
    let names: Vec<String> = match subjects {
        [only] => only.texts.iter().map(|text| title_of(text)).collect(),
        many => many
            .iter()
            .filter(|subject| !subject.folder.is_empty())
            .map(|subject| readable(subject.folder))
            .collect(),
    };
    let mut before = ": ";
    for name in names {
        let length = description.chars().count() + before.len() + name.chars().count();
        if length > MAX_DESCRIPTION_CHARS {
            break;
        }
        description.push_str(before);
        description.push_str(&name);
        before = "; ";
    }
    description.push('.');
    description
}

fn title_of(text: &Text) -> String {
    let name = Path::new(&text.version.name).file_stem();
    readable(&name.unwrap_or_default().to_string_lossy())
}

fn list_of(subject: &Subject, library: &Path) -> String {
    let mut list = format!(
        "# {}\n\nEach text of `{}` with its size and chapters.\n\n",
        heading_of(subject),
        for_a_shell(&library.join(subject.folder))
    );
    let room = MAX_LIST_BYTES / subject.texts.len().max(1);
    for text in &subject.texts {
        let name = Path::new(&text.version.name);
        let name = name.strip_prefix(subject.folder).unwrap_or(name);
        let tokens = tokens_in(&(0..text.length));
        let entry = format!("- `{}` ({tokens} tokens)", name.display());
        let room = room.saturating_sub(entry.len());
        let chapters = shortened(&text.chapters, room);
        list.push_str(&entry);
        if !chapters.is_empty() {
            list.push_str(": ");
            list.push_str(chapters);
        }
        list.push('\n');
    }
    match subject.copies {
        0 => {}
        1 => list.push_str("\nOne more text is a copy of one of these.\n"),
        copies => list.push_str(&format!("\n{copies} more texts are copies of these.\n")),
    }
    list
}

fn shortened(chapters: &str, room: usize) -> &str {
    if chapters.len() <= room {
        return chapters;
    }
    let kept = &chapters[..chapters.floor_char_boundary(room)];
    kept.rfind("; ").map_or("", |end| &kept[..end])
}

fn for_a_shell(path: &Path) -> String {
    let path = full_path(path);
    if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path
    }
}

fn heading_of(subject: &Subject) -> String {
    if subject.folder.is_empty() {
        OUTSIDE.to_owned()
    } else {
        readable(subject.folder)
    }
}

fn guide(name: &str, library: &Path, program: &str, lists: &[(String, &Subject)]) -> String {
    let subjects: Vec<&Subject> = lists.iter().map(|(_, subject)| *subject).collect();
    let about = description(&subjects).replace(['"', '\\'], "");
    let count = count_of(subjects.iter().map(|subject| subject.texts.len()).sum());
    let library = for_a_shell(library);
    let mut guide = format!(
        r#"---
name: {name}
description: "{about}"
---

{MARK}

# Library

{count} in `{library}`. `{program}` searches all of it at once. Do not open a whole text: many are
longer than your context.

1. Search with two to six words that the text itself would use. It matches words, not meaning:
   search again with other words, and in the other languages of the library, when the first ones miss.
   `{program} "{library}" --search "write skew"`
2. Read the places that fit before you answer. The search names the document and the line. A title,
   "page 213" or "Figure 5-2" works too, and `--read` alone lists the titles.
   `{program} "DOCUMENT" --read "line 8412"`
3. Check every quote before you give it. A quote that is not there comes back with the true passage.
   `{program} "{library}" --quote "Data outlives code."`

Name the document, the section and the page of each fact. When the library does not have the answer,
say so, and say what comes from your memory instead.

If you have the tools `search_documents`, `read_section` and `check_quote` of the oximd server,
use them in place of the commands.

## Subjects

Name the folder of a subject in place of the library to search only there. Each list gives its texts
with their sizes and chapters.

"#
    );
    for (file, subject) in lists {
        let folder = match subject.folder {
            "" => OUTSIDE.to_owned(),
            folder => format!("`{folder}`"),
        };
        let count = count_of(subject.texts.len());
        guide.push_str(&format!("- [{folder}]({file}): {count}\n"));
    }
    guide
}

impl Skill {
    pub(super) fn of(texts: &[Text], library: &Path, folder: &Path, program: &str) -> Self {
        let subjects = subjects_of(texts);
        let mut taken = HashSet::new();
        let mut file_of = |subject: &Subject| {
            let name = match slug(&heading_of(subject)) {
                name if name.is_empty() => "subject".to_owned(),
                name => name,
            };
            let numbered = (2..).map(|number| format!("{name}-{number}"));
            let mut names = iter::once(name.clone()).chain(numbered);
            let name = names.find(|name| taken.insert(name.clone()));
            format!("subjects/{}.md", name.unwrap_or_default())
        };
        let lists: Vec<(String, &Subject)> = subjects
            .iter()
            .map(|subject| (file_of(subject), subject))
            .collect();
        let guide = guide(&name_of(folder), library, program, &lists);
        let texts = subjects.iter().map(|subject| subject.texts.len()).sum();
        let mut files = vec![("SKILL.md".to_owned(), guide)];
        for (file, subject) in lists {
            files.push((file, list_of(subject, library)));
        }
        Self { texts, files }
    }

    pub(super) fn write(&self, folder: &Path) -> Result<(), Error> {
        let old = fs::read_to_string(folder.join("SKILL.md")).unwrap_or_default();
        if !old.is_empty() && !old.contains(MARK) {
            return Err(Error::Conversion(format!(
                "{} holds a skill that oximd did not write; name another folder",
                folder.display()
            )));
        }
        fs::create_dir_all(folder.join("subjects"))?;
        for (name, text) in &self.files {
            fs::write(folder.join(name), text)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;
    use crate::index::{Index, Version};

    fn index_of(texts: &[(&str, String)]) -> Index {
        let indexes: Vec<Index> = texts
            .iter()
            .map(|(name, text)| {
                let version = Version {
                    name: Path::new(name)
                        .components()
                        .collect::<std::path::PathBuf>()
                        .to_string_lossy()
                        .into_owned(),
                    ..Version::default()
                };
                Index::of(version, &Document::new(text.clone()))
            })
            .collect();
        Index::merged(&indexes, |_| true).unwrap()
    }

    fn book(about: &str, titles: bool) -> String {
        (1..=6)
            .map(|chapter| {
                let title = if titles {
                    format!("# {about} {chapter}\n\n")
                } else {
                    String::new()
                };
                let words: String = (0..80)
                    .map(|at| format!("{about}{chapter}x{at} "))
                    .collect();
                format!("{title}{words}\n\n")
            })
            .collect()
    }

    #[test]
    fn a_skill_tells_how_to_ask_and_lists_the_texts_by_subject() {
        let index = index_of(&[
            ("01_HAND_TOOLS/Saws_and_Planes.md", book("Saw", true)),
            ("01_HAND_TOOLS/saws-copy.md", book("Saw", false)),
            ("Wood/oak.md", book("Oak", true)),
            ("notes.md", book("Note", false)),
        ]);
        let (skill, books) = (Path::new("skills/My Library"), Path::new("/books"));
        let skill = Skill::of(index.texts(), books, skill, "oximd");
        let files = &skill.files;
        assert_eq!(skill.texts, 3);
        let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
        let lists = [
            "subjects/in-no-folder.md",
            "subjects/hand-tools.md",
            "subjects/wood.md",
        ];
        assert_eq!(names[0], "SKILL.md");
        assert!(lists.iter().all(|list| names.contains(list)), "{names:?}");

        let guide = &files[0].1;
        assert!(guide.starts_with("---\nname: my-library\ndescription: \"Finds, reads"));
        assert!(
            guide.contains(" the library. 3 texts: hand tools; Wood.\"\n---\n"),
            "{guide}"
        );
        let search = format!("`oximd \"{}\" --search \"write skew\"`", for_a_shell(books));
        assert!(guide.contains(&search), "{guide}");
        assert!(guide.contains("- [`01_HAND_TOOLS`](subjects/hand-tools.md): 1 text\n"));

        let tools = &files.iter().find(|(name, _)| name == lists[1]).unwrap().1;
        assert!(tools.contains("- `Saws_and_Planes.md` ("), "{tools}");
        assert!(tools.contains(" tokens): Saw 1; Saw 2; Saw 3; Saw 4; Saw 5; Saw 6\n"));
        assert!(tools.ends_with("One more text is a copy of one of these.\n"));
    }

    #[test]
    fn a_library_without_folders_is_described_by_its_texts() {
        let names: Vec<String> = (0..300)
            .map(|at| format!("A_book_about_thing_{at}.md"))
            .collect();
        let texts: Vec<(&str, String)> = names
            .iter()
            .enumerate()
            .map(|(at, name)| (name.as_str(), book(&format!("Thing{at}"), true)))
            .collect();
        let index = index_of(&texts);
        let folder = Path::new("\u{5185}");
        let files = Skill::of(index.texts(), Path::new("books"), folder, "oximd").files;
        let about = files[0].1.lines().nth(2).unwrap();
        assert!(files[0].1.contains("\nname: library\n"));
        assert!(
            about.contains(": A book about thing 0; A book about thing 1; "),
            "{about}"
        );
        assert!(
            about.chars().count() < 1024 && about.ends_with(".\""),
            "{about}"
        );
        assert_eq!(files.len(), 2);
        assert_eq!(files[1].1.matches("\n- `A_book").count(), 300);
        assert!(files[1].1.len() < MAX_LIST_BYTES + 1_000);
    }

    #[test]
    fn a_skill_of_someone_else_is_not_written_over() {
        let folder = std::env::temp_dir().join(format!("oximd_skill_{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let skill = |text: &str| Skill {
            texts: 1,
            files: vec![("SKILL.md".to_owned(), format!("{MARK}\n{text}"))],
        };
        fs::write(folder.join("SKILL.md"), "Mine.").unwrap();
        assert!(skill("one").write(&folder).is_err());
        assert_eq!(
            fs::read_to_string(folder.join("SKILL.md")).unwrap(),
            "Mine."
        );
        fs::remove_file(folder.join("SKILL.md")).unwrap();
        skill("one").write(&folder).unwrap();
        skill("two").write(&folder).unwrap();
        let text = fs::read_to_string(folder.join("SKILL.md")).unwrap();
        assert!(text.ends_with("two"));
        fs::remove_dir_all(folder).unwrap();
    }
}
