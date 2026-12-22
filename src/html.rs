//! HTML rendering, byte-for-byte compatible with the CommonMark reference
//! renderer.
//!
//! Rendering walks the tree with an explicit stack instead of recursion, so
//! nesting depth is not limited by the call stack.

use std::fmt::Write;

use crate::ast::{Block, Inline, Link, ListKind};
use crate::text::push_escaped_html;

const HEADING_OPEN: [&str; 6] = ["<h1>", "<h2>", "<h3>", "<h4>", "<h5>", "<h6>"];
const HEADING_CLOSE: [&str; 6] = ["</h1>", "</h2>", "</h3>", "</h4>", "</h5>", "</h6>"];

/// Renders blocks (e.g. [`Document::blocks`](crate::Document::blocks)) as HTML.
#[must_use]
pub fn render_html(blocks: &[Block]) -> String {
    let mut renderer = Renderer::default();
    renderer.push_blocks(blocks, false);
    while let Some(step) = renderer.stack.pop() {
        renderer.step(step);
    }
    renderer.out
}

/// A pending unit of work. Steps are pushed in reverse order.
#[derive(Clone, Copy)]
enum Step<'a> {
    Block {
        block: &'a Block,
        tight: bool,
    },
    Inline(&'a Inline),
    /// Markup that is suppressed inside image alt text.
    Tag(&'static str),
    /// Ensure the output ends with a newline.
    Cr,
    /// Close an image (`alt` attribute, title, `/>`).
    ImageEnd(&'a Link),
}

#[derive(Default)]
struct Renderer<'a> {
    out: String,
    stack: Vec<Step<'a>>,
    /// Depth of image nesting; inside an image only alt text is written.
    in_image: usize,
}

impl<'a> Renderer<'a> {
    /// `tight` is true for the direct children of a tight list item.
    fn push_blocks(&mut self, blocks: &'a [Block], tight: bool) {
        self.stack.extend(
            blocks
                .iter()
                .rev()
                .map(|block| Step::Block { block, tight }),
        );
    }

    fn push_inlines(&mut self, inlines: &'a [Inline]) {
        self.stack.extend(inlines.iter().rev().map(Step::Inline));
    }

    fn cr(&mut self) {
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
    }

    fn escaped(&mut self, text: &str) {
        push_escaped_html(&mut self.out, text);
    }

    fn tag(&mut self, tag: &str) {
        if self.in_image == 0 {
            self.out.push_str(tag);
        }
    }

    fn step(&mut self, step: Step<'a>) {
        match step {
            Step::Block { block, tight } => self.block(block, tight),
            Step::Inline(inline) => self.inline(inline),
            Step::Tag(tag) => self.tag(tag),
            Step::Cr => self.cr(),
            Step::ImageEnd(link) => {
                self.in_image -= 1;
                if self.in_image == 0 {
                    self.out.push('"');
                    self.title(link);
                    self.out.push_str(" />");
                }
            }
        }
    }

    fn block(&mut self, block: &'a Block, tight: bool) {
        match block {
            Block::Paragraph(content) if tight => self.push_inlines(content),
            Block::Paragraph(content) => {
                self.cr();
                self.out.push_str("<p>");
                self.stack.extend([Step::Cr, Step::Tag("</p>")]);
                self.push_inlines(content);
            }
            Block::Heading { level, content } => {
                let index = usize::from(level.clamp(&1, &6) - 1);
                self.cr();
                self.out.push_str(HEADING_OPEN[index]);
                self.stack
                    .extend([Step::Cr, Step::Tag(HEADING_CLOSE[index])]);
                self.push_inlines(content);
            }
            Block::ThematicBreak => {
                self.cr();
                self.out.push_str("<hr />");
                self.cr();
            }
            Block::CodeBlock { info, literal } => {
                self.cr();
                self.out.push_str("<pre><code");
                if let Some(language) = info.split_ascii_whitespace().next() {
                    self.out.push_str(" class=\"language-");
                    self.escaped(language);
                    self.out.push('"');
                }
                self.out.push('>');
                self.escaped(literal);
                self.out.push_str("</code></pre>");
                self.cr();
            }
            Block::HtmlBlock(html) => {
                self.cr();
                self.out.push_str(html);
                self.cr();
            }
            Block::BlockQuote(children) => {
                self.cr();
                self.out.push_str("<blockquote>");
                self.cr();
                self.stack
                    .extend([Step::Cr, Step::Tag("</blockquote>"), Step::Cr]);
                self.push_blocks(children, false);
            }
            Block::List { kind, tight, items } => {
                self.cr();
                let close = match kind {
                    ListKind::Ordered { start, .. } => {
                        if *start == 1 {
                            self.out.push_str("<ol>");
                        } else {
                            let _ = write!(self.out, "<ol start=\"{start}\">");
                        }
                        "</ol>"
                    }
                    ListKind::Bullet(_) => {
                        self.out.push_str("<ul>");
                        "</ul>"
                    }
                };
                self.cr();
                self.stack.extend([Step::Cr, Step::Tag(close), Step::Cr]);
                for item in items.iter().rev() {
                    self.stack.extend([Step::Cr, Step::Tag("</li>")]);
                    self.push_blocks(item, *tight);
                    self.stack.push(Step::Tag("<li>"));
                }
            }
        }
    }

    fn inline(&mut self, inline: &'a Inline) {
        match inline {
            Inline::Text(text) => self.escaped(text),
            Inline::Code(code) => {
                self.tag("<code>");
                self.escaped(code);
                self.tag("</code>");
            }
            Inline::Emphasis(children) => {
                self.tag("<em>");
                self.stack.push(Step::Tag("</em>"));
                self.push_inlines(children);
            }
            Inline::Strong(children) => {
                self.tag("<strong>");
                self.stack.push(Step::Tag("</strong>"));
                self.push_inlines(children);
            }
            Inline::Link(link) => {
                if self.in_image == 0 {
                    self.out.push_str("<a href=\"");
                    self.escaped(&link.destination);
                    self.out.push('"');
                    self.title(link);
                    self.out.push('>');
                }
                self.stack.push(Step::Tag("</a>"));
                self.push_inlines(&link.children);
            }
            Inline::Image(link) => {
                if self.in_image == 0 {
                    self.out.push_str("<img src=\"");
                    self.escaped(&link.destination);
                    self.out.push_str("\" alt=\"");
                }
                self.in_image += 1;
                self.stack.push(Step::ImageEnd(link));
                self.push_inlines(&link.children);
            }
            Inline::Html(html) => self.out.push_str(html),
            Inline::SoftBreak => self.out.push('\n'),
            Inline::HardBreak => {
                self.tag("<br />");
                self.cr();
            }
        }
    }

    fn title(&mut self, link: &Link) {
        if !link.title.is_empty() {
            self.out.push_str(" title=\"");
            self.escaped(&link.title);
            self.out.push('"');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Inline {
        Inline::Text(s.into())
    }

    fn link(title: &str, children: Vec<Inline>) -> Link {
        Link {
            destination: "/a&b".into(),
            title: title.into(),
            children,
        }
    }

    #[test]
    fn empty() {
        assert_eq!(render_html(&[]), "");
    }

    #[test]
    fn leaf_blocks() {
        let blocks = [
            Block::Heading {
                level: 2,
                content: vec![text("h")],
            },
            Block::ThematicBreak,
            Block::CodeBlock {
                info: "rust extra".into(),
                literal: "<x>\n".into(),
            },
            Block::CodeBlock {
                info: String::new(),
                literal: String::new(),
            },
            Block::HtmlBlock("<div>".into()),
        ];
        assert_eq!(
            render_html(&blocks),
            "<h2>h</h2>\n<hr />\n<pre><code class=\"language-rust\">&lt;x&gt;\n</code></pre>\n\
             <pre><code></code></pre>\n<div>\n"
        );
    }

    #[test]
    fn lists() {
        let items = vec![vec![Block::Paragraph(vec![text("a")])], vec![]];
        let tight = Block::List {
            kind: ListKind::Ordered {
                start: 3,
                delimiter: b'.',
            },
            tight: true,
            items: items.clone(),
        };
        assert_eq!(
            render_html(&[tight]),
            "<ol start=\"3\">\n<li>a</li>\n<li></li>\n</ol>\n"
        );
        let loose = Block::List {
            kind: ListKind::Bullet(b'-'),
            tight: false,
            items,
        };
        assert_eq!(
            render_html(&[loose]),
            "<ul>\n<li>\n<p>a</p>\n</li>\n<li></li>\n</ul>\n"
        );
    }

    #[test]
    fn block_quote() {
        let quote = Block::BlockQuote(vec![Block::Paragraph(vec![text("q")])]);
        assert_eq!(
            render_html(&[quote]),
            "<blockquote>\n<p>q</p>\n</blockquote>\n"
        );
    }

    #[test]
    fn inlines() {
        let content = vec![
            Inline::Code("<c>".into()),
            Inline::Emphasis(vec![text("e")]),
            Inline::Strong(vec![text("s")]),
            Inline::Link(link("t\"", vec![text("l")])),
            Inline::Html("<b>".into()),
            Inline::SoftBreak,
            Inline::HardBreak,
            text("x"),
        ];
        assert_eq!(
            render_html(&[Block::Paragraph(content)]),
            "<p><code>&lt;c&gt;</code><em>e</em><strong>s</strong>\
             <a href=\"/a&amp;b\" title=\"t&quot;\">l</a><b>\n<br />\nx</p>\n"
        );
    }

    #[test]
    fn image_alt_text_is_plain() {
        let image = Inline::Image(link(
            "t",
            vec![
                Inline::Emphasis(vec![text("a")]),
                Inline::Code("c".into()),
                Inline::Link(link("", vec![text("l")])),
                Inline::Image(link("", vec![text("i")])),
                Inline::HardBreak,
            ],
        ));
        assert_eq!(
            render_html(&[Block::Paragraph(vec![image])]),
            "<p><img src=\"/a&amp;b\" alt=\"acli\n\" title=\"t\" /></p>\n"
        );
    }
}
