//! Store tests against a real temporary folder.

use std::io::{Cursor, Write};

use zip::write::SimpleFileOptions;

use super::*;
use crate::model::{HighlightColor, Location, ReaderTheme};

fn epub_files(title: &str, body: &str) -> Vec<(String, Vec<u8>)> {
    let container = r#"<?xml version="1.0"?>
<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
 <rootfiles><rootfile full-path="OPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;
    let opf = format!(
        r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
 <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
  <dc:title>{title}</dc:title><dc:creator>Test Author</dc:creator><dc:language>en</dc:language>
 </metadata>
 <manifest><item id="c" href="chapter.xhtml" media-type="application/xhtml+xml"/></manifest>
 <spine><itemref idref="c"/></spine>
</package>"#
    );
    let chapter = format!(
        r#"<?xml version="1.0"?>
<html xmlns="http://www.w3.org/1999/xhtml"><body><p>{body}</p></body></html>"#
    );

    vec![
        (
            "META-INF/container.xml".into(),
            container.as_bytes().to_vec(),
        ),
        ("OPS/book.opf".into(), opf.into_bytes()),
        ("OPS/chapter.xhtml".into(), chapter.into_bytes()),
    ]
}

fn epub_bytes(title: &str, body: &str) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in epub_files(title, body) {
        zip.start_file(name, opts).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn store(dir: &tempfile::TempDir) -> Store {
    Store::open(dir.path()).unwrap()
}

#[test]
fn imports_a_book_and_deduplicates_by_content() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = store(&dir);

    let imported = store.import_bytes(epub_bytes("One", "Hello")).unwrap();
    assert!(imported.added);
    let book = store.book(&imported.id).cloned().unwrap();
    assert_eq!(book.title, "One");
    assert_eq!(book.authors, ["Test Author"]);
    assert!(book.is_downloaded());
    assert!(store.file_path(&book).unwrap().exists());

    let again = store.import_bytes(epub_bytes("One", "Hello")).unwrap();
    assert!(!again.added);
    assert_eq!(store.books().len(), 1);
}

#[test]
fn imports_an_unzipped_folder_as_a_normal_epub() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("Unpacked");
    for (name, bytes) in epub_files("Folder Book", "Packed from a folder") {
        let path = source.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    let mut store = store(&dir);
    let imported = store.import_epub(&source).unwrap();
    assert!(imported.added);

    let book = store.book(&imported.id).cloned().unwrap();
    assert_eq!(book.title, "Folder Book");
    let file = store.file_path(&book).unwrap();
    assert!(file.exists(), "the folder became a stored EPUB");

    let again = store.import_epub(&source).unwrap();
    assert!(!again.added, "the same folder deduplicates");
    assert_eq!(store.books().len(), 1);
}

#[test]
fn keeps_highlights_and_notes_across_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let mut store = store(&dir);
        let id = store.import_bytes(epub_bytes("One", "Hello")).unwrap().id;
        let highlight = Highlight {
            chapter: 2,
            block: 4,
            start: 6,
            end: 11,
            text: "Hello".into(),
            note: String::new(),
            color: HighlightColor::Sage,
            created_at: 1,
        };
        let index = store.add_highlight(&id, highlight).unwrap();
        assert_eq!(index, 0);
        assert!(
            store
                .set_highlight_note(&id, index, "A note.".into())
                .unwrap()
        );
        id
    };

    let mut store = store(&dir);
    let highlights = store.highlights(&id);
    assert_eq!(highlights.len(), 1);
    assert_eq!(highlights[0].color, HighlightColor::Sage);
    assert_eq!(highlights[0].note, "A note.");

    assert!(store.remove_highlight(&id, 0).unwrap());
    assert!(store.highlights(&id).is_empty());
    assert!(store.library().annotations.is_empty());
}

#[test]
fn dictionary_config_persists() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut store = store(&dir);
        store
            .set_dictionary_config(DictionaryConfig {
                merriam_key: "key".into(),
            })
            .unwrap();
    }
    let store = store(&dir);
    assert_eq!(store.dictionary_config().merriam_key, "key");
}

#[test]
fn persists_books_progress_and_preferences_across_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let mut store = store(&dir);
        let id = store.import_bytes(epub_bytes("One", "Hello")).unwrap().id;
        store.mark_opened(&id).unwrap();
        store
            .save_progress(
                &id,
                Location {
                    chapter: 3,
                    fraction: 0.4,
                },
                42.0,
            )
            .unwrap();

        let mut prefs = store.prefs().clone();
        prefs.theme = ReaderTheme::Dark;
        prefs.font_size = 24.0;
        store.set_prefs(prefs).unwrap();
        id
    };

    let store = store(&dir);
    let progress = store.progress(&id);
    assert_eq!(progress.location.chapter, 3);
    assert_eq!(progress.percent, 42.0);
    assert!(!progress.finished);
    assert_eq!(store.prefs().theme, ReaderTheme::Dark);
    assert_eq!(store.prefs().font_size, 24.0);
    assert!(store.books()[0].opened_at.is_some());
}

#[test]
fn marks_a_book_finished_at_the_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = store(&dir);
    let id = store.import_bytes(epub_bytes("One", "Hello")).unwrap().id;
    store
        .save_progress(
            &id,
            Location {
                chapter: 4,
                fraction: 1.0,
            },
            100.0,
        )
        .unwrap();
    assert!(store.progress(&id).finished);
    assert_eq!(store.library().finished_count(), 1);
}

#[test]
fn library_file_is_owner_only() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = store(&dir);
    store.import_bytes(epub_bytes("One", "Hello")).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.path().join(LIBRARY_FILE);
        let mode = std::fs::metadata(path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn removes_a_book_and_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = store(&dir);
    let id = store.import_bytes(epub_bytes("One", "Hello")).unwrap().id;
    let file = store.file_path(store.book(&id).unwrap()).unwrap();

    store.remove(&id).unwrap();
    assert!(store.books().is_empty());
    assert!(!file.exists());
}

#[test]
fn catalog_entries_update_without_touching_local_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = store(&dir);

    let draft = BookDraft {
        title: "Remote".into(),
        authors: vec!["Someone".into()],
        drm: true,
        ..BookDraft::default()
    };
    let id = store.upsert_catalog("vol1", draft.clone()).unwrap();
    assert_eq!(id.as_str(), "g:vol1");
    assert_eq!(store.books().len(), 1);

    let id2 = store.upsert_catalog("vol1", draft).unwrap();
    assert_eq!(id, id2);
    assert_eq!(store.books().len(), 1);

    store
        .attach_file(&id, epub_bytes("Local Copy", "Readable"))
        .unwrap();
    let book = store.book(&id).cloned().unwrap();
    assert!(book.file.is_some());
    assert!(!book.drm, "a readable local file clears the DRM mark");
}

#[test]
fn attaching_the_same_bytes_merges_into_the_import() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = store(&dir);
    let bytes = epub_bytes("Same", "Body");
    let imported = store.import_bytes(bytes.clone()).unwrap().id;
    let placeholder = store
        .upsert_catalog(
            "vol9",
            BookDraft {
                title: "Same".into(),
                ..BookDraft::default()
            },
        )
        .unwrap();

    let merged = store.attach_file(&placeholder, bytes).unwrap();
    assert_eq!(merged, imported);
    assert_eq!(store.books().len(), 1);
    assert_eq!(store.books()[0].google_id.as_deref(), Some("vol9"));
}

#[test]
fn cover_downloads_are_stored_beside_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = store(&dir);
    let id = store.import_bytes(epub_bytes("One", "Hello")).unwrap().id;
    store.save_cover(&id, b"jpeg-bytes", "jpg").unwrap();
    let book = store.book(&id).unwrap();
    let path = store.cover_path(book).unwrap();
    assert_eq!(std::fs::read(path).unwrap(), b"jpeg-bytes");
}

#[test]
fn continue_reading_skips_finished_books() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = store(&dir);
    let first = store.import_bytes(epub_bytes("One", "Hello")).unwrap().id;
    store.mark_opened(&first).unwrap();
    store
        .save_progress(&first, Location::default(), 12.0)
        .unwrap();
    assert_eq!(store.library().continue_reading().unwrap().id, first);

    store
        .save_progress(
            &first,
            Location {
                chapter: 9,
                fraction: 1.0,
            },
            100.0,
        )
        .unwrap();
    assert!(store.library().continue_reading().is_none());
}

#[test]
fn adopts_a_playbooks_library_on_first_launch() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join(LEGACY_APP_DIR);
    let new = dir.path().join(APP_DIR);
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join(LIBRARY_FILE), b"{}").unwrap();

    assert_eq!(adopt_root(&new, &old), new);
    assert!(new.join(LIBRARY_FILE).exists());
    assert!(!old.exists());
}

#[test]
fn leaves_both_folders_alone_when_the_new_one_exists() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join(LEGACY_APP_DIR);
    let new = dir.path().join(APP_DIR);
    std::fs::create_dir_all(&old).unwrap();
    std::fs::create_dir_all(&new).unwrap();

    assert_eq!(adopt_root(&new, &old), new);
    assert!(old.exists());
}
