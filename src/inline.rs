//! Inline parsing: code spans, emphasis, links, images, autolinks, raw HTML,
//! entities, escapes and line breaks.
//!
//! Follows the algorithm of the CommonMark reference implementation: a
//! single left-to-right scan produces a flat list of items while tracking a
//! bracket stack for links; emphasis delimiters are resolved afterwards (and
//! for each link's content when the link is closed) with the delimiter-run
//! algorithm.

use std::collections::HashMap;

use crate::ast::{Inline, Link};
use crate::scan;
use crate::text::{
    is_line_whitespace, is_unicode_punctuation, is_unicode_whitespace, normalize_label,
    normalize_uri, parse_entity, unescape,
};

/// Maximum number of characters allowed inside a link label's brackets.
const MAX_LABEL_CHARS: usize = 999;

/// A link reference definition: `[label]: destination "title"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LinkDefinition {
    pub destination: String,
    pub title: String,
}

/// Link reference definitions keyed by normalized label.
pub(crate) type RefMap = HashMap<String, LinkDefinition>;

/// Parses inline content. `text` is the raw content of a paragraph or heading.
#[must_use]
pub(crate) fn parse_inlines(text: &str, refmap: &RefMap) -> Vec<Inline> {
    let subject = text.trim_matches(|c: char| c.is_ascii() && is_line_whitespace(c as u8));
    let mut parser = InlineParser::new(subject, refmap);
    parser.run();
    resolve(parser.items)
}

/// Tries to parse link reference definitions at the start of `text`,
/// adding them to `refmap`. Returns the number of bytes consumed.
pub(crate) fn parse_reference(text: &str, refmap: &mut RefMap) -> usize {
    let empty = RefMap::new();
    let mut parser = InlineParser::new(text, &empty);
    let Some((label, definition)) = parser.reference() else {
        return 0;
    };
    refmap.entry(label).or_insert(definition);
    parser.pos
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Emphasis {
    Single,
    Double,
}

impl Emphasis {
    fn width(self) -> usize {
        match self {
            Emphasis::Single => 1,
            Emphasis::Double => 2,
        }
    }

    fn wrap(self, children: Vec<Inline>) -> Inline {
        match self {
            Emphasis::Single => Inline::Emphasis(children),
            Emphasis::Double => Inline::Strong(children),
        }
    }
}

/// A flat inline item produced by the scanner.
#[derive(Debug)]
enum Item {
    Text(String),
    /// A run of `*` or `_` that may open and/or close emphasis.
    Delimiter {
        marker: u8,
        len: usize,
        can_open: bool,
        can_close: bool,
    },
    Node(Inline),
}

/// An unclosed `[` or `![`.
struct Bracket {
    /// Index of the bracket's text item in `items`.
    item: usize,
    /// Byte offset of the `[` in the subject.
    index: usize,
    image: bool,
    active: bool,
    /// Whether another bracket was opened after this one.
    has_later_opener: bool,
}

struct InlineParser<'a> {
    subject: &'a str,
    bytes: &'a [u8],
    pos: usize,
    refmap: &'a RefMap,
    items: Vec<Item>,
    brackets: Vec<Bracket>,
    /// Last start offset of each backtick run length, filled lazily the first
    /// time a code span fails to close, so unmatched runs stay linear.
    backtick_runs: Option<HashMap<usize, usize>>,
}

impl<'a> InlineParser<'a> {
    fn new(subject: &'a str, refmap: &'a RefMap) -> Self {
        Self {
            subject,
            bytes: subject.as_bytes(),
            pos: 0,
            refmap,
            items: Vec::new(),
            brackets: Vec::new(),
            backtick_runs: None,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn text(&mut self, text: impl Into<String>) {
        self.items.push(Item::Text(text.into()));
    }

    fn run(&mut self) {
        while let Some(c) = self.peek() {
            let handled = match c {
                b'\n' => self.newline(),
                b'\\' => self.backslash(),
                b'`' => self.backticks(),
                b'*' | b'_' => self.delimiter_run(c),
                b'[' => self.open_bracket(),
                b'!' => self.bang(),
                b']' => self.close_bracket(),
                b'<' => self.autolink() || self.html_tag(),
                b'&' => self.entity(),
                _ => self.string(),
            };
            if !handled {
                self.pos += 1;
                self.text(char::from(c));
            }
        }
    }

    /// Plain text up to the next character that may start a construct.
    fn string(&mut self) -> bool {
        let start = self.pos;
        let len = self.bytes[start..]
            .iter()
            .position(|b| {
                matches!(
                    b,
                    b'\n' | b'`' | b'[' | b']' | b'\\' | b'!' | b'<' | b'&' | b'*' | b'_'
                )
            })
            .unwrap_or(self.bytes.len() - start);
        self.pos += len;
        self.text(&self.subject[start..self.pos]);
        true
    }

    fn newline(&mut self) -> bool {
        self.pos += 1;
        let mut node = Inline::SoftBreak;
        if let Some(Item::Text(last)) = self.items.last_mut()
            && last.ends_with(' ')
        {
            if last.ends_with("  ") {
                node = Inline::HardBreak;
            }
            last.truncate(last.trim_end_matches(' ').len());
        }
        self.items.push(Item::Node(node));
        while self.peek() == Some(b' ') {
            self.pos += 1;
        }
        true
    }

    fn backslash(&mut self) -> bool {
        self.pos += 1;
        match self.peek() {
            Some(b'\n') => {
                self.pos += 1;
                self.items.push(Item::Node(Inline::HardBreak));
            }
            Some(c) if c.is_ascii_punctuation() => {
                self.pos += 1;
                self.text(char::from(c));
            }
            _ => self.text("\\"),
        }
        true
    }

    fn backticks(&mut self) -> bool {
        let start = self.pos;
        let ticks = self.bytes[start..]
            .iter()
            .take_while(|&&b| b == b'`')
            .count();
        let after_open = start + ticks;

        if let Some(close) = self.find_backtick_run(after_open, ticks) {
            let contents = self.subject[after_open..close].replace('\n', " ");
            let literal = if contents.len() >= 2
                && contents.starts_with(' ')
                && contents.ends_with(' ')
                && contents.bytes().any(|b| b != b' ')
            {
                contents[1..contents.len() - 1].to_owned()
            } else {
                contents
            };
            self.items.push(Item::Node(Inline::Code(literal)));
            self.pos = close + ticks;
        } else {
            self.pos = after_open;
            self.text(&self.subject[start..after_open]);
        }
        true
    }

    /// Finds the start of the next run of exactly `len` backticks at or after `from`.
    fn find_backtick_run(&mut self, from: usize, len: usize) -> Option<usize> {
        if let Some(runs) = &self.backtick_runs
            && runs.get(&len).is_none_or(|&last| last < from)
        {
            return None;
        }
        let mut i = from;
        while let Some(offset) = self.bytes[i..].iter().position(|&b| b == b'`') {
            let run_start = i + offset;
            let run_len = self.bytes[run_start..]
                .iter()
                .take_while(|&&b| b == b'`')
                .count();
            if run_len == len {
                return Some(run_start);
            }
            i = run_start + run_len;
        }
        // The cache is only consulted before searching, so this is the first
        // failure: index all runs once.
        self.backtick_runs = Some(index_backtick_runs(self.bytes));
        None
    }

    fn delimiter_run(&mut self, marker: u8) -> bool {
        let start = self.pos;
        let len = self.bytes[start..]
            .iter()
            .take_while(|&&b| b == marker)
            .count();
        self.pos += len;

        let before = self.subject[..start].chars().next_back().unwrap_or('\n');
        let after = self.subject[self.pos..].chars().next().unwrap_or('\n');
        let (before_space, before_punct) = (
            is_unicode_whitespace(before),
            is_unicode_punctuation(before),
        );
        let (after_space, after_punct) =
            (is_unicode_whitespace(after), is_unicode_punctuation(after));
        let left_flanking = !after_space && (!after_punct || before_space || before_punct);
        let right_flanking = !before_space && (!before_punct || after_space || after_punct);

        let (can_open, can_close) = if marker == b'*' {
            (left_flanking, right_flanking)
        } else {
            (
                left_flanking && (!right_flanking || before_punct),
                right_flanking && (!left_flanking || after_punct),
            )
        };

        if can_open || can_close {
            self.items.push(Item::Delimiter {
                marker,
                len,
                can_open,
                can_close,
            });
        } else {
            self.text(&self.subject[start..self.pos]);
        }
        true
    }

    fn push_bracket(&mut self, index: usize, image: bool) {
        if let Some(last) = self.brackets.last_mut() {
            last.has_later_opener = true;
        }
        self.brackets.push(Bracket {
            item: self.items.len() - 1,
            index,
            image,
            active: true,
            has_later_opener: false,
        });
    }

    fn open_bracket(&mut self) -> bool {
        let index = self.pos;
        self.pos += 1;
        self.text("[");
        self.push_bracket(index, false);
        true
    }

    fn bang(&mut self) -> bool {
        self.pos += 1;
        if self.peek() == Some(b'[') {
            self.pos += 1;
            self.text("![");
            self.push_bracket(self.pos - 1, true);
        } else {
            self.text("!");
        }
        true
    }

    fn close_bracket(&mut self) -> bool {
        self.pos += 1;
        let after_bracket = self.pos;

        // The opener is removed from the stack whatever the outcome.
        let Some(opener) = self.brackets.pop().filter(|opener| opener.active) else {
            self.text("]");
            return true;
        };
        let image = opener.image;

        let target = self.inline_link_target().or_else(|| {
            self.reference_target(opener.index, after_bracket, opener.has_later_opener)
        });
        let Some(definition) = target else {
            self.pos = after_bracket;
            self.text("]");
            return true;
        };

        let children = resolve(self.items.split_off(opener.item + 1));
        self.items.pop(); // the bracket's own `[` / `![` text
        let link = Link {
            destination: definition.destination,
            title: definition.title,
            children,
        };
        self.items.push(Item::Node(if image {
            Inline::Image(link)
        } else {
            Inline::Link(link)
        }));

        // No links inside links: deactivate earlier link openers.
        if !image {
            for bracket in &mut self.brackets {
                if !bracket.image {
                    bracket.active = false;
                }
            }
        }
        true
    }

    /// `(destination "title")` right after `]`.
    fn inline_link_target(&mut self) -> Option<LinkDefinition> {
        let save = self.pos;
        let result = self.try_inline_link_target();
        if result.is_none() {
            self.pos = save;
        }
        result
    }

    fn try_inline_link_target(&mut self) -> Option<LinkDefinition> {
        if self.peek() != Some(b'(') {
            return None;
        }
        self.pos += 1;
        self.skip_spaces_and_newline();
        let destination = self.link_destination()?;
        self.skip_spaces_and_newline();
        let title = if self.pos > 0 && is_line_whitespace(self.bytes[self.pos - 1]) {
            self.link_title()
        } else {
            None
        };
        self.skip_spaces_and_newline();
        if self.peek() != Some(b')') {
            return None;
        }
        self.pos += 1;
        Some(LinkDefinition {
            destination,
            title: title.unwrap_or_default(),
        })
    }

    /// Full (`[text][label]`), collapsed (`[text][]`) or shortcut (`[text]`) reference.
    fn reference_target(
        &mut self,
        opener_index: usize,
        after_bracket: usize,
        has_later_opener: bool,
    ) -> Option<LinkDefinition> {
        let before_label = self.pos;
        let label_len = self.link_label();
        let label = if label_len > 2 {
            Some(&self.subject[before_label..before_label + label_len])
        } else if !has_later_opener {
            Some(&self.subject[opener_index..after_bracket])
        } else {
            None
        };
        if label_len == 0 {
            self.pos = after_bracket;
        }
        let label = label?;
        let inner = &label[1..label.len() - 1];
        if inner.chars().count() > MAX_LABEL_CHARS {
            return None;
        }
        self.refmap.get(&normalize_label(inner)).cloned()
    }

    fn skip_spaces_and_newline(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.pos += 1;
        }
        if self.peek() == Some(b'\n') {
            self.pos += 1;
            while matches!(self.peek(), Some(b' ' | b'\t')) {
                self.pos += 1;
            }
        }
    }

    /// Length of a link label (`[...]`, including brackets) at the current
    /// position, advancing past it; 0 if there is none.
    fn link_label(&mut self) -> usize {
        if self.peek() != Some(b'[') {
            return 0;
        }
        let mut i = self.pos + 1;
        while let Some(&b) = self.bytes.get(i) {
            match b {
                b'\\' if i + 1 < self.bytes.len() => i += 2,
                b'[' => return 0,
                b']' => {
                    let len = i + 1 - self.pos;
                    let inner = &self.subject[self.pos + 1..i];
                    if inner.chars().count() > MAX_LABEL_CHARS {
                        return 0;
                    }
                    self.pos = i + 1;
                    return len;
                }
                _ => i += 1,
            }
        }
        0
    }

    fn link_destination(&mut self) -> Option<String> {
        let start = self.pos;
        if self.peek() == Some(b'<') {
            let mut i = start + 1;
            while let Some(&b) = self.bytes.get(i) {
                match b {
                    b'>' => {
                        self.pos = i + 1;
                        return Some(normalize_uri(&unescape(&self.subject[start + 1..i])));
                    }
                    b'<' | b'\n' => return None,
                    b'\\' if self.bytes.get(i + 1).is_some_and(|&c| c != b'\n') => i += 2,
                    _ => i += 1,
                }
            }
            return None;
        }

        let mut depth = 0usize;
        while let Some(b) = self.peek() {
            match b {
                b'\\'
                    if self
                        .bytes
                        .get(self.pos + 1)
                        .is_some_and(u8::is_ascii_punctuation) =>
                {
                    self.pos += 2;
                }
                b'(' => {
                    depth += 1;
                    self.pos += 1;
                }
                b')' if depth == 0 => break,
                b')' => {
                    depth -= 1;
                    self.pos += 1;
                }
                b if b <= b' ' || b == 0x7F => break,
                _ => self.pos += 1,
            }
        }
        if (self.pos == start && self.peek() != Some(b')')) || depth != 0 {
            self.pos = start;
            return None;
        }
        Some(normalize_uri(&unescape(&self.subject[start..self.pos])))
    }

    fn link_title(&mut self) -> Option<String> {
        let open = self.peek()?;
        let close = match open {
            b'"' | b'\'' => open,
            b'(' => b')',
            _ => return None,
        };
        let mut i = self.pos + 1;
        while let Some(&b) = self.bytes.get(i) {
            if b == b'\\' && i + 1 < self.bytes.len() {
                i += 2;
            } else if b == close {
                let title = unescape(&self.subject[self.pos + 1..i]);
                self.pos = i + 1;
                return Some(title);
            } else if open == b'(' && b == b'(' {
                return None;
            } else {
                i += 1;
            }
        }
        None
    }

    fn autolink(&mut self) -> bool {
        let rest = &self.bytes[self.pos..];
        let (len, email) = if let Some(len) = scan::email_autolink(rest) {
            (len, true)
        } else if let Some(len) = scan::uri_autolink(rest) {
            (len, false)
        } else {
            return false;
        };
        let target = &self.subject[self.pos + 1..self.pos + len - 1];
        let destination = if email {
            normalize_uri(&format!("mailto:{target}"))
        } else {
            normalize_uri(target)
        };
        self.items.push(Item::Node(Inline::Link(Link {
            destination,
            title: String::new(),
            children: vec![Inline::Text(target.to_owned())],
        })));
        self.pos += len;
        true
    }

    fn html_tag(&mut self) -> bool {
        let Some(len) = scan::html_tag(&self.bytes[self.pos..]) else {
            return false;
        };
        let html = self.subject[self.pos..self.pos + len].to_owned();
        self.items.push(Item::Node(Inline::Html(html)));
        self.pos += len;
        true
    }

    fn entity(&mut self) -> bool {
        let Some((text, len)) = parse_entity(&self.subject[self.pos..]) else {
            return false;
        };
        self.pos += len;
        self.text(text);
        true
    }

    /// `[label]: destination "title"` followed by the end of the line.
    fn reference(&mut self) -> Option<(String, LinkDefinition)> {
        let label_len = self.link_label();
        if label_len == 0 || self.peek() != Some(b':') {
            return None;
        }
        let label = normalize_label(&self.subject[1..label_len - 1]);
        if label.is_empty() {
            return None;
        }
        self.pos += 1;
        self.skip_spaces_and_newline();
        let destination = self.link_destination()?;

        let before_title = self.pos;
        self.skip_spaces_and_newline();
        let title = if self.pos == before_title {
            None
        } else {
            self.link_title()
        };
        if title.is_some() && self.at_line_end() {
            return Some((
                label,
                LinkDefinition {
                    destination,
                    title: title.unwrap_or_default(),
                },
            ));
        }
        // Without a (valid) title, the destination must end the line.
        self.pos = before_title;
        self.at_line_end().then(|| {
            (
                label,
                LinkDefinition {
                    destination,
                    title: String::new(),
                },
            )
        })
    }

    /// Skips trailing spaces and tabs; true (and past the newline) if the line ends here.
    fn at_line_end(&mut self) -> bool {
        let mut i = self.pos;
        while matches!(self.bytes.get(i), Some(b' ' | b'\t')) {
            i += 1;
        }
        match self.bytes.get(i) {
            None => {
                self.pos = i;
                true
            }
            Some(b'\n') => {
                self.pos = i + 1;
                true
            }
            Some(_) => false,
        }
    }
}

/// Maps each backtick run length to the start offset of its last occurrence.
fn index_backtick_runs(bytes: &[u8]) -> HashMap<usize, usize> {
    let mut runs = HashMap::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let len = bytes[i..].iter().take_while(|&&b| b == b'`').count();
            runs.insert(len, i);
            i += len;
        } else {
            i += 1;
        }
    }
    runs
}

// ---------------------------------------------------------------------------
// Emphasis resolution

struct DelimiterState {
    marker: u8,
    len: usize,
    remaining: usize,
    can_open: bool,
    can_close: bool,
    /// Emphasis opened by this run, innermost first.
    opens: Vec<Emphasis>,
    /// Emphasis closed by this run, innermost first.
    closes: Vec<Emphasis>,
}

impl DelimiterState {
    /// Index into the `openers_bottom` table: marker x closer-can-open x len mod 3.
    fn bottom_key(&self) -> usize {
        usize::from(self.marker == b'_') * 6 + usize::from(self.can_open) * 3 + self.len % 3
    }
}

fn can_pair(opener: &DelimiterState, closer: &DelimiterState) -> bool {
    if opener.marker != closer.marker {
        return false;
    }
    // Rule of 3: if either run can both open and close, the sum of the
    // lengths must not be a multiple of 3 unless both are.
    let ambiguous = opener.can_close || closer.can_open;
    !(ambiguous
        && (opener.len + closer.len).is_multiple_of(3)
        && !(opener.len.is_multiple_of(3) && closer.len.is_multiple_of(3)))
}

fn match_delimiters(delimiters: &mut [DelimiterState]) {
    // Indices of potential openers, each with `remaining > 0`.
    let mut stack: Vec<usize> = Vec::new();
    // Per key, stack positions below this were already searched without success.
    let mut openers_bottom = [0usize; 12];

    for closer in 0..delimiters.len() {
        if delimiters[closer].can_close {
            let key = delimiters[closer].bottom_key();
            while delimiters[closer].remaining > 0 {
                let found = (openers_bottom[key]..stack.len())
                    .rev()
                    .find(|&j| can_pair(&delimiters[stack[j]], &delimiters[closer]));
                let Some(j) = found else {
                    openers_bottom[key] = stack.len();
                    break;
                };

                let opener = stack[j];
                let kind = if delimiters[opener].remaining >= 2 && delimiters[closer].remaining >= 2
                {
                    Emphasis::Double
                } else {
                    Emphasis::Single
                };
                delimiters[opener].remaining -= kind.width();
                delimiters[opener].opens.push(kind);
                delimiters[closer].remaining -= kind.width();
                delimiters[closer].closes.push(kind);

                // Delimiters between opener and closer can no longer match.
                let keep = if delimiters[opener].remaining > 0 {
                    j + 1
                } else {
                    j
                };
                stack.truncate(keep);
                for bottom in &mut openers_bottom {
                    *bottom = (*bottom).min(keep);
                }
            }
        }
        if delimiters[closer].can_open && delimiters[closer].remaining > 0 {
            stack.push(closer);
        }
    }
}

/// Builds the inline tree from a flat stream of text / node / open / close events.
#[derive(Default)]
struct TreeBuilder {
    root: Vec<Inline>,
    open: Vec<(Emphasis, Vec<Inline>)>,
}

impl TreeBuilder {
    fn current(&mut self) -> &mut Vec<Inline> {
        match self.open.last_mut() {
            Some((_, children)) => children,
            None => &mut self.root,
        }
    }

    fn text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let current = self.current();
        if let Some(Inline::Text(last)) = current.last_mut() {
            last.push_str(text);
        } else {
            current.push(Inline::Text(text.to_owned()));
        }
    }

    fn node(&mut self, node: Inline) {
        self.current().push(node);
    }

    fn open(&mut self, kind: Emphasis) {
        self.open.push((kind, Vec::new()));
    }

    fn close(&mut self) {
        if let Some((kind, children)) = self.open.pop() {
            self.current().push(kind.wrap(children));
        }
    }
}

/// Resolves emphasis among `items` and builds the final inline tree.
fn resolve(items: Vec<Item>) -> Vec<Inline> {
    let mut delimiters: Vec<DelimiterState> = items
        .iter()
        .filter_map(|item| match *item {
            Item::Delimiter {
                marker,
                len,
                can_open,
                can_close,
            } => Some(DelimiterState {
                marker,
                len,
                remaining: len,
                can_open,
                can_close,
                opens: Vec::new(),
                closes: Vec::new(),
            }),
            _ => None,
        })
        .collect();
    match_delimiters(&mut delimiters);

    let mut tree = TreeBuilder::default();
    let mut delimiters = delimiters.into_iter();
    let mut marker_buf = String::new();
    for item in items {
        match item {
            Item::Text(text) => tree.text(&text),
            Item::Node(node) => tree.node(node),
            Item::Delimiter { .. } => {
                let Some(d) = delimiters.next() else { continue };
                // A run is laid out as [closing chars][literal chars][opening chars].
                for _ in &d.closes {
                    tree.close();
                }
                marker_buf.clear();
                marker_buf.extend(std::iter::repeat_n(char::from(d.marker), d.remaining));
                tree.text(&marker_buf);
                for &kind in d.opens.iter().rev() {
                    tree.open(kind);
                }
            }
        }
    }
    tree.root
}

#[cfg(test)]
mod tests {
    use super::*;
    use Inline::{Code, Emphasis as Em, HardBreak, Html, SoftBreak, Strong, Text};

    fn parse(s: &str) -> Vec<Inline> {
        parse_inlines(s, &RefMap::new())
    }

    fn t(s: &str) -> Inline {
        Text(s.into())
    }

    fn link(destination: &str, title: &str, children: Vec<Inline>) -> Inline {
        Inline::Link(Link {
            destination: destination.into(),
            title: title.into(),
            children,
        })
    }

    #[test]
    fn plain_and_empty() {
        assert_eq!(parse("hello"), vec![t("hello")]);
        assert_eq!(parse("  \n "), vec![]);
    }

    #[test]
    fn emphasis_basics() {
        assert_eq!(parse("*a*"), vec![Em(vec![t("a")])]);
        assert_eq!(parse("__a__"), vec![Strong(vec![t("a")])]);
        assert_eq!(parse("***x***"), vec![Em(vec![Strong(vec![t("x")])])]);
        assert_eq!(
            parse("*a **b** c*"),
            vec![Em(vec![t("a "), Strong(vec![t("b")]), t(" c")])]
        );
        assert_eq!(parse("*foo"), vec![t("*foo")]);
        assert_eq!(parse("**foo*"), vec![t("*"), Em(vec![t("foo")])]);
        assert_eq!(parse("snake_case_name"), vec![t("snake_case_name")]);
        assert_eq!(parse("*foo**bar*"), vec![Em(vec![t("foo**bar")])]);
        assert_eq!(parse("a * b"), vec![t("a * b")]);
    }

    #[test]
    fn unicode_flanking() {
        // `€` is punctuation, so a closer between it and a letter is not right-flanking.
        assert_eq!(parse("*€*x"), vec![t("*€*x")]);
        assert_eq!(parse("a *€* b"), vec![t("a "), Em(vec![t("€")]), t(" b")]);
        assert_eq!(parse("a\u{A0}*b*"), vec![t("a\u{A0}"), Em(vec![t("b")])]);
    }

    #[test]
    fn code_spans() {
        assert_eq!(parse("`a`"), vec![Code("a".into())]);
        assert_eq!(parse("`` a`b ``"), vec![Code("a`b".into())]);
        assert_eq!(parse("`  `"), vec![Code("  ".into())]);
        assert_eq!(parse("`a\nb`"), vec![Code("a b".into())]);
        assert_eq!(parse("``a`"), vec![t("``a`")]);
        // Repeated unmatched runs use the cached index.
        assert_eq!(parse("`` ` `` ``"), vec![Code("`".into()), t(" ``")]);
        assert_eq!(parse("```a``b`"), vec![t("```a``b`")]);
    }

    #[test]
    fn breaks_and_escapes() {
        assert_eq!(parse("a  \nb"), vec![t("a"), HardBreak, t("b")]);
        assert_eq!(parse("a \n  b"), vec![t("a"), SoftBreak, t("b")]);
        assert_eq!(parse("a\\\nb"), vec![t("a"), HardBreak, t("b")]);
        assert_eq!(parse("\\*a\\b\\"), vec![t("*a\\b\\")]);
    }

    #[test]
    fn entities_and_html() {
        assert_eq!(parse("&copy; &nope; &"), vec![t("© &nope; &")]);
        assert_eq!(
            parse("a <b>c</b>"),
            vec![t("a "), Html("<b>".into()), t("c"), Html("</b>".into())]
        );
        assert_eq!(parse("a < b"), vec![t("a < b")]);
    }

    #[test]
    fn autolinks() {
        assert_eq!(parse("<http://a.b/c d>"), vec![t("<http://a.b/c d>")]);
        assert_eq!(
            parse("<http://a.b/[x]>"),
            vec![link("http://a.b/%5Bx%5D", "", vec![t("http://a.b/[x]")])]
        );
        assert_eq!(
            parse("<me@x.org>"),
            vec![link("mailto:me@x.org", "", vec![t("me@x.org")])]
        );
    }

    #[test]
    fn inline_links() {
        assert_eq!(parse("[a](/u \"t\")"), vec![link("/u", "t", vec![t("a")])]);
        assert_eq!(parse("[a]()"), vec![link("", "", vec![t("a")])]);
        assert_eq!(
            parse("[a](<b c> 'd')"),
            vec![link("b%20c", "d", vec![t("a")])]
        );
        assert_eq!(
            parse("[a](x(y)z (t))"),
            vec![link("x(y)z", "t", vec![t("a")])]
        );
        assert_eq!(parse("[a](x \"t)"), vec![t("[a](x \"t)")]);
        assert_eq!(parse("[a](<b)"), vec![t("[a](<b)")]);
        assert_eq!(
            parse("[a](b\"t\")"),
            vec![link("b%22t%22", "", vec![t("a")])]
        );
        assert_eq!(parse("[a](x (t(u)))"), vec![t("[a](x (t(u)))")]);
    }

    #[test]
    fn images_and_nesting() {
        assert_eq!(
            parse("![*a*](i.png)"),
            vec![Inline::Image(Link {
                destination: "i.png".into(),
                title: String::new(),
                children: vec![Em(vec![t("a")])],
            })]
        );
        // No links inside links: the outer brackets stay literal.
        assert_eq!(
            parse("[a [b](c)](d)"),
            vec![t("[a "), link("c", "", vec![t("b")]), t("](d)")]
        );
        assert_eq!(parse("]["), vec![t("][")]);
    }

    #[test]
    fn reference_links() {
        let mut refmap = RefMap::new();
        assert_eq!(
            parse_reference("[Foo Bar]: /url 'title'\nrest", &mut refmap),
            24
        );
        let p = |s| parse_inlines(s, &refmap);
        let foo = |children| link("/url", "title", children);
        assert_eq!(p("[foo bar]"), vec![foo(vec![t("foo bar")])]);
        assert_eq!(p("[x][FOO  bar]"), vec![foo(vec![t("x")])]);
        assert_eq!(p("[foo bar][]"), vec![foo(vec![t("foo bar")])]);
        assert_eq!(p("[x][nope]"), vec![t("[x][nope]")]);
        assert_eq!(p("[x][]"), vec![t("[x][]")]);
    }

    #[test]
    fn reference_definitions() {
        let mut refmap = RefMap::new();
        assert_eq!(parse_reference("[a]: <> \"t\"  \n", &mut refmap), 14);
        assert_eq!(parse_reference("[b]:\n/u\n'multi\nline'", &mut refmap), 20);
        // A title that doesn't end the line is dropped, keeping the definition.
        assert_eq!(parse_reference("[c]: /u\n\"t\" x", &mut refmap), 8);
        assert_eq!(refmap["C"].title, "");
        // First definition wins.
        assert_eq!(parse_reference("[A]: /other", &mut refmap), 11);
        assert_eq!(refmap["A"].destination, "");
        for bad in [
            "[d]: /u x",
            "[e] /u",
            "[]: /u",
            "[ ]: /u",
            "x",
            "[f]:",
            "[g]: <a",
        ] {
            assert_eq!(parse_reference(bad, &mut refmap), 0, "{bad:?}");
        }
    }

    #[test]
    fn reference_edge_cases() {
        let mut refmap = RefMap::new();
        // Indentation after the line break before the destination.
        assert_eq!(parse_reference("[a]:\n   /u", &mut refmap), 10);
        assert_eq!(refmap["A"].destination, "/u");
        // Unterminated label.
        assert_eq!(parse_reference("[abc", &mut refmap), 0);
        assert_eq!(parse_reference("[a\\", &mut refmap), 0);
    }

    #[test]
    fn tree_builder_ignores_unbalanced_close() {
        let mut tree = TreeBuilder::default();
        tree.close();
        tree.text("x");
        assert_eq!(tree.root, vec![t("x")]);
    }

    #[test]
    fn long_labels_are_rejected() {
        let mut refmap = RefMap::new();
        let long = "x".repeat(1000);
        assert_eq!(parse_reference(&format!("[{long}]: /u"), &mut refmap), 0);
        let shorter = "x".repeat(999);
        assert!(parse_reference(&format!("[{shorter}]: /u"), &mut refmap) > 0);
        assert_eq!(
            parse_inlines(&format!("[{long}]"), &refmap),
            vec![t(&format!("[{long}]"))]
        );
    }
}
