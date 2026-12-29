use super::package::{Package, Relation};
use crate::extraction::asset_destination;
use crate::extraction::assets::{Assets, ImageUse};
use crate::extraction::inline::link_destination;

pub(super) struct Pictures<'a> {
    assets: &'a mut Assets,
}

impl<'a> Pictures<'a> {
    pub(super) fn new(assets: &'a mut Assets) -> Self {
        Self { assets }
    }

    pub(super) fn markdown(
        &mut self,
        package: &mut Package,
        picture: &Relation,
        about: &str,
    ) -> Option<String> {
        let about = description(about);
        if picture.is_external {
            let link = link_destination(&picture.target);
            return link
                .starts_with("http")
                .then(|| format!("![{about}]({link})"));
        }
        let saved = self
            .assets
            .resolve("", &picture.target, ImageUse::Asset, |part| {
                package.part(part).ok().flatten()
            });
        let link = match saved {
            Some(link) => asset_destination(&link),
            None if about.is_empty() => return None,
            None => link_destination(picture.target.rsplit('/').next()?),
        };
        Some(format!("![{about}]({link})"))
    }
}

/// Nobody described a picture that carries only quotes or the name of its file.
fn description(about: &str) -> String {
    const ENDINGS: [&str; 10] = [
        "png", "jpg", "jpeg", "gif", "bmp", "emf", "wmf", "tif", "tiff", "svg",
    ];
    let about = about.replace(['[', ']'], " ");
    let about = about.split_whitespace().collect::<Vec<_>>().join(" ");
    let is_a_file = about.rsplit_once('.').is_some_and(|(_, ending)| {
        ENDINGS
            .iter()
            .any(|known| ending.eq_ignore_ascii_case(known))
    });
    if is_a_file || !about.contains(char::is_alphanumeric) {
        return String::new();
    }
    about
}

#[cfg(test)]
mod tests {
    use super::description;

    #[test]
    fn a_picture_is_described_by_words_and_not_by_the_name_of_its_file() {
        assert_eq!(description("A map\n of [old] Rome."), "A map of old Rome.");
        for name in ["\"\"", " ", "C:\\Users\\a b\\7_02 figure.JPG", "image1.png"] {
            assert_eq!(description(name), "", "{name}");
        }
    }
}
