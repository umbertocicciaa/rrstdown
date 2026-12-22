//! Command-line handling for the `rrstdown` binary.

use rrstdown::compile;
use std::error::Error;
use std::fs;
use std::path::PathBuf;

pub(crate) const USAGE: &str = "usage: rrstdown <input.md> <output.html>";

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Config {
    pub input: PathBuf,
    pub output: PathBuf,
}

impl Config {
    /// Builds a config from `std::env::args()`-style arguments (program name first).
    pub(crate) fn build(mut args: impl Iterator<Item = String>) -> Result<Self, &'static str> {
        args.next();
        let (Some(input), Some(output), None) = (args.next(), args.next(), args.next()) else {
            return Err(USAGE);
        };
        Ok(Self {
            input: input.into(),
            output: output.into(),
        })
    }
}

/// Reads the input fully before creating the output, so using the same path
/// for both is safe.
pub(crate) fn run(config: &Config) -> Result<(), Box<dyn Error>> {
    let markdown = fs::read_to_string(&config.input)?;
    fs::write(&config.output, compile(&markdown))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::path::Path;

    fn args(list: &[&str]) -> impl Iterator<Item = String> {
        list.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .into_iter()
    }

    fn temp_path(name: &str) -> PathBuf {
        env::temp_dir().join(format!("rrstdown-cli-{}-{name}", std::process::id()))
    }

    #[test]
    fn build_ok() {
        assert_eq!(
            Config::build(args(&["bin", "in.md", "out.html"])),
            Ok(Config {
                input: "in.md".into(),
                output: "out.html".into(),
            })
        );
    }

    #[test]
    fn build_wrong_arg_count() {
        assert_eq!(Config::build(args(&[])), Err(USAGE));
        assert_eq!(Config::build(args(&["bin"])), Err(USAGE));
        assert_eq!(Config::build(args(&["bin", "in.md"])), Err(USAGE));
        assert_eq!(Config::build(args(&["bin", "a", "b", "c"])), Err(USAGE));
    }

    #[test]
    fn run_compiles_file() {
        let input = temp_path("in.md");
        let output = temp_path("out.html");
        fs::write(&input, "# Hi").unwrap();
        run(&Config {
            input: input.clone(),
            output: output.clone(),
        })
        .unwrap();
        assert_eq!(fs::read_to_string(&output).unwrap(), "<h1>Hi</h1>\n");
        fs::remove_file(input).unwrap();
        fs::remove_file(output).unwrap();
    }

    #[test]
    fn run_same_input_and_output_does_not_lose_data() {
        let path = temp_path("same.md");
        fs::write(&path, "*hi*").unwrap();
        run(&Config {
            input: path.clone(),
            output: path.clone(),
        })
        .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "<p><em>hi</em></p>\n");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn run_missing_input_does_not_create_output() {
        let output = temp_path("never.html");
        let result = run(&Config {
            input: temp_path("missing.md"),
            output: output.clone(),
        });
        assert!(result.is_err());
        assert!(!Path::new(&output).exists());
    }
}
