//! The window: sidebar page, overlays, toast and fatal state.

use rune::{Cx, El, col, el, row, text};

use crate::components;
use crate::state::{Page, State};
use crate::theme;
use crate::views;

pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    let p = theme::palette(cx.system_dark());
    if let Some(error) = &state.fatal {
        return fatal(state, error, &p);
    }

    if state.reader.is_some() {
        return views::reader::view(state, cx);
    }

    let page = match state.page {
        Page::Library => views::library::view(state, cx),
        Page::Search => views::search::view(state, cx),
        Page::Sources => views::sources::view(state, cx),
        Page::Settings => views::settings::view(state, cx),
    };

    let mut root = col().w_full().h_full().fill(p.bg).child(
        row()
            .w_full()
            .h_full()
            .min_h(0.0)
            .child(components::sidebar(state, cx))
            .child(page),
    );

    if let Some(detail) = views::detail::view(state, cx) {
        root = root.child(detail);
    }

    if let Some(url) = views::import_url::view(state, cx) {
        root = root.child(url);
    }

    if let Some(confirm) = views::detail::confirm(state, cx) {
        root = root.child(confirm);
    }

    if let Some(toast) = components::toast(state, cx) {
        root = root.child(toast);
    }

    root
}

fn fatal(state: &State, error: &str, p: &theme::Palette) -> El {
    col()
        .w_full()
        .h_full()
        .center()
        .gap(12.0)
        .fill(p.bg)
        .child(components::medallion(components::I_CLOSE, p))
        .child(
            text("The library could not open.")
                .font(theme::DISPLAY)
                .color(p.text),
        )
        .child(
            text(error.to_string())
                .font(theme::UI_SMALL)
                .color(p.muted)
                .max_lines(3)
                .wrap()
                .w(520.0),
        )
        .child(
            text(format!("{}", state.root.display()))
                .font(theme::UI_SMALL)
                .color(p.faint),
        )
        .child(el().h(4.0))
        .child(components::button(
            "fatal-retry",
            "Try again",
            components::Kind::Outline,
            p,
            |state: &mut State| state.retry(),
        ))
}
