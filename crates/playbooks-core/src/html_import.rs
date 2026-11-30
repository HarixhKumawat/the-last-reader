//! Wraps a web page in a minimal EPUB so the reader can ingest an HTML URL.
//!
//! ```text
//! GET https://host/chapter.html
//!             │
//!             ▼
//!   title + raw HTML ──▶ OEBPS/page.xhtml
//!             │                │
//!             └── OPF/spine ────┘
//!                        ▼
//!                    EPUB bytes
//! ```
//!
//! The page keeps its HTML; the reader parses HTML5, not strict XHTML.

use std::io::{Cursor, Write};

use zip::write::SimpleFileOptions;

use crate::error::{Error, Result};

const CONTAINER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#;

/// Builds a one-chapter EPUB from an HTML page. `source` is stored as the book's identifier.
pub fn epub_from_html(html: &str, source: &str) -> Result<Vec<u8>> {
    let title = page_title(html).unwrap_or_else(|| "Imported page".into());
    let page = wrap_page(html);
    let nav = nav_xhtml(&title);
    let opf = opf_xml(&title, source);

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let deflated =
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    zip.start_file("mimetype", stored)?;
    zip.write_all(b"application/epub+zip")?;

    for (name, data) in [
        ("META-INF/container.xml", CONTAINER),
        ("OEBPS/content.opf", opf.as_str()),
        ("OEBPS/nav.xhtml", nav.as_str()),
        ("OEBPS/page.xhtml", page.as_str()),
    ] {
        zip.start_file(name, deflated)?;
        zip.write_all(data.as_bytes())?;
    }

    zip.finish()
        .map(|cursor| cursor.into_inner())
        .map_err(|error| Error::Book(format!("could not build EPUB: {error}")))
}

/// Extracts `<title>` with a forgiving scan; HTML parsing here would cost more than it saves.
pub fn page_title(html: &str) -> Option<String> {
    let lower = html.to_lowercase();
    let start = lower.find("<title")?;
    let open_end = lower[start..].find('>')? + start + 1;
    let close = lower[open_end..].find("</title>")? + open_end;
    let title = strip_tags(&html[open_end..close]);
    let title = crate::epub::entities::decode(title.trim(), crate::epub::entities::Mode::Text);
    (!title.is_empty()).then(|| title.to_string())
}

fn wrap_page(html: &str) -> String {
    // Keep the page as authored. html5ever tolerates a full document inside page.xhtml.
    if html.to_lowercase().contains("<body") {
        return html.to_string();
    }
    format!("<!DOCTYPE html><html><head><meta charset=\"utf-8\"></head><body>{html}</body></html>")
}

fn nav_xhtml(title: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
<head><title>Contents</title></head>
<body><nav epub:type="toc"><ol><li><a href="page.xhtml">{}</a></li></ol></nav></body>
</html>"#,
        xml_escape(title)
    )
}

fn opf_xml(title: &str, source: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="uid">{}</dc:identifier>
    <dc:title>{}</dc:title>
    <dc:language>en</dc:language>
    <dc:source>{}</dc:source>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="page" href="page.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine><itemref idref="page"/></spine>
</package>"#,
        xml_escape(source),
        xml_escape(title),
        xml_escape(source)
    )
}

fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::epub::Epub;

    const PAGE: &str = r#"<html><head><title>Server Chapter</title></head>
<body><h1>Arrival</h1><p>First line<p>Second line</body></html>"#;

    #[test]
    fn wraps_html_into_a_readable_epub() {
        let bytes = epub_from_html(PAGE, "https://example.test/chapter.html").unwrap();
        let epub = Epub::from_bytes(bytes).unwrap();

        assert_eq!(epub.title(), "Server Chapter");
        assert_eq!(epub.chapters().len(), 1);

        let chapter = epub.chapter(0).unwrap();
        let texts: Vec<&str> = chapter.blocks.iter().map(|block| block.text()).collect();
        assert_eq!(texts, ["Arrival", "First line", "Second line"]);
    }

    #[test]
    fn finds_a_title_case_insensitively() {
        assert_eq!(
            page_title("<HTML><TITLE> A &amp; B </TITLE></HTML>").as_deref(),
            Some("A & B")
        );
        assert_eq!(page_title("<p>no title</p>"), None);
    }
}
