use std::path::{Path, PathBuf};

use oximd_convert::convert_path;
use oximd_core::{Mode, OcrMode, Options};
use oximd_document::{PageImages, save_picture_as_pdf};

fn scan_of_the_fixture(folder: &Path) -> PathBuf {
    std::fs::create_dir_all(folder).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/dummy.pdf");
    let (picture, scan) = (folder.join("page.png"), folder.join("scan.pdf"));
    let pages = PageImages::open(&source.to_string_lossy(), None, 200.0).unwrap();
    pages.image(0).unwrap().pixels.save(&picture).unwrap();
    save_picture_as_pdf(&picture, &scan).unwrap();
    scan
}

#[test]
fn a_scan_is_read_without_being_asked_to_and_left_alone_when_asked() {
    let folder = std::env::temp_dir().join(format!("oximd-scan-{}", std::process::id()));
    let scan = scan_of_the_fixture(&folder);
    let read = |options: Options| {
        let output = folder.join("scan.md");
        convert_path(
            &scan.to_string_lossy(),
            &output.to_string_lossy(),
            None,
            options,
        )
        .unwrap()
    };
    let by_default = read(Options::default());
    let off = read(Options {
        ocr_mode: OcrMode::Off,
        ..Options::of(Mode::Clean)
    });
    std::fs::remove_dir_all(&folder).unwrap();

    assert!(by_default.contains("Dummy PDF file"), "{by_default}");
    assert!(!by_default.contains("--ocr auto"), "{by_default}");
    assert!(off.contains("Try `--ocr auto`"), "{off}");
}
