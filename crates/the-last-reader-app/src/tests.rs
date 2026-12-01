//! Headless interaction tests: real view tree, scripted pointer, real store.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;

use rune::{Env, Key, KeyEvent, Mods, Runtime};

use the_last_reader_core::books_api::Volume;
use the_last_reader_core::dictionary::Definition;
use the_last_reader_core::model::{HighlightColor, Location};
use the_last_reader_core::remote::Provider;
use the_last_reader_core::store::Store;

use crate::demo;
use crate::state::{Filter, Page, Selection, SelectionPiece, State, percent_through};
use crate::ui;

fn seeded() -> (tempfile::TempDir, State) {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path()).unwrap();
    store.import_bytes(demo::SAMPLE.to_vec()).unwrap();
    let state = State::new(store);
    (dir, state)
}

fn runtime(state: State) -> Runtime<State> {
    let env = Env {
        system_dark: false,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, ui::view, (1180.0, 780.0), env);
    rt.frame(0.0);
    rt
}

/// Writes the smallest valid EPUB as an unpacked folder.
fn unpacked_book(root: &std::path::Path, title: &str) {
    let container = r#"<?xml version="1.0"?>
<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
 <rootfiles><rootfile full-path="OPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;
    let opf = format!(
        r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
 <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
  <dc:title>{title}</dc:title><dc:creator>Folder Author</dc:creator><dc:language>en</dc:language>
 </metadata>
 <manifest><item id="c" href="chapter.xhtml" media-type="application/xhtml+xml"/></manifest>
 <spine><itemref idref="c"/></spine>
</package>"#
    );
    let chapter = r#"<?xml version="1.0"?>
<html xmlns="http://www.w3.org/1999/xhtml"><body><p>From a folder.</p></body></html>"#;

    for (name, data) in [
        ("META-INF/container.xml", container),
        ("OPS/book.opf", opf.as_str()),
        ("OPS/chapter.xhtml", chapter),
    ] {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    }
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

#[test]
fn cover_opens_detail_and_read_opens_the_reader() {
    let (_dir, state) = seeded();
    let id = state.books()[0].id.clone();
    let mut rt = runtime(state);

    click(&mut rt, &format!("book-{id}"));
    assert_eq!(rt.state.detail, Some(id.clone()));

    click(&mut rt, "detail-read");
    let reader = rt.state.reader.as_ref().expect("reader opened");
    assert_eq!(reader.book, id);
    assert!(!reader.blocks.is_empty());
    assert_eq!(reader.chapters.len(), 3);
}

#[test]
fn chapter_buttons_move_and_persist_the_chapter() {
    let (_dir, mut state) = seeded();
    let id = state.books()[0].id.clone();
    state.open_reader(id.clone());
    let mut rt = runtime(state);

    click(&mut rt, "reader-next-top");
    assert_eq!(rt.state.reader.as_ref().unwrap().index, 1);
    assert_eq!(rt.state.progress(&id).location.chapter, 1);

    click(&mut rt, "reader-prev-top");
    assert_eq!(rt.state.reader.as_ref().unwrap().index, 0);

    click(&mut rt, "reader-back");
    assert!(rt.state.reader.is_none());
    assert_eq!(rt.state.page, Page::Library);
}

#[test]
fn selecting_prose_shows_the_toolbar() {
    let (_dir, mut state) = seeded();
    let id = state.books()[0].id.clone();
    state.open_reader(id);
    let block = state
        .reader
        .as_ref()
        .unwrap()
        .blocks
        .iter()
        .position(|block| block.text().len() > 40)
        .expect("a paragraph to select");

    let mut rt = runtime(state);
    let key = format!("block-{block}");
    let info = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key.as_str()))
        .expect("the paragraph is mounted");
    let [x, y, w, h] = info.rect;
    let middle = y + h / 2.0;

    rt.pointer_move(x + 4.0, middle);
    rt.pointer_down(x + 4.0, middle);
    rt.pointer_move(x + w - 4.0, middle);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x + w - 4.0, middle);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    assert!(rt.state.selection.is_some(), "the drag selected prose");
    assert!(rt.find("selection-toolbar").is_some());

    click(&mut rt, "mark-Gold");
    assert_eq!(rt.state.highlights().len(), 1);
    assert!(
        rt.state.selection.is_none(),
        "the toolbar closes after marking"
    );
}

#[test]
fn highlights_notes_and_removal_persist() {
    let (_dir, mut state) = seeded();
    let id = state.books()[0].id.clone();
    state.open_reader(id.clone());

    let block = state
        .reader
        .as_ref()
        .unwrap()
        .blocks
        .iter()
        .position(|block| block.text().len() > 8)
        .expect("a paragraph to mark");
    let text = state.reader.as_ref().unwrap().blocks[block]
        .text()
        .to_string();
    let end = text
        .char_indices()
        .nth(6)
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    state.selection = Some(Selection {
        chapter: 0,
        pieces: vec![SelectionPiece {
            block,
            start: 0,
            end,
            text: text[..end].to_string(),
        }],
    });

    let mut tx = rune::Tx::default();
    state.highlight_selection(HighlightColor::Gold, &mut tx);
    assert_eq!(state.highlights().len(), 1);
    assert_eq!(state.highlights()[0].block, block);

    state.open_note(0);
    state.note_edit.as_mut().unwrap().draft = rune::TextEdit::new("A note.");
    state.save_note();
    assert_eq!(state.highlights()[0].note, "A note.");

    state.remove_highlight(0);
    assert!(state.highlights().is_empty());
}

#[test]
fn notes_panel_and_editor_render() {
    let (_dir, mut state) = seeded();
    let id = state.books()[0].id.clone();
    state.open_reader(id);
    let block = state
        .reader
        .as_ref()
        .unwrap()
        .blocks
        .iter()
        .position(|block| block.text().len() > 4)
        .expect("a paragraph to mark");
    let text = state.reader.as_ref().unwrap().blocks[block]
        .text()
        .to_string();
    let end = text
        .char_indices()
        .nth(4)
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    state.selection = Some(Selection {
        chapter: 0,
        pieces: vec![SelectionPiece {
            block,
            start: 0,
            end,
            text: text[..end].to_string(),
        }],
    });
    state.highlight_selection(HighlightColor::Sage, &mut rune::Tx::default());
    state.toggle_notes();

    let mut rt = runtime(state);
    assert!(rt.find("reader-notes-panel").is_some());
    assert!(rt.find("note-card-0").is_some());

    click(&mut rt, "note-edit-0");
    assert!(rt.find("note-editor").is_some());
    click(&mut rt, "note-cancel");
    assert!(rt.state.note_edit.is_none());
}

#[test]
fn dictionary_panel_renders_a_definition() {
    let (_dir, mut state) = seeded();
    let id = state.books()[0].id.clone();
    state.open_reader(id);
    state.dictionary_open = true;
    state.dictionary_entry = Some(Definition {
        word: "lantern".into(),
        phonetic: Some("/\u{2c8}l\u{e6}n.t\u{259}n/".into()),
        part_of_speech: Some("noun".into()),
        senses: vec!["A case that protects a flame.".into()],
        example: Some("a lantern on the porch".into()),
        etymology: None,
        source: "dictionaryapi.dev".into(),
    });

    let mut rt = runtime(state);
    assert!(rt.find("dictionary-panel").is_some());
    click(&mut rt, "dictionary-close");
    assert!(!rt.state.dictionary_open);
}

#[test]
fn dictionary_key_saves_with_settings() {
    let (_dir, mut state) = seeded();
    state.settings.merriam_key = rune::TextEdit::new("merriam-key");
    state.save_settings();

    assert_eq!(
        state
            .store
            .as_ref()
            .unwrap()
            .dictionary_config()
            .merriam_key,
        "merriam-key"
    );
}

#[test]
fn filters_narrow_the_shelf() {
    let (_dir, mut state) = seeded();
    let id = state.books()[0].id.clone();
    state
        .store
        .as_mut()
        .unwrap()
        .save_progress(
            &id,
            Location {
                chapter: 2,
                fraction: 1.0,
            },
            100.0,
        )
        .unwrap();

    state.set_filter(Filter::Finished);
    let finished = state.visible_books();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].id, id);

    state.set_filter(Filter::Reading);
    assert!(state.visible_books().is_empty());

    state.set_filter(Filter::Downloads);
    assert_eq!(state.visible_books().len(), 1);
}

#[test]
fn scroll_fraction_is_saved_and_restored() {
    let (_dir, mut state) = seeded();
    let id = state.books()[0].id.clone();
    state.open_reader(id.clone());
    {
        let reader = state.reader.as_mut().unwrap();
        reader.index = 1;
        reader.scroll.set([300.0, 1000.0]);
    }
    state.now = 10.0;
    assert!(state.save_reader(crate::state::SaveMode::Force));

    let progress = state.progress(&id);
    assert!((progress.location.fraction - 0.3).abs() < 0.01);
    assert!(progress.percent > 40.0 && progress.percent < 50.0);

    // A pending restore asks the viewport to move when its range is known.
    {
        let reader = state.reader.as_mut().unwrap();
        reader.pending = Some(0.5);
        reader.scroll.set([0.0, 800.0]);
    }
    let mut tx = rune::Tx::default();
    let _ = crate::state::poll(&mut state, 11.0, &mut tx);
    assert!(state.reader.as_ref().unwrap().pending.is_none());
}

#[test]
fn finishing_the_last_chapter_marks_the_book() {
    let (_dir, mut state) = seeded();
    let id = state.books()[0].id.clone();
    state.open_reader(id.clone());
    state.reader_goto(2);
    state.reader_next();

    assert!(state.progress(&id).finished);
    assert_eq!(state.reader_percent(), 100.0);
}

#[test]
fn brightness_steps_down_to_zero() {
    let (_dir, mut state) = seeded();
    let id = state.books()[0].id.clone();
    state.open_reader(id);

    let mut tx = rune::Tx::default();
    let down = KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    };
    assert!(crate::on_key(&mut state, &down, &mut tx));
    assert_eq!(state.brightness(), 95.0);

    let fine = KeyEvent {
        key: Key::Down,
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    };
    assert!(crate::on_key(&mut state, &fine, &mut tx));
    assert_eq!(state.brightness(), 94.0);

    let mut prefs = state.prefs();
    prefs.brightness = 8.0;
    state.store.as_mut().unwrap().set_prefs(prefs).unwrap();
    assert!(crate::on_key(&mut state, &down, &mut tx));
    assert_eq!(state.brightness(), 0.0);
}

#[test]
fn full_screen_preference_persists() {
    let (dir, mut state) = seeded();
    state.set_auto_full_screen(true);
    assert!(Store::open(dir.path()).unwrap().prefs().auto_full_screen);
}

#[test]
fn url_dialog_opens_and_closes() {
    let (_dir, mut state) = seeded();
    state.open_url_dialog();
    let mut rt = runtime(state);
    assert!(rt.find("url-input").is_some());
    click(&mut rt, "url-close");
    assert!(!rt.state.url_open);
}

#[test]
fn imports_html_from_a_local_server() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 1024];
        let _ = stream.read(&mut request);
        let body =
            "<html><head><title>Server Book</title></head><body><h1>One</h1><p>Hello</body></html>";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).unwrap();
    });

    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let mut state = State::new(store);
    state.url_text = rune::TextEdit::new(format!("http://127.0.0.1:{port}/book.html"));
    state.import_url();

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while state.url_busy && std::time::Instant::now() < deadline {
        let _ = crate::state::poll(&mut state, 0.0, &mut rune::Tx::default());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert!(!state.url_busy, "the server import finished");
    assert_eq!(state.books().len(), 1);
    assert_eq!(state.books()[0].title, "Server Book");
}

#[test]
fn sources_page_renders_and_saves_connector_settings() {
    let (dir, mut state) = seeded();
    state.remote_form.oauth_mut(Provider::Drive).id = rune::TextEdit::new("drive-id");
    state.remote_form.oauth_mut(Provider::Drive).secret = rune::TextEdit::new("drive-secret");
    state.remote_form.oauth_mut(Provider::Dropbox).id = rune::TextEdit::new("dropbox-key");
    state.remote_form.oauth_mut(Provider::Box).id = rune::TextEdit::new("box-id");
    state.remote_form.oauth_mut(Provider::Box).secret = rune::TextEdit::new("box-secret");
    state.remote_form.server.url = rune::TextEdit::new("https://files.example/books/");
    state.remote_form.server.user = rune::TextEdit::new("reader");
    state.remote_form.opds.url = rune::TextEdit::new("https://catalog.example/opds");
    state.remote_form.s3.endpoint = rune::TextEdit::new("s3.example.com");
    state.remote_form.s3.bucket = rune::TextEdit::new("books");
    state.remote_form.s3.access_key = rune::TextEdit::new("key");
    state.remote_form.s3.secret_key = rune::TextEdit::new("secret");
    state.remote_form.folder_path = rune::TextEdit::new("/tmp/books");
    state.set_page(Page::Sources);

    let mut rt = runtime(state);
    assert!(rt.find("drive-id").is_some());
    assert!(rt.find("server-url").is_some());
    assert!(rt.find("box-id").is_some());
    assert!(rt.find("pcloud-id").is_some());
    assert!(rt.find("yandex-id").is_some());
    assert!(rt.find("s3-endpoint").is_some());
    assert!(rt.find("opds-url").is_some());
    assert!(rt.find("folder-path").is_some());
    click(&mut rt, "sources-save");

    let reopened = Store::open(dir.path()).unwrap();
    let config = reopened.remote_config();
    assert_eq!(config.drive.client_id, "drive-id");
    assert_eq!(config.dropbox.client_id, "dropbox-key");
    assert_eq!(config.box_app.client_id, "box-id");
    assert_eq!(config.box_app.client_secret, "box-secret");
    assert_eq!(config.server.username, "reader");
    assert!(config.server.is_configured());
    assert_eq!(config.opds.url, "https://catalog.example/opds");
    assert_eq!(config.s3.endpoint, "s3.example.com");
    assert_eq!(config.s3.bucket, "books");
    assert_eq!(config.folder.path, "/tmp/books");
}

#[test]
fn server_browser_lists_and_imports_an_epub() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let index = r#"<html><body><pre>
        <a href="../">../</a>
        <a href="demo.epub">demo.epub</a>
        <a href="notes.pdf">notes.pdf</a>
    </pre></body></html>"#;

    let server = std::thread::spawn(move || {
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 2048];
            let read = stream.read(&mut buffer).unwrap_or_default();
            let request = String::from_utf8_lossy(&buffer[..read]);
            let line = request.lines().next().unwrap_or_default();

            let (status, content_type, body): (&str, &str, Vec<u8>) = match line {
                line if line.starts_with("PROPFIND") => {
                    ("405 Method Not Allowed", "text/plain", b"no dav".to_vec())
                }
                line if line.contains("demo.epub") => {
                    ("200 OK", "application/epub+zip", demo::SAMPLE.to_vec())
                }
                _ => ("200 OK", "text/html", index.as_bytes().to_vec()),
            };
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        }
    });

    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let mut state = State::new(store);
    state.remote_form.server.url = rune::TextEdit::new(format!("http://127.0.0.1:{port}/books/"));
    state.browse_source(Provider::Server);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while state
        .remote
        .browse
        .as_ref()
        .is_some_and(|browse| browse.busy)
    {
        assert!(std::time::Instant::now() < deadline, "listing timed out");
        let _ = crate::state::poll(&mut state, 0.0, &mut rune::Tx::default());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let browse = state.remote.browse.as_ref().expect("browser open");
    assert_eq!(browse.entries.len(), 1);
    assert_eq!(browse.entries[0].name, "demo.epub");

    state.browse_open(browse.entries[0].clone());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while state.books().is_empty() {
        assert!(std::time::Instant::now() < deadline, "download timed out");
        let _ = crate::state::poll(&mut state, 0.0, &mut rune::Tx::default());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    server.join().unwrap();

    assert_eq!(state.books().len(), 1);
    assert_eq!(state.books()[0].title, "The Lantern Keeper");
    assert!(state.detail.is_some());
    assert!(state.remote.browse.is_some(), "the browser stays open");
}

#[test]
fn imports_an_unzipped_epub_folder() {
    let (_dir, mut state) = seeded();
    let books = tempfile::tempdir().unwrap();
    let folder = books.path().join("Unpacked");
    unpacked_book(&folder, "Unpacked Book");

    state.import_path(folder);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while state.books().len() < 2 {
        assert!(std::time::Instant::now() < deadline, "import timed out");
        let _ = crate::state::poll(&mut state, 0.0, &mut rune::Tx::default());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert!(!state.import_busy);
    assert!(
        state
            .books()
            .iter()
            .any(|book| book.title == "Unpacked Book"),
        "the folder became a book"
    );
}

#[test]
fn local_folder_browses_and_imports_an_epub() {
    let books = tempfile::tempdir().unwrap();
    std::fs::write(
        books.path().join("tide.epub"),
        include_bytes!("../../../assets/demo/tide.epub"),
    )
    .unwrap();

    let (_dir, mut state) = seeded();
    state.remote_form.folder_path = rune::TextEdit::new(books.path().display().to_string());
    state.connect_source(Provider::Folder);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while state
        .remote
        .browse
        .as_ref()
        .is_some_and(|browse| browse.busy)
    {
        assert!(std::time::Instant::now() < deadline, "listing timed out");
        let _ = crate::state::poll(&mut state, 0.0, &mut rune::Tx::default());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let browse = state.remote.browse.as_ref().expect("browser open");
    assert_eq!(browse.entries.len(), 1);
    assert_eq!(browse.entries[0].name, "tide.epub");

    state.browse_open(browse.entries[0].clone());
    while state.books().len() < 2 {
        assert!(std::time::Instant::now() < deadline, "download timed out");
        let _ = crate::state::poll(&mut state, 0.0, &mut rune::Tx::default());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(state.books().len(), 2);
}

#[test]
fn browse_preview_renders_rows_and_closes() {
    let (_dir, mut state) = seeded();
    state.preview_browse();
    let mut rt = runtime(state);

    assert!(rt.find("browse-scroll").is_some());
    assert!(rt.find("remote-entry-0").is_some());
    assert!(rt.find("crumb-0").is_some());
    click(&mut rt, "browse-close");
    assert!(rt.state.remote.browse.is_none());
}

#[test]
fn escape_unwinds_the_reader_before_the_browser() {
    let (_dir, mut state) = seeded();
    let id = state.books()[0].id.clone();
    state.preview_browse();
    state.open_reader(id);

    let mut tx = rune::Tx::default();
    let escape = rune::KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    };
    assert!(crate::on_key(&mut state, &escape, &mut tx));
    assert!(state.reader.is_none());
    assert!(state.remote.browse.is_some());

    assert!(crate::on_key(&mut state, &escape, &mut tx));
    assert!(state.remote.browse.is_none());
}

#[test]
fn escape_clears_a_selection_before_the_reader() {
    let (_dir, mut state) = seeded();
    let id = state.books()[0].id.clone();
    state.open_reader(id);
    state.selection = Some(Selection {
        chapter: 0,
        pieces: vec![SelectionPiece {
            block: 0,
            start: 0,
            end: 1,
            text: "T".into(),
        }],
    });

    let mut tx = rune::Tx::default();
    let escape = rune::KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    };
    assert!(crate::on_key(&mut state, &escape, &mut tx));
    assert!(state.selection.is_none());
    assert!(state.reader.is_some(), "the reader stays open");
}

#[test]
fn text_size_changes_persist_to_disk() {
    let (dir, mut state) = seeded();
    let before = state.prefs().font_size;
    state.set_font_size(2.0);

    let reopened = Store::open(dir.path()).unwrap();
    assert_eq!(reopened.prefs().font_size, before + 2.0);
}

#[test]
fn catalog_entries_join_the_shelf_once() {
    let (_dir, mut state) = seeded();
    let volume = Volume {
        id: "vol-1".into(),
        title: "Remote Book".into(),
        authors: vec!["Ada".into()],
        ..Volume::default()
    };

    state.add_catalog(&volume);
    state.add_catalog(&volume);
    assert!(state.has_google("vol-1"));

    let matches: Vec<_> = state
        .books()
        .iter()
        .filter(|book| book.google_id.as_deref() == Some("vol-1"))
        .collect();
    assert_eq!(matches.len(), 1);
    assert!(!matches[0].is_downloaded());
}

#[test]
fn reading_percent_handles_short_chapters_and_the_last_page() {
    assert_eq!(percent_through(0, 0.0, 0), 0.0);
    assert_eq!(percent_through(0, 0.0, 4), 0.0);
    assert!((percent_through(2, 0.5, 4) - 62.5).abs() < 0.01);
    assert_eq!(percent_through(3, 1.0, 4), 100.0);
    assert_eq!(percent_through(3, 0.5, 4), 87.5);
}

#[test]
fn progress_restores_on_reopen() {
    let (dir, mut state) = seeded();
    let id = state.books()[0].id.clone();
    state.open_reader(id.clone());
    {
        let reader = state.reader.as_mut().unwrap();
        reader.index = 2;
        reader.pending = Some(0.0);
    }
    state.now = 10.0;
    state.save_reader(crate::state::SaveMode::Force);

    let reopened = State::new(Store::open(dir.path()).unwrap());
    assert!(reopened.reader.is_none());
    assert_eq!(reopened.progress(&id).location.chapter, 2);
    assert!(reopened.progress(&id).percent > 66.0);
}

#[test]
fn images_are_loaded_for_chapters_and_covers() {
    let (dir, mut state) = seeded();
    state.cache = Some(rune::ImageCache::new(Arc::new(|| {})));

    // A PNG cover saved beside the library is decoded from a file.
    let id = state.books()[0].id.clone();
    let epub = the_last_reader_core::Epub::open(
        state
            .store
            .as_ref()
            .unwrap()
            .file_path(state.book(&id).unwrap())
            .unwrap(),
    )
    .unwrap();
    let png = epub.resource("/OEBPS/Images/boat.png").unwrap();
    state
        .store
        .as_mut()
        .unwrap()
        .save_cover(&id, &png, "png")
        .unwrap();

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let _ = crate::state::poll(&mut state, 0.0, &mut rune::Tx::default());
        let ready = state.covers.values().any(|image| image.size().is_some());
        if ready {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "cover never decoded");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    state.open_reader(id);
    state.reader_goto(1);
    let _ = crate::state::poll(&mut state, 1.0, &mut rune::Tx::default());
    let reader = state.reader.as_ref().unwrap();
    let image_blocks = reader
        .blocks
        .iter()
        .filter(|block| matches!(block, the_last_reader_core::epub::Block::Image { .. }))
        .count();
    assert!(image_blocks >= 1, "demo chapter has an illustration");
    assert!(
        !reader.images.is_empty(),
        "chapter image was read from the EPUB"
    );

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let ready = state
            .reader
            .as_ref()
            .unwrap()
            .images
            .values()
            .any(|image| image.size().is_some());
        if ready {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "chapter image never decoded"
        );
        let _ = crate::state::poll(&mut state, 2.0, &mut rune::Tx::default());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let _ = dir;
}
