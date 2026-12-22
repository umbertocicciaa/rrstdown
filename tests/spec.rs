//! Runs every example of the CommonMark 0.31.2 spec (`tests/spec/spec.json`).

use std::fmt::Write;

use serde_json::Value;

struct Example {
    number: u64,
    section: String,
    markdown: String,
    html: String,
}

fn examples() -> Vec<Example> {
    let json: Value =
        serde_json::from_str(include_str!("spec/spec.json")).expect("valid spec.json");
    json.as_array()
        .expect("array of examples")
        .iter()
        .map(|e| Example {
            number: e["example"].as_u64().expect("example number"),
            section: e["section"].as_str().expect("section").to_owned(),
            markdown: e["markdown"].as_str().expect("markdown").to_owned(),
            html: e["html"].as_str().expect("html").to_owned(),
        })
        .collect()
}

#[test]
fn commonmark_spec() {
    let examples = examples();
    assert_eq!(examples.len(), 652);
    let mut report = String::new();
    let mut failures = 0;
    for example in &examples {
        let actual = rrstdown::compile(&example.markdown);
        if actual != example.html {
            failures += 1;
            let _ = writeln!(
                report,
                "--- example {} ({})\nmarkdown: {:?}\nexpected: {:?}\nactual:   {:?}\n",
                example.number, example.section, example.markdown, example.html, actual
            );
        }
    }
    assert!(
        failures == 0,
        "{failures}/{} spec examples failed:\n{report}",
        examples.len()
    );
}
