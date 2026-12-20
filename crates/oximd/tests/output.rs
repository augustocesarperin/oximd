use std::path::Path;
use std::process::Command;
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
