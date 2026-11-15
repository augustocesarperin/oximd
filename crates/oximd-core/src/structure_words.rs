use crate::unstyled_char;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Division {
    Chapter,
    Part,
    Appendix,
    Section,
}

const ENGLISH_DIVISIONS: [(&str, Division); 4] = [
    ("chapter", Division::Chapter),
    ("part", Division::Part),
    ("appendix", Division::Appendix),
    ("section", Division::Section),
];

const NUMBERED_DIVISIONS: [(&str, Division); 16] = [
    ("capitulo", Division::Chapter),
    ("chapitre", Division::Chapter),
    ("capitolo", Division::Chapter),
    ("kapitel", Division::Chapter),
    ("parte", Division::Part),
    ("partie", Division::Part),
    ("teil", Division::Part),
    ("apendice", Division::Appendix),
    ("anexo", Division::Appendix),
    ("appendice", Division::Appendix),
    ("annexe", Division::Appendix),
    ("anhang", Division::Appendix),
    ("secao", Division::Section),
    ("seccion", Division::Section),
    ("sezione", Division::Section),
    ("abschnitt", Division::Section),
];

const CONTENTS_TITLES: [&str; 18] = [
    "contents",
    "tableofcontents",
    "briefcontents",
    "contentsindetail",
    "sumario",
    "indice",
    "indicegeral",
    "conteudo",
    "conteudos",
    "contenido",
    "contenidos",
    "tabladecontenido",
    "tabladecontenidos",
    "tabledesmatieres",
    "sommaire",
    "sommario",
    "inhalt",
    "inhaltsverzeichnis",
];

const FRONT_MATTER_TITLES: [&str; 21] = [
    "forward",
    "foreword",
    "preface",
    "introduction",
    "afterword",
    "acknowledgments",
    "acknowledgements",
    "prefacio",
    "prologo",
    "introducao",
    "introduccion",
    "apresentacao",
    "presentacion",
    "posfacio",
    "agradecimentos",
    "agradecimientos",
    "avantpropos",
    "remerciements",
    "prefazione",
    "introduzione",
    "vorwort",
];

const INDEX_TITLES: [&str; 3] = ["index", "indiceremissivo", "indicealfabetico"];

const BACK_MATTER_TITLES: [&str; 10] = [
    "bibliography",
    "references",
    "glossary",
    "bibliografia",
    "referencias",
    "referenciasbibliograficas",
    "glossario",
    "glosario",
    "bibliographie",
    "literaturverzeichnis",
];

const ENGLISH_CAPTIONS: [&str; 4] = ["figure", "table", "listing", "diagram"];

const NUMBERED_CAPTIONS: [&str; 9] = [
    "fig",
    "figura",
    "tabela",
    "tabla",
    "quadro",
    "listagem",
    "tableau",
    "abbildung",
    "tabelle",
];

pub fn opening_division(text: &str) -> Option<Division> {
    let (name, label) = opening_word(text)?;
    let find = |words: &[(&str, Division)]| {
        words
            .iter()
            .find(|(word, _)| *word == name)
            .map(|&(_, division)| division)
    };
    if let Some(division) = find(&ENGLISH_DIVISIONS) {
        return Some(division);
    }
    let division = find(&NUMBERED_DIVISIONS)?;
    let letter = label.len() == 1 && label.starts_with(|ch: char| ch.is_ascii_uppercase());
    let roman = !label.is_empty() && label.chars().all(|ch| "IVXLC".contains(ch));
    let lettered = match division {
        Division::Appendix => letter,
        _ => roman && (label.len() > 1 || "IVX".contains(label)),
    };
    (lettered || is_number(label)).then_some(division)
}

/// A label with an explicit separator names the caption itself, not a
/// reference such as "Figure 2 shows ...".
pub fn has_caption_label(text: &str) -> bool {
    let mut words = text.split_whitespace();
    let Some(name) = words.next() else {
        return false;
    };
    let Some(number) = words.next() else {
        return false;
    };
    let separated = number.ends_with(['.', ':', '-', '–', '—'])
        || matches!(words.next(), Some(":" | "-" | "–" | "—"));
    if !separated {
        return false;
    }
    let label = number.trim_end_matches(['.', ':', '-', '–', '—']);
    let roman = !label.is_empty() && label.chars().all(|c| "IVXLC".contains(c));
    if !is_number(label) && !roman {
        return false;
    }
    let name = folded(name);
    ENGLISH_CAPTIONS.contains(&name.as_str()) || NUMBERED_CAPTIONS.contains(&name.as_str())
}

pub fn has_table_caption_label(text: &str) -> bool {
    has_caption_label(text)
        && opening_word(text).is_some_and(|(name, _)| {
            matches!(
                name.as_str(),
                "table" | "tabela" | "tabla" | "quadro" | "tableau" | "tabelle"
            )
        })
}

pub fn opens_a_caption(text: &str) -> bool {
    opening_word(text).is_some_and(|(name, label)| {
        ENGLISH_CAPTIONS.contains(&name.as_str())
            || (NUMBERED_CAPTIONS.contains(&name.as_str())
                && (is_number(label) || has_caption_label(text)))
    })
}

pub fn is_contents_title(text: &str) -> bool {
    CONTENTS_TITLES.contains(&folded(text).as_str())
}

pub fn is_front_matter_title(text: &str) -> bool {
    FRONT_MATTER_TITLES.contains(&folded(text).as_str())
}

pub fn is_back_matter_title(text: &str) -> bool {
    let name = folded(text);
    BACK_MATTER_TITLES.contains(&name.as_str()) || INDEX_TITLES.contains(&name.as_str())
}

pub fn is_index_title(text: &str) -> bool {
    INDEX_TITLES.contains(&folded(text).as_str())
}

fn opening_word(text: &str) -> Option<(String, &str)> {
    let mut words = text.split_whitespace();
    let name = words.next()?;
    let label = words
        .next()?
        .trim_end_matches(['.', ':', ')', '-', '–', '—']);
    name.chars()
        .all(char::is_alphabetic)
        .then(|| (folded(name), label))
}

fn is_number(label: &str) -> bool {
    label.starts_with(|ch: char| ch.is_ascii_digit())
        && label.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
}

fn folded(text: &str) -> String {
    text.chars()
        .map(unstyled_char)
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .map(without_accent)
        .collect()
}

fn without_accent(ch: char) -> char {
    match ch {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        _ => ch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbered_divisions_are_known_in_several_languages() {
        for (text, division) in [
            ("Chapter 3", Division::Chapter),
            ("chapter three", Division::Chapter),
            ("Capítulo 1", Division::Chapter),
            ("CAPÍTULO 5. FUNÇÕES", Division::Chapter),
            ("Capitulo IV: Ponteiros", Division::Chapter),
            ("Chapitre 2 – Les types", Division::Chapter),
            ("Kapitel 7", Division::Chapter),
            ("Part II", Division::Part),
            ("Parte II", Division::Part),
            ("Appendix A", Division::Appendix),
            ("Apêndice A – Tabela ASCII", Division::Appendix),
            ("Anexo B", Division::Appendix),
            ("Section 4", Division::Section),
            ("Seção 2.1", Division::Section),
        ] {
            assert_eq!(opening_division(text), Some(division), "{text}");
        }
    }

    #[test]
    fn a_sentence_that_opens_with_such_a_word_is_not_a_division() {
        for text in [
            "Parte do programa fica na memória.",
            "Parte A",
            "Capítulo anterior",
            "Anexo ao contrato",
            "Section",
            "Capítulo",
            "Chapters",
        ] {
            assert_eq!(opening_division(text), None, "{text}");
        }
    }

    #[test]
    fn contents_titles_are_known_in_several_languages() {
        for text in [
            "Contents",
            "Table of Contents",
            "CONTENTS IN DETAIL",
            "Sumário",
            "SUMÁRIO",
            "Índice",
            "Conteúdo",
            "Tabla de contenido",
            "Table des matières",
            "Inhaltsverzeichnis",
        ] {
            assert!(is_contents_title(text), "{text}");
        }
        for text in ["Índice remissivo", "Index", "Sumário executivo", ""] {
            assert!(!is_contents_title(text), "{text}");
        }
    }

    #[test]
    fn matter_titles_and_captions_are_known_in_several_languages() {
        for text in [
            "Preface",
            "Prefácio",
            "AGRADECIMENTOS",
            "Introducción",
            "Avant-propos",
        ] {
            assert!(is_front_matter_title(text), "{text}");
        }
        for text in [
            "Bibliography",
            "Referências Bibliográficas",
            "Índice remissivo",
            "Glossário",
        ] {
            assert!(is_back_matter_title(text), "{text}");
        }
        for text in [
            "Figure 3",
            "Table of symbols",
            "Figura 2.1 – Memória",
            "Tabela 4:",
            "Quadro 1",
        ] {
            assert!(opens_a_caption(text), "{text}");
        }
        for text in ["Figura a seguir", "Tabela ASCII", "Quadro"] {
            assert!(!opens_a_caption(text), "{text}");
        }
    }
}
