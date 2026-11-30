//! Google Books search: the catalog path into the local shelf.

use rune::{Align, Cx, El, ScrollSpec, Tx, col, el, row, text, text_input};

use the_last_reader_core::books_api::Volume;

use crate::components::{self, Kind};
use crate::state::{Page, State};
use crate::theme::{self, radius, space};

const SUGGESTIONS: [(&str, &str); 3] = [
    ("Pride and Prejudice", "pride and prejudice austen"),
    ("Moby Dick", "moby dick melville"),
    ("Sherlock Holmes", "sherlock holmes doyle"),
];

pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    let p = theme::palette(cx.system_dark());

    let header = row()
        .w_full()
        .h(72.0)
        .px(32.0)
        .gap(12.0)
        .center_y()
        .child(components::icon_button(
            "search-back",
            components::I_LEFT,
            "Back to library",
            18.0,
            &p,
            |state: &mut State| state.set_page(Page::Library),
        ))
        .child(
            row()
                .w_full()
                .max_w(420.0)
                .min_w(180.0)
                .grow(1.0)
                .h(38.0)
                .px(12.0)
                .gap(8.0)
                .center_y()
                .radius(radius::MD)
                .fill(p.card)
                .border(1.0, p.border)
                .child(components::icon(components::I_SEARCH, 16.0, p.faint))
                .child(
                    text_input(&state.search_text, theme::UI)
                        .key("google-query")
                        .label("Search Google Books")
                        .placeholder("Title, author or ISBN", p.faint)
                        .color(p.text)
                        .single_line()
                        .align_y(Align::Center)
                        .grow(1.0)
                        .h_full()
                        .px(0.0)
                        .on_edit(|state: &mut State| &mut state.search_text)
                        .on_submit(|state: &mut State, _| state.search_google()),
                ),
        )
        .child(components::button(
            "google-search",
            match state.search_busy {
                true => "Searching…",
                false => "Search",
            },
            Kind::Primary,
            &p,
            |state: &mut State| state.search_google(),
        ))
        .child(el().grow(1.0))
        .child(
            text("Google Books API")
                .font(theme::UI_SMALL)
                .color(p.faint),
        );

    let mut content = col().w_full().px(32.0).pt(8.0).pb(56.0).gap(0.0);

    if let Some(error) = &state.search_error {
        content = content.child(
            row()
                .w_full()
                .padding(14.0)
                .radius(radius::MD)
                .fill(p.danger.alpha(0.12))
                .border(1.0, p.danger.alpha(0.4))
                .gap(10.0)
                .child(components::icon(components::I_CLOSE, 16.0, p.danger))
                .child(
                    text(error.clone())
                        .font(theme::UI_SMALL)
                        .color(p.danger)
                        .grow(1.0),
                ),
        );
        content = content.child(el().h(20.0));
    }

    if state.catalog.is_empty() {
        content = content.child(blank(state, &p));
    } else {
        content = content
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(
                        text(format!("{} results", state.catalog.len()))
                            .font(theme::UI_SMALL)
                            .color(p.faint),
                    )
                    .child(
                        text("Downloads are unencrypted EPUBs only")
                            .font(theme::UI_SMALL)
                            .color(p.faint),
                    ),
            )
            .child(el().h(16.0));

        let mut list = col().w_full().gap(12.0);
        for volume in &state.catalog {
            list = list.child(result_card(volume, state, &p));
        }
        content = content.child(list);
    }

    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .grow(1.0)
        .fill(p.bg)
        .child(header)
        .child(
            col()
                .key("search-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(content),
        )
}

fn blank(state: &State, p: &theme::Palette) -> El {
    let mut chips = row().gap(space::SM);
    for (label, query) in SUGGESTIONS {
        chips = chips.child(components::button(
            format!("suggest-{label}"),
            label,
            components::Kind::Outline,
            p,
            move |state: &mut State| {
                state.search_text.text = query.to_string();
                let end = state.search_text.text.len();
                state.search_text.anchor = end;
                state.search_text.focus = end;
                state.search_google();
            },
        ));
    }

    col()
        .w_full()
        .pt(72.0)
        .items_center()
        .gap(space::MD)
        .child(components::medallion(components::I_SEARCH, p))
        .child(text("Find your next book.").font(theme::serif(30.0)).color(p.text))
        .child(
            text("Search Google's catalog. Free, unencrypted EPUBs download into your shelf. Purchased Play Books stay locked to Google.")
                .font(theme::UI)
                .color(p.muted)
                .max_lines(3)
                .wrap()
                .w(520.0),
        )
        .child(el().h(4.0))
        .child(chips)
        .child(match state.search_busy {
            true => components::spinner("Searching the catalog…", p),
            false => match state.has_api_key() {
                true => el().h(10.0),
                false => text("Catalog search needs a Google Books API key in Settings.")
                    .font(theme::UI_SMALL)
                    .color(p.gold),
            },
        })
}

fn result_card(volume: &Volume, state: &State, p: &theme::Palette) -> El {
    let in_library = state.has_google(&volume.id);
    let readable = volume.is_readable();
    let added = volume.clone();
    let got = volume.clone();
    let preview = volume.preview.clone();

    let meta = row()
        .gap(10.0)
        .center_y()
        .child(match volume.published.clone() {
            Some(date) => text(date).font(theme::UI_SMALL).color(p.faint),
            None => text("").font(theme::UI_SMALL),
        })
        .child(match volume.page_count {
            Some(pages) => text(format!("{pages} pages"))
                .font(theme::UI_SMALL)
                .color(p.faint),
            None => text("").font(theme::UI_SMALL),
        })
        .child(match volume.isbn.clone() {
            Some(isbn) => text(isbn).font(theme::UI_SMALL).color(p.faint),
            None => text("").font(theme::UI_SMALL),
        })
        .child(match readable {
            true => components::badge("FREE EPUB", p.accent, p.accent_soft),
            false => components::badge("PLAY BOOKS ONLY", p.gold, p.gold.alpha(0.14)),
        });

    let mut actions = col().w(170.0).gap(space::SM).justify_center();
    actions = match in_library {
        true => actions.child(components::badge("IN LIBRARY", p.muted, p.hover)),
        false => actions.child(components::button(
            format!("add-{}", volume.id),
            "Add",
            Kind::Outline,
            p,
            move |state: &mut State| state.add_catalog(&added),
        )),
    };

    if readable {
        actions = match state.downloading.as_deref() == Some(volume.id.as_str()) {
            true => actions.child(components::spinner("Downloading…", p)),
            false => actions.child(components::button(
                format!("get-{}", volume.id),
                "Get EPUB",
                Kind::Primary,
                p,
                move |state: &mut State| state.download_catalog(&got),
            )),
        };
    }

    if let Some(url) = preview {
        actions = actions.child(components::button_tx(
            format!("preview-{}", volume.id),
            "Open in Play Books",
            Kind::Quiet,
            p,
            move |_: &mut State, tx: &mut Tx| {
                let _ = tx.open_url(&url);
            },
        ));
    }

    row()
        .key(format!("result-{}", volume.id))
        .w_full()
        .padding(16.0)
        .gap(20.0)
        .radius(radius::LG)
        .fill(p.card)
        .border(1.0, p.border)
        .child(components::cover(
            &the_last_reader_core::model::BookId::new(&volume.id),
            &volume.title,
            &volume.authors.join(", "),
            None,
            64.0,
            96.0,
            p,
        ))
        .child(
            col()
                .grow(1.0)
                .gap(5.0)
                .justify_center()
                .child(
                    text(volume.title.clone())
                        .font(theme::serif(19.0))
                        .color(p.text)
                        .max_lines(2)
                        .wrap(),
                )
                .child(
                    text(match volume.authors.is_empty() {
                        true => "Unknown author".to_string(),
                        false => volume.authors.join(" · "),
                    })
                    .font(theme::UI)
                    .color(p.muted),
                )
                .child(
                    text(volume.description.clone().unwrap_or_default())
                        .font(theme::UI_SMALL)
                        .color(p.faint)
                        .max_lines(2)
                        .wrap(),
                )
                .child(meta),
        )
        .child(actions)
}
