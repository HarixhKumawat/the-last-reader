//! Connected shelves: cloud accounts, server folders, object storage and catalogs.
//!
//! ```text
//! OAuth providers ──OAuth──▶ token ──▶ folder listing
//! WebDAV / HTTP ──PROPFIND or GET────▶ folder listing
//! OPDS catalog ──Atom──▶ navigation + EPUB links
//! S3 ──SigV4──▶ ListObjectsV2
//! Local folder ──fs──▶ folder listing
//!                                  │
//!                     EPUB ──▶ bytes ──▶ Store::import_bytes
//! ```
//!
//! Cloud providers use the reader's own app. Server folders, OPDS catalogs, S3 buckets and
//! local folders carry their own credentials and need no OAuth.

use std::collections::BTreeMap;
use std::io::Read;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::auth::Tokens;
use crate::error::{Error, Result};
use crate::model::now_secs;

mod box_cloud;
mod drive;
mod dropbox;
mod folder;
pub mod oauth;
mod onedrive;
mod opds;
mod pcloud;
mod s3;
mod server;
mod yandex;

#[cfg(test)]
mod tests;

pub const REMOTE_TOKENS_FILE: &str = "remote-tokens.json";
pub const DEFAULT_REMOTE_PORT: u16 = 8976;
pub const REDIRECT_PATH: &str = "/oauth2callback";
pub const MAX_ENTRIES: usize = 1_000;

/// How a source authenticates and where its settings live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthKind {
    OAuth,
    Http,
    S3,
    Folder,
}

/// A shelf that can be browsed. Everything except local folders talks over HTTP.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Provider {
    Drive,
    OneDrive,
    Dropbox,
    Box,
    Pcloud,
    Yandex,
    Server,
    Opds,
    S3,
    Folder,
}

impl Provider {
    pub const ALL: [Self; 10] = [
        Self::Drive,
        Self::OneDrive,
        Self::Dropbox,
        Self::Box,
        Self::Pcloud,
        Self::Yandex,
        Self::Server,
        Self::Opds,
        Self::S3,
        Self::Folder,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Drive => "drive",
            Self::OneDrive => "onedrive",
            Self::Dropbox => "dropbox",
            Self::Box => "box",
            Self::Pcloud => "pcloud",
            Self::Yandex => "yandex",
            Self::Server => "server",
            Self::Opds => "opds",
            Self::S3 => "s3",
            Self::Folder => "folder",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Drive => "Google Drive",
            Self::OneDrive => "OneDrive",
            Self::Dropbox => "Dropbox",
            Self::Box => "Box",
            Self::Pcloud => "pCloud",
            Self::Yandex => "Yandex Disk",
            Self::Server => "WebDAV / HTTP",
            Self::Opds => "OPDS catalog",
            Self::S3 => "S3 storage",
            Self::Folder => "Local folder",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|provider| provider.key() == key)
    }

    pub fn auth(self) -> AuthKind {
        match self {
            Self::Drive
            | Self::OneDrive
            | Self::Dropbox
            | Self::Box
            | Self::Pcloud
            | Self::Yandex => AuthKind::OAuth,
            Self::Server | Self::Opds => AuthKind::Http,
            Self::S3 => AuthKind::S3,
            Self::Folder => AuthKind::Folder,
        }
    }

    pub fn is_oauth(self) -> bool {
        self.auth() == AuthKind::OAuth
    }

    /// Google, Box, pCloud and Yandex require a client secret. Microsoft and Dropbox accept PKCE.
    pub fn needs_secret(self) -> bool {
        matches!(self, Self::Drive | Self::Box | Self::Pcloud | Self::Yandex)
    }

    pub fn uses_pkce(self) -> bool {
        matches!(
            self,
            Self::Drive | Self::OneDrive | Self::Dropbox | Self::Box
        )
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

/// A WebDAV or HTTP directory, also used for OPDS feeds. Credentials are optional.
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

/// How the bucket appears in the request URL. Auto uses virtual-hosted for AWS and
/// path-style for R2, B2 and MinIO.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum S3Addressing {
    #[default]
    Auto,
    VirtualHosted,
    Path,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct S3Config {
    #[serde(default)]
    pub endpoint: String,
    #[serde(default = "default_s3_region")]
    pub region: String,
    #[serde(default)]
    pub bucket: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub access_key: String,
    #[serde(default)]
    pub secret_key: String,
    #[serde(default)]
    pub session_token: String,
    #[serde(default)]
    pub addressing: S3Addressing,
}

pub const DEFAULT_S3_REGION: &str = "us-east-1";

fn default_s3_region() -> String {
    DEFAULT_S3_REGION.into()
}

impl Default for S3Config {
    fn default() -> Self {
        Self {
            endpoint: String::new(),
            region: default_s3_region(),
            bucket: String::new(),
            prefix: String::new(),
            access_key: String::new(),
            secret_key: String::new(),
            session_token: String::new(),
            addressing: S3Addressing::default(),
        }
    }
}

impl S3Config {
    pub fn is_configured(&self) -> bool {
        !self.endpoint.trim().is_empty()
            && !self.bucket.trim().is_empty()
            && !self.region.trim().is_empty()
            && !self.access_key.trim().is_empty()
            && !self.secret_key.trim().is_empty()
    }
}

/// A folder on this computer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FolderConfig {
    #[serde(default)]
    pub path: String,
}

impl FolderConfig {
    pub fn is_configured(&self) -> bool {
        !self.path.trim().is_empty()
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
    #[serde(default, rename = "box")]
    pub box_app: OAuthApp,
    #[serde(default)]
    pub pcloud: OAuthApp,
    #[serde(default)]
    pub yandex: OAuthApp,
    #[serde(default)]
    pub server: ServerConfig,
    #[serde(default)]
    pub opds: ServerConfig,
    #[serde(default)]
    pub s3: S3Config,
    #[serde(default)]
    pub folder: FolderConfig,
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
            box_app: OAuthApp::default(),
            pcloud: OAuthApp::default(),
            yandex: OAuthApp::default(),
            server: ServerConfig::default(),
            opds: ServerConfig::default(),
            s3: S3Config::default(),
            folder: FolderConfig::default(),
        }
    }
}

impl RemoteConfig {
    pub fn app(&self, provider: Provider) -> Option<&OAuthApp> {
        match provider {
            Provider::Drive => Some(&self.drive),
            Provider::OneDrive => Some(&self.onedrive),
            Provider::Dropbox => Some(&self.dropbox),
            Provider::Box => Some(&self.box_app),
            Provider::Pcloud => Some(&self.pcloud),
            Provider::Yandex => Some(&self.yandex),
            Provider::Server | Provider::Opds | Provider::S3 | Provider::Folder => None,
        }
    }

    pub fn is_configured(&self, provider: Provider) -> bool {
        match provider.auth() {
            AuthKind::OAuth => self
                .app(provider)
                .is_some_and(|app| app.is_configured(provider)),
            AuthKind::Http => match provider {
                Provider::Server => self.server.is_configured(),
                Provider::Opds => self.opds.is_configured(),
                _ => false,
            },
            AuthKind::S3 => self.s3.is_configured(),
            AuthKind::Folder => self.folder.is_configured(),
        }
    }

    pub fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}{REDIRECT_PATH}", self.port)
    }
}

/// A folder to browse. Its id is a provider id, path, key or URL.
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
            Provider::Box => Ok(Self {
                id: "0".into(),
                name: "Box".into(),
            }),
            Provider::Pcloud => Ok(Self {
                id: "0".into(),
                name: "pCloud".into(),
            }),
            Provider::Yandex => Ok(Self {
                id: "disk:/".into(),
                name: "Yandex Disk".into(),
            }),
            Provider::Server => server::root(&config.server),
            Provider::Opds => opds::root(&config.opds),
            Provider::S3 => s3::root(&config.s3),
            Provider::Folder => folder::root(&config.folder),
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

    /// Yandex uses the OAuth scheme rather than Bearer.
    pub fn oauth(self, token: &str) -> Self {
        self.header("Authorization", format!("OAuth {token}"))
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
            // Box hands the download to another host; never carry the bearer token there.
            .redirect_auth_headers(ureq::RedirectAuthHeaders::Never)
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
    token: Option<&Tokens>,
    config: &RemoteConfig,
    folder: &Folder,
) -> Result<Listing> {
    let mut listing = match provider {
        Provider::Drive => drive::list(wire, access(provider, token)?, &folder.id)?,
        Provider::OneDrive => onedrive::list(wire, access(provider, token)?, &folder.id)?,
        Provider::Dropbox => dropbox::list(wire, access(provider, token)?, &folder.id)?,
        Provider::Box => box_cloud::list(wire, access(provider, token)?, &folder.id)?,
        Provider::Pcloud => pcloud::list(wire, cloud_token(provider, token)?, &folder.id)?,
        Provider::Yandex => yandex::list(wire, access(provider, token)?, &folder.id)?,
        Provider::Server => server::list(wire, &config.server, &folder.id)?,
        Provider::Opds => opds::list(wire, &config.opds, &folder.id)?,
        Provider::S3 => s3::list(wire, &config.s3, &folder.id)?,
        Provider::Folder => folder::list(&config.folder, &folder.id)?,
    };

    sort_entries(&mut listing.entries);
    Ok(listing)
}

/// Downloads one EPUB. The caller imports the bytes through [`crate::store::Store`].
pub fn download<W: Wire>(
    wire: &W,
    provider: Provider,
    token: Option<&Tokens>,
    config: &RemoteConfig,
    entry: &Entry,
) -> Result<Vec<u8>> {
    if entry.folder {
        return Err(Error::Http("that row is a folder".into()));
    }

    let response = match provider {
        Provider::Drive => drive::download(wire, access(provider, token)?, &entry.id)?,
        Provider::OneDrive => onedrive::download(wire, access(provider, token)?, entry)?,
        Provider::Dropbox => dropbox::download(wire, access(provider, token)?, &entry.id)?,
        Provider::Box => box_cloud::download(wire, access(provider, token)?, &entry.id)?,
        Provider::Pcloud => pcloud::download(wire, cloud_token(provider, token)?, &entry.id)?,
        Provider::Yandex => yandex::download(wire, access(provider, token)?, entry)?,
        Provider::Server => server::download(wire, &config.server, entry)?,
        Provider::Opds => opds::download(wire, &config.opds, entry)?,
        Provider::S3 => s3::download(wire, &config.s3, &entry.id)?,
        Provider::Folder => folder::download(&config.folder, entry)?,
    };
    ensure_ok(response).map(|response| response.body)
}

/// Returns a valid access token, refreshing it when needed. Non-OAuth sources carry none.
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

fn access(provider: Provider, token: Option<&Tokens>) -> Result<&str> {
    let tokens = cloud_token(provider, token)?;
    match tokens.access_token.is_empty() {
        true => Err(Error::Auth(format!("connect {} first", provider.name()))),
        false => Ok(&tokens.access_token),
    }
}

fn cloud_token(provider: Provider, token: Option<&Tokens>) -> Result<&Tokens> {
    token
        .filter(|tokens| !tokens.access_token.is_empty())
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

pub(crate) fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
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
