use std::fs;
use std::path::Path;

use oximd_convert::{convert_path, has_pages};
use oximd_core::Options;

#[test]
fn the_original_stands_beside_its_markdown_and_the_markdown_stays_as_it_was() {
    let folder = std::env::temp_dir().join(format!("oximd-compare-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let source = "../../fixtures/table-ambiguous-review.pdf";
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(source);
    let convert = |name: &str, compare: bool| {
        let output = folder.join(name);
        let options = Options {
            compare,
            ..Options::default()
        };
        convert_path(
            &source.to_string_lossy(),
            &output.to_string_lossy(),
            None,
            options,
        )
        .unwrap()
    };
    let (plain, compared) = (convert("plain.md", false), convert("beside.md", true));
    let page = fs::read_to_string(folder.join("beside.compare.html")).unwrap();
    let without = folder.join("plain.compare.html").exists();
    let web = folder.join("web.html");
    fs::write(&web, "<html><body><p>No pages here.</p></body></html>").unwrap();
    let options = Options {
        compare: true,
        ..Options::default()
    };
    let output = folder.join("web.md");
    let from_web = convert_path(
        &web.to_string_lossy(),
        &output.to_string_lossy(),
        None,
        options,
    );
    let web_has_pages = has_pages(&web);
    fs::remove_dir_all(&folder).unwrap();

    assert_eq!(plain, compared);
    assert!(!without && !web_has_pages && has_pages(&source));
    assert!(from_web.unwrap().contains("No pages here."));
    assert!(page.contains("src=\"data:image/jpeg;base64,/9j/"));
    assert!(
        page.contains("doubtful page") && page.contains("<p>"),
        "{page:.400}"
    );
    assert!(!page.contains("{{"));
    let row = plain.lines().find(|line| line.starts_with('|')).unwrap();
    assert!(
        page.contains(&format!("<span class=\"table\">{row}</span>")),
        "{row}"
    );
}
