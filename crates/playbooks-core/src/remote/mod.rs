//! Connected shelves: Google Drive, OneDrive, Dropbox and server directories.
//!
//! ```text
//! Drive / OneDrive / Dropbox ──OAuth──▶ token ──▶ folder listing
//! Server directory ──PROPFIND or GET────▶ folder listing
//!                                             │
//!                                EPUB ──▶ bytes ──▶ Store::import_bytes
//! ```
//!
//! Cloud providers use the reader's own OAuth app. Server directories need no OAuth: a
//! WebDAV PROPFIND or a plain HTTP autoindex is read with an optional Basic credential.

use std::collections::BTreeMap;
use std::io::Read;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::auth::Tokens;
use crate::error::{Error, Result};
use crate::model::now_secs;

mod drive;
mod dropbox;
pub mod oauth;
mod onedrive;
mod server;

#[cfg(test)]
mod tests;

pub const REMOTE_TOKENS_FILE: &str = "remote-tokens.json";
pub const DEFAULT_REMOTE_PORT: u16 = 8976;
pub const REDIRECT_PATH: &str = "/oauth2callback";

/// A shelf that can be browsed. Server is the odd one out: it has credentials, not tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Provider {
    Drive,
    OneDrive,
    Dropbox,
    Server,
}

impl Provider {
    pub const ALL: [Self; 4] = [Self::Drive, Self::OneDrive, Self::Dropbox, Self::Server];

    pub fn key(self) -> &'static str {
        match self {
            Self::Drive => "drive",
            Self::OneDrive => "onedrive",
            Self::Dropbox => "dropbox",
            Self::Server => "server",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Drive => "Google Drive",
            Self::OneDrive => "OneDrive",
            Self::Dropbox => "Dropbox",
            Self::Server => "Server directory",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|provider| provider.key() == key)
    }

    /// Google's installed-app flow needs the secret; Microsoft and Dropbox accept PKCE alone.
    pub fn needs_secret(self) -> bool {
        self == Self::Drive
    }

    pub fn is_cloud(self) -> bool {
        self != Self::Server
    }
}

/// OAuth client credentials. The reader registers the app; no shared secret ships here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OAuthApp {
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
}

impl OAuthApp {
    pub fn is_configured(&self, provider: Provider) -> bool {
        let id = !self.client_id.trim().is_empty();
        match provider.needs_secret() {
            true => id && !self.client_secret.trim().is_empty(),
            false => id,
        }
    }
}

/// A WebDAV or HTTP directory. Credentials are optional and kept owner-only with the library.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
}

impl ServerConfig {
    pub fn is_configured(&self) -> bool {
        Url::parse(self.url.trim()).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none()
        })
    }
}

/// Connector settings persisted inside `library.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RemoteConfig {
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub drive: OAuthApp,
    #[serde(default)]
    pub onedrive: OAuthApp,
    #[serde(default)]
    pub dropbox: OAuthApp,
    #[serde(default)]
    pub server: ServerConfig,
}

fn default_port() -> u16 {
    DEFAULT_REMOTE_PORT
}

impl Default for RemoteConfig {
    fn default() -> Self {
        Self {
            port: DEFAULT_REMOTE_PORT,
            drive: OAuthApp::default(),
            onedrive: OAuthApp::default(),
            dropbox: OAuthApp::default(),
            server: ServerConfig::default(),
        }
    }
}

impl RemoteConfig {
    pub fn app(&self, provider: Provider) -> Option<&OAuthApp> {
        match provider {
            Provider::Drive => Some(&self.drive),
            Provider::OneDrive => Some(&self.onedrive),
            Provider::Dropbox => Some(&self.dropbox),
            Provider::Server => None,
        }
    }

    pub fn is_configured(&self, provider: Provider) -> bool {
        match provider {
            Provider::Server => self.server.is_configured(),
            cloud => self.app(cloud).is_some_and(|app| app.is_configured(cloud)),
        }
    }

    pub fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}{REDIRECT_PATH}", self.port)
    }
}

/// A folder to browse. Its id is a provider id, Dropbox path or server URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub id: String,
    pub name: String,
}

impl Folder {
    pub fn root(provider: Provider, config: &RemoteConfig) -> Result<Self> {
        match provider {
            Provider::Drive => Ok(Self {
                id: "root".into(),
                name: "My Drive".into(),
            }),
            Provider::OneDrive => Ok(Self {
                id: "root".into(),
                name: "OneDrive".into(),
            }),
            Provider::Dropbox => Ok(Self {
                id: String::new(),
                name: "Dropbox".into(),
            }),
            Provider::Server => server::root(&config.server),
        }
    }
}

/// One folder row or one readable EPUB.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub folder: bool,
    pub size: Option<u64>,
    pub modified: Option<String>,
    /// A pre-signed download link when the provider supplies one.
    pub link: Option<String>,
}

impl Entry {
    /// Providers only return folders and EPUBs; other files are filtered during listing.
    pub fn is_epub(&self) -> bool {
        !self.folder
    }

    pub fn size_label(&self) -> String {
        match self.size {
            Some(size) if size >= 1_048_576 => format!("{:.1} MB", size as f64 / 1_048_576.0),
            Some(size) if size >= 1_024 => format!("{} KB", size / 1_024),
            Some(size) => format!("{size} B"),
            None => "EPUB".into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listing {
    pub entries: Vec<Entry>,
}

/// HTTP verbs used by the connectors. Dropbox listing is POST; WebDAV needs PROPFIND.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Propfind,
}

impl Method {
    fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Propfind => "PROPFIND",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: Method::Get,
            url: url.into(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    pub fn post(url: impl Into<String>, body: Vec<u8>) -> Self {
        Self {
            method: Method::Post,
            url: url.into(),
            headers: Vec::new(),
            body,
        }
    }

    pub fn propfind(url: impl Into<String>) -> Self {
        Self {
            method: Method::Propfind,
            url: url.into(),
            headers: vec![("Depth".into(), "1".into())],
            body: Vec::new(),
        }
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn bearer(self, token: &str) -> Self {
        self.header("Authorization", format!("Bearer {token}"))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Small transport seam so every provider parses without a network.
pub trait Wire: Send + Sync {
    fn send(&self, request: &Request) -> Result<Response>;
}

/// Real HTTP through ureq. Any status is returned; transport failures are errors.
pub struct Net {
    agent: ureq::Agent,
}

impl Net {
    pub fn new() -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(std::time::Duration::from_secs(15))
            .timeout_read(std::time::Duration::from_secs(90))
            .timeout_write(std::time::Duration::from_secs(30))
            .build();
        Self { agent }
    }
}

impl Default for Net {
    fn default() -> Self {
        Self::new()
    }
}

impl Wire for Net {
    fn send(&self, request: &Request) -> Result<Response> {
        let mut pending = self.agent.request(request.method.as_str(), &request.url);
        for (name, value) in &request.headers {
            pending = pending.set(name, value);
        }

        let result = match request.method {
            Method::Get => pending.call(),
            _ => pending.send_bytes(&request.body),
        };
        let response = match result {
            Ok(response) => response,
            Err(ureq::Error::Status(_, response)) => response,
            Err(ureq::Error::Transport(error)) => {
                return Err(Error::Network(error.to_string()));
            }
        };

        let status = response.status();
        let mut body = Vec::new();
        response
            .into_reader()
            .read_to_end(&mut body)
            .map_err(|error| Error::Network(error.to_string()))?;
        Ok(Response { status, body })
    }
}

/// Lists one folder. Pagination is followed internally; the cap keeps a huge drive cheap.
pub fn list<W: Wire>(
    wire: &W,
    provider: Provider,
    token: Option<&str>,
    config: &RemoteConfig,
    folder: &Folder,
) -> Result<Listing> {
    let mut listing = match provider {
        Provider::Drive => drive::list(wire, cloud_token(provider, token)?, &folder.id)?,
        Provider::OneDrive => onedrive::list(wire, cloud_token(provider, token)?, &folder.id)?,
        Provider::Dropbox => dropbox::list(wire, cloud_token(provider, token)?, &folder.id)?,
        Provider::Server => server::list(wire, &config.server, &folder.id)?,
    };

    sort_entries(&mut listing.entries);
    Ok(listing)
}

/// Downloads one EPUB. The caller imports the bytes through [`crate::store::Store`].
pub fn download<W: Wire>(
    wire: &W,
    provider: Provider,
    token: Option<&str>,
    config: &RemoteConfig,
    entry: &Entry,
) -> Result<Vec<u8>> {
    if entry.folder {
        return Err(Error::Http("that row is a folder".into()));
    }

    let response = match provider {
        Provider::Drive => drive::download(wire, cloud_token(provider, token)?, &entry.id)?,
        Provider::OneDrive => onedrive::download(wire, cloud_token(provider, token)?, entry)?,
        Provider::Dropbox => dropbox::download(wire, cloud_token(provider, token)?, &entry.id)?,
        Provider::Server => server::download(wire, &config.server, entry)?,
    };
    ensure_ok(response).map(|response| response.body)
}

/// Returns a valid access token, refreshing it when needed. Server shelves carry none.
pub fn fresh<W: Wire>(
    wire: &W,
    provider: Provider,
    config: &RemoteConfig,
    tokens: Tokens,
) -> Result<Tokens> {
    if tokens.is_valid(now_secs()) {
        return Ok(tokens);
    }
    if !tokens.can_refresh() {
        return Err(Error::Auth("the session expired; connect again".into()));
    }
    let app = config
        .app(provider)
        .ok_or_else(|| Error::Auth("this source needs no OAuth".into()))?;
    oauth::refresh(wire, provider, app, &tokens)
}

fn cloud_token(provider: Provider, token: Option<&str>) -> Result<&str> {
    token
        .filter(|token| !token.is_empty())
        .ok_or_else(|| Error::Auth(format!("connect {} first", provider.name())))
}

pub(crate) fn ensure_ok(response: Response) -> Result<Response> {
    if (200..300).contains(&response.status) {
        return Ok(response);
    }
    let detail = String::from_utf8_lossy(&response.body);
    let detail: String = detail.split_whitespace().collect::<Vec<_>>().join(" ");
    let detail: String = detail.chars().take(180).collect();
    Err(Error::Http(match detail.is_empty() {
        true => format!("HTTP {}", response.status),
        false => format!("HTTP {}: {detail}", response.status),
    }))
}

pub(crate) fn is_epub(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".epub")
}

pub(crate) fn sort_entries(entries: &mut [Entry]) {
    entries.sort_by(|a, b| {
        b.folder
            .cmp(&a.folder)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

pub(crate) fn basic_auth(config: &ServerConfig) -> Option<String> {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    let user = config.username.trim();
    if user.is_empty() {
        return None;
    }
    let pair = format!("{user}:{}", config.password);
    Some(format!("Basic {}", STANDARD.encode(pair)))
}

/// Token file for the cloud shelves. Shaped `{ "drive": { … }, … }`, owner-only.
pub struct TokenVault {
    path: std::path::PathBuf,
}

impl TokenVault {
    pub fn new(root: impl AsRef<std::path::Path>) -> Self {
        Self {
            path: root.as_ref().join(REMOTE_TOKENS_FILE),
        }
    }

    pub fn load(&self) -> BTreeMap<Provider, Tokens> {
        self.read()
            .into_iter()
            .filter_map(|(key, tokens)| Provider::from_key(&key).map(|provider| (provider, tokens)))
            .collect()
    }

    pub fn save(&self, provider: Provider, tokens: &Tokens) -> Result<()> {
        let mut all = self.read();
        all.insert(provider.key().into(), tokens.clone());
        let text = serde_json::to_vec_pretty(&all)?;
        std::fs::write(&self.path, text)?;
        restrict(&self.path)?;
        Ok(())
    }

    pub fn clear(&self, provider: Provider) -> Result<()> {
        let mut all = self.read();
        all.remove(provider.key());
        match all.is_empty() {
            true => match std::fs::remove_file(&self.path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(error.into()),
            },
            false => {
                let text = serde_json::to_vec_pretty(&all)?;
                std::fs::write(&self.path, text)?;
                restrict(&self.path)
            }
        }
    }

    fn read(&self) -> BTreeMap<String, Tokens> {
        let Ok(text) = std::fs::read_to_string(&self.path) else {
            return BTreeMap::new();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }
}

#[cfg(unix)]
fn restrict(path: &std::path::Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}

#[cfg(not(unix))]
fn restrict(_: &std::path::Path) -> Result<()> {
    Ok(())
}
