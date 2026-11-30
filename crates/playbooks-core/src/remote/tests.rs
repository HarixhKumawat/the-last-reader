//! Connector parsing and request-shape tests. No network is touched.

use std::collections::VecDeque;
use std::sync::Mutex;

use url::Url;

use super::oauth::{self, Login};
use super::*;
use crate::auth::Tokens;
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
        Some("tok"),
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
        Some("tok"),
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
        Some("tok"),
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
        Some("tok"),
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
        Some("tok"),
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
        Some("tok"),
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
        Some("tok"),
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
    let tokens = oauth::exchange(&fake, provider, &app, &login, "code-1").unwrap();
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
    };
    let dropbox = Tokens {
        access_token: "x".into(),
        refresh_token: None,
        expires_at: 2,
        scope: String::new(),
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
