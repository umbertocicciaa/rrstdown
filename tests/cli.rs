//! End-to-end tests for the `rrstdown` binary.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_rrstdown"))
}

fn temp_path(name: &str) -> PathBuf {
    env::temp_dir().join(format!("rrstdown-it-{}-{name}", std::process::id()))
}

#[test]
fn converts_file() {
    let input = temp_path("in.md");
    let output = temp_path("out.html");
    fs::write(&input, "# T\n\n**b**\n").unwrap();

    let status = bin().arg(&input).arg(&output).status().unwrap();

    assert!(status.success());
    assert_eq!(
        fs::read_to_string(&output).unwrap(),
        "<h1>T</h1>\n<p><strong>b</strong></p>\n"
    );
    fs::remove_file(input).unwrap();
    fs::remove_file(output).unwrap();
}

#[test]
fn missing_arguments_prints_usage() {
    let out = bin().output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("usage:"));
}

#[test]
fn missing_input_file_fails() {
    let out = bin()
        .arg(temp_path("does-not-exist.md"))
        .arg(temp_path("unused.html"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).starts_with("rrstdown:"));
}
