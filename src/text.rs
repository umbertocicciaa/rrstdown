//! Character classes and string transformations shared by the parsers and
//! the renderer.

use crate::entities::ENTITIES;
use crate::unicode_tables::PUNCTUATION;

/// Spaces, tabs and line endings (`[ \t\n\r]`).
pub(crate) fn is_line_whitespace(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

/// CommonMark "Unicode whitespace character": `Zs`, tab, LF, FF, CR.
pub(crate) fn is_unicode_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// CommonMark "Unicode punctuation character": general category `P*` or `S*`.
pub(crate) fn is_unicode_punctuation(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_punctuation();
    }
    let cp = u32::from(c);
    PUNCTUATION
        .binary_search_by(|&(lo, hi)| {
            if hi < cp {
                std::cmp::Ordering::Less
            } else if lo > cp {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Appends `text` with `&`, `<`, `>` and `"` replaced by entities.
pub(crate) fn push_escaped_html(out: &mut String, text: &str) {
    let mut last = 0;
    for (i, byte) in text.bytes().enumerate() {
        let entity = match byte {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            _ => continue,
        };
        out.push_str(&text[last..i]);
        out.push_str(entity);
        last = i + 1;
    }
    out.push_str(&text[last..]);
}

/// Looks up an HTML5 named character reference (without `&` and `;`).
pub(crate) fn named_entity(name: &str) -> Option<&'static str> {
    ENTITIES
        .binary_search_by(|(n, _)| n.cmp(&name))
        .ok()
        .map(|i| ENTITIES[i].1)
}

/// Parses an entity or numeric character reference at the start of `s`
/// (which must begin with `&`). Returns the decoded text and the number of
/// bytes consumed, or `None` if there is no valid reference.
pub(crate) fn parse_entity(s: &str) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    if bytes.first() != Some(&b'&') {
        return None;
    }
    if bytes.get(1) == Some(&b'#') {
        let (start, radix, max_digits) = if matches!(bytes.get(2), Some(b'x' | b'X')) {
            (3, 16, 6)
        } else {
            (2, 10, 7)
        };
        let digits = bytes[start..]
            .iter()
            .take_while(|b| b.is_ascii_hexdigit() && (radix == 16 || b.is_ascii_digit()))
            .count();
        if digits == 0 || digits > max_digits || bytes.get(start + digits) != Some(&b';') {
            return None;
        }
        let code = u32::from_str_radix(&s[start..start + digits], radix).ok()?;
        let c = match code {
            0 => char::REPLACEMENT_CHARACTER,
            _ => char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER),
        };
        return Some((c.to_string(), start + digits + 1));
    }

    let name_len = bytes[1..]
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric())
        .count();
    if !(2..=32).contains(&name_len)
        || !bytes[1].is_ascii_alphabetic()
        || bytes.get(1 + name_len) != Some(&b';')
    {
        return None;
    }
    named_entity(&s[1..=name_len]).map(|text| (text.to_owned(), name_len + 2))
}

/// Resolves backslash escapes and entity references in `s`.
pub(crate) fn unescape(s: &str) -> String {
    if !s.contains(['\\', '&']) {
        return s.to_owned();
    }
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if bytes.get(i + 1).is_some_and(u8::is_ascii_punctuation) => {
                out.push_str(&s[last..i]);
                out.push(char::from(bytes[i + 1]));
                i += 2;
                last = i;
            }
            b'&' => {
                if let Some((text, len)) = parse_entity(&s[i..]) {
                    out.push_str(&s[last..i]);
                    out.push_str(&text);
                    i += len;
                    last = i;
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    out.push_str(&s[last..]);
    out
}

/// Percent-encodes a link destination the way `commonmark.js` does: existing
/// `%XX` escapes and URL-safe characters are kept, everything else is
/// UTF-8 percent-encoded.
pub(crate) fn normalize_uri(uri: &str) -> String {
    const SAFE: &[u8] = b";/?:@&=+$,-_.!~*'()#";
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let bytes = uri.as_bytes();
    let mut out = String::with_capacity(uri.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'%'
            && bytes.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
            && bytes.get(i + 2).is_some_and(u8::is_ascii_hexdigit)
        {
            out.push_str(&uri[i..i + 3]);
            i += 3;
            continue;
        }
        if b.is_ascii_alphanumeric() || SAFE.contains(&b) {
            out.push(char::from(b));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(b >> 4)]));
            out.push(char::from(HEX[usize::from(b & 0xF)]));
        }
        i += 1;
    }
    out
}

/// Normalizes a link label (without its brackets) for reference matching:
/// trims, collapses internal whitespace and applies Unicode case folding.
pub(crate) fn normalize_label(label: &str) -> String {
    let collapsed = label
        .split(|c: char| c.is_ascii() && is_line_whitespace(c as u8))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    collapsed.to_lowercase().to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitespace_classes() {
        assert!(is_unicode_whitespace('\u{A0}'));
        assert!(is_unicode_whitespace('\u{3000}'));
        assert!(!is_unicode_whitespace('x'));
        assert!(!is_unicode_whitespace('\u{200B}'));
        assert!(is_line_whitespace(b'\r'));
        assert!(!is_line_whitespace(b'\x0C'));
    }

    #[test]
    fn punctuation_classes() {
        for c in ['!', '~', '£', '€', '¿', '—', '「', '\u{1F600}'] {
            assert!(is_unicode_punctuation(c), "{c:?}");
        }
        for c in ['a', '1', ' ', 'é', '中'] {
            assert!(!is_unicode_punctuation(c), "{c:?}");
        }
    }

    #[test]
    fn escaping() {
        let mut out = String::new();
        push_escaped_html(&mut out, "a<b>&\"c\"é");
        assert_eq!(out, "a&lt;b&gt;&amp;&quot;c&quot;é");
    }

    #[test]
    fn entities() {
        assert_eq!(parse_entity("&amp;x"), Some(("&".into(), 5)));
        assert_eq!(parse_entity("&ngE;"), Some(("\u{2267}\u{338}".into(), 5)));
        assert_eq!(parse_entity("&#35;"), Some(("#".into(), 5)));
        assert_eq!(parse_entity("&#X22;"), Some(("\"".into(), 6)));
        assert_eq!(parse_entity("&#0;"), Some(("\u{FFFD}".into(), 4)));
        assert_eq!(parse_entity("&#xD800;"), Some(("\u{FFFD}".into(), 8)));
        assert_eq!(parse_entity("&#x110000;"), Some(("\u{FFFD}".into(), 10)));
        assert_eq!(parse_entity("&#87654321;"), None);
        assert_eq!(parse_entity("&#abcdef0;"), None);
        assert_eq!(parse_entity("&#;"), None);
        assert_eq!(parse_entity("&#12"), None);
        assert_eq!(parse_entity("&nosuchentity;"), None);
        assert_eq!(parse_entity("&a;"), None);
        assert_eq!(parse_entity("&1ab;"), None);
        assert_eq!(parse_entity("&amp"), None);
        assert_eq!(parse_entity("amp;"), None);
    }

    #[test]
    fn unescaping() {
        assert_eq!(unescape("plain"), "plain");
        assert_eq!(unescape(r"\*a\b &amp; &bogus; \"), r"*a\b & &bogus; \");
        assert_eq!(unescape("&ouml;&"), "ö&");
    }

    #[test]
    fn uri_normalization() {
        assert_eq!(
            normalize_uri("http://a.b/c?d=e&f#g"),
            "http://a.b/c?d=e&f#g"
        );
        assert_eq!(normalize_uri("a b\\[ä]"), "a%20b%5C%5B%C3%A4%5D");
        assert_eq!(normalize_uri("%20%zz%4"), "%20%25zz%254");
    }

    #[test]
    fn label_normalization() {
        assert_eq!(normalize_label("  Foo \n\t bar "), "FOO BAR");
        assert_eq!(normalize_label("ẞ"), normalize_label("SS"));
        assert_eq!(normalize_label(" \n "), "");
    }
}
