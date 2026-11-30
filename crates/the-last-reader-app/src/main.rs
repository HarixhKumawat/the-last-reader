//! The Last Reader: a local-first EPUB reader with a Google Books catalog.
//!
//! Run `cargo run -p the-last-reader`; the `THE_LAST_READER_HOME` environment variable moves the library,
//! `THE_LAST_READER_DEMO=1` seeds the bundled shelf. Headless renders use Rune's flags:
//! `cargo run -p the-last-reader -- --snap target/library.png`.

#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

mod components;
mod demo;
mod state;
mod theme;
mod ui;

#[cfg(test)]
mod tests;
mod views;

use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx};

use crate::state::State;

const FONTS: &[&[u8]] = &[
    include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../../../assets/fonts/Literata-Variable.ttf"),
    include_bytes!("../../../assets/fonts/Literata-Italic-Variable.ttf"),
];

fn view(state: &State, cx: &mut Cx<State>) -> El {
    ui::view(state, cx)
}

fn on_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.is_command('f') && state.reader.is_none() {
        let key = match state.page {
            state::Page::Search => "google-query",
            _ => "filter",
        };
        tx.focus(key, true);
        return true;
    }

    if event.is_command('o') {
        views::library::open_import_dialog(state, tx);
        return true;
    }

    match event.key {
        Key::Escape => {
            if state.confirm_remove.is_some() {
                state.cancel_remove();
                return true;
            }
            if state.url_open {
                state.close_url_dialog();
                return true;
            }
            if state.detail.is_some() {
                state.close_detail();
                return true;
            }
            if let Some(reader) = &mut state.reader {
                if reader.prefs_open {
                    reader.prefs_open = false;
                    return true;
                }
                if reader.toc_open {
                    reader.toc_open = false;
                    return true;
                }
            }
            if state.reader.is_some() {
                state.close_reader();
                return true;
            }
            if state.remote.browse.is_some() {
                state.close_browse();
                return true;
            }
            if state.page != state::Page::Library {
                state.set_page(state::Page::Library);
                return true;
            }
            false
        }
        Key::Left if state.reader.is_some() => {
            state.reader_prev();
            true
        }
        Key::Right if state.reader.is_some() => {
            state.reader_next();
            true
        }
        Key::Up if state.reader.is_some() => {
            let step = match event.mods.cmd {
                true => the_last_reader_core::model::BRIGHTNESS_FINE_STEP,
                false => the_last_reader_core::model::BRIGHTNESS_STEP,
            };
            state.adjust_brightness(step);
            true
        }
        Key::Down if state.reader.is_some() => {
            let step = match event.mods.cmd {
                true => the_last_reader_core::model::BRIGHTNESS_FINE_STEP,
                false => the_last_reader_core::model::BRIGHTNESS_STEP,
            };
            state.adjust_brightness(-step);
            true
        }
        _ => false,
    }
}

fn scene_reader(state: &mut State) {
    let id = state
        .books()
        .iter()
        .find(|book| book.file.is_some() && !book.drm)
        .map(|book| book.id.clone());
    if let Some(id) = id {
        state.open_reader(id);
    }
}

fn scene_detail(state: &mut State) {
    let id = state.books().first().map(|book| book.id.clone());
    if let Some(id) = id {
        state.open_detail(id);
    }
}

fn scene_search(state: &mut State) {
    state.set_page(state::Page::Search);
}

fn scene_settings(state: &mut State) {
    state.set_page(state::Page::Settings);
}

fn scene_sources(state: &mut State) {
    state.set_page(state::Page::Sources);
}

fn scene_browse(state: &mut State) {
    state.preview_browse();
}

fn scene_prefs(state: &mut State) {
    scene_reader(state);
    if let Some(reader) = &mut state.reader {
        reader.prefs_open = true;
    }
}

fn scene_illustration(state: &mut State) {
    scene_reader(state);
    state.reader_goto(1);
}

fn scene_url(state: &mut State) {
    state.open_url_dialog();
}

fn scene_dim(state: &mut State) {
    scene_illustration(state);
    state.adjust_brightness(-85.0);
}

fn scene_toc(state: &mut State) {
    scene_reader(state);
    if let Some(reader) = &mut state.reader {
        reader.toc_open = true;
    }
}

fn main() {
    rune::run(AppSpec::<State> {
        fonts: FONTS,
        families: ("Inter", "ui-monospace"),
        min_size: Some((900.0, 600.0)),
        setup: Some(|state: &mut State, waker| state.setup(waker)),
        poll: Some(state::poll),
        on_key: Some(on_key),
        scenes: &[
            ("reader", scene_reader),
            ("detail", scene_detail),
            ("search", scene_search),
            ("settings", scene_settings),
            ("sources", scene_sources),
            ("browse", scene_browse),
            ("prefs", scene_prefs),
            ("toc", scene_toc),
            ("illustration", scene_illustration),
            ("url", scene_url),
            ("dim", scene_dim),
        ],
        ..AppSpec::new("The Last Reader", (1180.0, 740.0), State::bootstrap, view)
    });
}
