//! Hand-written matchers for the syntactic constructs the CommonMark spec
//! defines with regular expressions. All functions work on bytes and return
//! the length of the match at the start of the input.

/// Block-level tag names that start an HTML block of type 6.
const BLOCK_TAGS: &[&str] = &[
    "address",
    "article",
    "aside",
    "base",
    "basefont",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hr",
    "html",
    "iframe",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "menuitem",
    "nav",
    "noframes",
    "ol",
    "optgroup",
    "option",
    "p",
    "param",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
];

/// Tag names that start an HTML block of type 1.
const RAW_TAGS: &[&str] = &["pre", "script", "style", "textarea"];

fn is_space_or_tab(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

/// Whitespace as used inside HTML tags (`\s` in the reference regexes).
fn is_html_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0B' | b'\x0C')
}

fn skip_while(s: &[u8], mut i: usize, f: impl Fn(u8) -> bool) -> usize {
    while i < s.len() && f(s[i]) {
        i += 1;
    }
    i
}

/// Returns true if `s` contains only spaces and tabs.
pub(crate) fn is_blank(s: &[u8]) -> bool {
    s.iter().all(|&b| is_space_or_tab(b))
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn find_ignore_case(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle))
}

// ---------------------------------------------------------------------------
// Block markers

/// `---`, `***` or `___` (three or more, optionally space-separated).
pub(crate) fn thematic_break(s: &[u8]) -> bool {
    let Some(&marker) = s.first() else {
        return false;
    };
    if !matches!(marker, b'*' | b'-' | b'_') {
        return false;
    }
    let mut count = 0;
    for &b in s {
        if b == marker {
            count += 1;
        } else if !is_space_or_tab(b) {
            return false;
        }
    }
    count >= 3
}

/// ATX heading opener: returns `(level, length including trailing spaces)`.
pub(crate) fn atx_heading(s: &[u8]) -> Option<(u8, usize)> {
    let hashes = skip_while(s, 0, |b| b == b'#');
    if hashes == 0 || hashes > 6 {
        return None;
    }
    match s.get(hashes) {
        None => Some((u8::try_from(hashes).ok()?, hashes)),
        Some(&b) if is_space_or_tab(b) => Some((
            u8::try_from(hashes).ok()?,
            skip_while(s, hashes, is_space_or_tab),
        )),
        Some(_) => None,
    }
}

/// Removes an optional ATX closing sequence (`  ###  `) from heading content.
pub(crate) fn strip_atx_closing(s: &str) -> &str {
    let trimmed = s.trim_end_matches([' ', '\t']);
    let without_hashes = trimmed.trim_end_matches('#');
    if without_hashes.len() == trimmed.len() {
        return s;
    }
    if without_hashes.trim_start_matches([' ', '\t']).is_empty() {
        return "";
    }
    let before = without_hashes.trim_end_matches([' ', '\t']);
    if before.len() == without_hashes.len() {
        s
    } else {
        before
    }
}

/// Opening code fence: returns `(fence char, fence length)`.
pub(crate) fn open_code_fence(s: &[u8]) -> Option<(u8, usize)> {
    let &c = s.first()?;
    if c != b'`' && c != b'~' {
        return None;
    }
    let len = skip_while(s, 0, |b| b == c);
    if len < 3 || (c == b'`' && s[len..].contains(&b'`')) {
        return None;
    }
    Some((c, len))
}

/// Closing code fence made of `c`: returns its length.
pub(crate) fn close_code_fence(s: &[u8], c: u8) -> Option<usize> {
    let len = skip_while(s, 0, |b| b == c);
    (len >= 3 && is_blank(&s[len..])).then_some(len)
}

/// Setext underline: returns the heading level (1 for `=`, 2 for `-`).
pub(crate) fn setext_underline(s: &[u8]) -> Option<u8> {
    let &c = s.first()?;
    let level = match c {
        b'=' => 1,
        b'-' => 2,
        _ => return None,
    };
    let len = skip_while(s, 0, |b| b == c);
    is_blank(&s[len..]).then_some(level)
}

// ---------------------------------------------------------------------------
// HTML

fn tag_name(s: &[u8], i: usize) -> Option<usize> {
    if !s.get(i)?.is_ascii_alphabetic() {
        return None;
    }
    Some(skip_while(s, i + 1, |b| {
        b.is_ascii_alphanumeric() || b == b'-'
    }))
}

fn attribute_name(s: &[u8], i: usize) -> Option<usize> {
    let &first = s.get(i)?;
    if !(first.is_ascii_alphabetic() || first == b'_' || first == b':') {
        return None;
    }
    Some(skip_while(s, i + 1, |b| {
        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-')
    }))
}

fn attribute_value(s: &[u8], i: usize) -> Option<usize> {
    if let q @ (b'\'' | b'"') = *s.get(i)? {
        let end = s[i + 1..].iter().position(|&b| b == q)?;
        return Some(i + 1 + end + 1);
    }
    let end = skip_while(s, i, |b| {
        !matches!(b, b'"' | b'\'' | b'=' | b'<' | b'>' | b'`') && b > b' '
    });
    (end > i).then_some(end)
}

/// `<tag attr="value" ... />`
pub(crate) fn open_tag(s: &[u8]) -> Option<usize> {
    if s.first() != Some(&b'<') {
        return None;
    }
    let mut i = tag_name(s, 1)?;
    loop {
        let after_space = skip_while(s, i, is_html_space);
        if after_space == i {
            break;
        }
        let Some(name_end) = attribute_name(s, after_space) else {
            break;
        };
        i = name_end;
        let eq = skip_while(s, i, is_html_space);
        if s.get(eq) == Some(&b'=')
            && let Some(value_end) = attribute_value(s, skip_while(s, eq + 1, is_html_space))
        {
            i = value_end;
        }
    }
    i = skip_while(s, i, is_html_space);
    if s.get(i) == Some(&b'/') {
        i += 1;
    }
    (s.get(i) == Some(&b'>')).then_some(i + 1)
}

/// `</tag >`
pub(crate) fn close_tag(s: &[u8]) -> Option<usize> {
    if !s.starts_with(b"</") {
        return None;
    }
    let i = skip_while(s, tag_name(s, 2)?, is_html_space);
    (s.get(i) == Some(&b'>')).then_some(i + 1)
}

fn delimited(s: &[u8], open: &[u8], close: &[u8]) -> Option<usize> {
    if !s.starts_with(open) {
        return None;
    }
    find(&s[open.len()..], close).map(|end| open.len() + end + close.len())
}

fn comment(s: &[u8]) -> Option<usize> {
    if s.starts_with(b"<!-->") {
        Some(5)
    } else if s.starts_with(b"<!--->") {
        Some(6)
    } else {
        delimited(s, b"<!--", b"-->")
    }
}

fn declaration(s: &[u8]) -> Option<usize> {
    if !s.starts_with(b"<!") || !s.get(2)?.is_ascii_alphabetic() {
        return None;
    }
    s.iter().position(|&b| b == b'>').map(|end| end + 1)
}

/// Any inline raw HTML construct: open/close tag, comment, processing
/// instruction, declaration or CDATA section.
pub(crate) fn html_tag(s: &[u8]) -> Option<usize> {
    open_tag(s)
        .or_else(|| close_tag(s))
        .or_else(|| comment(s))
        .or_else(|| delimited(s, b"<?", b"?>"))
        .or_else(|| delimited(s, b"<![CDATA[", b"]]>"))
        .or_else(|| declaration(s))
}

fn tag_name_in(s: &[u8], names: &[&str]) -> bool {
    let end = skip_while(s, 0, |b| b.is_ascii_alphanumeric());
    names
        .iter()
        .any(|name| s[..end].eq_ignore_ascii_case(name.as_bytes()))
}

/// Determines which kind of HTML block (1-7) `s` starts, if any. Type 7
/// cannot interrupt a paragraph, so the caller says whether it is allowed.
pub(crate) fn html_block_start(s: &[u8], allow_type_7: bool) -> Option<u8> {
    if s.first() != Some(&b'<') {
        return None;
    }
    let rest = &s[1..];

    if tag_name_in(rest, RAW_TAGS) {
        let end = skip_while(rest, 0, |b| b.is_ascii_alphanumeric());
        if rest.get(end).is_none_or(|&b| b == b'>' || is_html_space(b)) {
            return Some(1);
        }
    }
    if rest.starts_with(b"!--") {
        return Some(2);
    }
    if rest.starts_with(b"?") {
        return Some(3);
    }
    if rest.starts_with(b"!") && rest.get(1).is_some_and(u8::is_ascii_alphabetic) {
        return Some(4);
    }
    if rest.starts_with(b"![CDATA[") {
        return Some(5);
    }

    let name = rest.strip_prefix(b"/").unwrap_or(rest);
    if tag_name_in(name, BLOCK_TAGS) {
        let end = skip_while(name, 0, |b| b.is_ascii_alphanumeric());
        let after = &name[end..];
        if after.is_empty()
            || is_html_space(after[0])
            || after[0] == b'>'
            || after.starts_with(b"/>")
        {
            return Some(6);
        }
    }

    if allow_type_7 && !tag_name_in(name, RAW_TAGS) {
        let end = open_tag(s).or_else(|| close_tag(s))?;
        if s[end..].iter().all(|&b| is_html_space(b)) {
            return Some(7);
        }
    }
    None
}

/// Whether `line` contains the end condition for an HTML block of `kind` 1-5.
pub(crate) fn html_block_end(kind: u8, line: &[u8]) -> bool {
    match kind {
        1 => RAW_TAGS.iter().any(|tag| {
            let close = format!("</{tag}>");
            find_ignore_case(line, close.as_bytes())
        }),
        2 => find(line, b"-->").is_some(),
        3 => find(line, b"?>").is_some(),
        4 => line.contains(&b'>'),
        5 => find(line, b"]]>").is_some(),
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Autolinks

/// `<scheme:...>`: returns the full match length.
pub(crate) fn uri_autolink(s: &[u8]) -> Option<usize> {
    if s.first() != Some(&b'<') || !s.get(1)?.is_ascii_alphabetic() {
        return None;
    }
    let scheme_end = skip_while(s, 2, |b| {
        b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-')
    });
    if !(3..=33).contains(&scheme_end) || s.get(scheme_end) != Some(&b':') {
        return None;
    }
    let end = skip_while(s, scheme_end + 1, |b| b > b' ' && b != b'<' && b != b'>');
    (s.get(end) == Some(&b'>')).then_some(end + 1)
}

/// `<user@example.com>`: returns the full match length.
pub(crate) fn email_autolink(s: &[u8]) -> Option<usize> {
    const LOCAL: &[u8] = b".!#$%&'*+/=?^_`{|}~-";
    if s.first() != Some(&b'<') {
        return None;
    }
    let at = skip_while(s, 1, |b| b.is_ascii_alphanumeric() || LOCAL.contains(&b));
    if at == 1 || s.get(at) != Some(&b'@') {
        return None;
    }
    let mut i = at + 1;
    loop {
        let end = skip_while(s, i, |b| b.is_ascii_alphanumeric() || b == b'-');
        let label = &s[i..end];
        if label.is_empty()
            || label.len() > 63
            || label[0] == b'-'
            || label[label.len() - 1] == b'-'
        {
            return None;
        }
        match s.get(end) {
            Some(b'.') => i = end + 1,
            Some(b'>') => return Some(end + 1),
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thematic_breaks() {
        assert!(thematic_break(b"***"));
        assert!(thematic_break(b"- - -\t"));
        assert!(!thematic_break(b"--"));
        assert!(!thematic_break(b"-*-"));
        assert!(!thematic_break(b"=="));
        assert!(!thematic_break(b""));
    }

    #[test]
    fn atx() {
        assert_eq!(atx_heading(b"# x"), Some((1, 2)));
        assert_eq!(atx_heading(b"###   x"), Some((3, 6)));
        assert_eq!(atx_heading(b"##"), Some((2, 2)));
        assert_eq!(atx_heading(b"#x"), None);
        assert_eq!(atx_heading(b"####### x"), None);
        assert_eq!(atx_heading(b"x"), None);
    }

    #[test]
    fn atx_closing() {
        assert_eq!(strip_atx_closing("foo ##  "), "foo");
        assert_eq!(strip_atx_closing("foo#"), "foo#");
        assert_eq!(strip_atx_closing("foo"), "foo");
        assert_eq!(strip_atx_closing(" ### "), "");
        assert_eq!(strip_atx_closing("foo \\#"), "foo \\#");
    }

    #[test]
    fn fences() {
        assert_eq!(open_code_fence(b"```rust"), Some((b'`', 3)));
        assert_eq!(open_code_fence(b"~~~~ a`b"), Some((b'~', 4)));
        assert_eq!(open_code_fence(b"``` a`b"), None);
        assert_eq!(open_code_fence(b"``"), None);
        assert_eq!(open_code_fence(b"x"), None);
        assert_eq!(open_code_fence(b""), None);
        assert_eq!(close_code_fence(b"````  ", b'`'), Some(4));
        assert_eq!(close_code_fence(b"``` x", b'`'), None);
    }

    #[test]
    fn setext() {
        assert_eq!(setext_underline(b"=== "), Some(1));
        assert_eq!(setext_underline(b"-"), Some(2));
        assert_eq!(setext_underline(b"-- -"), None);
        assert_eq!(setext_underline(b"x"), None);
        assert_eq!(setext_underline(b""), None);
    }

    #[test]
    fn tags() {
        assert_eq!(open_tag(b"<a href=\"x\" b='y' c=z d>rest"), Some(24));
        assert_eq!(open_tag(b"<br/>"), Some(5));
        assert_eq!(open_tag(b"<a b = >"), None);
        assert_eq!(open_tag(b"<1>"), None);
        assert_eq!(open_tag(b"x"), None);
        assert_eq!(close_tag(b"</a  >"), Some(6));
        assert_eq!(close_tag(b"</a b>"), None);
        assert_eq!(html_tag(b"<!-- c -->x"), Some(10));
        assert_eq!(html_tag(b"<!-->"), Some(5));
        assert_eq!(html_tag(b"<!--->"), Some(6));
        assert_eq!(html_tag(b"<?php x ?>"), Some(10));
        assert_eq!(html_tag(b"<!DOCTYPE html>"), Some(15));
        assert_eq!(html_tag(b"<![CDATA[x]]>"), Some(13));
        assert_eq!(html_tag(b"<!-- open"), None);
        assert_eq!(html_tag(b"<!1>"), None);
    }

    #[test]
    fn html_blocks() {
        assert_eq!(html_block_start(b"<script>", false), Some(1));
        assert_eq!(html_block_start(b"<PRE", false), Some(1));
        assert_eq!(html_block_start(b"<prefix>", false), None);
        assert_eq!(html_block_start(b"<!-- x", false), Some(2));
        assert_eq!(html_block_start(b"<?x", false), Some(3));
        assert_eq!(html_block_start(b"<!DOCTYPE", false), Some(4));
        assert_eq!(html_block_start(b"<![CDATA[", false), Some(5));
        assert_eq!(html_block_start(b"</div>", false), Some(6));
        assert_eq!(html_block_start(b"<td/>", false), Some(6));
        assert_eq!(html_block_start(b"<custom a=1>  ", true), Some(7));
        assert_eq!(html_block_start(b"<custom a=1>", false), None);
        assert_eq!(html_block_start(b"<custom> x", true), None);
        assert_eq!(html_block_start(b"<pre/>", true), None);
        assert_eq!(html_block_start(b"x", true), None);
        assert!(html_block_end(1, b"x</STYLE>"));
        assert!(html_block_end(2, b"-->"));
        assert!(html_block_end(3, b"?>"));
        assert!(html_block_end(4, b">"));
        assert!(html_block_end(5, b"]]>"));
        assert!(!html_block_end(6, b"</div>"));
    }

    #[test]
    fn autolinks() {
        assert_eq!(uri_autolink(b"<http://a.b>"), Some(12));
        assert_eq!(uri_autolink(b"<a:b>"), None);
        assert_eq!(uri_autolink(b"<http://a b>"), None);
        assert_eq!(uri_autolink(b"<http"), None);
        assert_eq!(email_autolink(b"<a.b@c-d.e>"), Some(11));
        assert_eq!(email_autolink(b"<a@-b.c>"), None);
        assert_eq!(email_autolink(b"<a@b.>"), None);
        assert_eq!(email_autolink(b"<@b>"), None);
        assert_eq!(email_autolink(b"<a@b"), None);
        assert_eq!(email_autolink(b"x"), None);
    }
}
