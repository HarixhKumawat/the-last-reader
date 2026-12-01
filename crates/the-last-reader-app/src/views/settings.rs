//! Reader preferences, Google credentials and library location.

use rune::{Align, Color, Cx, El, ScrollSpec, Tx, col, el, row, text, text_input};

use the_last_reader_core::model::ReaderTheme;

use crate::components::{self, Kind};
use crate::state::{Page, State};
use crate::theme::{self, radius, space};

pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    let p = theme::palette(cx.system_dark());

    let header = row()
        .w_full()
        .h(72.0)
        .px(32.0)
        .gap(12.0)
        .center_y()
        .child(components::icon_button(
            "settings-back",
            components::I_LEFT,
            "Back to library",
            18.0,
            &p,
            |state: &mut State| state.set_page(Page::Library),
        ))
        .child(text("Settings").font(theme::DISPLAY).color(p.text))
        .child(el().grow(1.0))
        .child(
            text(format!(
                "{} books · {} finished",
                state.books().len(),
                state.finished_count()
            ))
            .font(theme::UI_SMALL)
            .color(p.faint),
        );

    let mut content = col().w_full().pt(8.0).pb(64.0).items_center().gap(16.0);
    content = content
        .child(reading_card(state, &p))
        .child(google_card(state, &p))
        .child(dictionary_card(state, &p))
        .child(library_card(state, &p))
        .child(about_card(&p));

    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .grow(1.0)
        .fill(p.bg)
        .child(header)
        .child(
            col()
                .key("settings-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(content),
        )
}

fn reading_card(state: &State, p: &theme::Palette) -> El {
    let prefs = state.prefs();
    let paper = theme::paper(prefs.theme);

    let mut swatches = row().gap(10.0);
    for (theme, label) in [
        (ReaderTheme::Sepia, "Sepia"),
        (ReaderTheme::Light, "Paper"),
        (ReaderTheme::Dark, "Night"),
    ] {
        let paper = theme::paper(theme);
        let selected = prefs.theme == theme;
        swatches = swatches.child(
            col()
                .key(format!("theme-{:?}", theme))
                .w(92.0)
                .gap(6.0)
                .padding(4.0)
                .radius(radius::SM)
                .border(
                    match selected {
                        true => 2.0,
                        false => 1.0,
                    },
                    match selected {
                        true => p.accent,
                        false => p.border,
                    },
                )
                .cursor(rune::Cursor::Pointer)
                .role("radio")
                .label(label)
                .on_press(move |state: &mut State| state.set_reading_theme(theme))
                .child(
                    el().w_full().h(44.0).radius(4.0).fill(paper.bg).child(
                        text("Aa")
                            .font(theme::serif(18.0))
                            .color(match theme {
                                ReaderTheme::Dark => Color::WHITE.alpha(0.9),
                                _ => paper.text,
                            })
                            .center()
                            .w_full()
                            .h_full(),
                    ),
                )
                .child(
                    text(label)
                        .font(theme::UI_SMALL)
                        .color(match selected {
                            true => p.text,
                            false => p.muted,
                        })
                        .w_full()
                        .center(),
                ),
        );
    }

    let size = prefs.font_size.round() as u32;
    let line_heights = [(1.5, "Tight"), (1.7, "Balanced"), (1.9, "Airy")];

    let mut heights = row().gap(space::SM);
    for (height, label) in line_heights {
        let selected = (prefs.line_height - height).abs() < 0.01;
        heights = heights.child(components::chip(
            format!("lh-{height}"),
            label,
            selected,
            p,
            move |state: &mut State| state.set_line_height(height),
        ));
    }

    let sample = text("The lamp burned late, and the house was still. She turned the page.")
        .font(theme::prose(prefs.font_size, prefs.line_height))
        .color(paper.text)
        .max_lines(3)
        .wrap();

    card("reading", "Reading", p)
        .child(setting_row(
            "Text",
            "Literata, the Play Books face",
            row()
                .gap(6.0)
                .center_y()
                .child(components::icon_button(
                    "font-minus",
                    components::I_MINUS,
                    "Smaller text",
                    15.0,
                    p,
                    |state: &mut State| {
                        state.set_font_size(-the_last_reader_core::model::FONT_STEP)
                    },
                ))
                .child(
                    text(format!("{size}"))
                        .font(theme::UI_MEDIUM)
                        .color(p.text)
                        .w(28.0)
                        .center(),
                )
                .child(components::icon_button(
                    "font-plus",
                    components::I_PLUS,
                    "Larger text",
                    15.0,
                    p,
                    |state: &mut State| state.set_font_size(the_last_reader_core::model::FONT_STEP),
                )),
            p,
        ))
        .child(setting_row(
            "Paper",
            "Sepia keeps evening reading soft",
            swatches,
            p,
        ))
        .child(setting_row(
            "Line height",
            "Space between lines",
            heights,
            p,
        ))
        .child(setting_row(
            "Brightness",
            "Arrows in the reader; ⌘ for 1%",
            row()
                .gap(6.0)
                .center_y()
                .child(components::icon_button(
                    "settings-bright-down",
                    components::I_MINUS,
                    "Dim",
                    14.0,
                    p,
                    |state: &mut State| {
                        state.adjust_brightness(-the_last_reader_core::model::BRIGHTNESS_STEP)
                    },
                ))
                .child(
                    text(format!("{:.0}%", prefs.brightness))
                        .font(theme::UI_MEDIUM)
                        .color(p.text)
                        .w(40.0)
                        .center(),
                )
                .child(components::icon_button(
                    "settings-bright-up",
                    components::I_PLUS,
                    "Brighten",
                    14.0,
                    p,
                    |state: &mut State| {
                        state.adjust_brightness(the_last_reader_core::model::BRIGHTNESS_STEP)
                    },
                )),
            p,
        ))
        .child(setting_row(
            "Full screen",
            "Hide window chrome while reading",
            components::switch(
                "auto-full-screen",
                "Full screen while reading",
                prefs.auto_full_screen,
                p,
                |state: &mut State| {
                    let on = state.prefs().auto_full_screen;
                    state.set_auto_full_screen(!on);
                },
            ),
            p,
        ))
        .child(
            el().w_full()
                .padding(22.0)
                .radius(radius::MD)
                .fill(paper.bg)
                .border(1.0, paper.rule)
                .child(sample),
        )
}

fn google_card(state: &State, p: &theme::Palette) -> El {
    let connected = state.google.tokens.is_some();
    let config = &state.settings;

    let status = row()
        .gap(8.0)
        .center_y()
        .child(el().size(8.0, 8.0).radius(4.0).fill(match connected {
            true => rune::oklch(0.62, 0.14, 150.0),
            false => p.faint,
        }))
        .child(
            text(match connected {
                true => "Connected. Sync pulls your shelves.",
                false => "Not connected.",
            })
            .font(theme::UI_SMALL)
            .color(p.muted),
        )
        .child(el().grow(1.0))
        .child(match state.google.last_sync.clone() {
            Some(sync) => text(sync).font(theme::UI_SMALL).color(p.faint),
            None => el(),
        });

    let mut buttons = row().gap(space::SM).center_y();
    buttons = buttons.child(components::button(
        "settings-save",
        "Save",
        Kind::Outline,
        p,
        |state: &mut State| state.save_settings(),
    ));
    buttons = match (connected, state.signin_busy) {
        (true, _) => buttons.child(components::button(
            "settings-sync",
            match state.sync_busy {
                true => "Syncing…",
                false => "Sync now",
            },
            Kind::Primary,
            p,
            |state: &mut State| state.start_sync(),
        )),
        (false, true) => buttons.child(components::spinner("Finish in your browser", p)),
        (false, false) => buttons.child(components::button(
            "settings-signin",
            "Sign in with Google",
            Kind::Primary,
            p,
            |state: &mut State| state.sign_in(),
        )),
    };
    if connected {
        buttons = buttons.child(components::button(
            "settings-signout",
            "Sign out",
            Kind::Quiet,
            p,
            |state: &mut State| state.sign_out(),
        ));
    }

    card("google", "Google Play Books", p)
        .child(
            text("Google publishes no Play Books API for desktop apps. This app uses the Books API with your own OAuth client and API key: free, unencrypted EPUBs download and read here. DRM-locked purchases open in Play Books.")
                .font(theme::UI_SMALL)
                .color(p.muted)
                .max_lines(5)
                .wrap()
                .w_full(),
        )
        .child(status)
        .child(field(
            "Client ID",
            "Google Cloud → Credentials → Desktop app",
            text_input(&config.client_id, theme::UI)
                .key("client-id")
                .label("Google client id")
                .placeholder("1234.apps.googleusercontent.com", p.faint)
                .color(p.text)
                .single_line()
                .align_y(Align::Center)
                .h(36.0)
                .px(10.0)
                .radius(radius::SM)
                .fill(p.bg)
                .border(1.0, p.border)
                .on_edit(|state: &mut State| &mut state.settings.client_id),
            p,
        ))
        .child(field(
            "Client secret",
            "Installed-app secret from the same client",
            text_input(&config.client_secret, theme::UI)
                .key("client-secret")
                .label("Google client secret")
                .placeholder("GOCSPX-…", p.faint)
                .color(p.text)
                .single_line()
                .align_y(Align::Center)
                .secure()
                .h(36.0)
                .px(10.0)
                .radius(radius::SM)
                .fill(p.bg)
                .border(1.0, p.border)
                .on_edit(|state: &mut State| &mut state.settings.client_secret),
            p,
        ))
        .child(
            row()
                .w_full()
                .gap(space::MD)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(field(
                            "API key",
                            "Your own quota; search fails without one",
                            text_input(&config.api_key, theme::UI)
                                .key("api-key")
                                .label("Google Books API key")
                                .placeholder("AIza…", p.faint)
                                .color(p.text)
                                .single_line()
                                .align_y(Align::Center)
                                .h(36.0)
                                .px(10.0)
                                .radius(radius::SM)
                                .fill(p.bg)
                                .border(1.0, p.border)
                                .on_edit(|state: &mut State| &mut state.settings.api_key),
                            p,
                        )),
                )
                .child(
                    col()
                        .w(170.0)
                        .child(field(
                            "Redirect port",
                            "Must match the OAuth client",
                            text_input(&config.port, theme::UI)
                                .key("oauth-port")
                                .label("OAuth redirect port")
                                .color(p.text)
                                .single_line()
                                .align_y(Align::Center)
                                .h(36.0)
                                .px(10.0)
                                .radius(radius::SM)
                                .fill(p.bg)
                                .border(1.0, p.border)
                                .on_edit(|state: &mut State| &mut state.settings.port),
                            p,
                        )),
                ),
        )
        .child(
            text(format!("Redirect URI: {}", config.config().redirect_uri()))
                .font(theme::UI_SMALL)
                .color(p.faint),
        )
        .child(el().h(2.0))
        .child(buttons)
}

fn dictionary_card(state: &State, p: &theme::Palette) -> El {
    let config = &state.settings;
    card("dictionary", "Dictionary", p)
        .child(
            text("Define looks up the first word of a selection. A Merriam-Webster key is optional; without one, the keyless dictionaryapi.dev answers. Merriam-Webster's free key allows 1,000 lookups a day for non-commercial use.")
                .font(theme::UI_SMALL)
                .color(p.muted)
                .max_lines(4)
                .wrap()
                .w_full(),
        )
        .child(field(
            "Merriam-Webster key",
            "Free at dictionaryapi.com",
            text_input(&config.merriam_key, theme::UI)
                .key("merriam-key")
                .label("Merriam-Webster API key")
                .placeholder("Optional", p.faint)
                .color(p.text)
                .single_line()
                .align_y(Align::Center)
                .h(36.0)
                .px(10.0)
                .radius(radius::SM)
                .fill(p.bg)
                .border(1.0, p.border)
                .on_edit(|state: &mut State| &mut state.settings.merriam_key),
            p,
        ))
        .child(
            row()
                .gap(space::SM)
                .center_y()
                .child(components::button(
                    "dictionary-save",
                    "Save key",
                    Kind::Outline,
                    p,
                    |state: &mut State| state.save_settings(),
                ))
                .child(
                    text("Collegiate Dictionary")
                        .font(theme::UI_SMALL)
                        .color(p.faint),
                ),
        )
}

fn library_card(state: &State, p: &theme::Palette) -> El {
    let root = state.root.clone();
    let synced = state
        .books()
        .iter()
        .filter(|book| book.file.is_some())
        .count();
    card("library", "Library", p)
        .child(setting_row(
            "Folder",
            "EPUBs, covers and progress live here",
            text(format!("{}", state.root.display()))
                .font(theme::UI_SMALL)
                .color(p.faint)
                .max_lines(1)
                .truncate(),
            p,
        ))
        .child(setting_row(
            "Offline files",
            "Downloaded and imported books",
            text(format!(
                "{synced} of {} available offline",
                state.books().len()
            ))
            .font(theme::UI_SMALL)
            .color(p.muted),
            p,
        ))
        .child(
            row()
                .gap(space::SM)
                .child(components::button_tx(
                    "open-folder",
                    "Open folder",
                    Kind::Outline,
                    p,
                    move |_: &mut State, tx: &mut Tx| {
                        let _ = tx.open_path(&root);
                    },
                ))
                .child(components::button(
                    "settings-url",
                    "From URL",
                    Kind::Outline,
                    p,
                    |state: &mut State| state.open_url_dialog(),
                ))
                .child(
                    text("Unencrypted EPUB only. No PDF, no DRM.")
                        .font(theme::UI_SMALL)
                        .color(p.faint),
                ),
        )
}

fn about_card(p: &theme::Palette) -> El {
    card("about", "About", p)
        .child(setting_row(
            "The Last Reader",
            "Local-first EPUB reader",
            text(format!("v{}", env!("CARGO_PKG_VERSION")))
                .font(theme::UI_SMALL)
                .color(p.faint),
            p,
        ))
        .child(setting_row(
            "Built with Rune",
            "Native GPU-rendered Rust UI",
            text("anomalyco/rune").font(theme::UI_SMALL).color(p.faint),
            p,
        ))
}

fn card(key: &'static str, title: &str, p: &theme::Palette) -> El {
    col()
        .key(key)
        .w_full()
        .max_w(760.0)
        .padding(24.0)
        .gap(16.0)
        .radius(radius::LG)
        .fill(p.card)
        .border(1.0, p.border)
        .child(
            col()
                .gap(3.0)
                .child(components::overline(&title.to_uppercase(), p.faint))
                .child(el().h(2.0)),
        )
}

fn setting_row(label: &str, help: &str, control: El, p: &theme::Palette) -> El {
    row()
        .w_full()
        .gap(20.0)
        .center_y()
        .child(
            col()
                .w(220.0)
                .gap(2.0)
                .child(text(label).font(theme::UI_MEDIUM).color(p.text))
                .child(
                    text(help)
                        .font(theme::UI_SMALL)
                        .color(p.faint)
                        .max_lines(2)
                        .wrap(),
                ),
        )
        .child(control)
}

fn field(label: &str, help: &str, input: El, p: &theme::Palette) -> El {
    col()
        .w_full()
        .gap(5.0)
        .child(text(label).font(theme::UI_SMALL).color(p.muted))
        .child(input)
        .child(text(help).font(theme::UI_SMALL).color(p.faint))
}
