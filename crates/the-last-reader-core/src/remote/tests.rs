//! Connector parsing and request-shape tests. No network is touched.

use std::collections::VecDeque;
use std::sync::Mutex;

use url::Url;

use super::oauth::{self, Login};
use super::*;
use crate::auth::{Callback, Tokens};
use crate::error::{Error, Result};
use crate::model::now_secs;

struct Fake {
    responses: Mutex<VecDeque<Response>>,
    calls: Mutex<Vec<Request>>,
}

impl Fake {
    fn new(responses: Vec<Response>) -> Self {
        Self {
            responses: Mutex::new(responses.into()),
            calls: Mutex::new(Vec::new()),
        }
    }

    fn reply(body: &str) -> Self {
        Self::new(vec![Response {
            status: 200,
            body: body.as_bytes().to_vec(),
        }])
    }

    fn take_calls(&self) -> Vec<Request> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }
}

impl Wire for Fake {
    fn send(&self, request: &Request) -> Result<Response> {
        self.calls.lock().unwrap().push(request.clone());
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| Error::Network("no queued response".into()))
    }
}

fn response(status: u16, body: &str) -> Response {
    Response {
        status,
        body: body.as_bytes().to_vec(),
    }
}

fn header<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn config() -> RemoteConfig {
    RemoteConfig {
        port: 8976,
        drive: OAuthApp {
            client_id: "drive-id".into(),
            client_secret: "drive-secret".into(),
        },
        onedrive: OAuthApp {
            client_id: "ms-id".into(),
            client_secret: String::new(),
        },
        dropbox: OAuthApp {
            client_id: "db-key".into(),
            client_secret: String::new(),
        },
        server: ServerConfig::default(),
        ..RemoteConfig::default()
    }
}

fn token(access: &str) -> Tokens {
    Tokens {
        access_token: access.into(),
        expires_at: now_secs() + 3_600,
        ..Tokens::default()
    }
}

fn folder(id: &str) -> Folder {
    Folder {
        id: id.into(),
        name: "Folder".into(),
    }
}

const DRIVE_PAGE: &str = r#"{
  "nextPageToken": "page-2",
  "files": [
    {"id":"f1","name":"Novels","mimeType":"application/vnd.google-apps.folder"},
    {"id":"b1","name":"Book.epub","mimeType":"application/epub+zip","size":"2048","modifiedTime":"2026-01-02T03:04:05Z"},
    {"id":"b2","name":"Other.EPUB","mimeType":"application/octet-stream"},
    {"id":"b3","name":"Notes.pdf","mimeType":"application/pdf"}
  ]
}"#;

#[test]
fn drive_lists_folders_and_epubs_and_follows_pages() {
    let fake = Fake::new(vec![
        response(200, DRIVE_PAGE),
        response(
            200,
            r#"{"files":[{"id":"b3","name":"Third.epub","mimeType":"application/epub+zip"}]}"#,
        ),
    ]);
    let listing = list(
        &fake,
        Provider::Drive,
        Some(&token("tok")),
        &config(),
        &folder("root"),
    )
    .unwrap();

    assert_eq!(
        listing
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        ["Novels", "Book.epub", "Other.EPUB", "Third.epub"]
    );
    assert!(listing.entries[0].folder);
    assert_eq!(listing.entries[1].size, Some(2048));

    let calls = fake.take_calls();
    assert_eq!(calls.len(), 2);
    let query = Url::parse(&calls[0].url).unwrap();
    assert_eq!(query.host_str(), Some("www.googleapis.com"));
    assert!(calls[0].url.contains("pageSize=1000"));
    assert!(calls[0].url.contains("trashed"));
    assert_eq!(header(&calls[0], "Authorization"), Some("Bearer tok"));
    assert!(calls[1].url.contains("pageToken=page-2"));
}

#[test]
fn drive_download_uses_alt_media() {
    let fake = Fake::new(vec![Response {
        status: 200,
        body: b"PK-book".to_vec(),
    }]);
    let bytes = download(
        &fake,
        Provider::Drive,
        Some(&token("tok")),
        &config(),
        &Entry {
            id: "b1".into(),
            name: "Book.epub".into(),
            folder: false,
            size: None,
            modified: None,
            link: None,
        },
    )
    .unwrap();

    assert_eq!(bytes, b"PK-book");
    let calls = fake.take_calls();
    assert!(
        calls[0].url.ends_with("/files/b1?alt=media"),
        "{}",
        calls[0].url
    );
    assert_eq!(header(&calls[0], "Authorization"), Some("Bearer tok"));
}

const ONEDRIVE_PAGE: &str = r#"{
  "@odata.nextLink": "https://graph.microsoft.com/v1.0/me/drive/root/children?page=2",
  "value": [
    {"id":"f1","name":"Shelf","folder":{"childCount":2}},
    {"id":"b1","name":"Novel.epub","size":4096,"file":{"mimeType":"application/epub+zip"},"lastModifiedDateTime":"2026-02-03T04:05:06Z","@microsoft.graph.downloadUrl":"https://download.example/novel"},
    {"id":"b2","name":"Paper.pdf","file":{"mimeType":"application/pdf"}}
  ]
}"#;

#[test]
fn onedrive_lists_children_and_follows_next_link() {
    let fake = Fake::new(vec![
        response(200, ONEDRIVE_PAGE),
        response(
            200,
            r#"{"value":[{"id":"b2","name":"Second.epub","file":{"mimeType":"application/epub+zip"}}]}"#,
        ),
    ]);
    let listing = list(
        &fake,
        Provider::OneDrive,
        Some(&token("tok")),
        &config(),
        &folder("root"),
    )
    .unwrap();

    assert_eq!(listing.entries.len(), 3);
    assert!(listing.entries[0].folder);
    assert_eq!(
        listing.entries[1].link.as_deref(),
        Some("https://download.example/novel")
    );
    assert_eq!(
        listing.entries[1].modified.as_deref(),
        Some("2026-02-03T04:05:06Z")
    );

    let calls = fake.take_calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].url.contains("/root/children"));
    assert!(calls[0].url.contains("%24select") || calls[0].url.contains("$select"));
    assert_eq!(header(&calls[0], "Authorization"), Some("Bearer tok"));
    assert_eq!(
        calls[1].url,
        "https://graph.microsoft.com/v1.0/me/drive/root/children?page=2"
    );
}

#[test]
fn onedrive_download_prefers_the_signed_link() {
    let fake = Fake::new(vec![Response {
        status: 200,
        body: b"PK".to_vec(),
    }]);
    download(
        &fake,
        Provider::OneDrive,
        Some(&token("tok")),
        &config(),
        &Entry {
            id: "b1".into(),
            name: "Novel.epub".into(),
            folder: false,
            size: None,
            modified: None,
            link: Some("https://download.example/novel".into()),
        },
    )
    .unwrap();

    let calls = fake.take_calls();
    assert_eq!(calls[0].url, "https://download.example/novel");
    assert_eq!(header(&calls[0], "Authorization"), None);
}

#[test]
fn onedrive_download_falls_back_to_graph_content() {
    let fake = Fake::new(vec![Response {
        status: 200,
        body: b"PK".to_vec(),
    }]);
    download(
        &fake,
        Provider::OneDrive,
        Some(&token("tok")),
        &config(),
        &Entry {
            id: "b1".into(),
            name: "Novel.epub".into(),
            folder: false,
            size: None,
            modified: None,
            link: None,
        },
    )
    .unwrap();

    let calls = fake.take_calls();
    assert!(calls[0].url.ends_with("/items/b1/content"));
    assert_eq!(header(&calls[0], "Authorization"), Some("Bearer tok"));
}

#[test]
fn dropbox_lists_and_continues_with_a_cursor() {
    let fake = Fake::new(vec![
        response(
            200,
            r#"{"entries":[
                {".tag":"folder","name":"Books","path_lower":"/books"},
                {".tag":"file","name":"One.epub","path_lower":"/one.epub","size":1234},
                {".tag":"file","name":"Skip.txt","path_lower":"/skip.txt"}
            ],"cursor":"cursor-1","has_more":true}"#,
        ),
        response(
            200,
            r#"{"entries":[{".tag":"file","name":"Two.epub","path_lower":"/two.epub"}],"cursor":"cursor-2","has_more":false}"#,
        ),
    ]);
    let listing = list(
        &fake,
        Provider::Dropbox,
        Some(&token("tok")),
        &config(),
        &folder(""),
    )
    .unwrap();

    assert_eq!(listing.entries.len(), 3);
    assert_eq!(listing.entries[0].id, "/books");
    assert_eq!(listing.entries[1].id, "/one.epub");

    let calls = fake.take_calls();
    assert_eq!(calls.len(), 2);
    let first: serde_json::Value = serde_json::from_slice(&calls[0].body).unwrap();
    assert_eq!(first["path"], "");
    assert_eq!(first["limit"], 500);
    let second: serde_json::Value = serde_json::from_slice(&calls[1].body).unwrap();
    assert_eq!(second["cursor"], "cursor-1");
    assert_eq!(header(&calls[0], "Authorization"), Some("Bearer tok"));
}

#[test]
fn dropbox_download_sends_the_path_argument() {
    let fake = Fake::new(vec![Response {
        status: 200,
        body: b"PK".to_vec(),
    }]);
    download(
        &fake,
        Provider::Dropbox,
        Some(&token("tok")),
        &config(),
        &Entry {
            id: "/Books/One.epub".into(),
            name: "One.epub".into(),
            folder: false,
            size: None,
            modified: None,
            link: None,
        },
    )
    .unwrap();

    let calls = fake.take_calls();
    assert_eq!(calls[0].method, Method::Post);
    let arg: serde_json::Value =
        serde_json::from_str(header(&calls[0], "Dropbox-API-Arg").unwrap()).unwrap();
    assert_eq!(arg["path"], "/Books/One.epub");
    assert!(calls[0].body.is_empty());
}

const DAV: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<D:multistatus xmlns:D="DAV:">
  <D:response>
    <D:href>/books/</D:href>
    <D:propstat><D:prop>
      <D:displayname>books</D:displayname>
      <D:resourcetype><D:collection/></D:resourcetype>
    </D:prop></D:propstat>
  </D:response>
  <D:response>
    <D:href>/books/novels/</D:href>
    <D:propstat><D:prop>
      <D:displayname>novels</D:displayname>
      <D:resourcetype><D:collection/></D:resourcetype>
    </D:prop></D:propstat>
  </D:response>
  <D:response>
    <D:href>/books/novels/One.epub</D:href>
    <D:propstat><D:prop>
      <D:displayname>One.epub</D:displayname>
      <D:getcontentlength>2048</D:getcontentlength>
      <D:getlastmodified>Wed, 01 Jan 2026 10:00:00 GMT</D:getlastmodified>
      <D:resourcetype/>
    </D:prop></D:propstat>
  </D:response>
  <D:response>
    <D:href>/books/a-book.epub</D:href>
    <D:propstat><D:prop>
      <D:displayname>A Book</D:displayname>
      <D:resourcetype/>
    </D:prop></D:propstat>
  </D:response>
  <D:response>
    <D:href>/books/notes.pdf</D:href>
    <D:propstat><D:prop><D:displayname>notes.pdf</D:displayname></D:prop></D:propstat>
  </D:response>
  <D:response>
    <D:href>https://elsewhere.example/books/stolen.epub</D:href>
    <D:propstat><D:prop><D:displayname>stolen.epub</D:displayname></D:prop></D:propstat>
  </D:response>
</D:multistatus>"#;

#[test]
fn server_reads_webdav_and_skips_self_and_foreign_hosts() {
    let fake = Fake::new(vec![response(207, DAV)]);
    let cfg = ServerConfig {
        url: "https://files.example/books".into(),
        username: String::new(),
        password: String::new(),
    };
    let listing = list(
        &fake,
        Provider::Server,
        None,
        &config_with_server(cfg),
        &folder("https://files.example/books/"),
    )
    .unwrap();

    assert_eq!(listing.entries.len(), 3);
    assert_eq!(listing.entries[0].name, "novels");
    assert!(listing.entries[0].folder);
    assert!(listing.entries[0].id.ends_with("/books/novels/"));
    assert_eq!(listing.entries[1].name, "A Book");
    assert!(listing.entries[1].is_epub(), "non-folder rows are EPUBs");
    assert_eq!(listing.entries[2].name, "One.epub");
    assert_eq!(listing.entries[2].size, Some(2048));

    let calls = fake.take_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, Method::Propfind);
    assert_eq!(header(&calls[0], "Depth"), Some("1"));
}

const INDEX: &str = r#"<html><body><h1>Index of /books</h1><pre>
<a href="../">../</a>
<a href="?C=N;O=D">Name</a>
<a href="novels/">novels/</a>
<a href="One.epub">One.epub</a>
<a href="/books/Two.EPUB">Two.EPUB</a>
<a href="https://elsewhere.example/books/Stolen.epub">Stolen.epub</a>
<a href="notes.pdf">notes.pdf</a>
</pre></body></html>"#;

#[test]
fn server_falls_back_to_an_html_directory_index() {
    let fake = Fake::new(vec![response(405, ""), response(200, INDEX)]);
    let cfg = ServerConfig {
        url: "https://files.example/books/".into(),
        username: String::new(),
        password: String::new(),
    };
    let listing = list(
        &fake,
        Provider::Server,
        None,
        &config_with_server(cfg),
        &folder("https://files.example/books/"),
    )
    .unwrap();

    assert_eq!(
        listing
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        ["novels", "One.epub", "Two.EPUB"]
    );

    let calls = fake.take_calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].method, Method::Propfind);
    assert_eq!(calls[1].method, Method::Get);
}

#[test]
fn server_download_carries_basic_auth() {
    use base64::Engine;

    let fake = Fake::new(vec![Response {
        status: 200,
        body: b"PK".to_vec(),
    }]);
    let cfg = ServerConfig {
        url: "https://files.example/books/".into(),
        username: "reader".into(),
        password: "paper".into(),
    };
    download(
        &fake,
        Provider::Server,
        None,
        &config_with_server(cfg.clone()),
        &Entry {
            id: "https://files.example/books/One.epub".into(),
            name: "One.epub".into(),
            folder: false,
            size: None,
            modified: None,
            link: Some("https://files.example/books/One.epub".into()),
        },
    )
    .unwrap();

    let expected = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode("reader:paper")
    );
    let calls = fake.take_calls();
    assert_eq!(header(&calls[0], "Authorization"), Some(expected.as_str()));
}

#[test]
fn server_refuses_a_download_outside_its_origin() {
    let fake = Fake::new(vec![Response {
        status: 200,
        body: b"PK".to_vec(),
    }]);
    let cfg = ServerConfig {
        url: "https://files.example/books/".into(),
        username: "reader".into(),
        password: "paper".into(),
    };
    let error = download(
        &fake,
        Provider::Server,
        None,
        &config_with_server(cfg),
        &Entry {
            id: "https://evil.example/books/One.epub".into(),
            name: "One.epub".into(),
            folder: false,
            size: None,
            modified: None,
            link: None,
        },
    )
    .unwrap_err();

    assert!(error.to_string().contains("outside"), "{error}");
    assert!(fake.take_calls().is_empty());
}

fn config_with_server(server: ServerConfig) -> RemoteConfig {
    RemoteConfig { server, ..config() }
}

fn config_with_folder(folder: FolderConfig) -> RemoteConfig {
    RemoteConfig { folder, ..config() }
}

fn config_with_opds(opds: ServerConfig) -> RemoteConfig {
    RemoteConfig { opds, ..config() }
}

#[test]
fn folder_roots_match_each_provider() {
    let cfg = config_with_server(ServerConfig {
        url: "https://files.example/books".into(),
        ..ServerConfig::default()
    });

    assert_eq!(Folder::root(Provider::Drive, &cfg).unwrap().id, "root");
    assert_eq!(Folder::root(Provider::Dropbox, &cfg).unwrap().id, "");
    assert_eq!(
        Folder::root(Provider::Server, &cfg).unwrap().id,
        "https://files.example/books/"
    );

    let encoded = config_with_server(ServerConfig {
        url: "https://files.example/My%20Books".into(),
        ..ServerConfig::default()
    });
    assert_eq!(
        Folder::root(Provider::Server, &encoded).unwrap().id,
        "https://files.example/My%20Books/"
    );
}

#[test]
fn configuration_requires_the_secret_only_for_google() {
    let mut cfg = RemoteConfig::default();
    assert!(!cfg.is_configured(Provider::Drive));

    cfg.drive.client_id = "id".into();
    assert!(!cfg.is_configured(Provider::Drive));
    cfg.drive.client_secret = "secret".into();
    assert!(cfg.is_configured(Provider::Drive));

    cfg.onedrive.client_id = "ms".into();
    assert!(cfg.is_configured(Provider::OneDrive));

    cfg.dropbox.client_id = "key".into();
    assert!(cfg.is_configured(Provider::Dropbox));

    cfg.server.url = "not a url".into();
    assert!(!cfg.is_configured(Provider::Server));
    cfg.server.url = "https://user:secret@files.example/books".into();
    assert!(!cfg.is_configured(Provider::Server));
    cfg.server.url = "https://files.example/books".into();
    assert!(cfg.is_configured(Provider::Server));
}

#[test]
fn missing_cloud_token_is_a_friendly_error() {
    let error = list(
        &Fake::new(Vec::new()),
        Provider::Drive,
        None,
        &config(),
        &folder("root"),
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("connect Google Drive"),
        "{error}"
    );
}

fn login_url(provider: Provider, app: &OAuthApp) -> Url {
    let login = Login::new(provider, app, 8976).unwrap();
    Url::parse(&login.url).unwrap()
}

#[test]
fn oauth_authorize_urls_carry_scope_and_pkce() {
    let cfg = config();
    let drive = login_url(Provider::Drive, &cfg.drive);
    let params: std::collections::HashMap<_, _> = drive.query_pairs().collect();
    assert_eq!(params["scope"], oauth::GOOGLE_SCOPE);
    assert_eq!(params["access_type"], "offline");
    assert_eq!(
        params["redirect_uri"],
        "http://127.0.0.1:8976/oauth2callback"
    );
    assert_eq!(params["code_challenge_method"], "S256");

    let one = login_url(Provider::OneDrive, &cfg.onedrive);
    let params: std::collections::HashMap<_, _> = one.query_pairs().collect();
    assert_eq!(params["scope"], oauth::MICROSOFT_SCOPE);
    assert_eq!(params["response_mode"], "query");

    let dropbox = login_url(Provider::Dropbox, &cfg.dropbox);
    let params: std::collections::HashMap<_, _> = dropbox.query_pairs().collect();
    assert_eq!(params["scope"], oauth::DROPBOX_SCOPE);
    assert_eq!(params["token_access_type"], "offline");
}

#[test]
fn oauth_rejects_an_unconfigured_app() {
    let error = Login::new(Provider::Drive, &OAuthApp::default(), 8976).unwrap_err();
    assert!(error.to_string().contains("not set"), "{error}");
    assert!(Login::new(Provider::Server, &OAuthApp::default(), 8976).is_err());
}

fn exchange_reply(provider: Provider, app: OAuthApp, response: &str) -> (Fake, Tokens) {
    let fake = Fake::reply(response);
    let login = Login::new(provider, &app, 8976).unwrap();
    let callback = Callback {
        code: "code-1".into(),
        params: std::collections::BTreeMap::new(),
    };
    let tokens = oauth::exchange(&fake, provider, &app, &login, &callback).unwrap();
    (fake, tokens)
}

#[test]
fn oauth_exchange_sends_provider_specific_forms() {
    let reply = r#"{"access_token":"a","refresh_token":"r","expires_in":3600,"scope":"s"}"#;
    let (fake, tokens) = exchange_reply(Provider::Drive, config().drive, reply);
    assert_eq!(tokens.access_token, "a");
    assert_eq!(tokens.refresh_token.as_deref(), Some("r"));

    let calls = fake.take_calls();
    let form: std::collections::HashMap<_, _> =
        url::form_urlencoded::parse(&calls[0].body).collect();
    assert_eq!(form["grant_type"], "authorization_code");
    assert_eq!(form["code"], "code-1");
    assert_eq!(form["client_secret"], "drive-secret");
    assert_eq!(
        header(&calls[0], "Content-Type"),
        Some("application/x-www-form-urlencoded")
    );

    let (fake, _) = exchange_reply(Provider::Dropbox, config().dropbox, reply);
    let calls = fake.take_calls();
    let form: std::collections::HashMap<_, _> =
        url::form_urlencoded::parse(&calls[0].body).collect();
    assert!(!form.contains_key("client_secret"));

    let (fake, _) = exchange_reply(Provider::OneDrive, config().onedrive, reply);
    let calls = fake.take_calls();
    let form: std::collections::HashMap<_, _> =
        url::form_urlencoded::parse(&calls[0].body).collect();
    assert_eq!(form["scope"], oauth::MICROSOFT_SCOPE);
}

#[test]
fn oauth_refresh_keeps_the_old_refresh_token() {
    let fake = Fake::reply(r#"{"access_token":"fresh","expires_in":1800}"#);
    let old = Tokens {
        access_token: "old".into(),
        refresh_token: Some("keep".into()),
        expires_at: 0,
        scope: String::new(),
        api_host: None,
    };
    let tokens = oauth::refresh(&fake, Provider::OneDrive, &config().onedrive, &old).unwrap();

    assert_eq!(tokens.access_token, "fresh");
    assert_eq!(tokens.refresh_token.as_deref(), Some("keep"));
    let calls = fake.take_calls();
    let form: std::collections::HashMap<_, _> =
        url::form_urlencoded::parse(&calls[0].body).collect();
    assert_eq!(form["refresh_token"], "keep");
    assert_eq!(form["scope"], oauth::MICROSOFT_SCOPE);
}

#[test]
fn fresh_refreshes_only_when_expired() {
    let valid = Tokens {
        access_token: "valid".into(),
        refresh_token: Some("refresh".into()),
        expires_at: now_secs() + 600,
        scope: String::new(),
        api_host: None,
    };
    let fake = Fake::new(Vec::new());
    assert_eq!(
        fresh(&fake, Provider::Drive, &config(), valid.clone()).unwrap(),
        valid
    );
    assert!(fake.take_calls().is_empty());

    let expired = Tokens {
        expires_at: 0,
        ..valid
    };
    let fake = Fake::reply(r#"{"access_token":"new","expires_in":3600}"#);
    let tokens = fresh(&fake, Provider::Drive, &config(), expired).unwrap();
    assert_eq!(tokens.access_token, "new");
}

#[test]
fn token_vault_round_trips_is_owner_only_and_clears_one_provider() {
    let dir = tempfile::tempdir().unwrap();
    let vault = TokenVault::new(dir.path());
    let drive = Tokens {
        access_token: "d".into(),
        refresh_token: Some("dr".into()),
        expires_at: 1,
        scope: String::new(),
        api_host: None,
    };
    let dropbox = Tokens {
        access_token: "x".into(),
        refresh_token: None,
        expires_at: 2,
        scope: String::new(),
        api_host: None,
    };

    vault.save(Provider::Drive, &drive).unwrap();
    vault.save(Provider::Dropbox, &dropbox).unwrap();
    let loaded = vault.load();
    assert_eq!(loaded.len(), 2);
    assert_eq!(loaded[&Provider::Drive], drive);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.path().join(REMOTE_TOKENS_FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    vault.clear(Provider::Drive).unwrap();
    assert!(!vault.load().contains_key(&Provider::Drive));
    assert!(vault.load().contains_key(&Provider::Dropbox));
    vault.clear(Provider::Dropbox).unwrap();
    assert!(!dir.path().join(REMOTE_TOKENS_FILE).exists());
}

#[test]
fn box_lists_items_and_downloads_content() {
    let page = r#"{"total_count":2,"entries":[
        {"type":"folder","id":"11","name":"Novels"},
        {"type":"file","id":"22","name":"Book.epub","size":2048,"modified_at":"2026-01-02T03:04:05Z"},
        {"type":"file","id":"33","name":"Notes.pdf"}
    ]}"#;
    let fake = Fake::new(vec![
        response(200, page),
        Response {
            status: 200,
            body: b"PK".to_vec(),
        },
    ]);
    let listing = list(
        &fake,
        Provider::Box,
        Some(&token("tok")),
        &config(),
        &folder("0"),
    )
    .unwrap();

    assert_eq!(
        listing
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        ["Novels", "Book.epub"]
    );
    assert_eq!(listing.entries[1].size, Some(2048));

    let bytes = download(
        &fake,
        Provider::Box,
        Some(&token("tok")),
        &config(),
        &listing.entries[1],
    )
    .unwrap();
    assert_eq!(bytes, b"PK");

    let calls = fake.take_calls();
    assert!(
        calls[0]
            .url
            .starts_with("https://api.box.com/2.0/folders/0/items")
    );
    assert!(calls[0].url.contains("limit=1000"));
    assert!(
        calls[0]
            .url
            .contains("fields=id%2Ctype%2Cname%2Csize%2Cmodified_at")
    );
    assert_eq!(header(&calls[0], "Authorization"), Some("Bearer tok"));
    assert!(calls[1].url.ends_with("/2.0/files/22/content"));
}

#[test]
fn pcloud_lists_and_resolves_its_download_host() {
    let pc = Tokens {
        access_token: "tok".into(),
        expires_at: i64::MAX,
        api_host: Some("eapi.pcloud.com".into()),
        ..Tokens::default()
    };
    let fake = Fake::new(vec![
        response(
            200,
            r#"{"result":0,"metadata":{"contents":[
                {"name":"Books","isfolder":true,"folderid":5},
                {"name":"Book.epub","fileid":7,"size":1234,"modified":"Wed, 01 Jan 2026 10:00:00 +0000"},
                {"name":"skip.pdf","fileid":8}
            ]}}"#,
        ),
        response(
            200,
            r#"{"result":0,"hosts":["c1.pcloud.com"],"path":"/get/7"}"#,
        ),
        Response {
            status: 200,
            body: b"PK".to_vec(),
        },
    ]);
    let listing = list(&fake, Provider::Pcloud, Some(&pc), &config(), &folder("0")).unwrap();
    assert_eq!(
        listing
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        ["Books", "Book.epub"]
    );

    let bytes = download(
        &fake,
        Provider::Pcloud,
        Some(&pc),
        &config(),
        &listing.entries[1],
    )
    .unwrap();
    assert_eq!(bytes, b"PK");

    let calls = fake.take_calls();
    assert!(
        calls[0]
            .url
            .starts_with("https://eapi.pcloud.com/listfolder")
    );
    assert_eq!(header(&calls[0], "Authorization"), Some("Bearer tok"));
    assert!(calls[1].url.contains("/getfilelink?fileid=7"));
    assert_eq!(calls[2].url, "https://c1.pcloud.com/get/7");
    assert_eq!(header(&calls[2], "Authorization"), None);
}

#[test]
fn yandex_lists_resources_and_resolves_the_signed_link() {
    let fake = Fake::new(vec![
        response(
            200,
            r#"{"_embedded":{"total":2,"items":[
                {"name":"Books","path":"disk:/Books","type":"dir"},
                {"name":"Book.epub","path":"disk:/Book.epub","type":"file","size":99}
            ]}}"#,
        ),
        response(200, r#"{"href":"https://down.example/book"}"#),
        Response {
            status: 200,
            body: b"PK".to_vec(),
        },
    ]);
    let listing = list(
        &fake,
        Provider::Yandex,
        Some(&token("tok")),
        &config(),
        &folder("disk:/"),
    )
    .unwrap();
    assert_eq!(listing.entries.len(), 2);
    assert_eq!(listing.entries[1].id, "disk:/Book.epub");

    let bytes = download(
        &fake,
        Provider::Yandex,
        Some(&token("tok")),
        &config(),
        &listing.entries[1],
    )
    .unwrap();
    assert_eq!(bytes, b"PK");

    let calls = fake.take_calls();
    assert!(
        calls[0]
            .url
            .starts_with("https://cloud-api.yandex.net/v1/disk/resources")
    );
    assert!(calls[0].url.contains("path=disk%3A%2F"));
    assert_eq!(header(&calls[0], "Authorization"), Some("OAuth tok"));
    assert!(calls[1].url.contains("/resources/download"));
    assert_eq!(calls[2].url, "https://down.example/book");
    assert_eq!(header(&calls[2], "Authorization"), None);
}

const OPDS_FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:opds="http://opds-spec.org/2010/catalog">
  <title>Catalog</title>
  <link rel="next" href="https://catalog.example/opds?page=2"/>
  <entry>
    <title>Novels</title>
    <updated>2026-01-01T00:00:00Z</updated>
    <link rel="subsection" type="application/atom+xml" href="https://catalog.example/opds/novels"/>
  </entry>
  <entry>
    <title>Book</title>
    <updated>2026-01-02T00:00:00Z</updated>
    <link rel="http://opds-spec.org/acquisition/open-access" type="application/epub+zip" href="https://cdn.example/book.epub" length="2048"/>
    <link rel="http://opds-spec.org/image" type="image/jpeg" href="https://cdn.example/cover.jpg"/>
  </entry>
  <entry>
    <title>Skip</title>
    <link rel="http://opds-spec.org/acquisition" type="application/pdf" href="https://cdn.example/book.pdf"/>
  </entry>
</feed>"#;

#[test]
fn opds_reads_navigation_acquisitions_and_pages() {
    let fake = Fake::new(vec![
        response(200, OPDS_FEED),
        response(
            200,
            r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry><title>Second</title><link rel="http://opds-spec.org/acquisition" type="application/epub+zip" href="https://cdn.example/two.epub"/></entry></feed>"#,
        ),
        Response {
            status: 200,
            body: b"PK".to_vec(),
        },
    ]);
    let cfg = ServerConfig {
        url: "https://catalog.example/opds".into(),
        username: "u".into(),
        password: "p".into(),
    };
    let listing = list(
        &fake,
        Provider::Opds,
        None,
        &config_with_opds(cfg.clone()),
        &super::opds::root(&cfg).unwrap(),
    )
    .unwrap();

    assert_eq!(
        listing
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        ["Novels", "Book", "Second"]
    );
    assert!(listing.entries[0].folder);
    assert_eq!(listing.entries[1].size, Some(2048));
    assert_eq!(
        listing.entries[1].link.as_deref(),
        Some("https://cdn.example/book.epub")
    );

    let bytes = download(
        &fake,
        Provider::Opds,
        None,
        &config_with_opds(cfg),
        &listing.entries[1],
    )
    .unwrap();
    assert_eq!(bytes, b"PK");

    let calls = fake.take_calls();
    assert_eq!(
        header(&calls[0], "Authorization"),
        Some("Basic dTpw"),
        "same-origin OPDS requests carry Basic"
    );
    assert_eq!(calls[1].url, "https://catalog.example/opds?page=2");
    assert_eq!(
        header(&calls[2], "Authorization"),
        None,
        "CDN link gets no Basic"
    );
}

#[test]
fn local_folder_lists_epubs_and_reads_bytes() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("Books")).unwrap();
    std::fs::write(dir.path().join("One.epub"), b"PK-one").unwrap();
    std::fs::write(dir.path().join("notes.txt"), b"not a book").unwrap();
    std::fs::write(dir.path().join(".hidden.epub"), b"hidden").unwrap();

    let cfg = FolderConfig {
        path: dir.path().display().to_string(),
    };
    let root = super::folder::root(&cfg).unwrap();
    let listing = list(
        &Fake::new(Vec::new()),
        Provider::Folder,
        None,
        &config_with_folder(cfg.clone()),
        &root,
    )
    .unwrap();

    assert_eq!(
        listing
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        ["Books", "One.epub"]
    );
    assert!(listing.entries[0].folder);

    let bytes = download(
        &Fake::new(Vec::new()),
        Provider::Folder,
        None,
        &config_with_folder(cfg.clone()),
        &listing.entries[1],
    )
    .unwrap();
    assert_eq!(bytes, b"PK-one");

    let outside = Entry {
        id: "/etc/passwd".into(),
        name: "passwd".into(),
        folder: false,
        size: None,
        modified: None,
        link: None,
    };
    assert!(
        download(
            &Fake::new(Vec::new()),
            Provider::Folder,
            None,
            &config_with_folder(cfg),
            &outside
        )
        .is_err()
    );
}

#[test]
fn local_folder_lists_an_unpacked_book_and_zips_it() {
    let dir = tempfile::tempdir().unwrap();
    let unpacked = dir.path().join("Tide");
    let demo = include_bytes!("../../../../assets/demo/tide.epub");
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&demo[..])).unwrap();
    archive.extract(&unpacked).unwrap();

    let cfg = FolderConfig {
        path: dir.path().display().to_string(),
    };
    let root = super::folder::root(&cfg).unwrap();
    let listing = list(
        &Fake::new(Vec::new()),
        Provider::Folder,
        None,
        &config_with_folder(cfg.clone()),
        &root,
    )
    .unwrap();

    assert_eq!(listing.entries.len(), 1, "the book folder is not navigable");
    assert_eq!(listing.entries[0].name, "Tide");
    assert!(!listing.entries[0].folder);
    assert!(listing.entries[0].size.is_none());

    let response = download(
        &Fake::new(Vec::new()),
        Provider::Folder,
        None,
        &config_with_folder(cfg),
        &listing.entries[0],
    )
    .unwrap();
    let book = crate::epub::Epub::from_bytes(response).unwrap();
    assert!(!book.chapters().is_empty());

    // Choosing the unpacked book itself as the source lists the book, not its internals.
    let own = FolderConfig {
        path: unpacked.display().to_string(),
    };
    let root = super::folder::root(&own).unwrap();
    let listing = list(
        &Fake::new(Vec::new()),
        Provider::Folder,
        None,
        &config_with_folder(own),
        &root,
    )
    .unwrap();
    assert_eq!(listing.entries.len(), 1);
    assert_eq!(listing.entries[0].name, "Tide");
}

#[test]
fn s3_lists_a_prefix_and_signs_the_request() {
    let mut cfg = config();
    cfg.s3 = S3Config {
        endpoint: "s3.us-west-2.amazonaws.com".into(),
        region: "us-west-2".into(),
        bucket: "books".into(),
        access_key: "AKID".into(),
        secret_key: "SECRET".into(),
        ..S3Config::default()
    };
    let body = r#"<?xml version="1.0"?><ListBucketResult>
        <IsTruncated>false</IsTruncated>
        <Contents><Key>Books/One.epub</Key><Size>10</Size></Contents>
        <CommonPrefixes><Prefix>Books/Novels/</Prefix></CommonPrefixes>
    </ListBucketResult>"#;
    let fake = Fake::new(vec![response(200, body)]);
    let listing = list(&fake, Provider::S3, None, &cfg, &folder("Books/")).unwrap();
    assert_eq!(listing.entries.len(), 2);

    let calls = fake.take_calls();
    assert!(
        calls[0]
            .url
            .starts_with("https://books.s3.us-west-2.amazonaws.com/")
    );
    assert!(calls[0].url.contains("prefix=Books%2F"));
    assert!(
        header(&calls[0], "Authorization")
            .unwrap()
            .starts_with("AWS4-HMAC-SHA256")
    );
}

#[test]
fn oauth_new_providers_carry_their_own_authorize_shapes() {
    let boxed = login_url(
        Provider::Box,
        &OAuthApp {
            client_id: "box-id".into(),
            client_secret: "box-secret".into(),
        },
    );
    assert_eq!(boxed.host_str(), Some("account.box.com"));
    assert!(boxed.query_pairs().any(|(key, _)| key == "code_challenge"));

    let pcloud = login_url(
        Provider::Pcloud,
        &OAuthApp {
            client_id: "pcloud-id".into(),
            client_secret: "pcloud-secret".into(),
        },
    );
    assert_eq!(pcloud.host_str(), Some("my.pcloud.com"));
    assert!(!pcloud.query_pairs().any(|(key, _)| key == "code_challenge"));
    assert!(!pcloud.query_pairs().any(|(key, _)| key == "scope"));

    let yandex = login_url(
        Provider::Yandex,
        &OAuthApp {
            client_id: "yandex-id".into(),
            client_secret: "yandex-secret".into(),
        },
    );
    let params: std::collections::HashMap<_, _> = yandex.query_pairs().collect();
    assert_eq!(params["scope"], oauth::YANDEX_SCOPE);
    assert!(!params.contains_key("code_challenge"));
}

#[test]
fn pcloud_exchange_keeps_the_redirect_host() {
    let fake = Fake::reply(r#"{"result":0,"access_token":"pc-token","token_type":"bearer"}"#);
    let app = OAuthApp {
        client_id: "pcloud-id".into(),
        client_secret: "pcloud-secret".into(),
    };
    let login = Login::new(Provider::Pcloud, &app, 8976).unwrap();
    let mut params = std::collections::BTreeMap::new();
    params.insert("hostname".into(), "eapi.pcloud.com".into());
    let callback = Callback {
        code: "code".into(),
        params,
    };
    let tokens = oauth::exchange(&fake, Provider::Pcloud, &app, &login, &callback).unwrap();

    assert_eq!(tokens.access_token, "pc-token");
    assert_eq!(tokens.api_host.as_deref(), Some("eapi.pcloud.com"));
    assert_eq!(tokens.expires_at, i64::MAX);
    let calls = fake.take_calls();
    let form: std::collections::HashMap<_, _> =
        url::form_urlencoded::parse(&calls[0].body).collect();
    assert_eq!(form["code"], "code");
    assert_eq!(form["client_secret"], "pcloud-secret");
    assert!(!form.contains_key("grant_type"));
}

#[test]
fn remote_config_persists_with_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = crate::store::Store::open(dir.path()).unwrap();
    let mut cfg = config();
    cfg.server.url = "https://files.example/books".into();
    cfg.server.username = "reader".into();
    store.set_remote_config(cfg.clone()).unwrap();

    let reopened = crate::store::Store::open(dir.path()).unwrap();
    assert_eq!(reopened.remote_config(), &cfg);
}
