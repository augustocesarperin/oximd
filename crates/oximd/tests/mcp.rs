use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::Value;

#[test]
fn the_program_serves_the_folder_it_is_given() {
    let library = std::env::temp_dir().join(format!("oximd-served-{}", std::process::id()));
    fs::create_dir(&library).unwrap();
    let mut server = Command::new(env!("CARGO_BIN_EXE_oximd"))
        .arg("--mcp")
        .arg(&library)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let question = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
    writeln!(server.stdin.take().unwrap(), "{question}").unwrap();
    let output = server.wait_with_output().unwrap();
    fs::remove_dir_all(&library).unwrap();

    let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(output.status.success());
    assert_eq!(answer["result"]["serverInfo"]["name"], "oximd");
    let instructions = answer["result"]["instructions"].as_str().unwrap();
    assert!(instructions.contains(library.to_str().unwrap()));
}
