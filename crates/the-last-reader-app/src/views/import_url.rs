//! Import from an HTTP(S) URL: EPUB file or a single HTML page.

use rune::{Align, Cx, El, col, el, row, text, text_input};

use crate::components::{self, Kind};
use crate::state::State;
use crate::theme::{self, radius, space};

pub fn view(state: &State, cx: &mut Cx<State>) -> Option<El> {
    if !state.url_open {
        return None;
    }
    let p = theme::palette(cx.system_dark());

    let field = text_input(&state.url_text, theme::UI)
        .key("url-input")
        .label("Server URL")
        .placeholder("https://example.com/book.epub", p.faint)
        .color(p.text)
        .single_line()
        .align_y(Align::Center)
        .h(38.0)
        .px(12.0)
        .radius(radius::SM)
        .fill(p.bg)
        .border(1.0, p.border)
        .grow(1.0)
        .on_edit(|state: &mut State| &mut state.url_text)
        .on_submit(|state: &mut State, _| state.import_url());

    let card = col()
        .w_full()
        .max_w(560.0)
        .padding(26.0)
        .gap(14.0)
        .radius(radius::LG)
        .fill(p.card)
        .border(1.0, p.border)
        .shadow(24.0, 70.0, p.shadow)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Read from a server").font(theme::serif(24.0)).color(p.text))
                .child(components::icon_button(
                    "url-close",
                    components::I_CLOSE,
                    "Close",
                    14.0,
                    &p,
                    |state: &mut State| state.close_url_dialog(),
                )),
        )
        .child(
            text("Paste an EPUB link, or an HTML page. An HTML page becomes a one-page book with its title and headings.")
                .font(theme::UI_SMALL)
                .color(p.muted)
                .max_lines(3)
                .wrap()
                .w_full(),
        )
        .child(field)
        .child(
            row()
                .w_full()
                .justify_end()
                .center_y()
                .gap(space::SM)
                .child(match state.url_busy {
                    true => components::spinner("Fetching…", &p),
                    false => components::button(
                        "url-cancel",
                        "Cancel",
                        Kind::Quiet,
                        &p,
                        |state: &mut State| state.close_url_dialog(),
                    ),
                })
                .child(components::button(
                    "url-import",
                    match state.url_busy {
                        true => "Importing…",
                        false => "Import",
                    },
                    Kind::Primary,
                    &p,
                    |state: &mut State| state.import_url(),
                )),
        );

    Some(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(p.scrim)
            .center()
            .modal(true, |state: &mut State| state.close_url_dialog())
            .child(card),
    )
}
