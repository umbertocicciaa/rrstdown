# rrstdown

[![CI](https://github.com/umbertocicciaa/rrstdown/actions/workflows/ci.yml/badge.svg)](https://github.com/umbertocicciaa/rrstdown/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/rrstdown.svg)](https://crates.io/crates/rrstdown)
[![docs.rs](https://docs.rs/rrstdown/badge.svg)](https://docs.rs/rrstdown)

A fast Markdown to HTML library for Rust that is fully compliant with
[CommonMark 0.31.2](https://spec.commonmark.org/0.31.2/): all 652 spec
examples pass. It has no dependencies.

- Pathological inputs (unclosed delimiters, thousands of nested lists, …) are
  handled in linear time.
- Arbitrarily deep nesting is parsed, rendered and dropped without recursion,
  so it never overflows the stack.

Looking for a command-line tool? See
[rrstdown-cli](https://github.com/umbertocicciaa/rrstdown-cli).

## Usage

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
cargo test        # unit tests, doc tests and the CommonMark spec suite
cargo cov         # coverage report (needs `cargo install cargo-llvm-cov`)
cargo cov-html    # HTML coverage report in target/llvm-cov/html
```

Releases are described in [RELEASING.md](RELEASING.md).

## License

[MIT](LICENSE)
