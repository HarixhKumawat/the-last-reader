//! XHTML entity repair.
//!
//! EPUB XHTML declares the XHTML DTD, whose named entities a strict XML parser does not load.
//! Decode the common set before parsing. The five XML built-ins stay encoded in XHTML mode,
//! because decoding `&amp;` into `&` would make the document invalid XML.

/// Which grammar will read the output.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// For an XML parser: leave `amp`, `lt`, `gt`, `quot` and `apos` alone.
    Xhtml,
    /// For plain display text: decode every entity.
    Text,
}

/// Named entities worth carrying into the reader. Typography is most of them.
const NAMED: [(&str, &str); 34] = [
    ("nbsp", "\u{a0}"),
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("apos", "'"),
    ("mdash", "\u{2014}"),
    ("ndash", "\u{2013}"),
    ("hellip", "\u{2026}"),
    ("lsquo", "\u{2018}"),
    ("rsquo", "\u{2019}"),
    ("ldquo", "\u{201c}"),
    ("rdquo", "\u{201d}"),
    ("laquo", "\u{ab}"),
    ("raquo", "\u{bb}"),
    ("copy", "\u{a9}"),
    ("reg", "\u{ae}"),
    ("trade", "\u{2122}"),
    ("deg", "\u{b0}"),
    ("middot", "\u{b7}"),
    ("bull", "\u{2022}"),
    ("dagger", "\u{2020}"),
    ("eacute", "\u{e9}"),
    ("egrave", "\u{e8}"),
    ("agrave", "\u{e0}"),
    ("aacute", "\u{e1}"),
    ("iacute", "\u{ed}"),
    ("oacute", "\u{f3}"),
    ("uacute", "\u{fa}"),
    ("ntilde", "\u{f1}"),
    ("uuml", "\u{fc}"),
    ("ouml", "\u{f6}"),
    ("auml", "\u{e4}"),
    ("szlig", "\u{df}"),
];

/// XML's own entities, which every conforming parser already knows.
const XML_BUILTIN: [&str; 5] = ["amp", "lt", "gt", "quot", "apos"];

/// Decodes numeric and known named entities. Unknown names stay untouched for the fallback.
pub fn decode(input: &str, mode: Mode) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find(';') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let name = &after[..end];

        if mode == Mode::Xhtml && XML_BUILTIN.contains(&name) {
            out.push('&');
            out.push_str(name);
            out.push(';');
            rest = &after[end + 1..];
            continue;
        }

        if let Some(text) = entity(name) {
            out.push_str(&text);
            rest = &after[end + 1..];
            continue;
        }

        // Unknown entity: hand it back as text so the parser's failure triggers the caller's
        // strip-tags fallback rather than silently losing a paragraph.
        out.push('&');
        out.push_str(name);
        out.push(';');
        rest = &after[end + 1..];
    }

    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<String> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(code).map(|c| c.to_string());
    }

    NAMED
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| (*value).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_named_and_numeric_entities() {
        let text = decode("a&nbsp;b &amp; c &#8212; d &#x2014; e", Mode::Text);
        assert_eq!(text, "a\u{a0}b & c \u{2014} d \u{2014} e");
    }

    #[test]
    fn xhtml_mode_keeps_xml_builtins() {
        assert_eq!(decode("a &amp; b", Mode::Xhtml), "a &amp; b");
        assert_eq!(decode("a &nbsp; b", Mode::Xhtml), "a \u{a0} b");
    }

    #[test]
    fn leaves_unknown_entities_for_the_fallback() {
        assert_eq!(decode("x &bogus; y", Mode::Text), "x &bogus; y");
    }
}
