//! Headless interaction tests: real view tree, scripted pointer, real store.

use std::sync::Arc;

use rune::{Env, Runtime};

use playbooks_core::books_api::Volume;
use playbooks_core::model::Location;
use playbooks_core::store::Store;

use crate::demo;
use crate::state::{Filter, Page, State, percent_through};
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
    let epub = playbooks_core::Epub::open(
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
        .filter(|block| matches!(block, playbooks_core::epub::Block::Image { .. }))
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
