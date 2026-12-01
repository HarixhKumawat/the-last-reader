//! The shelf: continue-reading card, filters and the cover grid.

use rune::{Align, Cx, El, FileDialogOptions, ScrollSpec, Tx, col, el, row, text, text_input};

use crate::components::{self, Kind};
use crate::state::{Filter, Page, State};
use crate::theme::{self, radius, space};

pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    let p = theme::palette(cx.system_dark());
    let books = state.visible_books();

    let header = row()
        .w_full()
        .h(72.0)
        .px(32.0)
        .gap(16.0)
        .center_y()
        .child(
            col()
                .gap(2.0)
                .child(text("Library").font(theme::DISPLAY).color(p.text))
                .child(
                    text(format!("{} books", state.books().len()))
                        .font(theme::UI_SMALL)
                        .color(p.faint),
                ),
        )
        .child(el().grow(1.0))
        .child(search_field(state, &p))
        .child(components::button_tx(
            "import",
            "Import EPUB",
            Kind::Primary,
            &p,
            open_import_dialog,
        ))
        .child(components::button_tx(
            "import-folder",
            "Import folder",
            Kind::Outline,
            &p,
            open_folder_dialog,
        ))
        .child(components::button(
            "import-url",
            "From URL",
            Kind::Outline,
            &p,
            |state: &mut State| state.open_url_dialog(),
        ));

    let mut chips = row().gap(space::SM).center_y();
    for filter in [
        Filter::All,
        Filter::Reading,
        Filter::Finished,
        Filter::Downloads,
    ] {
        let key = format!("chip-{:?}", filter);
        chips = chips.child(components::chip(
            key,
            filter.label(),
            state.filter == filter,
            &p,
            move |state: &mut State| state.set_filter(filter),
        ));
    }

    let mut content = col().w_full().gap(0.0).pt(8.0).pb(56.0).px(32.0);

    if state.filter == Filter::All
        && state.filter_text.text.trim().is_empty()
        && let Some(hero) = hero(state, &p)
    {
        content = content.child(hero).child(el().h(28.0));
    }

    content = content
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(chips)
                .child(
                    text(format!(
                        "{} {}",
                        books.len(),
                        if books.len() == 1 { "book" } else { "books" }
                    ))
                    .font(theme::UI_SMALL)
                    .color(p.faint),
                ),
        )
        .child(el().h(20.0));

    content = match books.is_empty() {
        true => content.child(empty(state, &p)),
        false => content.child(grid(state, &books, &p)),
    };

    let main = col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .grow(1.0)
        .fill(p.bg)
        .child(header)
        .child(
            col()
                .key("library-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(content),
        );

    main.on_drop_files(
        |state: &mut State, paths: &[std::path::PathBuf], _: &mut Tx| {
            for path in paths {
                let book = path.is_dir()
                    || path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("epub"));
                if book {
                    state.import_path(path.clone());
                }
            }
        },
    )
}

fn search_field(state: &State, p: &theme::Palette) -> El {
    row()
        .w(250.0)
        .h(36.0)
        .px(10.0)
        .gap(7.0)
        .center_y()
        .radius(radius::MD)
        .fill(p.card)
        .border(1.0, p.border)
        .child(components::icon(components::I_SEARCH, 15.0, p.faint))
        .child(
            text_input(&state.filter_text, theme::UI)
                .key("filter")
                .label("Search library")
                .placeholder("Search your library", p.faint)
                .color(p.text)
                .single_line()
                .align_y(Align::Center)
                .grow(1.0)
                .h_full()
                .px(0.0)
                .on_edit(|state: &mut State| &mut state.filter_text),
        )
}

fn hero(state: &State, p: &theme::Palette) -> Option<El> {
    let book = state.continue_reading()?;
    let progress = state.progress(&book.id);
    let cover = state.local_covers_for(&book.id);
    let id = book.id.clone();
    let resume_id = book.id.clone();

    let details = col()
        .gap(space::SM)
        .grow(1.0)
        .justify_center()
        .child(components::overline("CONTINUE READING", p.gold))
        .child(
            text(book.title.clone())
                .font(theme::HERO)
                .color(p.text)
                .max_lines(2)
                .wrap(),
        )
        .child(text(book.author_line()).font(theme::UI).color(p.muted))
        .child(el().h(10.0))
        .child(components::progress(
            progress.percent,
            p.gold,
            p.border,
            3.0,
        ))
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text(progress.percent_label())
                        .font(theme::UI_SMALL)
                        .color(p.faint),
                )
                .child(
                    text(format!("Chapter {}", progress.location.chapter + 1))
                        .font(theme::UI_SMALL)
                        .color(p.faint),
                ),
        );

    let resume = components::button(
        "resume",
        "Resume",
        Kind::Primary,
        p,
        move |state: &mut State| {
            state.open_reader(resume_id.clone());
        },
    );

    let details_button = components::button(
        "hero-details",
        "Details",
        Kind::Quiet,
        p,
        move |state: &mut State| {
            state.open_detail(id.clone());
        },
    );

    Some(
        row()
            .w_full()
            .padding(24.0)
            .gap(28.0)
            .radius(radius::LG)
            .fill(p.card)
            .border(1.0, p.border)
            .child(components::cover(
                &book.id,
                &book.title,
                &book.author_line(),
                cover,
                118.0,
                177.0,
                p,
            ))
            .child(details)
            .child(
                col()
                    .justify_center()
                    .gap(space::SM)
                    .child(resume)
                    .child(details_button),
            ),
    )
}

fn grid(state: &State, books: &[&the_last_reader_core::model::Book], p: &theme::Palette) -> El {
    let mut grid = el().w_full().auto_fill_columns(164.0).gap(26.0);
    for book in books {
        grid = grid.child(card(state, book, p));
    }
    grid
}

fn card(state: &State, book: &the_last_reader_core::model::Book, p: &theme::Palette) -> El {
    let progress = state.progress(&book.id);
    let cover = state.local_covers_for(&book.id);
    let id = book.id.clone();
    let title_id = book.id.clone();

    col()
        .key(format!("book-{}", book.id))
        .w(theme::COVER_W)
        .gap(10.0)
        .padding(5.0)
        .radius(radius::SM)
        .hover_fill(p.hover)
        .cursor(rune::Cursor::Pointer)
        .role("button")
        .label(book.title.clone())
        .on_press(move |state: &mut State| state.open_detail(id.clone()))
        .child(components::cover(
            &title_id,
            &book.title,
            &book.author_line(),
            cover,
            theme::COVER_W,
            theme::COVER_H,
            p,
        ))
        .child(
            text(book.title.clone())
                .font(theme::CARD_TITLE)
                .color(p.text)
                .max_lines(2)
                .wrap(),
        )
        .child(
            text(book.author_line())
                .font(theme::CARD_AUTHOR)
                .color(p.muted)
                .max_lines(1),
        )
        .child(match progress.percent > 0.0 {
            true => components::progress(progress.percent, p.gold, p.border, 2.0),
            false => el().h(2.0),
        })
}

fn empty(state: &State, p: &theme::Palette) -> El {
    let importing = state.import_busy;
    col()
        .w_full()
        .pt(64.0)
        .items_center()
        .gap(space::MD)
        .child(components::medallion(components::I_BOOK, p))
        .child(
            text("A quiet shelf, for now.")
                .font(theme::serif(30.0))
                .color(p.text),
        )
        .child(
            text("Import an EPUB or an unzipped EPUB folder, or connect Google Books to bring your library across.")
                .font(theme::UI)
                .color(p.muted)
                .max_lines(2)
                .wrap(),
        )
        .child(el().h(8.0))
        .child(
            row()
                .gap(space::SM)
                .child(components::button_tx(
                    "empty-import",
                    match importing {
                        true => "Importing…",
                        false => "Import EPUB",
                    },
                    Kind::Primary,
                    p,
                    open_import_dialog,
                ))
                .child(components::button_tx(
                    "empty-folder",
                    "Import folder",
                    Kind::Outline,
                    p,
                    open_folder_dialog,
                ))
                .child(components::button(
                    "empty-search",
                    "Search Google Books",
                    Kind::Outline,
                    p,
                    |state: &mut State| state.set_page(Page::Search),
                ))
                .child(components::button(
                    "empty-url",
                    "From URL",
                    Kind::Outline,
                    p,
                    |state: &mut State| state.open_url_dialog(),
                ))
                .child(components::button(
                    "empty-sample",
                    "Read a sample",
                    Kind::Quiet,
                    p,
                    |state: &mut State| state.import_sample(),
                )),
        )
        .child(
            text("EPUB files and unzipped EPUB folders. DRM-locked purchases stay in Play Books.")
                .font(theme::UI_SMALL)
                .color(p.faint)
                .pt(12.0),
        )
}

/// Opens the native picker and imports every chosen EPUB.
pub fn open_import_dialog(_: &mut State, tx: &mut Tx) {
    tx.open_files(
        FileDialogOptions {
            title: "Import EPUB".into(),
            directory: None,
            file_name: None,
            filters: vec![("EPUB".into(), vec!["epub".into()])],
        },
        |state: &mut State, result, _| {
            let Ok(Some(paths)) = result else {
                return;
            };
            for path in paths {
                state.import_path(path);
            }
        },
    );
}

/// Opens the native picker for an unzipped EPUB folder.
pub fn open_folder_dialog(_: &mut State, tx: &mut Tx) {
    tx.open_folder(
        FileDialogOptions {
            title: "Import unzipped EPUB folder".into(),
            directory: None,
            file_name: None,
            filters: Vec::new(),
        },
        |state: &mut State, result, _| {
            let Ok(Some(path)) = result else {
                return;
            };
            state.import_path(path);
        },
    );
}
