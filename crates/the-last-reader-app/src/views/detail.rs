//! Book detail sheet: metadata, resume, Play Books link and removal.

use rune::{Cx, El, ScrollSpec, Tx, col, el, row, text};

use the_last_reader_core::model::BookSource;

use crate::components::{self, Kind};
use crate::state::State;
use crate::theme::{self, radius, space};

pub fn view(state: &State, cx: &mut Cx<State>) -> Option<El> {
    let id = state.detail.clone()?;
    let book = state.book(&id)?.clone();
    let p = theme::palette(cx.system_dark());
    let progress = state.progress(&id);
    let cover = state.local_covers_for(&id);

    let read_id = book.id.clone();
    let remove_id = book.id.clone();
    let can_read = book.is_downloaded() && !book.drm;
    let google_id = book.google_id.clone();

    let meta = row()
        .w_full()
        .gap(22.0)
        .child(meta_item(
            "PUBLISHER",
            book.publisher.clone().unwrap_or_else(|| "—".into()),
            &p,
        ))
        .child(meta_item(
            "PUBLISHED",
            book.published.clone().unwrap_or_else(|| "—".into()),
            &p,
        ))
        .child(meta_item(
            "LANGUAGE",
            book.language.clone().unwrap_or_else(|| "—".into()),
            &p,
        ))
        .child(meta_item(
            "PAGES",
            book.page_count
                .map(|pages| pages.to_string())
                .unwrap_or_else(|| "—".into()),
            &p,
        ));

    let mut actions = row().gap(space::SM).center_y();
    if can_read {
        actions = actions.child(components::button(
            "detail-read",
            "Read",
            Kind::Primary,
            &p,
            move |state: &mut State| {
                state.open_reader(read_id.clone());
            },
        ));
    } else if book.drm {
        actions = actions.child(components::badge("DRM-LOCKED", p.gold, p.gold.alpha(0.14)));
    } else {
        actions = actions.child(components::badge("NOT DOWNLOADED", p.muted, p.hover));
    }

    if let Some(volume) = google_id {
        let url = format!("https://play.google.com/store/books/details?id={volume}");
        actions = actions.child(components::button_tx(
            "detail-google",
            "Open in Play Books",
            Kind::Outline,
            &p,
            move |_: &mut State, tx: &mut Tx| {
                let _ = tx.open_url(&url);
            },
        ));
    }

    let description = book
        .description
        .clone()
        .unwrap_or_else(|| "No description in this EPUB.".into());

    let info = col()
        .grow(1.0)
        .min_h(0.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_start()
                .child(
                    col()
                        .gap(6.0)
                        .grow(1.0)
                        .child(components::overline(
                            match book.source {
                                BookSource::GooglePlay => "GOOGLE BOOKS",
                                BookSource::Imported => "YOUR LIBRARY",
                            },
                            p.gold,
                        ))
                        .child(
                            text(book.title.clone())
                                .font(theme::serif(30.0))
                                .color(p.text)
                                .max_lines(3)
                                .wrap(),
                        )
                        .child(text(book.author_line()).font(theme::UI).color(p.muted)),
                )
                .child(components::icon_button(
                    "detail-close",
                    components::I_CLOSE,
                    "Close",
                    16.0,
                    &p,
                    |state: &mut State| state.close_detail(),
                )),
        )
        .child(meta)
        .child(components::divider(p.border))
        .child(
            col()
                .w_full()
                .max_h(170.0)
                .scroll(ScrollSpec::default())
                .child(
                    text(description)
                        .font(theme::UI)
                        .color(p.muted)
                        .w_full()
                        .wrap(),
                ),
        )
        .child(el().grow(1.0))
        .child(match progress.percent > 0.0 {
            true => components::progress(progress.percent, p.gold, p.border, 3.0),
            false => el().h(3.0),
        })
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(actions)
                .child(components::button(
                    "detail-remove",
                    "Remove",
                    Kind::Quiet,
                    &p,
                    move |state: &mut State| state.ask_remove(remove_id.clone()),
                )),
        )
        .child(match book.drm {
            true => text("This EPUB is encrypted. Play Books is the only reader for it.")
                .font(theme::UI_SMALL)
                .color(p.gold),
            false => el(),
        });

    let sheet = row()
        .w_full()
        .max_w(820.0)
        .max_h(580.0)
        .padding(28.0)
        .gap(28.0)
        .radius(radius::LG)
        .fill(p.card)
        .border(1.0, p.border)
        .shadow(24.0, 70.0, p.shadow)
        .child(components::cover(
            &book.id,
            &book.title,
            &book.author_line(),
            cover,
            204.0,
            306.0,
            &p,
        ))
        .child(info);

    Some(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(p.scrim)
            .center()
            .modal(true, |state: &mut State| state.close_detail())
            .child(sheet),
    )
}

fn meta_item(label: &str, value: String, p: &theme::Palette) -> El {
    col()
        .gap(3.0)
        .child(components::overline(label, p.faint))
        .child(text(value).font(theme::UI_SMALL).color(p.text).max_lines(1))
}

pub fn confirm(state: &State, cx: &mut Cx<State>) -> Option<El> {
    let id = state.confirm_remove.clone()?;
    let book = state.book(&id)?;
    let p = theme::palette(cx.system_dark());
    let title = book.title.clone();
    let target = book.id.clone();

    let card = col()
        .w(420.0)
        .padding(24.0)
        .gap(14.0)
        .radius(radius::LG)
        .fill(p.card)
        .border(1.0, p.border)
        .shadow(24.0, 60.0, p.shadow)
        .child(
            text("Remove this book?")
                .font(theme::serif(24.0))
                .color(p.text),
        )
        .child(
            text(format!(
                "\u{201c}{title}\u{201d} and its saved progress leave this device."
            ))
            .font(theme::UI)
            .color(p.muted)
            .wrap(),
        )
        .child(el().h(4.0))
        .child(
            row()
                .w_full()
                .justify_end()
                .gap(space::SM)
                .child(components::button(
                    "remove-cancel",
                    "Cancel",
                    Kind::Outline,
                    &p,
                    |state: &mut State| state.cancel_remove(),
                ))
                .child(components::button(
                    "remove-confirm",
                    "Remove",
                    Kind::Danger,
                    &p,
                    move |state: &mut State| state.remove_book(target.clone()),
                )),
        );

    Some(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(p.scrim)
            .center()
            .modal(true, |state: &mut State| state.cancel_remove())
            .child(card),
    )
}
