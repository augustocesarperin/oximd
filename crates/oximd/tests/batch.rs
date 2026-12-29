use oximd_core::run_bounded;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

#[test]
fn a_folder_asks_for_the_batch_option_and_an_empty_one_is_named() {
    let dir = std::env::temp_dir().join(format!("oximd-empty-batch-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let run = |options: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_oximd"));
        let output = command.arg(&dir).args(options).output().unwrap();
        let said = String::from_utf8(output.stderr).unwrap();
        (output.status.success(), said)
    };
    let (alone, batch) = (run(&[]), run(&["--batch"]));
    fs::remove_dir_all(&dir).unwrap();

    assert!(!alone.0 && alone.1.contains("add --batch"), "{alone:?}");
    assert!(batch.0 && batch.1.contains("no document in"), "{batch:?}");
}

#[test]
fn a_folder_gives_the_same_text_however_many_files_go_at_once() {
    let out = std::env::temp_dir().join(format!("oximd-same-batch-{}", std::process::id()));
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let texts = |name: &str, options: &[&str]| -> BTreeMap<OsString, String> {
        let written = out.join(name);
        Command::new(env!("CARGO_BIN_EXE_oximd"))
            .arg(&fixtures)
            .args(["--batch", "--no-cache", "--output"])
            .arg(&written)
            .args(options)
            .output()
            .unwrap();
        fs::read_dir(&written)
            .unwrap()
            .map(|entry| entry.unwrap())
            .map(|entry| (entry.file_name(), fs::read_to_string(entry.path()).unwrap()))
            .collect()
    };
    let one = texts("one", &["--workers", "1"]);
    let several = texts("several", &[]);
    fs::remove_dir_all(&out).unwrap();

    assert!(one.len() > 4, "{:?}", one.keys());
    assert_eq!(one, several);
}

#[test]
fn parallel_pdfs_can_share_a_cold_layout_model() {
    let dir = std::env::temp_dir().join(format!("oximd-cold-batch-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/dummy.pdf");
    for i in 0..7 {
        fs::copy(&source, dir.join(format!("{i}.pdf"))).unwrap();
    }

    let output = run_bounded(
        Command::new(env!("CARGO_BIN_EXE_oximd")).arg(&dir).args([
            "--batch",
            "--workers",
            "2",
            "--mode",
            "ai",
            "--no-cache",
        ]),
        Duration::from_secs(20),
    );
    let complete = (0..7).all(|i| {
        fs::read_to_string(dir.join(format!("{i}.md")))
            .is_ok_and(|text| text.contains("Dummy PDF file"))
    });
    fs::remove_dir_all(&dir).unwrap();
    let output = output.expect("a parallel batch should finish without waiting on itself");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(complete);
}
