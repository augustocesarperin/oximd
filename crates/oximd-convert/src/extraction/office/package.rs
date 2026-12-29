use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};

use oximd_core::Error;
use zip::ZipArchive;

use super::xml::Tree;
use crate::extraction::assets::{normalize_path, parent_dir, resource_path};

const MAX_UNPACKED_PART: u64 = 512 << 20;
const MAX_UNPACKED_TOTAL: u64 = 2 << 30;

pub(super) struct Relation {
    pub(super) kind: String,
    pub(super) target: String,
    pub(super) is_external: bool,
}

pub(super) type Relations = HashMap<String, Relation>;

pub(super) struct Package {
    archive: ZipArchive<BufReader<File>>,
    entries: HashMap<String, usize>,
    unpacked: u64,
}

impl Package {
    pub(super) fn open(path: &str) -> Result<Self, Error> {
        let file = File::open(path).map_err(|err| Error::opening(path, err))?;
        let archive = ZipArchive::new(BufReader::new(file))
            .map_err(|err| format!("The document is damaged or an incomplete download: {err}"))?;
        let entries = (0..archive.len())
            .filter_map(|at| Some((key(&archive.name_for_index(at)?.ok()?), at)))
            .collect();
        Ok(Self {
            archive,
            entries,
            unpacked: 0,
        })
    }

    pub(super) fn holds(&self, part: &str) -> bool {
        self.entries.contains_key(&key(part))
    }

    pub(super) fn part(&mut self, part: &str) -> Result<Option<Vec<u8>>, Error> {
        let Some(&at) = self.entries.get(&key(part)) else {
            return Ok(None);
        };
        let entry = self
            .archive
            .by_index(at)
            .map_err(|err| format!("The document is damaged: {part}: {err}"))?;
        let mut bytes = Vec::new();
        entry
            .take(MAX_UNPACKED_PART + 1)
            .read_to_end(&mut bytes)
            .map_err(|err| format!("The document is damaged: {part}: {err}"))?;
        self.unpacked += bytes.len() as u64;
        if bytes.len() as u64 > MAX_UNPACKED_PART || self.unpacked > MAX_UNPACKED_TOTAL {
            return Err(format!(
                "The document was refused: it unpacks to more than {} MB",
                MAX_UNPACKED_PART >> 20
            )
            .into());
        }
        Ok(Some(bytes))
    }

    pub(super) fn tree(&mut self, part: &str) -> Result<Tree, Error> {
        let bytes = self
            .part(part)?
            .ok_or_else(|| format!("The document is damaged: it lacks {part}"))?;
        Tree::parse(&bytes)
    }

    pub(super) fn relations(&mut self, part: &str) -> Relations {
        let dir = parent_dir(part);
        let file = part.rsplit('/').next().unwrap_or(part);
        let Ok(tree) = self.tree(&normalize_path(&format!("{dir}/_rels/{file}.rels"))) else {
            return Relations::new();
        };
        let relation = |node: super::xml::Element<'_>| {
            let target = node.attr("Target")?;
            let is_external = node.attr("TargetMode") == Some("External");
            Some((
                node.attr("Id")?.to_owned(),
                Relation {
                    kind: node.attr("Type")?.rsplit('/').next()?.to_owned(),
                    target: if is_external {
                        target.to_owned()
                    } else {
                        resource_path(dir, target)?
                    },
                    is_external,
                },
            ))
        };
        tree.root()
            .all("rel:Relationship")
            .filter_map(relation)
            .collect()
    }

    pub(super) fn main_part(&mut self) -> Option<String> {
        const USUAL: [&str; 4] = [
            "word/document.xml",
            "xl/workbook.xml",
            "xl/workbook.bin",
            "ppt/presentation.xml",
        ];
        let named = self
            .relations("")
            .into_values()
            .find(|relation| relation.kind == "officeDocument" && !relation.is_external)
            .map(|relation| relation.target)
            .filter(|part| self.holds(part));
        named.or_else(|| {
            USUAL
                .iter()
                .find(|part| self.holds(part))
                .map(|part| part.to_string())
        })
    }
}

pub(super) fn of_kind<'r>(relations: &'r Relations, kind: &str) -> Option<&'r str> {
    relations
        .values()
        .find(|relation| relation.kind == kind && !relation.is_external)
        .map(|relation| relation.target.as_str())
}

fn key(part: &str) -> String {
    part.replace('\\', "/")
        .trim_start_matches('/')
        .to_lowercase()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;

    pub(in crate::extraction::office) fn package<T: AsRef<[u8]>>(parts: &[(&str, T)]) -> Vec<u8> {
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in parts {
            archive
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            archive.write_all(content.as_ref()).unwrap();
        }
        archive.finish().unwrap().into_inner()
    }

    pub(in crate::extraction::office) struct OnDisk {
        folder: tempfile::TempDir,
        name: String,
    }

    impl OnDisk {
        pub(in crate::extraction::office) fn new(name: &str, bytes: &[u8]) -> Self {
            let folder = tempfile::tempdir().unwrap();
            std::fs::write(folder.path().join(name), bytes).unwrap();
            Self {
                folder,
                name: name.to_owned(),
            }
        }

        pub(in crate::extraction::office) fn path(&self) -> String {
            self.beside(&self.name)
        }

        pub(in crate::extraction::office) fn beside(&self, name: &str) -> String {
            let path = self.folder.path().join(name);
            path.to_string_lossy().into_owned()
        }
    }

    fn opened(parts: &[(&str, &str)]) -> (OnDisk, Package) {
        let file = OnDisk::new("file.docx", &package(parts));
        let package = Package::open(&file.path()).unwrap();
        (file, package)
    }

    const RELATIONS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
    const KINDS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

    #[test]
    fn relations_are_read_from_the_folder_of_the_part() {
        let relations = format!(
            "<Relationships xmlns='{RELATIONS}'>
               <Relationship Id='a' Type='{KINDS}/image' Target='media/a%20b.png'/>
               <Relationship Id='b' Type='{KINDS}/styles' Target='/word/styles.xml'/>
               <Relationship Id='c' Type='{KINDS}/chart' Target='../charts/c1.xml'/>
               <Relationship Id='d' Type='{KINDS}/hyperlink' Target='https://a.org/?q=1#x'
                             TargetMode='External'/>
             </Relationships>"
        );
        let (_file, mut package) = opened(&[("word/_rels/main.xml.rels", &relations)]);
        let relations = package.relations("word/main.xml");
        assert_eq!(relations["a"].target, "word/media/a b.png");
        assert_eq!(of_kind(&relations, "styles"), Some("word/styles.xml"));
        assert_eq!(relations["c"].target, "charts/c1.xml");
        assert_eq!(relations["d"].target, "https://a.org/?q=1#x");
        assert!(relations["d"].is_external);
        assert!(package.relations("word/other.xml").is_empty());
    }

    #[test]
    fn the_main_part_is_the_one_named_by_the_package_whatever_its_path() {
        let relations = format!(
            "<Relationships xmlns='{RELATIONS}'>
               <Relationship Id='a' Type='{KINDS}/officeDocument' Target='word/document2.xml'/>
             </Relationships>"
        );
        let (_file, mut named) = opened(&[
            ("_rels/.rels", &relations),
            ("Word\\Document2.xml", "<a/>"),
            ("word/document.xml", "<b/>"),
        ]);
        assert_eq!(named.main_part().as_deref(), Some("word/document2.xml"));
        assert_eq!(named.tree("word/document2.xml").unwrap().root().name(), "a");
        let (_file, mut unnamed) = opened(&[("word/document.xml", "<b/>")]);
        assert_eq!(unnamed.main_part().as_deref(), Some("word/document.xml"));
        let (_file, mut other) = opened(&[("mimetype", "x")]);
        assert_eq!(other.main_part(), None);
    }

    #[test]
    fn a_part_that_is_not_there_is_none_and_a_cut_archive_an_error() {
        let bytes = package(&[("a.xml", "<a/>")]);
        let file = OnDisk::new("cut.docx", &bytes[..bytes.len() / 2]);
        let error = Package::open(&file.path()).err().unwrap();
        assert!(error.to_string().contains("damaged"), "{error}");
        let (_file, mut package) = opened(&[("a.xml", "<a/>")]);
        assert!(package.part("b.xml").unwrap().is_none());
        assert!(package.tree("b.xml").is_err());
    }
}
