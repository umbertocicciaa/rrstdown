//! Block-level parsing.
//!
//! Implements the two-phase CommonMark algorithm: each line is fed through
//! the chain of open container blocks (block quotes, lists, items), which
//! either continue or get closed; then new block starts are tried, and the
//! rest of the line is added to the innermost open leaf block. When all lines
//! are consumed, link reference definitions are known and the inline content
//! of paragraphs and headings is parsed.

use crate::ast::{Block, ListKind};
use crate::inline::{RefMap, parse_inlines, parse_reference};
use crate::scan;

/// Indentation (in columns) that makes a line an indented code block.
const CODE_INDENT: usize = 4;
/// Index of the document node in the arena.
const DOCUMENT: usize = 0;

/// Parses a complete Markdown document into blocks.
#[must_use]
pub(crate) fn parse_document(input: &str) -> Vec<Block> {
    let mut parser = BlockParser::new();
    let mut lines = LineSplitter::new(input).peekable();
    while let Some(line) = lines.next() {
        // A final line ending does not start another (empty) line.
        if line.is_empty() && lines.peek().is_none() && !input.is_empty() {
            break;
        }
        parser.incorporate_line(line);
    }
    parser.finish()
}

/// Splits on `\n`, `\r\n` and `\r`.
struct LineSplitter<'a> {
    rest: Option<&'a str>,
}

impl<'a> LineSplitter<'a> {
    fn new(input: &'a str) -> Self {
        Self { rest: Some(input) }
    }
}

impl<'a> Iterator for LineSplitter<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        let rest = self.rest?;
        let Some(i) = rest.find(['\n', '\r']) else {
            self.rest = None;
            return Some(rest);
        };
        let skip = if rest[i..].starts_with("\r\n") { 2 } else { 1 };
        self.rest = Some(&rest[i + skip..]);
        Some(&rest[..i])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ListData {
    kind: ListKind,
    /// Columns of indentation before the marker.
    marker_offset: usize,
    /// Columns from the marker start to the item content.
    padding: usize,
}

impl ListData {
    fn matches(&self, other: &ListData) -> bool {
        match (self.kind, other.kind) {
            (ListKind::Bullet(a), ListKind::Bullet(b)) => a == b,
            (ListKind::Ordered { delimiter: a, .. }, ListKind::Ordered { delimiter: b, .. }) => {
                a == b
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fence {
    marker: u8,
    len: usize,
    /// Indentation of the opening fence, removed from content lines.
    indent: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Document,
    BlockQuote,
    List { data: ListData, tight: bool },
    Item(ListData),
    Paragraph,
    Heading(u8),
    ThematicBreak,
    CodeBlock { fence: Option<Fence>, info: String },
    HtmlBlock(u8),
}

impl Kind {
    fn accepts_lines(&self) -> bool {
        matches!(
            self,
            Kind::Paragraph | Kind::CodeBlock { .. } | Kind::HtmlBlock(_)
        )
    }

    fn can_contain(&self, child: &Kind) -> bool {
        match self {
            Kind::Document | Kind::BlockQuote | Kind::Item(_) => !matches!(child, Kind::Item(_)),
            Kind::List { .. } => matches!(child, Kind::Item(_)),
            _ => false,
        }
    }
}

#[derive(Debug)]
struct Node {
    kind: Kind,
    parent: usize,
    children: Vec<usize>,
    open: bool,
    start_line: usize,
    end_line: usize,
    content: String,
}

/// Result of trying to continue an open block on the current line.
enum Continuation {
    Matched,
    Failed,
    /// The line was fully consumed (closing code fence).
    Consumed,
}

/// Result of trying the block starts on the current line.
enum Start {
    None,
    Container,
    Leaf,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the per-line state of the reference parser"
)]
struct BlockParser {
    nodes: Vec<Node>,
    tip: usize,
    old_tip: usize,
    last_matched_container: usize,
    all_closed: bool,
    refmap: RefMap,

    line: String,
    line_number: usize,
    offset: usize,
    column: usize,
    next_nonspace: usize,
    next_nonspace_column: usize,
    indent: usize,
    indented: bool,
    blank: bool,
    partially_consumed_tab: bool,
}

fn is_space_or_tab(b: Option<u8>) -> bool {
    matches!(b, Some(b' ' | b'\t'))
}

impl BlockParser {
    fn new() -> Self {
        Self {
            nodes: vec![Node {
                kind: Kind::Document,
                parent: DOCUMENT,
                children: Vec::new(),
                open: true,
                start_line: 1,
                end_line: 0,
                content: String::new(),
            }],
            tip: DOCUMENT,
            old_tip: DOCUMENT,
            last_matched_container: DOCUMENT,
            all_closed: true,
            refmap: RefMap::new(),
            line: String::new(),
            line_number: 0,
            offset: 0,
            column: 0,
            next_nonspace: 0,
            next_nonspace_column: 0,
            indent: 0,
            indented: false,
            blank: false,
            partially_consumed_tab: false,
        }
    }

    // -- line cursor -------------------------------------------------------

    fn byte(&self, i: usize) -> Option<u8> {
        self.line.as_bytes().get(i).copied()
    }

    fn rest(&self, from: usize) -> &[u8] {
        &self.line.as_bytes()[from.min(self.line.len())..]
    }

    fn find_next_nonspace(&mut self) {
        // The previous result stays valid while the offset hasn't reached it;
        // reusing it keeps deeply nested containers linear per line.
        if self.next_nonspace <= self.offset {
            let mut i = self.offset;
            let mut cols = self.column;
            loop {
                match self.byte(i) {
                    Some(b' ') => {
                        i += 1;
                        cols += 1;
                    }
                    Some(b'\t') => {
                        i += 1;
                        cols += 4 - cols % 4;
                    }
                    _ => break,
                }
            }
            self.next_nonspace = i;
            self.next_nonspace_column = cols;
        }
        self.blank = self.next_nonspace >= self.line.len();
        self.indent = self.next_nonspace_column - self.column;
        self.indented = self.indent >= CODE_INDENT;
    }

    fn advance_next_nonspace(&mut self) {
        self.offset = self.next_nonspace;
        self.column = self.next_nonspace_column;
        self.partially_consumed_tab = false;
    }

    /// Advances by `count` characters, or by `count` columns if `columns`
    /// (in which case a tab may be only partially consumed).
    fn advance_offset(&mut self, mut count: usize, columns: bool) {
        while count > 0 {
            let Some(c) = self.byte(self.offset) else {
                break;
            };
            if c == b'\t' {
                let chars_to_tab = 4 - self.column % 4;
                if columns {
                    self.partially_consumed_tab = chars_to_tab > count;
                    let advance = chars_to_tab.min(count);
                    self.column += advance;
                    if !self.partially_consumed_tab {
                        self.offset += 1;
                    }
                    count -= advance;
                } else {
                    self.partially_consumed_tab = false;
                    self.column += chars_to_tab;
                    self.offset += 1;
                    count -= 1;
                }
            } else {
                self.partially_consumed_tab = false;
                self.offset += 1;
                self.column += 1;
                count -= 1;
            }
        }
    }

    fn advance_to_end(&mut self) {
        let remaining = self.line.len() - self.offset;
        self.advance_offset(remaining, false);
    }

    // -- tree --------------------------------------------------------------

    fn kind(&self, node: usize) -> &Kind {
        &self.nodes[node].kind
    }

    fn last_open_child(&self, node: usize) -> Option<usize> {
        let &last = self.nodes[node].children.last()?;
        self.nodes[last].open.then_some(last)
    }

    fn add_child(&mut self, kind: Kind) -> usize {
        while !self.kind(self.tip).can_contain(&kind) {
            self.finalize(self.tip, self.line_number - 1);
        }
        let id = self.nodes.len();
        self.nodes.push(Node {
            kind,
            parent: self.tip,
            children: Vec::new(),
            open: true,
            start_line: self.line_number,
            end_line: self.line_number,
            content: String::new(),
        });
        self.nodes[self.tip].children.push(id);
        self.tip = id;
        id
    }

    fn add_line(&mut self) {
        let tip = &mut self.nodes[self.tip];
        if self.partially_consumed_tab {
            self.offset += 1;
            let chars_to_tab = 4 - self.column % 4;
            tip.content.extend(std::iter::repeat_n(' ', chars_to_tab));
        }
        tip.content
            .push_str(&self.line[self.offset.min(self.line.len())..]);
        tip.content.push('\n');
    }

    fn close_unmatched_blocks(&mut self) {
        if self.all_closed {
            return;
        }
        while self.old_tip != self.last_matched_container {
            let parent = self.nodes[self.old_tip].parent;
            self.finalize(self.old_tip, self.line_number - 1);
            self.old_tip = parent;
        }
        self.all_closed = true;
    }

    /// Strips leading link reference definitions from a paragraph's content.
    fn extract_references(&mut self, node: usize) {
        let content = &self.nodes[node].content;
        let mut start = 0;
        while content[start..].starts_with('[') {
            let consumed = parse_reference(&content[start..], &mut self.refmap);
            if consumed == 0 {
                break;
            }
            start += consumed;
        }
        self.nodes[node].content.drain(..start);
    }

    fn finalize(&mut self, node: usize, line_number: usize) {
        let parent = self.nodes[node].parent;
        self.nodes[node].open = false;
        self.nodes[node].end_line = line_number;

        match self.nodes[node].kind.clone() {
            Kind::Paragraph => {
                self.extract_references(node);
                // Remove paragraphs that consisted only of definitions.
                if self.nodes[node]
                    .content
                    .bytes()
                    .all(|b| matches!(b, b' ' | b'\t' | b'\n'))
                {
                    self.nodes[parent].children.retain(|&c| c != node);
                }
            }
            Kind::CodeBlock {
                fence: fence @ Some(_),
                ..
            } => {
                let content = std::mem::take(&mut self.nodes[node].content);
                let (first, rest) = content.split_once('\n').unwrap_or((&content, ""));
                let info = crate::text::unescape(first.trim());
                rest.clone_into(&mut self.nodes[node].content);
                self.nodes[node].kind = Kind::CodeBlock { fence, info };
            }
            Kind::CodeBlock { fence: None, .. } => {
                let content = &mut self.nodes[node].content;
                let mut lines: Vec<&str> = content.split('\n').collect();
                while lines.last().is_some_and(|l| scan::is_blank(l.as_bytes())) {
                    lines.pop();
                }
                let mut literal = lines.join("\n");
                literal.push('\n');
                *content = literal;
            }
            Kind::HtmlBlock(_) => {
                let content = &mut self.nodes[node].content;
                loop {
                    let without_spaces = content.trim_end_matches(' ');
                    if !without_spaces.ends_with('\n') {
                        break;
                    }
                    let len = without_spaces.len() - 1;
                    content.truncate(len);
                }
            }
            Kind::Item(_) => {
                self.nodes[node].end_line = match self.nodes[node].children.last() {
                    Some(&last) => self.nodes[last].end_line,
                    None => self.nodes[node].start_line,
                };
            }
            Kind::List { data, .. } => self.finalize_list(node, data),
            _ => {}
        }
        self.tip = parent;
    }

    fn finalize_list(&mut self, list: usize, data: ListData) {
        let ends_with_blank_line = |siblings: &[usize], i: usize| {
            siblings.get(i + 1).is_some_and(|&next| {
                self.nodes[siblings[i]].end_line + 1 != self.nodes[next].start_line
            })
        };
        let items = &self.nodes[list].children;
        let loose = (0..items.len()).any(|i| {
            ends_with_blank_line(items, i) || {
                let children = &self.nodes[items[i]].children;
                (0..children.len()).any(|j| ends_with_blank_line(children, j))
            }
        });
        // A list always has at least one item.
        self.nodes[list].end_line = items
            .last()
            .map_or(self.nodes[list].end_line, |&last| self.nodes[last].end_line);
        self.nodes[list].kind = Kind::List {
            data,
            tight: !loose,
        };
    }

    // -- line processing ---------------------------------------------------

    fn incorporate_line(&mut self, line: &str) {
        self.line.clear();
        if line.contains('\0') {
            self.line.push_str(&line.replace('\0', "\u{FFFD}"));
        } else {
            self.line.push_str(line);
        }
        self.line_number += 1;
        self.offset = 0;
        self.column = 0;
        self.next_nonspace = 0;
        self.next_nonspace_column = 0;
        self.blank = false;
        self.partially_consumed_tab = false;
        self.old_tip = self.tip;

        // 1. Walk the open blocks, checking that each continues on this line.
        let mut container = DOCUMENT;
        while let Some(child) = self.last_open_child(container) {
            container = child;
            self.find_next_nonspace();
            match self.continue_block(container) {
                Continuation::Matched => {}
                Continuation::Failed => {
                    container = self.nodes[container].parent;
                    break;
                }
                Continuation::Consumed => return,
            }
        }
        self.all_closed = container == self.old_tip;
        self.last_matched_container = container;

        // 2. Look for new block starts.
        let mut matched_leaf =
            *self.kind(container) != Kind::Paragraph && self.kind(container).accepts_lines();
        while !matched_leaf {
            self.find_next_nonspace();
            let maybe_special = self.byte(self.next_nonspace).is_some_and(|b| {
                matches!(
                    b,
                    b'#' | b'`' | b'~' | b'*' | b'+' | b'_' | b'=' | b'<' | b'>' | b'-'
                ) || b.is_ascii_digit()
            });
            if !self.indented && !maybe_special {
                self.advance_next_nonspace();
                break;
            }
            match self.try_block_starts(container) {
                Start::None => {
                    self.advance_next_nonspace();
                    break;
                }
                Start::Container => container = self.tip,
                Start::Leaf => {
                    container = self.tip;
                    matched_leaf = true;
                }
            }
        }

        // 3. Add the rest of the line to the right block.
        if !self.all_closed && !self.blank && *self.kind(self.tip) == Kind::Paragraph {
            // Lazy paragraph continuation.
            self.add_line();
            return;
        }
        self.close_unmatched_blocks();
        if self.kind(container).accepts_lines() {
            self.add_line();
            if let Kind::HtmlBlock(html_kind @ 1..=5) = *self.kind(container)
                && scan::html_block_end(html_kind, self.rest(self.offset))
            {
                self.finalize(container, self.line_number);
            }
        } else if self.offset < self.line.len() && !self.blank {
            self.add_child(Kind::Paragraph);
            self.advance_next_nonspace();
            self.add_line();
        }
    }

    fn continue_block(&mut self, node: usize) -> Continuation {
        match self.kind(node).clone() {
            Kind::Document | Kind::List { .. } => Continuation::Matched,
            Kind::BlockQuote => {
                if self.indented || self.byte(self.next_nonspace) != Some(b'>') {
                    return Continuation::Failed;
                }
                self.advance_next_nonspace();
                self.advance_offset(1, false);
                if is_space_or_tab(self.byte(self.offset)) {
                    self.advance_offset(1, true);
                }
                Continuation::Matched
            }
            Kind::Item(data) => {
                if self.blank {
                    if self.nodes[node].children.is_empty() {
                        // A list item can begin with at most one blank line.
                        return Continuation::Failed;
                    }
                    self.advance_next_nonspace();
                } else if self.indent >= data.marker_offset + data.padding {
                    self.advance_offset(data.marker_offset + data.padding, true);
                } else {
                    return Continuation::Failed;
                }
                Continuation::Matched
            }
            Kind::Heading(_) | Kind::ThematicBreak => Continuation::Failed,
            Kind::CodeBlock {
                fence: Some(fence), ..
            } => {
                if self.indent < CODE_INDENT
                    && self.byte(self.next_nonspace) == Some(fence.marker)
                    && scan::close_code_fence(self.rest(self.next_nonspace), fence.marker)
                        .is_some_and(|len| len >= fence.len)
                {
                    self.finalize(node, self.line_number);
                    return Continuation::Consumed;
                }
                let mut remaining = fence.indent;
                while remaining > 0 && is_space_or_tab(self.byte(self.offset)) {
                    self.advance_offset(1, true);
                    remaining -= 1;
                }
                Continuation::Matched
            }
            Kind::CodeBlock { fence: None, .. } => {
                if self.indent >= CODE_INDENT {
                    self.advance_offset(CODE_INDENT, true);
                } else if self.blank {
                    self.advance_next_nonspace();
                } else {
                    return Continuation::Failed;
                }
                Continuation::Matched
            }
            Kind::HtmlBlock(html_kind) => {
                if self.blank && (html_kind == 6 || html_kind == 7) {
                    Continuation::Failed
                } else {
                    Continuation::Matched
                }
            }
            Kind::Paragraph => {
                if self.blank {
                    Continuation::Failed
                } else {
                    Continuation::Matched
                }
            }
        }
    }

    fn try_block_starts(&mut self, container: usize) -> Start {
        if !self.indented {
            if let Some(start) = self.block_quote_start() {
                return start;
            }
            if let Some(start) = self.atx_heading_start() {
                return start;
            }
            if let Some(start) = self.fenced_code_start() {
                return start;
            }
            if let Some(start) = self.html_block_start(container) {
                return start;
            }
            if let Some(start) = self.setext_heading_start(container) {
                return start;
            }
            if let Some(start) = self.thematic_break_start() {
                return start;
            }
        }
        if (!self.indented || matches!(self.kind(container), Kind::List { .. }))
            && let Some(start) = self.list_item_start(container)
        {
            return start;
        }
        if self.indented && *self.kind(self.tip) != Kind::Paragraph && !self.blank {
            self.advance_offset(CODE_INDENT, true);
            self.close_unmatched_blocks();
            self.add_child(Kind::CodeBlock {
                fence: None,
                info: String::new(),
            });
            return Start::Leaf;
        }
        Start::None
    }

    fn block_quote_start(&mut self) -> Option<Start> {
        if self.byte(self.next_nonspace) != Some(b'>') {
            return None;
        }
        self.advance_next_nonspace();
        self.advance_offset(1, false);
        if is_space_or_tab(self.byte(self.offset)) {
            self.advance_offset(1, true);
        }
        self.close_unmatched_blocks();
        self.add_child(Kind::BlockQuote);
        Some(Start::Container)
    }

    fn atx_heading_start(&mut self) -> Option<Start> {
        let (level, len) = scan::atx_heading(self.rest(self.next_nonspace))?;
        self.advance_next_nonspace();
        self.advance_offset(len, false);
        self.close_unmatched_blocks();
        let heading = self.add_child(Kind::Heading(level));
        self.nodes[heading].content = scan::strip_atx_closing(&self.line[self.offset..]).to_owned();
        self.advance_to_end();
        Some(Start::Leaf)
    }

    fn fenced_code_start(&mut self) -> Option<Start> {
        let (marker, len) = scan::open_code_fence(self.rest(self.next_nonspace))?;
        self.close_unmatched_blocks();
        self.add_child(Kind::CodeBlock {
            fence: Some(Fence {
                marker,
                len,
                indent: self.indent,
            }),
            info: String::new(),
        });
        self.advance_next_nonspace();
        self.advance_offset(len, false);
        Some(Start::Leaf)
    }

    fn html_block_start(&mut self, container: usize) -> Option<Start> {
        let lazy_paragraph =
            !self.all_closed && !self.blank && *self.kind(self.tip) == Kind::Paragraph;
        let allow_type_7 = *self.kind(container) != Kind::Paragraph && !lazy_paragraph;
        let html_kind = scan::html_block_start(self.rest(self.next_nonspace), allow_type_7)?;
        self.close_unmatched_blocks();
        // Leading spaces are part of the HTML block, so the offset stays put.
        self.add_child(Kind::HtmlBlock(html_kind));
        Some(Start::Leaf)
    }

    fn setext_heading_start(&mut self, container: usize) -> Option<Start> {
        if *self.kind(container) != Kind::Paragraph {
            return None;
        }
        let level = scan::setext_underline(self.rest(self.next_nonspace))?;
        self.close_unmatched_blocks();
        self.extract_references(container);
        if self.nodes[container].content.is_empty() {
            return None;
        }
        self.nodes[container].kind = Kind::Heading(level);
        self.tip = container;
        self.advance_to_end();
        Some(Start::Leaf)
    }

    fn thematic_break_start(&mut self) -> Option<Start> {
        if !scan::thematic_break(self.rest(self.next_nonspace)) {
            return None;
        }
        self.close_unmatched_blocks();
        self.add_child(Kind::ThematicBreak);
        self.advance_to_end();
        Some(Start::Leaf)
    }

    fn list_item_start(&mut self, container: usize) -> Option<Start> {
        let data = self.parse_list_marker(container)?;
        self.close_unmatched_blocks();
        let continues_list = match self.kind(self.tip) {
            Kind::List { data: list, .. } => list.matches(&data),
            _ => false,
        };
        if !continues_list {
            self.add_child(Kind::List { data, tight: true });
        }
        self.add_child(Kind::Item(data));
        Some(Start::Container)
    }

    fn parse_list_marker(&mut self, container: usize) -> Option<ListData> {
        if self.indent >= CODE_INDENT {
            return None;
        }
        let rest = self.rest(self.next_nonspace);
        let in_paragraph = *self.kind(container) == Kind::Paragraph;
        let (kind, marker_len) = if let Some(&c @ (b'*' | b'+' | b'-')) = rest.first() {
            (ListKind::Bullet(c), 1)
        } else {
            let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
            let &delimiter = rest.get(digits)?;
            if !(1..=9).contains(&digits) || !matches!(delimiter, b'.' | b')') {
                return None;
            }
            let start: u32 = std::str::from_utf8(&rest[..digits]).ok()?.parse().ok()?;
            // Only lists starting at 1 may interrupt a paragraph.
            if in_paragraph && start != 1 {
                return None;
            }
            (ListKind::Ordered { start, delimiter }, digits + 1)
        };
        let after_marker = self.byte(self.next_nonspace + marker_len);
        if !(after_marker.is_none() || is_space_or_tab(after_marker)) {
            return None;
        }
        // An empty item cannot interrupt a paragraph.
        if in_paragraph && scan::is_blank(self.rest(self.next_nonspace + marker_len)) {
            return None;
        }

        self.advance_next_nonspace();
        self.advance_offset(marker_len, true);
        let spaces_start_column = self.column;
        let spaces_start_offset = self.offset;
        loop {
            self.advance_offset(1, true);
            if !(self.column - spaces_start_column < 5 && is_space_or_tab(self.byte(self.offset))) {
                break;
            }
        }
        let blank_item = self.byte(self.offset).is_none();
        let spaces_after_marker = self.column - spaces_start_column;
        let padding = if !(1..5).contains(&spaces_after_marker) || blank_item {
            // Content starts one space after the marker (the rest is
            // indented code, or the item is empty).
            self.column = spaces_start_column;
            self.offset = spaces_start_offset;
            if is_space_or_tab(self.byte(self.offset)) {
                self.advance_offset(1, true);
            }
            marker_len + 1
        } else {
            marker_len + spaces_after_marker
        };
        Some(ListData {
            kind,
            marker_offset: self.indent,
            padding,
        })
    }

    // -- output ------------------------------------------------------------

    fn finish(mut self) -> Vec<Block> {
        while self.tip != DOCUMENT {
            self.finalize(self.tip, self.line_number);
        }
        self.finalize(DOCUMENT, self.line_number);
        self.convert_tree()
    }

    /// Converts the node arena into the AST. Iterative (explicit stack) so
    /// nesting depth is not limited by the call stack.
    fn convert_tree(&mut self) -> Vec<Block> {
        let mut ancestors: Vec<Frame> = Vec::new();
        let mut current = self.frame(DOCUMENT);
        loop {
            if let Some(child) = current.pending.next() {
                if matches!(
                    self.nodes[child].kind,
                    Kind::BlockQuote | Kind::List { .. } | Kind::Item(_)
                ) {
                    let frame = self.frame(child);
                    ancestors.push(std::mem::replace(&mut current, frame));
                } else {
                    let leaf = self.convert_leaf(child);
                    current.blocks.push(leaf);
                }
                continue;
            }

            let Some(mut parent) = ancestors.pop() else {
                return current.blocks;
            };
            match &self.nodes[current.node].kind {
                Kind::Item(_) => parent.items.push(current.blocks),
                Kind::List { data, tight } => parent.blocks.push(Block::List {
                    kind: data.kind,
                    tight: *tight,
                    items: current.items,
                }),
                _ => parent.blocks.push(Block::BlockQuote(current.blocks)),
            }
            current = parent;
        }
    }

    fn frame(&mut self, node: usize) -> Frame {
        Frame {
            node,
            pending: std::mem::take(&mut self.nodes[node].children).into_iter(),
            blocks: Vec::new(),
            items: Vec::new(),
        }
    }

    fn convert_leaf(&mut self, node: usize) -> Block {
        let content = std::mem::take(&mut self.nodes[node].content);
        match std::mem::replace(&mut self.nodes[node].kind, Kind::ThematicBreak) {
            Kind::Paragraph => Block::Paragraph(parse_inlines(&content, &self.refmap)),
            Kind::Heading(level) => Block::Heading {
                level,
                content: parse_inlines(&content, &self.refmap),
            },
            Kind::CodeBlock { info, .. } => Block::CodeBlock {
                info,
                literal: content,
            },
            Kind::HtmlBlock(_) => Block::HtmlBlock(content),
            // Thematic breaks; containers never get here (see `convert_tree`).
            _ => Block::ThematicBreak,
        }
    }
}

/// A container being converted: its unvisited children and converted output.
struct Frame {
    node: usize,
    pending: std::vec::IntoIter<usize>,
    /// Converted child blocks (block quotes, items, the document).
    blocks: Vec<Block>,
    /// Converted items (lists).
    items: Vec<Vec<Block>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::Inline;

    fn para(text: &str) -> Block {
        Block::Paragraph(vec![Inline::Text(text.into())])
    }

    #[test]
    fn line_splitting() {
        let lines: Vec<_> = LineSplitter::new("a\nb\r\nc\rd").collect();
        assert_eq!(lines, ["a", "b", "c", "d"]);
        let lines: Vec<_> = LineSplitter::new("").collect();
        assert_eq!(lines, [""]);
    }

    #[test]
    fn empty_documents() {
        assert_eq!(parse_document(""), vec![]);
        assert_eq!(parse_document("\n\n  \n"), vec![]);
    }

    #[test]
    fn final_newline_does_not_add_a_line() {
        assert_eq!(parse_document("a\n"), vec![para("a")]);
        assert_eq!(parse_document("a\r"), vec![para("a")]);
    }

    #[test]
    fn nul_is_replaced() {
        assert_eq!(parse_document("a\0b"), vec![para("a\u{FFFD}b")]);
    }

    #[test]
    fn setext_and_references() {
        // Only definitions before the underline: not a heading.
        assert_eq!(parse_document("[a]: /u\n===\n"), vec![para("===")]);
        assert_eq!(parse_document("[a]: /u\n---\n"), vec![Block::ThematicBreak]);
    }

    #[test]
    fn tight_and_loose_lists() {
        let tight = |src| match &parse_document(src)[0] {
            Block::List { tight, .. } => *tight,
            other => panic!("not a list: {other:?}"),
        };
        assert!(tight("- a\n- b\n"));
        assert!(!tight("- a\n\n- b\n"));
        assert!(!tight("- a\n\n  b\n"));
        assert!(tight("- a\n  - b\n\n    c\n- d\n"));
    }

    #[test]
    fn list_data_matching() {
        let bullet = |c| ListData {
            kind: ListKind::Bullet(c),
            marker_offset: 0,
            padding: 2,
        };
        let ordered = |d| ListData {
            kind: ListKind::Ordered {
                start: 1,
                delimiter: d,
            },
            marker_offset: 0,
            padding: 3,
        };
        assert!(bullet(b'-').matches(&bullet(b'-')));
        assert!(!bullet(b'-').matches(&bullet(b'+')));
        assert!(ordered(b'.').matches(&ordered(b'.')));
        assert!(!ordered(b'.').matches(&ordered(b')')));
        assert!(!bullet(b'-').matches(&ordered(b'.')));
    }
}
