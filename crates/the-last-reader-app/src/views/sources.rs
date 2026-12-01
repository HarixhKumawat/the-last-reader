//! Connected shelves: accounts, servers, catalogs, local folders and the file browser.

use rune::{
    Align, Cx, El, FileDialogOptions, ScrollSpec, TextEdit, col, el, row, text, text_input,
};

use the_last_reader_core::remote::{Entry, Provider, S3Addressing};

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
        .gap(12.0);
    content = content
        .child(
            col()
                .w_full()
                .max_w(760.0)
                .child(
                    text("Bring EPUBs in from a cloud account, a server, an object store or a folder on this computer. Books copy into your library; reading stays local.")
                        .font(theme::UI)
                        .color(p.muted)
                        .max_lines(3)
                        .wrap()
                        .w_full(),
                ),
        )
        .child(section("Cloud accounts", p));

    for provider in [
        Provider::Drive,
        Provider::OneDrive,
        Provider::Dropbox,
        Provider::Box,
        Provider::Pcloud,
        Provider::Yandex,
    ] {
        content = content.child(cloud_card(state, provider, p));
    }

    content = content
        .child(section("Servers and storage", p))
        .child(server_card(state, p))
        .child(s3_card(state, p))
        .child(section("Catalogs", p))
        .child(opds_card(state, p))
        .child(section("This computer", p))
        .child(folder_card(state, p))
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

fn section(title: &str, p: &Palette) -> El {
    row()
        .w_full()
        .max_w(760.0)
        .pt(14.0)
        .gap(12.0)
        .center_y()
        .child(components::overline(&title.to_uppercase(), p.faint))
        .child(el().grow(1.0).h(1.0).fill(p.border))
}

fn cloud_card(state: &State, provider: Provider, p: &Palette) -> El {
    let app = state.remote_form.oauth(provider);
    let config = state.remote_form.config();
    let connected = state.source_connected(provider);
    let configured = config.is_configured(provider);
    let signing = state.remote.signing_in == Some(provider);

    let mut fields = vec![field(
        id_label(provider),
        id_help(provider),
        input(
            &app.id,
            &format!("{}-id", provider.key()),
            &format!("{} client id", provider.name()),
            id_placeholder(provider),
            false,
            p,
        )
        .on_edit(move |state: &mut State| &mut state.remote_form.oauth_mut(provider).id),
        p,
    )];
    if provider != Provider::OneDrive {
        fields.push(field(
            "Client secret",
            secret_help(provider),
            input(
                &app.secret,
                &format!("{}-secret", provider.key()),
                &format!("{} client secret", provider.name()),
                secret_placeholder(provider),
                true,
                p,
            )
            .on_edit(move |state: &mut State| &mut state.remote_form.oauth_mut(provider).secret),
            p,
        ));
    }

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
            text(cloud_help(provider))
                .font(theme::UI_SMALL)
                .color(p.faint)
                .max_lines(3)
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

    card.child(actions)
}

fn server_card(state: &State, p: &Palette) -> El {
    let fields = &state.remote_form.server;
    let config = state.remote_form.server.config();
    let configured = config.is_configured();
    let connected = state.source_connected(Provider::Server);

    let status = row()
        .gap(8.0)
        .center_y()
        .child(status_dot(connected, p))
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
        |state: &mut State| state.connect_source(Provider::Server),
    ));
    if connected {
        actions = actions.child(components::button(
            "server-forget",
            "Forget",
            Kind::Quiet,
            p,
            |state: &mut State| state.disconnect_source(Provider::Server),
        ));
    }

    card("server", "WebDAV / HTTP", p)
        .child(
            text("WebDAV folders, plain HTTP indexes, Nextcloud, ownCloud and Koofr. Basic credentials are optional.")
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
                &fields.url,
                "server-url",
                "Server folder URL",
                "https://files.example.com/books/",
                false,
                p,
            )
            .on_edit(|state: &mut State| &mut state.remote_form.server.url),
            p,
        ))
        .child(
            row()
                .w_full()
                .gap(space::MD)
                .child(field_flex(
                    "User",
                    "Optional Basic user",
                    input(
                        &fields.user,
                        "server-user",
                        "Server user",
                        "reader",
                        false,
                        p,
                    )
                    .on_edit(|state: &mut State| &mut state.remote_form.server.user),
                    p,
                ))
                .child(field_flex(
                    "Password",
                    "Stored owner-only with the library",
                    input(
                        &fields.password,
                        "server-password",
                        "Server password",
                        "Optional",
                        true,
                        p,
                    )
                    .on_edit(|state: &mut State| &mut state.remote_form.server.password),
                    p,
                )),
        )
        .child(actions)
}

fn s3_card(state: &State, p: &Palette) -> El {
    let fields = &state.remote_form.s3;
    let configured = fields.config().is_configured();
    let connected = state.source_connected(Provider::S3);
    let status = row()
        .gap(8.0)
        .center_y()
        .child(status_dot(connected, p))
        .child(
            text(match configured {
                true => "Bucket saved. Listing reads the configured prefix.",
                false => "Fill in the endpoint, bucket and keys.",
            })
            .font(theme::UI_SMALL)
            .color(p.muted),
        );

    let addressing = row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .child(
            text("Addressing")
                .font(theme::UI_SMALL)
                .color(p.muted)
                .w(96.0),
        )
        .child(components::chip(
            "s3-addressing-auto",
            "Auto",
            fields.addressing == S3Addressing::Auto,
            p,
            |state: &mut State| state.remote_form.s3.addressing = S3Addressing::Auto,
        ))
        .child(components::chip(
            "s3-addressing-virtual",
            "Virtual-hosted",
            fields.addressing == S3Addressing::VirtualHosted,
            p,
            |state: &mut State| state.remote_form.s3.addressing = S3Addressing::VirtualHosted,
        ))
        .child(components::chip(
            "s3-addressing-path",
            "Path-style",
            fields.addressing == S3Addressing::Path,
            p,
            |state: &mut State| state.remote_form.s3.addressing = S3Addressing::Path,
        ));

    let mut actions = row().gap(space::SM).center_y().child(components::button(
        "s3-browse",
        "Browse bucket",
        Kind::Primary,
        p,
        |state: &mut State| state.connect_source(Provider::S3),
    ));
    if connected {
        actions = actions.child(components::button(
            "s3-forget",
            "Forget",
            Kind::Quiet,
            p,
            |state: &mut State| state.disconnect_source(Provider::S3),
        ));
    }

    card("s3", "S3 storage", p)
        .child(
            text("AWS S3, Cloudflare R2, Backblaze B2, Wasabi and MinIO. Auto uses virtual-hosted URLs for AWS and path-style elsewhere.")
                .font(theme::UI_SMALL)
                .color(p.faint)
                .max_lines(3)
                .wrap()
                .w_full(),
        )
        .child(status)
        .child(field(
            "Endpoint",
            "The service host, without the bucket",
            input(
                &fields.endpoint,
                "s3-endpoint",
                "S3 endpoint",
                "s3.us-west-2.amazonaws.com",
                false,
                p,
            )
            .on_edit(|state: &mut State| &mut state.remote_form.s3.endpoint),
            p,
        ))
        .child(
            row()
                .w_full()
                .gap(space::MD)
                .child(field_flex(
                    "Region",
                    "Use auto for R2",
                    input(
                        &fields.region,
                        "s3-region",
                        "S3 region",
                        "us-east-1",
                        false,
                        p,
                    )
                    .on_edit(|state: &mut State| &mut state.remote_form.s3.region),
                    p,
                ))
                .child(field_flex(
                    "Bucket",
                    "The bucket name",
                    input(
                        &fields.bucket,
                        "s3-bucket",
                        "S3 bucket",
                        "my-books",
                        false,
                        p,
                    )
                    .on_edit(|state: &mut State| &mut state.remote_form.s3.bucket),
                    p,
                )),
        )
        .child(field(
            "Prefix",
            "Optional folder inside the bucket",
            input(
                &fields.prefix,
                "s3-prefix",
                "S3 prefix",
                "books/",
                false,
                p,
            )
            .on_edit(|state: &mut State| &mut state.remote_form.s3.prefix),
            p,
        ))
        .child(
            row()
                .w_full()
                .gap(space::MD)
                .child(field_flex(
                    "Access key",
                    "Read-only credentials are enough",
                    input(
                        &fields.access_key,
                        "s3-access",
                        "S3 access key",
                        "AKIA…",
                        false,
                        p,
                    )
                    .on_edit(|state: &mut State| &mut state.remote_form.s3.access_key),
                    p,
                ))
                .child(field_flex(
                    "Secret key",
                    "Stored owner-only with the library",
                    input(
                        &fields.secret_key,
                        "s3-secret",
                        "S3 secret key",
                        "Secret",
                        true,
                        p,
                    )
                    .on_edit(|state: &mut State| &mut state.remote_form.s3.secret_key),
                    p,
                )),
        )
        .child(field(
            "Session token",
            "Optional, for temporary AWS credentials",
            input(
                &fields.session_token,
                "s3-session",
                "S3 session token",
                "Optional",
                true,
                p,
            )
            .on_edit(|state: &mut State| &mut state.remote_form.s3.session_token),
            p,
        ))
        .child(addressing)
        .child(actions)
}

fn opds_card(state: &State, p: &Palette) -> El {
    let fields = &state.remote_form.opds;
    let configured = fields.config().is_configured();
    let connected = state.source_connected(Provider::Opds);
    let status = row()
        .gap(8.0)
        .center_y()
        .child(status_dot(connected, p))
        .child(
            text(match configured {
                true => "Catalog saved. Browsing reads its Atom feed.",
                false => "Paste a Calibre-Web or OPDS feed URL.",
            })
            .font(theme::UI_SMALL)
            .color(p.muted),
        );

    let mut actions = row().gap(space::SM).center_y().child(components::button(
        "opds-browse",
        "Browse catalog",
        Kind::Primary,
        p,
        |state: &mut State| state.connect_source(Provider::Opds),
    ));
    if connected {
        actions = actions.child(components::button(
            "opds-forget",
            "Forget",
            Kind::Quiet,
            p,
            |state: &mut State| state.disconnect_source(Provider::Opds),
        ));
    }

    card("opds", "OPDS catalog", p)
        .child(
            text("Calibre-Web, Calibre's content server, Standard Ebooks and other OPDS 1.2 Atom catalogs. EPUB links only.")
                .font(theme::UI_SMALL)
                .color(p.faint)
                .max_lines(2)
                .wrap()
                .w_full(),
        )
        .child(status)
        .child(field(
            "Catalog URL",
            "The OPDS feed, not the web page",
            input(
                &fields.url,
                "opds-url",
                "OPDS catalog URL",
                "https://books.example.com/opds",
                false,
                p,
            )
            .on_edit(|state: &mut State| &mut state.remote_form.opds.url),
            p,
        ))
        .child(
            row()
                .w_full()
                .gap(space::MD)
                .child(field_flex(
                    "User",
                    "Optional Basic user",
                    input(
                        &fields.user,
                        "opds-user",
                        "Catalog user",
                        "reader",
                        false,
                        p,
                    )
                    .on_edit(|state: &mut State| &mut state.remote_form.opds.user),
                    p,
                ))
                .child(field_flex(
                    "Password",
                    "Stored owner-only with the library",
                    input(
                        &fields.password,
                        "opds-password",
                        "Catalog password",
                        "Optional",
                        true,
                        p,
                    )
                    .on_edit(|state: &mut State| &mut state.remote_form.opds.password),
                    p,
                )),
        )
        .child(actions)
}

fn folder_card(state: &State, p: &Palette) -> El {
    let configured = !state.remote_form.folder_path.text.trim().is_empty();
    let connected = state.source_connected(Provider::Folder);
    let status = row()
        .gap(8.0)
        .center_y()
        .child(status_dot(connected, p))
        .child(
            text(match configured {
                true => "Folder saved. Browsing lists its EPUBs.",
                false => "Choose a folder to begin.",
            })
            .font(theme::UI_SMALL)
            .color(p.muted),
        );

    let mut actions = row().gap(space::SM).center_y().child(components::button_tx(
        "folder-browse",
        "Browse folder",
        Kind::Primary,
        p,
        |state: &mut State, _tx| state.connect_source(Provider::Folder),
    ));
    actions = actions.child(components::button_tx(
        "folder-pick",
        "Choose folder",
        Kind::Outline,
        p,
        |_, tx| {
            tx.open_folder(
                FileDialogOptions {
                    title: "Choose a book folder".into(),
                    directory: None,
                    file_name: None,
                    filters: Vec::new(),
                },
                |state: &mut State, result, _| {
                    let Ok(Some(path)) = result else {
                        return;
                    };
                    state.remote_form.folder_path = TextEdit::new(path.display().to_string());
                    state.connect_source(Provider::Folder);
                },
            );
        },
    ));
    if connected {
        actions = actions.child(components::button(
            "folder-forget",
            "Forget",
            Kind::Quiet,
            p,
            |state: &mut State| state.disconnect_source(Provider::Folder),
        ));
    }

    card("folder", "Local folder", p)
        .child(
            text("Any folder on this computer, including iCloud Drive, an external disk or a mounted NAS share. Unzipped EPUB folders appear as books.")
                .font(theme::UI_SMALL)
                .color(p.faint)
                .max_lines(2)
                .wrap()
                .w_full(),
        )
        .child(status)
        .child(field(
            "Folder path",
            "Absolute path, or start with ~",
            input(
                &state.remote_form.folder_path,
                "folder-path",
                "Local folder path",
                "~/Documents/Books",
                false,
                p,
            )
            .on_edit(|state: &mut State| &mut state.remote_form.folder_path),
            p,
        ))
        .child(actions)
}

fn redirect_card(state: &State, p: &Palette) -> El {
    let config = state.remote_form.config();
    card("remote-oauth", "OAuth redirect", p)
        .child(
            text("One loopback port serves every OAuth account. Register this exact URI in each app registration.")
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

fn footnote(p: &Palette) -> El {
    text("Every source is read-only. Credentials stay in the owner-only library file; access tokens live in remote-tokens.json. Only EPUB files are listed.")
        .font(theme::UI_SMALL)
        .color(p.faint)
        .max_lines(3)
        .wrap()
        .w_full()
        .max_w(760.0)
}

fn cloud_help(provider: Provider) -> &'static str {
    match provider {
        Provider::Drive => {
            "Google Cloud → Credentials → Desktop app. Enable the Drive API. Read-only scope."
        }
        Provider::OneDrive => {
            "Microsoft Entra → App registrations → Mobile and desktop. Public client flows on."
        }
        Provider::Dropbox => {
            "Dropbox App Console → Scoped access. Permissions: files.metadata.read, files.content.read."
        }
        Provider::Box => {
            "Box Developer Console → Custom App → OAuth 2.0. Enable read access to files and folders."
        }
        Provider::Pcloud => {
            "pCloud app → OAuth 2.0. The redirect reports your US or EU API host automatically."
        }
        Provider::Yandex => {
            "Yandex OAuth app with the cloud_api:disk.read scope. Read-only access to Disk."
        }
        _ => "",
    }
}

fn id_label(provider: Provider) -> &'static str {
    match provider {
        Provider::Dropbox => "App key",
        Provider::OneDrive => "Application (client) ID",
        _ => "Client ID",
    }
}

fn id_help(provider: Provider) -> &'static str {
    match provider {
        Provider::Drive => "The desktop client id",
        Provider::OneDrive => "The app registration id",
        Provider::Dropbox => "The app's key",
        Provider::Box => "The app's client id",
        Provider::Pcloud => "The app's client id",
        Provider::Yandex => "The app's client id",
        _ => "",
    }
}

fn id_placeholder(provider: Provider) -> &'static str {
    match provider {
        Provider::Drive => "1234.apps.googleusercontent.com",
        Provider::OneDrive => "00000000-0000-0000-0000-000000000000",
        Provider::Dropbox => "abc123…",
        Provider::Box => "box-client-id",
        Provider::Pcloud => "pcloud-client-id",
        Provider::Yandex => "yandex-client-id",
        _ => "",
    }
}

fn secret_help(provider: Provider) -> &'static str {
    match provider {
        Provider::Dropbox => "Optional for a PKCE public app",
        Provider::Drive => "The installed-app secret",
        _ => "Stored owner-only with the library",
    }
}

fn secret_placeholder(provider: Provider) -> &'static str {
    match provider {
        Provider::Drive => "GOCSPX-…",
        Provider::Dropbox => "Optional",
        Provider::Box => "box-client-secret",
        Provider::Pcloud => "pcloud-client-secret",
        Provider::Yandex => "yandex-client-secret",
        _ => "Secret",
    }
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

/// A field inside a two-column row. It grows instead of claiming the full row width.
fn field_flex(label: &str, help: &str, control: El, p: &Palette) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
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
