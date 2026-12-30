use std::path::Path;
use std::process::{Command, Stdio};
use std::{fs, io};

#[test]
fn a_reader_that_stops_listening_does_not_stop_the_program() {
    let dir = std::env::temp_dir().join(format!("oximd-closed-output-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let markdown = dir.join("dummy.md");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/dummy.pdf");
    let run = |args: &[&std::ffi::OsStr]| {
        let (reader, writer) = io::pipe().unwrap();
        drop(reader);
        Command::new(env!("CARGO_BIN_EXE_oximd"))
            .args(args)
            .stdout(writer)
            .output()
            .unwrap()
    };

    let printed = run(&["--setup".as_ref()]);
    let converted = run(&[
        source.as_ref(),
        "--no-cache".as_ref(),
        "-o".as_ref(),
        markdown.as_ref(),
    ]);
    let is_written = markdown.exists();
    fs::remove_dir_all(&dir).unwrap();

    for output in [printed, converted] {
        let messages = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{messages}");
        assert_eq!(messages, "");
    }
    assert!(is_written);
}

#[test]
fn the_name_alone_and_an_unknown_file_say_what_the_program_reads() {
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_oximd"))
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success(), "{output:?}");
        String::from_utf8(output.stderr).unwrap()
    };
    let alone = run(&[]);
    assert!(alone.contains("oximd book.pdf"), "{alone}");
    let unknown = run(&[concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")]);
    assert!(
        unknown.contains("Word") && unknown.contains("EPUB"),
        "{unknown}"
    );
}

#[test]
fn a_page_without_text_is_told_in_the_terminal_too() {
    let dir = std::env::temp_dir().join(format!("oximd-no-text-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let scan = dir.join("scan.pdf");
    let pdf = "%PDF-1.4\n\
        1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
        2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
        3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj\n\
        trailer<</Root 1 0 R/Size 4>>\n%%EOF\n";
    fs::write(&scan, pdf).unwrap();
    let run = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_oximd"));
        command.env("OXIMD_CACHE_DIR", dir.join("cache"));
        command.arg(&scan).output().unwrap()
    };
    let (converted, cached) = (run(), run());
    fs::remove_dir_all(&dir).unwrap();

    for output in [converted, cached] {
        let messages = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{output:?}");
        assert!(messages.contains("No text extracted."), "{output:?}");
    }
}

#[test]
fn a_document_can_come_from_a_pipe_and_go_to_one() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/dummy.pdf");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_oximd"))
            .args(args)
            .stdin(Stdio::from(fs::File::open(&source).unwrap()))
            .output()
            .unwrap()
    };
    let named = source.to_string_lossy();
    for args in [
        &["-"][..],
        &[&named, "-o", "-"],
        &["-", "-o", "-", "--fast"],
    ] {
        let output = run(args);
        assert_eq!(output.stdout, b"# Dummy PDF file\n", "{args:?} {output:?}");
        assert!(output.stderr.is_empty(), "{args:?} {output:?}");
    }
    let output = run(&["-", "--export-json"]);
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success() && output.stdout.is_empty());
    assert!(message.contains("name a file with -o"), "{message}");
}
