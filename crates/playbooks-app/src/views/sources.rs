//! Connected shelves: app credentials, server folders and the remote file browser.

use rune::{Align, Cx, El, ScrollSpec, TextEdit, col, el, row, text, text_input};

use playbooks_core::remote::{Entry, Provider};

use crate::components::{self, Kind};
use crate::state::{Browse, Page, State};
use crate::theme::{self, Palette, radius, space};

pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    let p = theme::palette(cx.system_dark());
    match &state.remote.browse {
        Some(browse) => browse_page(browse, &p),
        None => sources_page(state, &p),
    }
}

fn sources_page(state: &State, p: &Palette) -> El {
    let header = row()
        .w_full()
        .h(72.0)
        .px(32.0)
        .gap(12.0)
        .center_y()
        .child(components::icon_button(
            "sources-back",
            components::I_LEFT,
            "Back to library",
            18.0,
            p,
            |state: &mut State| state.set_page(Page::Library),
        ))
        .child(
            col()
                .gap(2.0)
                .child(text("Sources").font(theme::DISPLAY).color(p.text))
                .child(
                    text(format!(
                        "{} of {} connected",
                        state.connected_sources(),
                        Provider::ALL.len()
                    ))
                    .font(theme::UI_SMALL)
                    .color(p.faint),
                ),
        )
        .child(el().grow(1.0))
        .child(components::button(
            "sources-save",
            "Save",
            Kind::Outline,
            p,
            |state: &mut State| state.save_remote_form(),
        ));

    let mut content = col()
        .w_full()
        .px(32.0)
        .pt(8.0)
        .pb(64.0)
        .items_center()
        .gap(16.0);
    content = content
        .child(
            col()
                .w_full()
                .max_w(760.0)
                .child(
                    text("Bring EPUBs in from a cloud folder or a server directory. Books copy into your library; reading stays local.")
                        .font(theme::UI)
                        .color(p.muted)
                        .max_lines(3)
                        .wrap()
                        .w_full(),
                ),
        )
        .child(cloud_card(
            state,
            Provider::Drive,
            p,
            "Google Cloud → Credentials → Desktop app. Enable the Drive API. Read-only scope.",
            vec![
                field(
                    "Client ID",
                    "The desktop client id",
                    input(
                        &state.remote_form.drive_id,
                        "drive-id",
                        "Google Drive client id",
                        "1234.apps.googleusercontent.com",
                        false,
                        p,
                    )
                    .on_edit(|state: &mut State| &mut state.remote_form.drive_id),
                    p,
                ),
                field(
                    "Client secret",
                    "The installed-app secret",
                    input(
                        &state.remote_form.drive_secret,
                        "drive-secret",
                        "Google Drive client secret",
                        "GOCSPX-…",
                        true,
                        p,
                    )
                    .on_edit(|state: &mut State| &mut state.remote_form.drive_secret),
                    p,
                ),
            ],
        ))
        .child(cloud_card(
            state,
            Provider::OneDrive,
            p,
            "Microsoft Entra → App registrations → Mobile and desktop. Public client flows on.",
            vec![field(
                "Application (client) ID",
                "The app registration id",
                input(
                    &state.remote_form.onedrive_id,
                    "onedrive-id",
                    "OneDrive application id",
                    "00000000-0000-0000-0000-000000000000",
                    false,
                    p,
                )
                .on_edit(|state: &mut State| &mut state.remote_form.onedrive_id),
                p,
            )],
        ))
        .child(cloud_card(
            state,
            Provider::Dropbox,
            p,
            "Dropbox App Console → Scoped access. Permissions: files.metadata.read, files.content.read.",
            vec![
                field(
                    "App key",
                    "The app's key",
                    input(
                        &state.remote_form.dropbox_key,
                        "dropbox-key",
                        "Dropbox app key",
                        "abc123…",
                        false,
                        p,
                    )
                    .on_edit(|state: &mut State| &mut state.remote_form.dropbox_key),
                    p,
                ),
                field(
                    "App secret",
                    "Optional for a PKCE public app",
                    input(
                        &state.remote_form.dropbox_secret,
                        "dropbox-secret",
                        "Dropbox app secret",
                        "Optional",
                        true,
                        p,
                    )
                    .on_edit(|state: &mut State| &mut state.remote_form.dropbox_secret),
                    p,
                ),
            ],
        ))
        .child(server_card(state, p))
        .child(redirect_card(state, p))
        .child(footnote(p));

    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .grow(1.0)
        .fill(p.bg)
        .child(header)
        .child(
            col()
                .key("sources-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(content),
        )
}

fn redirect_card(state: &State, p: &Palette) -> El {
    let config = state.remote_form.config();
    card("remote-oauth", "OAuth redirect", p)
        .child(
            text("One loopback port serves all three cloud connectors. Register this exact URI in every app registration.")
                .font(theme::UI_SMALL)
                .color(p.muted)
                .max_lines(3)
                .wrap()
                .w_full(),
        )
        .child(field(
            "Port",
            &format!("Redirect URI: {}", config.redirect_uri()),
            input(
                &state.remote_form.port,
                "remote-port",
                "OAuth redirect port",
                "8976",
                false,
                p,
            )
            .w(110.0)
            .on_edit(|state: &mut State| &mut state.remote_form.port),
            p,
        ))
}

fn cloud_card(state: &State, provider: Provider, p: &Palette, help: &str, fields: Vec<El>) -> El {
    let connected = state.source_connected(provider);
    let configured = state.remote_config().is_configured(provider);
    let signing = state.remote.signing_in == Some(provider);

    let status = row()
        .gap(8.0)
        .center_y()
        .child(status_dot(connected, p))
        .child(
            text(match (connected, configured) {
                (true, _) => "Connected. Browse the files your app can read.",
                (false, true) => "App saved. Connect to browse.",
                (false, false) => "Add the app credentials, then connect.",
            })
            .font(theme::UI_SMALL)
            .color(p.muted),
        );

    let mut card = card(provider.key(), provider.name(), p)
        .child(
            text(help)
                .font(theme::UI_SMALL)
                .color(p.faint)
                .max_lines(2)
                .wrap()
                .w_full(),
        )
        .child(status);
    for field in fields {
        card = card.child(field);
    }

    let mut actions = row().gap(space::SM).center_y();
    actions = match signing {
        true => actions.child(components::spinner("Finish in your browser", p)),
        false => actions.child(components::button(
            format!("{}-browse", provider.key()),
            match connected {
                true => "Browse",
                false => "Connect",
            },
            Kind::Primary,
            p,
            move |state: &mut State| state.connect_source(provider),
        )),
    };
    if connected {
        actions = actions.child(components::button(
            format!("{}-disconnect", provider.key()),
            "Disconnect",
            Kind::Quiet,
            p,
            move |state: &mut State| state.disconnect_source(provider),
        ));
    }

    card.child(
        text(format!(
            "Redirect URI: {}",
            state.remote_form.config().redirect_uri()
        ))
        .font(theme::UI_SMALL)
        .color(p.faint),
    )
    .child(actions)
}

fn server_card(state: &State, p: &Palette) -> El {
    let configured = state.remote_config().server.is_configured();

    let status = row()
        .gap(8.0)
        .center_y()
        .child(status_dot(configured, p))
        .child(
            text(match configured {
                true => "Folder saved. Browsing reads its EPUB links.",
                false => "Paste a directory URL to begin.",
            })
            .font(theme::UI_SMALL)
            .color(p.muted),
        );

    let mut actions = row().gap(space::SM).center_y().child(components::button(
        "server-browse",
        "Browse server",
        Kind::Primary,
        p,
        |state: &mut State| state.browse_source(Provider::Server),
    ));
    if configured {
        actions = actions.child(components::button(
            "server-forget",
            "Forget",
            Kind::Quiet,
            p,
            |state: &mut State| state.disconnect_source(Provider::Server),
        ));
    }

    card("server", "Server directory", p)
        .child(
            text("WebDAV folders and plain HTTP directory indexes both work. Basic credentials are optional.")
                .font(theme::UI_SMALL)
                .color(p.faint)
                .max_lines(2)
                .wrap()
                .w_full(),
        )
        .child(status)
        .child(field(
            "Folder URL",
            "An http(s) directory, with or without a trailing slash",
            input(
                &state.remote_form.server_url,
                "server-url",
                "Server folder URL",
                "https://files.example.com/books/",
                false,
                p,
            )
            .on_edit(|state: &mut State| &mut state.remote_form.server_url),
            p,
        ))
        .child(
            row()
                .w_full()
                .gap(space::MD)
                .child(field(
                    "User",
                    "Optional Basic user",
                    input(
                        &state.remote_form.server_user,
                        "server-user",
                        "Server user",
                        "reader",
                        false,
                        p,
                    )
                    .on_edit(|state: &mut State| &mut state.remote_form.server_user),
                    p,
                ))
                .child(field(
                    "Password",
                    "Stored owner-only with the library",
                    input(
                        &state.remote_form.server_password,
                        "server-password",
                        "Server password",
                        "Optional",
                        true,
                        p,
                    )
                    .on_edit(|state: &mut State| &mut state.remote_form.server_password),
                    p,
                )),
        )
        .child(actions)
}

fn footnote(p: &Palette) -> El {
    text("Connectors list folders and EPUB files only. Credentials stay in the owner-only library file; access tokens live in remote-tokens.json.")
        .font(theme::UI_SMALL)
        .color(p.faint)
        .max_lines(2)
        .wrap()
        .w_full()
        .max_w(760.0)
}

fn browse_page(browse: &Browse, p: &Palette) -> El {
    let folder = browse
        .folder()
        .map(|folder| folder.name.clone())
        .unwrap_or_default();

    let header = row()
        .w_full()
        .h(72.0)
        .px(32.0)
        .gap(12.0)
        .center_y()
        .child(components::icon_button(
            "browse-back",
            components::I_UP,
            "Back",
            18.0,
            p,
            |state: &mut State| state.browse_up(),
        ))
        .child(
            col()
                .gap(2.0)
                .child(
                    text(browse.provider.name())
                        .font(theme::DISPLAY)
                        .color(p.text),
                )
                .child(
                    text(folder)
                        .font(theme::UI_SMALL)
                        .color(p.faint)
                        .max_lines(1)
                        .truncate(),
                ),
        )
        .child(el().grow(1.0))
        .child(components::icon_button(
            "browse-close",
            components::I_CLOSE,
            "Close browser",
            16.0,
            p,
            |state: &mut State| state.close_browse(),
        ));

    let mut crumbs = row().gap(2.0).center_y();
    let start = browse.levels.len().saturating_sub(3);
    if start > 0 {
        crumbs = crumbs.child(text("…").font(theme::UI_SMALL).color(p.faint).px(4.0));
    }
    for (index, level) in browse.levels.iter().enumerate().skip(start) {
        if index > start {
            crumbs = crumbs.child(text("/").font(theme::UI_SMALL).color(p.faint));
        }
        let active = index + 1 == browse.levels.len();
        let name = level.name.clone();
        let label = name.clone();
        crumbs = crumbs.child(
            el().key(format!("crumb-{index}"))
                .h(30.0)
                .px(8.0)
                .radius(radius::SM)
                .center()
                .hover_fill(p.hover)
                .cursor(rune::Cursor::Pointer)
                .role("link")
                .label(label)
                .focusable(true)
                .child(
                    text(name)
                        .font(theme::UI_SMALL)
                        .color(match active {
                            true => p.text,
                            false => p.muted,
                        })
                        .max_w(180.0)
                        .truncate(),
                )
                .on_press(move |state: &mut State| state.browse_level(index)),
        );
    }

    let count = text(match browse.entries.len() {
        1 => "1 item".to_string(),
        count => format!("{count} items"),
    })
    .font(theme::UI_SMALL)
    .color(p.faint);

    let toolbar = row()
        .w_full()
        .px(32.0)
        .pb(12.0)
        .gap(12.0)
        .center_y()
        .child(crumbs)
        .child(el().grow(1.0))
        .child(count);

    let mut body = col().w_full().px(32.0).pb(56.0).gap(10.0);
    if browse.busy {
        body = body.child(
            row()
                .w_full()
                .pt(56.0)
                .justify_center()
                .child(components::spinner("Reading folder…", p)),
        );
    }
    if let Some(error) = &browse.error {
        body = body.child(error_banner(error, p));
    }
    if !browse.busy {
        body = match browse.entries.is_empty() && browse.error.is_none() {
            true => body.child(empty_folder(browse, p)),
            false => {
                let mut list = col().w_full().gap(2.0);
                for (index, entry) in browse.entries.iter().enumerate() {
                    list = list.child(entry_row(browse, entry, index, p));
                }
                body.child(list)
            }
        };
    }

    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .grow(1.0)
        .fill(p.bg)
        .child(header)
        .child(toolbar)
        .child(
            col()
                .key("browse-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(body),
        )
}

fn entry_row(browse: &Browse, entry: &Entry, index: usize, p: &Palette) -> El {
    let downloading = browse.downloading.as_deref() == Some(entry.name.as_str());
    let folder = entry.folder;
    let action = entry.clone();
    let meta = match folder {
        true => "Folder".to_string(),
        false => match entry.size {
            Some(_) => format!("EPUB · {}", entry.size_label()),
            None => "EPUB".to_string(),
        },
    };

    el().key(format!("remote-entry-{index}"))
        .w_full()
        .h(58.0)
        .px(16.0)
        .gap(12.0)
        .center_y()
        .radius(radius::MD)
        .hover_fill(p.hover)
        .cursor(rune::Cursor::Pointer)
        .role("button")
        .label(entry.name.clone())
        .focusable(true)
        .on_press(move |state: &mut State| state.browse_open(action.clone()))
        .child(
            el().size(34.0, 34.0)
                .radius(9.0)
                .center()
                .fill(match folder {
                    true => p.accent_soft,
                    false => p.bg,
                })
                .child(components::icon(
                    match folder {
                        true => components::I_FOLDER,
                        false => components::I_FILE,
                    },
                    17.0,
                    match folder {
                        true => p.accent,
                        false => p.muted,
                    },
                )),
        )
        .child(
            col()
                .grow(1.0)
                .gap(1.0)
                .child(
                    text(entry.name.clone())
                        .font(theme::UI_MEDIUM)
                        .color(p.text)
                        .max_lines(1)
                        .truncate(),
                )
                .child(text(meta).font(theme::UI_SMALL).color(p.faint)),
        )
        .child(match downloading {
            true => components::spinner("Adding…", p),
            false => components::icon(
                match folder {
                    true => components::I_RIGHT,
                    false => components::I_DOWNLOAD,
                },
                15.0,
                p.faint,
            ),
        })
}

fn error_banner(error: &str, p: &Palette) -> El {
    col()
        .w_full()
        .padding(16.0)
        .radius(radius::MD)
        .fill(p.card)
        .border(1.0, p.danger)
        .gap(8.0)
        .child(
            text(error.to_string())
                .font(theme::UI)
                .color(p.text)
                .max_lines(4)
                .wrap()
                .w_full(),
        )
        .child(components::button(
            "browse-retry",
            "Try again",
            Kind::Outline,
            p,
            |state: &mut State| state.retry_browse(),
        ))
}

fn empty_folder(browse: &Browse, p: &Palette) -> El {
    let mut empty = col()
        .w_full()
        .pt(56.0)
        .items_center()
        .gap(space::SM)
        .child(components::medallion(components::I_BOOK, p))
        .child(
            text("No EPUBs here.")
                .font(theme::serif(24.0))
                .color(p.text),
        )
        .child(
            text("This folder has no books or subfolders.")
                .font(theme::UI_SMALL)
                .color(p.muted),
        )
        .child(el().h(6.0));

    if browse.levels.len() > 1 {
        empty = empty.child(components::button(
            "browse-parent",
            "Go up",
            Kind::Outline,
            p,
            |state: &mut State| state.browse_up(),
        ));
    }
    empty
}

fn status_dot(connected: bool, p: &Palette) -> El {
    el().size(8.0, 8.0).radius(4.0).fill(match connected {
        true => rune::oklch(0.62, 0.14, 150.0),
        false => p.faint,
    })
}

fn card(key: impl Into<String>, title: &str, p: &Palette) -> El {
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

fn field(label: &str, help: &str, control: El, p: &Palette) -> El {
    col()
        .w_full()
        .gap(5.0)
        .child(text(label).font(theme::UI_SMALL).color(p.muted))
        .child(control)
        .child(text(help).font(theme::UI_SMALL).color(p.faint))
}

fn input(
    edit: &TextEdit,
    key: &str,
    label: &str,
    placeholder: &str,
    secure: bool,
    p: &Palette,
) -> El {
    let mut input = text_input(edit, theme::UI)
        .key(key)
        .label(label)
        .placeholder(placeholder, p.faint)
        .color(p.text)
        .single_line()
        .align_y(Align::Center)
        .h(36.0)
        .px(10.0)
        .radius(radius::SM)
        .fill(p.bg)
        .border(1.0, p.border);

    if secure {
        input = input.secure();
    }
    input
}
