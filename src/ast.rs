//! Abstract syntax tree produced by [`parse`](crate::parse) and consumed by
//! [`render_html`](crate::render_html).

/// A parsed document.
///
/// Dropping a `Document` is iterative, so arbitrarily deep trees (e.g. tens
/// of thousands of nested block quotes) never overflow the stack. Trees taken
/// out with [`Document::into_blocks`] lose that guarantee, as do the derived
/// `Clone`, `PartialEq` and `Debug` implementations, which recurse.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Document {
    blocks: Vec<Block>,
}

impl Document {
    /// The top-level blocks.
    #[must_use]
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// Mutable access to the top-level blocks.
    pub fn blocks_mut(&mut self) -> &mut Vec<Block> {
        &mut self.blocks
    }

    /// Takes the top-level blocks out of the document.
    #[must_use]
    pub fn into_blocks(mut self) -> Vec<Block> {
        std::mem::take(&mut self.blocks)
    }
}

impl From<Vec<Block>> for Document {
    fn from(blocks: Vec<Block>) -> Self {
        Self { blocks }
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        // Move children onto explicit stacks before each node is dropped, so
        // every node is dropped with no (deep) children left inside it.
        let mut blocks = std::mem::take(&mut self.blocks);
        let mut inlines = Vec::new();
        while let Some(block) = blocks.pop() {
            match block {
                Block::Paragraph(content) | Block::Heading { content, .. } => {
                    inlines.extend(content);
                }
                Block::BlockQuote(children) => blocks.extend(children),
                Block::List { items, .. } => blocks.extend(items.into_iter().flatten()),
                Block::ThematicBreak | Block::CodeBlock { .. } | Block::HtmlBlock(_) => {}
            }
        }
        while let Some(inline) = inlines.pop() {
            match inline {
                Inline::Emphasis(children) | Inline::Strong(children) => inlines.extend(children),
                Inline::Link(link) | Inline::Image(link) => inlines.extend(link.children),
                Inline::Text(_)
                | Inline::Code(_)
                | Inline::Html(_)
                | Inline::SoftBreak
                | Inline::HardBreak => {}
            }
        }
    }
}

/// A block-level element.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Block {
    /// A paragraph of inline content.
    Paragraph(Vec<Inline>),
    /// An ATX (`# Title`) or setext (`Title\n===`) heading.
    Heading {
        /// Heading level, `1..=6`.
        level: u8,
        /// Inline content.
        content: Vec<Inline>,
    },
    /// A thematic break (`---`, `***`, `___`).
    ThematicBreak,
    /// An indented or fenced code block.
    CodeBlock {
        /// The info string of a fenced block (unescaped), empty otherwise.
        /// Its first word is rendered as the `language-*` class.
        info: String,
        /// The code, including the final newline.
        literal: String,
    },
    /// A raw HTML block, emitted verbatim.
    HtmlBlock(String),
    /// A block quote (`> ...`).
    BlockQuote(Vec<Block>),
    /// A bullet or ordered list.
    List {
        /// Marker style and, for ordered lists, the start number.
        kind: ListKind,
        /// Tight lists render item paragraphs without `<p>` tags.
        tight: bool,
        /// The items, each a sequence of blocks.
        items: Vec<Vec<Block>>,
    },
}

/// The marker style of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ListKind {
    /// A bullet list; the marker is `b'-'`, `b'+'` or `b'*'`.
    Bullet(u8),
    /// An ordered list.
    Ordered {
        /// The number of the first item.
        start: u32,
        /// The delimiter after the number, `b'.'` or `b')'`.
        delimiter: u8,
    },
}

/// An inline element.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Inline {
    /// Literal text (entities and escapes already decoded).
    Text(String),
    /// A code span.
    Code(String),
    /// Emphasis (`*text*`), rendered as `<em>`.
    Emphasis(Vec<Inline>),
    /// Strong emphasis (`**text**`), rendered as `<strong>`.
    Strong(Vec<Inline>),
    /// A link (inline, reference or autolink).
    Link(Link),
    /// An image; its content is rendered as plain-text `alt`.
    Image(Link),
    /// Raw inline HTML, emitted verbatim.
    Html(String),
    /// A line ending inside a paragraph, rendered as a newline.
    SoftBreak,
    /// A hard line break (two trailing spaces or a backslash), rendered as `<br />`.
    HardBreak,
}

/// The target and content of a link or image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The percent-encoded destination URL.
    pub destination: String,
    /// The title, empty if none.
    pub title: String,
    /// The link text, or the image description.
    pub children: Vec<Inline>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_accessors() {
        let mut doc = Document::from(vec![Block::ThematicBreak]);
        assert_eq!(doc.blocks(), [Block::ThematicBreak]);
        doc.blocks_mut().push(Block::HtmlBlock("<hr>".into()));
        assert_eq!(doc.clone().into_blocks().len(), 2);
        assert_eq!(Document::default().blocks(), []);
    }

    #[test]
    fn dropping_deep_trees_does_not_overflow() {
        let depth = 200_000;
        let mut inline = Inline::Text("x".into());
        for i in 0..depth {
            inline = match i % 4 {
                0 => Inline::Emphasis(vec![inline]),
                1 => Inline::Strong(vec![inline]),
                2 => Inline::Link(Link {
                    destination: String::new(),
                    title: String::new(),
                    children: vec![inline, Inline::SoftBreak],
                }),
                _ => Inline::Image(Link {
                    destination: String::new(),
                    title: String::new(),
                    children: vec![inline, Inline::Code(String::new())],
                }),
            };
        }
        let mut block = Block::Paragraph(vec![inline]);
        for i in 0..depth {
            block = if i % 2 == 0 {
                Block::BlockQuote(vec![block, Block::ThematicBreak])
            } else {
                Block::List {
                    kind: ListKind::Bullet(b'-'),
                    tight: true,
                    items: vec![vec![block], vec![Block::HtmlBlock(String::new())]],
                }
            };
        }
        let heading = Block::Heading {
            level: 1,
            content: vec![Inline::Html(String::new()), Inline::HardBreak],
        };
        let code = Block::CodeBlock {
            info: String::new(),
            literal: String::new(),
        };
        drop(Document::from(vec![block, heading, code]));
    }
}
