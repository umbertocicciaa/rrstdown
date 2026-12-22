# rrstdown

[![CI](https://github.com/umbertocicciaa/rrstdown/actions/workflows/ci.yml/badge.svg)](https://github.com/umbertocicciaa/rrstdown/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/rrstdown.svg)](https://crates.io/crates/rrstdown)
[![docs.rs](https://docs.rs/rrstdown/badge.svg)](https://docs.rs/rrstdown)

A fast Markdown to HTML compiler that is fully compliant with
[CommonMark 0.31.2](https://spec.commonmark.org/0.31.2/): all 652 spec
examples pass. It ships as both a Rust library and a command-line tool, with
no runtime dependencies.

- Pathological inputs (unclosed delimiters, thousands of nested lists, …) are
  handled in linear time.
- Arbitrarily deep nesting is parsed, rendered and dropped without recursion,
  so it never overflows the stack.

## Command-line tool

### Install

```sh
# Prebuilt binary (Linux, macOS, Windows) via cargo-binstall
cargo binstall rrstdown

# Or build from source
cargo install rrstdown
```

Prebuilt archives with SHA-256 checksums are also attached to every
[GitHub Release](https://github.com/umbertocicciaa/rrstdown/releases), and a
container image is published to the GitHub Container Registry:

```sh
docker run --rm -v "$PWD:/work" --user "$(id -u):$(id -g)" \
  ghcr.io/umbertocicciaa/rrstdown README.md README.html
```

Release archives carry [build provenance attestations](https://docs.github.com/en/actions/security-for-github-actions/using-artifact-attestations);
verify one with `gh attestation verify <archive> --repo umbertocicciaa/rrstdown`.

### Usage

```sh
rrstdown <input.md> <output.html>
```

The input is read completely before the output is written, so both may be the
same file. Exit codes: `0` success, `1` I/O error, `2` wrong arguments.

## Library

```toml
[dependencies]
rrstdown = "0.1"
```

```rust
let html = rrstdown::compile("# Hello\n\nSome *emphasis*.");
assert_eq!(html, "<h1>Hello</h1>\n<p>Some <em>emphasis</em>.</p>\n");
```

To inspect or transform the document, parse it into a syntax tree first:

```rust
use rrstdown::Block;

let mut doc = rrstdown::parse("## Title");
for block in doc.blocks_mut() {
    if let Block::Heading { level, .. } = block {
        *level += 1;
    }
}
assert_eq!(rrstdown::render_html(doc.blocks()), "<h3>Title</h3>\n");
```

See the [API documentation](https://docs.rs/rrstdown) for details.

The minimum supported Rust version is 1.88.

## Development

```sh
cargo test        # unit tests, the CommonMark spec suite and CLI tests
cargo cov         # coverage report (needs `cargo install cargo-llvm-cov`)
cargo cov-html    # HTML coverage report in target/llvm-cov/html
```

Releases are described in [RELEASING.md](RELEASING.md).

## License

[MIT](LICENSE)
