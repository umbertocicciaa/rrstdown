//! A [CommonMark 0.31.2](https://spec.commonmark.org/0.31.2/) compliant
//! Markdown-to-HTML compiler, passing all 652 spec examples.
//!
//! # Usage
//!
//! Convert a string in one call:
//!
//! ```
//! let html = rrstdown::compile("# Hello\n\nSome *emphasis* and a [link](https://example.com).");
//! assert_eq!(
//!     html,
//!     "<h1>Hello</h1>\n<p>Some <em>emphasis</em> and a <a href=\"https://example.com\">link</a>.</p>\n"
//! );
//! ```
//!
//! Or parse to a syntax tree, inspect or modify it, then render it:
//!
//! ```
//! use rrstdown::{Block, Inline};
//!
//! let mut doc = rrstdown::parse("## Title\n\ntext");
//! for block in doc.blocks_mut() {
//!     if let Block::Heading { level, .. } = block {
//!         *level += 1;
//!     }
//! }
//! assert_eq!(rrstdown::render_html(doc.blocks()), "<h3>Title</h3>\n<p>text</p>\n");
//! ```
//!
//! Parsing, rendering and dropping a [`Document`] never recurse, so
//! arbitrarily deep input is safe on the default stack.

mod ast;
mod block;
mod entities;
mod html;
mod inline;
mod scan;
mod text;
mod unicode_tables;

pub use ast::{Block, Document, Inline, Link, ListKind};
pub use html::render_html;

/// Parses CommonMark source into a [`Document`].
#[must_use]
pub fn parse(markdown: &str) -> Document {
    Document::from(block::parse_document(markdown))
}

/// Compiles CommonMark source to HTML.
#[must_use]
pub fn compile(markdown: &str) -> String {
    render_html(parse(markdown).blocks())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_to_end() {
        let md = "# Title\n\nHello **world** and *rust*.\n---\n  - - -  \n***\n___\nfoo---bar\n";
        assert_eq!(
            compile(md),
            "<h1>Title</h1>\n\
             <h2>Hello <strong>world</strong> and <em>rust</em>.</h2>\n\
             <hr />\n\
             <hr />\n\
             <hr />\n\
             <p>foo---bar</p>\n"
        );
    }

    #[test]
    fn deep_nesting_on_a_small_stack() {
        // Test threads have a 2 MiB stack; recursion this deep would overflow.
        let depth = 100_000;
        let quotes = ">".repeat(depth) + " a";
        assert_eq!(compile(&quotes).matches("<blockquote>").count(), depth);
        let emphasis = format!("{}a{}", "*".repeat(depth), "*".repeat(depth));
        assert_eq!(compile(&emphasis).matches("<strong>").count(), depth / 2);
    }
}
