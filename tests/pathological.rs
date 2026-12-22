//! Inputs that are quadratic (or worse), or that nest deeply enough to
//! overflow the stack, in naive implementations. Each test would take minutes
//! or crash if the corresponding safeguard regressed.

use std::env;
use std::fmt::Write;
use std::fs;
use std::process::Command;
use std::time::{Duration, Instant};

const BUDGET: Duration = Duration::from_secs(10);

/// Compiles on the current (2 MiB test) thread, failing if it takes longer
/// than [`BUDGET`]. Deep nesting must not need a larger stack.
fn timed_compile(markdown: &str) -> String {
    let start = Instant::now();
    let html = rrstdown::compile(markdown);
    assert!(start.elapsed() < BUDGET, "took {:?}", start.elapsed());
    html
}

#[test]
fn deeply_nested_lists() {
    let depth = 2000;
    let markdown = (0..depth).fold(String::new(), |mut md, i| {
        let _ = writeln!(md, "{}- a", "  ".repeat(i));
        md
    });
    let html = timed_compile(&markdown);
    assert_eq!(html.matches("<ul>").count(), depth);
}

#[test]
fn many_reference_definitions() {
    let count = 50_000;
    let mut markdown = (0..count).fold(String::new(), |mut md, i| {
        let _ = writeln!(md, "[{i}]: /u{i}");
        md
    });
    markdown.push_str("[49999]");
    assert_eq!(
        timed_compile(&markdown),
        "<p><a href=\"/u49999\">49999</a></p>\n"
    );
}

#[test]
fn unmatched_delimiters_and_brackets() {
    let n = 50_000;
    for markdown in [
        "*a _b ".repeat(n),
        "[a".repeat(n),
        "![a".repeat(n),
        "`a ``b ".repeat(n),
        "<a ".repeat(n),
        format!("[a]({}", "(".repeat(n)),
    ] {
        timed_compile(&markdown);
    }
}

#[test]
fn many_distinct_backtick_runs() {
    let markdown: String = (1..2000).map(|i| "`".repeat(i) + " ").collect();
    timed_compile(&markdown);
}

#[test]
fn deep_nesting_through_the_cli() {
    let input = env::temp_dir().join(format!("rrstdown-deep-{}.md", std::process::id()));
    let output = input.with_extension("html");
    fs::write(&input, ">".repeat(100_000) + " a").unwrap();

    let status = Command::new(env!("CARGO_BIN_EXE_rrstdown"))
        .arg(&input)
        .arg(&output)
        .status()
        .unwrap();

    assert!(status.success());
    let html = fs::read_to_string(&output).unwrap();
    assert_eq!(html.matches("<blockquote>").count(), 100_000);
    fs::remove_file(input).unwrap();
    fs::remove_file(output).unwrap();
}
