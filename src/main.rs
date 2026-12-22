//! `rrstdown <input.md> <output.html>`: compiles a CommonMark file to HTML.

mod cli;

use std::env;
use std::process;

fn main() {
    let config = cli::Config::build(env::args()).unwrap_or_else(|err| {
        eprintln!("{err}");
        process::exit(2);
    });

    if let Err(err) = cli::run(&config) {
        eprintln!("rrstdown: {err}");
        process::exit(1);
    }
}
