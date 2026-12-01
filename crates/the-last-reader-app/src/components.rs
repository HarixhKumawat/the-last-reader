//! Shared widgets: icons, buttons, chips, covers, progress and the sidebar.
//!
//! Icons are 24×24 SVG paths stroked at 1.7 pt, drawn by Rune's own path renderer.

use rune::{
    Color, Cursor, Cx, El, Image, LineCap, Shape, SurfaceFit, Transition, col, el, row, text,
};

use the_last_reader_core::model::BookId;

use crate::state::{self, Filter, Page, State};
use crate::theme::{self, OVERLINE, Palette, radius, space};

pub const I_BACK: &str = "M19 12H5 M12 19l-7-7 7-7";
pub const I_SEARCH: &str = "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14 M20.5 20.5 16 16";
pub const I_SETTINGS: &str = "M4 7h9 M17 7h3 M4 17h3 M11 17h9 M15 4v6 M7 14v6";
pub const I_BOOK: &str =
    "M4 4h5a4 4 0 0 1 4 4v12a3 3 0 0 0-3-3H4z M20 4h-5a4 4 0 0 0-4 4v12a3 3 0 0 1 3-3h6z";
pub const I_DOWNLOAD: &str = "M12 3v12 M7 10l5 5 5-5 M5 21h14";
pub const I_CHECK: &str = "M4 12l5 5L20 6";
pub const I_LIST: &str = "M8 6h13 M8 12h13 M8 18h13 M3 6h.01 M3 12h.01 M3 18h.01";
pub const I_CLOSE: &str = "M6 6l12 12 M18 6 6 18";
pub const I_PLUS: &str = "M12 5v14 M5 12h14";
pub const I_MINUS: &str = "M5 12h14";
pub const I_LEFT: &str = "M15 6l-6 6 6 6";
pub const I_RIGHT: &str = "M9 6l6 6-6 6";
pub const I_UP: &str = "M12 19V5 M5 12l7-7 7 7";
pub const I_SYNC: &str =
    "M20 5v5h-5 M4 19v-5h5 M6.1 9a7 7 0 0 1 11.2-2.2L20 10 M4 14l2.7 3.2A7 7 0 0 0 17.9 15";
pub const I_FOLDER: &str =
    "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z";
pub const I_FILE: &str = "M7 3h7l4 4v14H7z M14 3v4h4";
pub const I_CLOUD: &str = "M7 18a4 4 0 0 1 .6-8A6 6 0 0 1 19 11a3.5 3.5 0 0 1-.5 7";
pub const I_NOTES: &str = "M6 3h12v18l-6-4-6 4z M9 8h6 M9 12h6";

const I_BOOKMARK: &str = "M6 3h12v18l-6-4-6 4z";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Quiet,
    Outline,
    Danger,
}

pub fn icon(path: &'static str, size: f32, color: Color) -> El {
    el().size(size, size).shape(
        Shape::new()
            .stroke_svg(path, 1.7, LineCap::Round, color)
            .view_box(24.0, 24.0),
    )
}

pub fn button(
    key: impl Into<String>,
    label: impl Into<String>,
    kind: Kind,
    palette: &Palette,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let label = label.into();
    let (fill, ink, hover) = match kind {
        Kind::Primary => (
            palette.accent,
            palette.on_accent,
            palette.accent.mix(Color::WHITE, 0.08),
        ),
        Kind::Quiet => (Color::TRANSPARENT, palette.text, palette.hover),
        Kind::Outline => (palette.card, palette.text, palette.hover),
        Kind::Danger => (
            palette.danger,
            palette.on_accent,
            palette.danger.mix(Color::WHITE, 0.08),
        ),
    };

    let mut el = el()
        .key(key)
        .h(36.0)
        .px(14.0)
        .radius(radius::MD)
        .center()
        .fill(fill)
        .hover_fill(hover)
        .press_scale(0.98)
        .cursor(Cursor::Pointer)
        .role("button")
        .focusable(true)
        .label(label.clone())
        .child(text(label).font(theme::UI_MEDIUM).color(ink))
        .on_press(on_press);

    if kind == Kind::Outline {
        el = el.border(1.0, palette.border);
    }
    el
}

pub fn button_tx(
    key: impl Into<String>,
    label: impl Into<String>,
    kind: Kind,
    palette: &Palette,
    on_press: impl Fn(&mut State, &mut rune::Tx) + 'static,
) -> El {
    let label = label.into();
    let (fill, ink, hover) = match kind {
        Kind::Primary => (
            palette.accent,
            palette.on_accent,
            palette.accent.mix(Color::WHITE, 0.08),
        ),
        Kind::Quiet => (Color::TRANSPARENT, palette.text, palette.hover),
        Kind::Outline => (palette.card, palette.text, palette.hover),
        Kind::Danger => (
            palette.danger,
            palette.on_accent,
            palette.danger.mix(Color::WHITE, 0.08),
        ),
    };

    let mut el = el()
        .key(key)
        .h(36.0)
        .px(14.0)
        .radius(radius::MD)
        .center()
        .fill(fill)
        .hover_fill(hover)
        .press_scale(0.98)
        .cursor(Cursor::Pointer)
        .role("button")
        .focusable(true)
        .label(label.clone())
        .child(text(label).font(theme::UI_MEDIUM).color(ink))
        .on_press_tx(on_press);

    if kind == Kind::Outline {
        el = el.border(1.0, palette.border);
    }
    el
}

pub fn switch(
    key: impl Into<String>,
    label: &str,
    on: bool,
    palette: &Palette,
    on_toggle: impl Fn(&mut State) + 'static,
) -> El {
    el().key(key)
        .size(38.0, 22.0)
        .radius(11.0)
        .fill(match on {
            true => palette.accent,
            false => palette.text.alpha(0.18),
        })
        .cursor(Cursor::Pointer)
        .role("switch")
        .label(label)
        .checked(on)
        .focusable(true)
        .child(
            el().absolute(
                match on {
                    true => 18.0,
                    false => 2.0,
                },
                2.0,
            )
            .size(18.0, 18.0)
            .radius(9.0)
            .fill(palette.card)
            .shadow(1.0, 3.0, palette.shadow),
        )
        .on_press(on_toggle)
}

pub fn icon_button(
    key: impl Into<String>,
    path: &'static str,
    label: impl Into<String>,
    size: f32,
    palette: &Palette,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let label = label.into();
    el().key(key)
        .size(32.0, 32.0)
        .radius(radius::SM)
        .center()
        .hover_fill(palette.hover)
        .press_scale(0.94)
        .cursor(Cursor::Pointer)
        .role("button")
        .focusable(true)
        .label(label)
        .child(icon(path, size, palette.muted))
        .on_press(on_press)
}

pub fn chip(
    key: impl Into<String>,
    label: &str,
    selected: bool,
    palette: &Palette,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    el().key(key)
        .h(30.0)
        .px(12.0)
        .radius(radius::PILL)
        .center()
        .fill(match selected {
            true => palette.accent_soft,
            false => Color::TRANSPARENT,
        })
        .hover_fill(palette.hover)
        .cursor(Cursor::Pointer)
        .role("tab")
        .focusable(true)
        .label(label)
        .child(text(label).font(theme::UI_SMALL).color(match selected {
            true => palette.accent,
            false => palette.muted,
        }))
        .on_press(on_press)
}

pub fn progress(percent: f32, color: Color, track: Color, height: f32) -> El {
    let percent = percent.clamp(0.0, 100.0);
    el().w_full()
        .h(height)
        .radius(height * 0.5)
        .fill(track)
        .child(
            el().w_frac(percent / 100.0)
                .h(height)
                .radius(height * 0.5)
                .fill(color),
        )
}

/// A cover image when decoded, otherwise a typographic cloth cover.
pub fn cover(
    id: &BookId,
    title: &str,
    author: &str,
    image: Option<&Image>,
    w: f32,
    h: f32,
    palette: &Palette,
) -> El {
    let ready = image.filter(|image| image.size().is_some());
    if let Some(image) = ready {
        return el()
            .w(w)
            .h(h)
            .radius(4.0)
            .shadow(8.0, 22.0, palette.shadow)
            .pixels_fit(image.pixels(), SurfaceFit::Fill);
    }

    generated_cover(id, title, author, w, h)
}

fn generated_cover(id: &BookId, title: &str, author: &str, w: f32, h: f32) -> El {
    let (cloth, ink) = theme::cloth(state::cloth_index(id));
    let size = if title.chars().count() > 46 {
        13.0
    } else if title.chars().count() > 26 {
        15.0
    } else {
        18.0
    };

    col()
        .w(w)
        .h(h)
        .padding(w * 0.1)
        .justify_between()
        .radius(4.0)
        .fill(cloth)
        .shadow(8.0, 22.0, oklcha_dark())
        .child(
            col()
                .gap(space::SM)
                .child(
                    text(title.to_string())
                        .font(theme::serif(size))
                        .color(ink)
                        .max_lines(5)
                        .wrap(),
                )
                .child(el().w(26.0).h(1.0).fill(ink.alpha(0.55)))
                .child(
                    text(author.to_string())
                        .font(theme::UI_SMALL)
                        .color(ink.alpha(0.72))
                        .max_lines(2)
                        .wrap(),
                ),
        )
        .child(text("THE LAST READER").font(OVERLINE).color(ink.alpha(0.5)))
}

fn oklcha_dark() -> Color {
    rune::oklcha(0.0, 0.0, 0.0, 0.32)
}

pub fn wordmark(palette: &Palette) -> El {
    row()
        .gap(10.0)
        .center_y()
        .child(icon(I_BOOK, 22.0, palette.accent))
        .child(
            text("The Last Reader")
                .font(theme::serif(20.0))
                .color(palette.text),
        )
}

pub fn nav(
    key: impl Into<String>,
    label: &str,
    path: &'static str,
    active: bool,
    palette: &Palette,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    el().key(key)
        .w_full()
        .h(38.0)
        .px(10.0)
        .radius(radius::SM)
        .gap(11.0)
        .center_y()
        .fill(match active {
            true => palette.hover,
            false => Color::TRANSPARENT,
        })
        .hover_fill(palette.hover)
        .cursor(Cursor::Pointer)
        .role("link")
        .focusable(true)
        .label(label)
        .child(icon(
            path,
            17.0,
            match active {
                true => palette.accent,
                false => palette.muted,
            },
        ))
        .child(
            text(label)
                .font(match active {
                    true => theme::UI_MEDIUM,
                    false => theme::UI,
                })
                .color(match active {
                    true => palette.text,
                    false => palette.muted,
                })
                .max_lines(1)
                .truncate(),
        )
        .on_press(on_press)
}

pub fn overline(label: &str, color: Color) -> El {
    text(label).font(OVERLINE).color(color)
}

pub fn divider(color: Color) -> El {
    el().w_full().h(1.0).fill(color)
}

pub fn badge(label: &str, ink: Color, fill: Color) -> El {
    el().h(22.0)
        .px(8.0)
        .radius(radius::PILL)
        .center()
        .fill(fill)
        .child(text(label).font(OVERLINE).color(ink))
}

pub fn spinner(label: &str, palette: &Palette) -> El {
    row()
        .gap(8.0)
        .center_y()
        .child(
            el().size(10.0, 10.0)
                .radius(5.0)
                .fill(palette.gold)
                .opacity(0.85),
        )
        .child(text(label).font(theme::UI_SMALL).color(palette.muted))
}

/// Sidebar shared by all pages.
pub fn sidebar(state: &State, cx: &mut Cx<State>) -> El {
    let p = theme::palette(cx.system_dark());
    let filters = [
        (Filter::All, "All books", I_BOOK),
        (Filter::Reading, "Reading now", I_BOOKMARK),
        (Filter::Finished, "Finished", I_CHECK),
        (Filter::Downloads, "Downloaded", I_DOWNLOAD),
    ];

    let mut navs = col().w_full().gap(2.0);
    for (filter, label, path) in filters {
        let active = state.page == Page::Library && state.filter == filter;
        let key = format!("filter-{:?}", filter);
        navs = navs.child(nav(
            key,
            label,
            path,
            active,
            &p,
            move |state: &mut State| {
                state.set_page(Page::Library);
                state.set_filter(filter);
            },
        ));
    }

    let connected = state.google.tokens.is_some();
    let google_row = row()
        .gap(8.0)
        .center_y()
        .child(el().size(7.0, 7.0).radius(3.5).fill(match connected {
            true => rune::oklch(0.62, 0.14, 150.0),
            false => p.faint,
        }))
        .child(
            text(match connected {
                true => "Google connected",
                false => "Google not connected",
            })
            .font(theme::UI_SMALL)
            .color(p.muted),
        );

    col()
        .w(theme::SIDEBAR_WIDTH)
        .h_full()
        .pt(52.0)
        .pb(20.0)
        .px(16.0)
        .gap(0.0)
        .fill(p.sidebar)
        .border_sides([0.0, 0.0, 1.0, 0.0], p.border)
        .child(px(row().gap(0.0).pl(6.0).child(wordmark(&p))))
        .child(el().h(30.0))
        .child(px(navs))
        .child(el().h(20.0))
        .child(px(overline("SHELVES", p.faint)))
        .child(el().h(8.0))
        .child(px(nav(
            "sources",
            "Sources",
            I_CLOUD,
            state.page == Page::Sources,
            &p,
            |state: &mut State| state.set_page(Page::Sources),
        )))
        .child(el().h(20.0))
        .child(px(overline("GOOGLE", p.faint)))
        .child(el().h(10.0))
        .child(px(google_row))
        .child(el().h(8.0))
        .child(px(nav(
            "sync",
            "Sync library",
            I_SYNC,
            false,
            &p,
            |state: &mut State| state.start_sync(),
        )))
        .child(px(nav(
            "search-google",
            "Search Google Books",
            I_SEARCH,
            false,
            &p,
            |state: &mut State| state.set_page(Page::Search),
        )))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .justify_end()
                .gap(2.0)
                .child(px(nav(
                    "settings",
                    "Settings",
                    I_SETTINGS,
                    state.page == Page::Settings,
                    &p,
                    |state: &mut State| state.set_page(Page::Settings),
                )))
                .child(px(text("Local EPUB reader")
                    .font(theme::UI_SMALL)
                    .color(p.faint)
                    .pl(10.0)
                    .pt(8.0))),
        )
}

fn px(child: El) -> El {
    row().w_full().pl(4.0).pr(4.0).child(child)
}

/// Small circular icon with a label, used by empty states.
pub fn medallion(path: &'static str, palette: &Palette) -> El {
    el().size(56.0, 56.0)
        .radius(28.0)
        .center()
        .fill(palette.accent_soft)
        .child(icon(path, 24.0, palette.accent))
}

pub fn toast(state: &State, cx: &mut Cx<State>) -> Option<El> {
    let (message, _) = state.toast.as_ref()?;
    let p = theme::palette(cx.system_dark());
    Some(
        el().pin(None, None, Some(28.0), Some(28.0))
            .h(40.0)
            .px(16.0)
            .radius(radius::MD)
            .center()
            .fill(p.text)
            .shadow(10.0, 26.0, p.shadow)
            .transition(Transition::opacity())
            .child(text(message.clone()).font(theme::UI_SMALL).color(p.bg)),
    )
}
