//! EPUB package and XHTML conversion tests, driven by small in-memory archives.

use std::io::{Cursor, Write};

use zip::write::SimpleFileOptions;

use super::xhtml::{TextKind, parse_chapter};
use super::*;

const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#;

const OPF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>  The Test Book  </dc:title>
    <dc:creator>Ada Author</dc:creator>
    <dc:creator>Bea Writer</dc:creator>
    <dc:language>en</dc:language>
    <dc:description>&lt;p&gt;A &lt;b&gt;short&lt;/b&gt; tale.&lt;/p&gt;</dc:description>
    <dc:publisher>Test Press</dc:publisher>
    <dc:date>2026-01-02</dc:date>
    <meta name="cover" content="cover"/>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ch1" href="Text/chapter.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch2" href="Text/chapter2.xhtml" media-type="application/xhtml+xml"/>
    <item id="cover" href="Images/cover.jpg" media-type="image/jpeg"/>
    <item id="map" href="Images/map%20image.png" media-type="image/png"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
    <itemref idref="ch2"/>
    <itemref idref="nav"/>
  </spine>
</package>"#;

const NAV: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
  <body>
    <nav epub:type="toc">
      <ol>
        <li><a href="Text/chapter.xhtml">The Start</a></li>
        <li><a href="Text/chapter2.xhtml#part">Second Wind</a></li>
        <li><a href="Text/chapter2.xhtml#later">Later Wind</a></li>
      </ol>
    </nav>
  </body>
</html>"#;

const CHAPTER_ONE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
  <body>
    <h1>Chapter One</h1>
    <p>A small <em>test</em> of <strong>bold</strong>.</p>
    <img src="../Images/map%20image.png" alt="A map"/>
    <blockquote><p>Quoted &amp; true.</p></blockquote>
    <ul><li>First item</li></ul>
  </body>
</html>"#;

const CHAPTER_TWO: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
  <body>
    <h1 id="part">Second Wind</h1>
    <p>Second chapter&nbsp;text.</p>
    <h1 id="later">Later Wind</h1>
    <p>Later text.</p>
  </body>
</html>"#;

fn entry_options() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)
}

fn build_epub(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        writer.start_file(*name, entry_options()).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn write_exploded(root: &std::path::Path, files: &[(&str, &[u8])]) {
    for (name, bytes) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}

fn standard_files() -> [(&'static str, &'static [u8]); 8] {
    [
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", CONTAINER.as_bytes()),
        ("OEBPS/content.opf", OPF.as_bytes()),
        ("OEBPS/nav.xhtml", NAV.as_bytes()),
        ("OEBPS/Text/chapter.xhtml", CHAPTER_ONE.as_bytes()),
        ("OEBPS/Text/chapter2.xhtml", CHAPTER_TWO.as_bytes()),
        ("OEBPS/Images/cover.jpg", b"fake-jpeg"),
        ("OEBPS/Images/map image.png", b"fake-png"),
    ]
}

fn standard_epub() -> Vec<u8> {
    build_epub(&standard_files())
}

fn book() -> Epub {
    Epub::from_bytes(standard_epub()).expect("valid test EPUB")
}

#[test]
fn reads_metadata_and_spine_titles() {
    let book = book();
    assert_eq!(book.title(), "The Test Book");
    assert_eq!(book.authors(), ["Ada Author", "Bea Writer"]);
    assert_eq!(book.language(), Some("en"));
    assert_eq!(book.publisher(), Some("Test Press"));
    assert_eq!(book.published(), Some("2026-01-02"));
    assert_eq!(book.description(), Some("A short tale."));

    let chapters = book.chapters();
    assert_eq!(chapters.len(), 3, "the nav document is not prose");
    assert_eq!(chapters[0].title, "The Start");
    assert_eq!(chapters[1].title, "Second Wind");
    assert_eq!(chapters[2].title, "Later Wind");
    assert_eq!(chapters[0].href, "/OEBPS/Text/chapter.xhtml");
    assert!(!book.is_drm());
}

#[test]
fn converts_paragraphs_spans_images_and_quotes() {
    let chapter = book().chapter(0).unwrap();
    let texts: Vec<&str> = chapter.blocks.iter().map(Block::text).collect();
    assert_eq!(
        texts,
        [
            "Chapter One",
            "A small test of bold.",
            "A map",
            "Quoted & true.",
            "First item"
        ]
    );

    let Block::Heading { level, .. } = &chapter.blocks[0] else {
        panic!("expected heading, got {:?}", chapter.blocks[0]);
    };
    assert_eq!(*level, 1);

    let Block::Paragraph { text, spans, .. } = &chapter.blocks[1] else {
        panic!("expected paragraph");
    };
    assert_eq!(text, "A small test of bold.");
    assert_eq!(&text[8..12], "test");
    assert_eq!(&text[16..20], "bold");
    assert_eq!(spans.len(), 2);
    assert!(spans[0].italic && !spans[0].bold);
    assert!(spans[1].bold && !spans[1].italic);

    let Block::Image { href, alt } = &chapter.blocks[2] else {
        panic!("expected image");
    };
    assert_eq!(href, "/OEBPS/Images/map image.png");
    assert_eq!(alt, "A map");

    let Block::Paragraph { kind, .. } = &chapter.blocks[3] else {
        panic!("expected quote paragraph");
    };
    assert_eq!(*kind, TextKind::Quote);

    let Block::Paragraph { kind, .. } = &chapter.blocks[4] else {
        panic!("expected list paragraph");
    };
    assert_eq!(*kind, TextKind::ListItem);
}

#[test]
fn decodes_entities_and_returns_covers_and_resources() {
    let chapter = book().chapter(1).unwrap();
    assert_eq!(chapter.blocks[0].text(), "Second Wind");
    assert_eq!(chapter.blocks[1].text(), "Second chapter\u{a0}text.");

    let later = book().chapter(2).unwrap();
    assert_eq!(later.blocks[0].text(), "Later Wind");
    assert_eq!(later.blocks[1].text(), "Later text.");
    assert_eq!(later.blocks.len(), 2, "slicing stops at the next anchor");

    let (bytes, ext) = book().cover().expect("cover from <meta name=cover>");
    assert_eq!(bytes, b"fake-jpeg");
    assert_eq!(ext, "jpg");

    let map = book().resource("/OEBPS/Images/map image.png").unwrap();
    assert_eq!(map, b"fake-png");
    assert_eq!(
        book()
            .resource_type("/OEBPS/Images/map image.png")
            .as_deref(),
        Some("image/png")
    );
}

#[test]
fn detects_content_encryption_but_not_font_obfuscation() {
    let chapter_drm = br#"<?xml version="1.0"?>
<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container"
            xmlns:enc="http://www.w3.org/2001/04/xmlenc#">
  <enc:EncryptedData>
    <enc:CipherData><enc:CipherReference URI="OEBPS/Text/chapter.xhtml"/></enc:CipherData>
  </enc:EncryptedData>
</encryption>"#;
    let mut files = standard_epub_files();
    files.push(("META-INF/encryption.xml", chapter_drm.as_slice()));
    let bytes = build_epub(&files);
    assert!(Epub::from_bytes(bytes).unwrap().is_drm());

    let font_only = br#"<?xml version="1.0"?>
<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container"
            xmlns:enc="http://www.w3.org/2001/04/xmlenc#">
  <enc:EncryptedData>
    <enc:CipherData><enc:CipherReference URI="OEBPS/Fonts/Book.otf"/></enc:CipherData>
  </enc:EncryptedData>
</encryption>"#;
    let mut files = standard_epub_files();
    files.push(("META-INF/encryption.xml", font_only.as_slice()));
    assert!(!Epub::from_bytes(build_epub(&files)).unwrap().is_drm());
}

fn standard_epub_files() -> Vec<(&'static str, &'static [u8])> {
    vec![
        ("META-INF/container.xml", CONTAINER.as_bytes()),
        ("OEBPS/content.opf", OPF.as_bytes()),
        ("OEBPS/nav.xhtml", NAV.as_bytes()),
        ("OEBPS/Text/chapter.xhtml", CHAPTER_ONE.as_bytes()),
        ("OEBPS/Text/chapter2.xhtml", CHAPTER_TWO.as_bytes()),
        ("OEBPS/Images/cover.jpg", b"fake-jpeg"),
        ("OEBPS/Images/map image.png", b"fake-png"),
    ]
}

#[test]
fn rejects_archives_without_a_container() {
    let bytes = build_epub(&[("hello.txt", b"not a book")]);
    let err = Epub::from_bytes(bytes).unwrap_err().to_string();
    assert!(err.contains("not an EPUB"), "{err}");
}

#[test]
fn resolves_relative_and_percent_encoded_paths() {
    assert_eq!(
        resolve_href("OEBPS/Text/", "../Images/a%20b.png"),
        "OEBPS/Images/a b.png"
    );
    assert_eq!(
        resolve_href("OEBPS/", "./Text/ch1.xhtml#p2"),
        "OEBPS/Text/ch1.xhtml"
    );
    assert_eq!(resolve_href("", "chapter.xhtml"), "chapter.xhtml");
}

#[test]
fn parses_malformed_html_as_html5() {
    let html = "<h1>One</h1><p>first<p>second &nbsp; line<br>third<b> bold";
    let blocks = parse_chapter(html, "c.xhtml");
    let texts: Vec<&str> = blocks.iter().map(Block::text).collect();
    assert_eq!(texts, ["One", "first", "second \u{a0} line\nthird bold"]);
    assert!(matches!(blocks[0], Block::Heading { level: 1, .. }));
    assert!(matches!(blocks[2], Block::Paragraph { .. }));
}

#[test]
fn merges_line_wrapped_paragraphs_and_promotes_bold_titles() {
    let mut html = String::from("<p><b>CHAPTER II.</b></p>");
    for _ in 0..12 {
        html.push_str("<p>a line of converted text with no final punctuation</p>");
    }
    let blocks = parse_chapter(&html, "c.xhtml");
    assert!(matches!(blocks[0], Block::Heading { level: 2, .. }));
    assert!(blocks.len() <= 3, "line-per-paragraph input is merged");
    assert!(blocks.iter().all(|block| !block.text().contains('\n')));
}

#[test]
fn keeps_real_paragraphs_untouched() {
    let mut html = String::new();
    for _ in 0..10 {
        html.push_str(&format!(
            "<p>{}</p>",
            "A complete sentence that belongs in its own paragraph. ".repeat(3)
        ));
    }
    let blocks = parse_chapter(&html, "c.xhtml");
    assert_eq!(blocks.len(), 10);
}

#[test]
fn plain_text_strips_tags_and_decodes_entities() {
    assert_eq!(
        plain_text("<p>Hello<br/>world &amp; all</p>"),
        "Hello world & all"
    );
}

#[test]
fn reads_an_upstream_rbook_fixture() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/rbook-example.epub"
    );
    let book = Epub::open(path).expect("rbook's example EPUB opens");

    assert_eq!(book.title(), "Example EPUB");
    let chapters = book.chapters();
    assert_eq!(
        chapters,
        [
            ChapterInfo {
                index: 0,
                title: "rbook Chapter 1".into(),
                href: "/EPUB/c1.xhtml".into(),
            },
            ChapterInfo {
                index: 1,
                title: "rbook Chapter 2".into(),
                href: "/EPUB/c2.xhtml".into(),
            },
        ]
    );

    let chapter = book.chapter(0).unwrap();
    assert_eq!(chapter.blocks[0].text(), "rbook c1");
}

#[test]
fn packs_an_unzipped_folder_into_a_readable_epub() {
    let dir = tempfile::tempdir().unwrap();
    write_exploded(dir.path(), &standard_files());

    let first = pack_directory(dir.path()).unwrap();

    // Finder metadata and archive junk must not change the content hash.
    std::fs::write(dir.path().join(".DS_Store"), b"junk").unwrap();
    let second = pack_directory(dir.path()).unwrap();
    assert_eq!(first, second, "the same folder packs to the same bytes");

    let book = Epub::from_bytes(first.clone()).unwrap();
    assert_eq!(book.title(), "The Test Book");
    assert_eq!(book.chapters().len(), 3);

    // The mimetype entry must come first and stay uncompressed.
    let mut archive = zip::ZipArchive::new(Cursor::new(first)).unwrap();
    let entry = archive.by_index(0).unwrap();
    assert_eq!(entry.name(), "mimetype");
    assert_eq!(entry.compression(), zip::CompressionMethod::Stored);
}

#[test]
fn rejects_a_folder_without_a_container() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("chapter.xhtml"), b"<p>Hello</p>").unwrap();

    let error = pack_directory(dir.path()).unwrap_err();
    assert!(error.to_string().contains("container.xml"), "{error}");
}

#[test]
fn opens_an_unzipped_folder_directly() {
    let dir = tempfile::tempdir().unwrap();
    write_exploded(dir.path(), &standard_files());

    let book = Epub::open(dir.path()).unwrap();
    assert_eq!(book.title(), "The Test Book");
}
