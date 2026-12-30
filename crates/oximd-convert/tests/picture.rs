use std::path::Path;

use oximd_convert::convert_path;
use oximd_core::Options;
use oximd_document::PageImages;

#[test]
fn a_photo_of_a_page_is_read_without_being_asked_to() {
    let folder = std::env::temp_dir().join(format!("oximd-photo-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/dummy.pdf");
    let page = PageImages::open(&source.to_string_lossy(), None, 150.0)
        .unwrap()
        .image(0)
        .unwrap();
    for name in ["page.png", "a name without an ending"] {
        let (photo, text) = (folder.join(name), folder.join("page.md"));
        page.pixels
            .save_with_format(&photo, image::ImageFormat::Png)
            .unwrap();
        let photo = photo.to_string_lossy();
        let markdown = convert_path(&photo, &text.to_string_lossy(), None, Options::default());
        let written = std::fs::read_to_string(&text).unwrap();
        assert!(written.contains("Dummy PDF file"), "{name}: {markdown:?}");
    }
    std::fs::remove_dir_all(&folder).unwrap();
}
