use oximd_core::run_bounded;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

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
