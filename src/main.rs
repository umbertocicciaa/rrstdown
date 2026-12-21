use rrstdown::compile;
use std::env;
use std::error::Error;
use std::fs::File;
use std::io::{Read, Write};
use std::process;

// Cli
struct Config {
    input_file_path: String,
    output_file_path: String,
}

impl Config {
    fn build(args: &[String]) -> Result<Config, &'static str> {
        if args.len() < 3 {
            return Err("Not enough arguments");
        }
        let input_file_path = args[1].clone();
        let output_file_path = args[2].clone();
        Ok(Config {
            input_file_path: input_file_path,
            output_file_path: output_file_path,
        })
    }
}

fn run(config: &Config) -> Result<(), Box<dyn Error>> {
    let mut file = File::open(&config.input_file_path)?;
    let mut output_file = File::create(&config.output_file_path)?;

    let mut markdown = String::new();
    file.read_to_string(&mut markdown)?;

    let html = compile(&markdown);

    output_file.write_all(html.as_bytes())?;
    Ok(())
}

// main
fn main() {
    let args: Vec<String> = env::args().collect();

    let config = Config::build(&args).unwrap_or_else(|err| {
        eprintln!("Problem parsing arguments: {err}");
        process::exit(1);
    });

    if let Err(e) = run(&config) {
        eprintln!("Application error: {e}");
        process::exit(1);
    }
}
