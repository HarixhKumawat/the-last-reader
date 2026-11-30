//! Google Books API: catalog search, the user's shelves, and EPUB downloads.
//!
//! ```text
//! search / shelves ──▶ Volume { id, metadata, thumbnail, epub }
//!                                   │
//!                     downloadable ─┴─ acsTokenLink (DRM, refuse)
//!                                   │
//!                              download bytes ──▶ Store::attach_file
//! ```
//!
//! Play Books has no public library API. The Books API's "My Library" shelves are the
//! closest documented surface, and they require the `books` OAuth scope.

use std::io::Read;

use serde::Deserialize;
use url::Url;

use crate::error::{Error, Result};
use crate::model::BookSource;
use crate::store::BookDraft;

pub const API_ROOT: &str = "https://www.googleapis.com/books/v1";
const SEARCH_LIMIT: usize = 40;

/// Small HTTP seam so the client is testable without a network.
pub trait Http: Send + Sync {
    fn get(&self, url: &str, bearer: Option<&str>) -> Result<Vec<u8>>;
    fn post_form(&self, url: &str, form: &[(&str, &str)]) -> Result<Vec<u8>>;
}

/// Real HTTP through ureq, with conservative timeouts.
pub struct Net {
    agent: ureq::Agent,
}

impl Net {
    pub fn new() -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(std::time::Duration::from_secs(15))
            .timeout_read(std::time::Duration::from_secs(30))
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

impl Http for Net {
    fn get(&self, url: &str, bearer: Option<&str>) -> Result<Vec<u8>> {
        let mut request = self.agent.get(url).set("Accept", "application/json");
        if let Some(token) = bearer {
            request = request.set("Authorization", &format!("Bearer {token}"));
        }
        body(request.call())
    }

    fn post_form(&self, url: &str, form: &[(&str, &str)]) -> Result<Vec<u8>> {
        let encoded = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(form)
            .finish();
        let request = self
            .agent
            .post(url)
            .set("Content-Type", "application/x-www-form-urlencoded")
            .set("Accept", "application/json");
        body(request.send_string(&encoded))
    }
}

fn body(result: std::result::Result<ureq::Response, ureq::Error>) -> Result<Vec<u8>> {
    match result {
        Ok(response) => {
            let mut bytes = Vec::new();
            response
                .into_reader()
                .read_to_end(&mut bytes)
                .map_err(|e| Error::Network(e.to_string()))?;
            Ok(bytes)
        }
        Err(ureq::Error::Status(code, response)) => {
            let text = response.into_string().unwrap_or_default();
            Err(Error::Http(format!("HTTP {code}: {}", snippet(&text))))
        }
        Err(ureq::Error::Transport(e)) => Err(Error::Network(e.to_string())),
    }
}

fn snippet(text: &str) -> String {
    let trimmed = text.trim();
    trimmed.chars().take(200).collect()
}

/// A catalog volume, flattened to what the shelf and detail views need.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Volume {
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub description: Option<String>,
    pub publisher: Option<String>,
    pub published: Option<String>,
    pub language: Option<String>,
    pub page_count: Option<u32>,
    pub thumbnail: Option<String>,
    pub epub_download: Option<String>,
    pub drm: bool,
    pub preview: Option<String>,
    pub isbn: Option<String>,
}

impl Volume {
    /// Metadata entry for the library, before any file exists.
    pub fn draft(&self) -> BookDraft {
        BookDraft {
            title: self.title.clone(),
            authors: self.authors.clone(),
            description: self.description.clone(),
            publisher: self.publisher.clone(),
            published: self.published.clone(),
            language: self.language.clone(),
            page_count: self.page_count,
            drm: self.drm,
            source: BookSource::GooglePlay,
            google_id: Some(self.id.clone()),
            cover: None,
        }
    }

    pub fn is_readable(&self) -> bool {
        self.epub_download.is_some() && !self.drm
    }
}

/// Shelves plus their deduplicated volumes.
#[derive(Clone, Debug, Default)]
pub struct LibraryFetch {
    pub shelves: Vec<Shelf>,
    pub volumes: Vec<Volume>,
}

/// One of the user's shelves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shelf {
    pub id: String,
    pub title: String,
    pub volume_count: u32,
}

/// Google Books client. `api_key` is optional for search and unused with OAuth.
pub struct Client<H: Http> {
    http: H,
    api_key: String,
}

impl<H: Http> Client<H> {
    pub fn new(http: H, api_key: impl Into<String>) -> Self {
        Self {
            http,
            api_key: api_key.into(),
        }
    }

    /// Full-text catalog search.
    pub fn search(&self, query: &str) -> Result<Vec<Volume>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }

        let url = self.url(
            "volumes",
            &[("q", query), ("maxResults", &SEARCH_LIMIT.to_string())],
        );
        let raw = self.http.get(&url, None)?;
        parse_volumes(&raw)
    }

    /// The signed-in user's shelves.
    pub fn shelves(&self, token: &str) -> Result<Vec<Shelf>> {
        let url = self.url("mylibrary/bookshelves", &[]);
        let raw = self.http.get(&url, Some(token))?;
        parse_shelves(&raw)
    }

    /// Volumes on one shelf. `shelf` is the shelf id from [`Client::shelves`].
    pub fn shelf_volumes(&self, token: &str, shelf: &str) -> Result<Vec<Volume>> {
        let url = self.url(
            &format!("mylibrary/bookshelves/{shelf}/volumes"),
            &[("maxResults", &SEARCH_LIMIT.to_string())],
        );
        let raw = self.http.get(&url, Some(token))?;
        parse_volumes(&raw)
    }

    /// Every shelf and the unique volumes on them. This is the user's accessible library.
    pub fn library(&self, token: &str) -> Result<LibraryFetch> {
        let shelves = self.shelves(token)?;
        let mut seen = std::collections::HashSet::new();
        let mut volumes = Vec::new();

        for shelf in &shelves {
            let Ok(found) = self.shelf_volumes(token, &shelf.id) else {
                continue;
            };
            for volume in found {
                if seen.insert(volume.id.clone()) {
                    volumes.push(volume);
                }
            }
        }

        Ok(LibraryFetch { shelves, volumes })
    }

    pub fn volume(&self, volume_id: &str) -> Result<Volume> {
        let url = self.url(&format!("volumes/{volume_id}"), &[]);
        let raw = self.http.get(&url, None)?;
        parse_volume(&raw)
    }

    /// Downloads an EPUB at a `downloadLink` from the API. No token: these links are
    /// pre-signed for public-domain titles.
    pub fn download(&self, link: &str) -> Result<Vec<u8>> {
        self.http.get(link, None)
    }

    fn url(&self, path: &str, query: &[(&str, &str)]) -> String {
        let mut url = Url::parse(&format!("{API_ROOT}/{path}")).expect("static API root");
        let api_key = self.api_key.trim();
        if api_key.is_empty() && query.is_empty() {
            return url.into();
        }

        let mut pairs = url.query_pairs_mut();
        if !api_key.is_empty() {
            pairs.append_pair("key", api_key);
        }
        for (key, value) in query {
            pairs.append_pair(key, value);
        }
        pairs.finish();
        drop(pairs);
        url.into()
    }
}

#[derive(Deserialize, Default)]
struct Envelope {
    #[serde(default)]
    items: Vec<RawVolume>,
}

#[derive(Deserialize, Default)]
struct RawVolume {
    #[serde(default)]
    id: String,
    #[serde(default)]
    #[serde(rename = "volumeInfo")]
    info: Info,
    #[serde(default)]
    #[serde(rename = "accessInfo")]
    access: Access,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Info {
    title: String,
    authors: Vec<String>,
    description: Option<String>,
    publisher: Option<String>,
    published_date: Option<String>,
    language: Option<String>,
    page_count: Option<u32>,
    image_links: ImageLinks,
    industry_identifiers: Vec<Identifier>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ImageLinks {
    thumbnail: Option<String>,
    small_thumbnail: Option<String>,
}

#[derive(Deserialize, Default)]
struct Identifier {
    #[serde(rename = "type")]
    kind: String,
    identifier: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Access {
    epub: Format,
    #[serde(rename = "viewability")]
    viewability: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Format {
    is_available: bool,
    download_link: Option<String>,
    acs_token_link: Option<String>,
}

fn parse_volumes(raw: &[u8]) -> Result<Vec<Volume>> {
    let envelope: Envelope = serde_json::from_slice(raw)?;
    Ok(envelope.items.iter().map(volume_from).collect())
}

fn parse_volume(raw: &[u8]) -> Result<Volume> {
    let raw: RawVolume = serde_json::from_slice(raw)?;
    Ok(volume_from(&raw))
}

fn volume_from(raw: &RawVolume) -> Volume {
    let epub = &raw.access.epub;
    let drm = epub.acs_token_link.is_some();
    let download = epub
        .download_link
        .clone()
        .filter(|_| epub.is_available && !drm);

    Volume {
        id: raw.id.clone(),
        title: if raw.info.title.trim().is_empty() {
            "Untitled".into()
        } else {
            raw.info.title.trim().to_string()
        },
        authors: raw.info.authors.clone(),
        description: raw.info.description.clone(),
        publisher: raw.info.publisher.clone(),
        published: raw.info.published_date.clone(),
        language: raw.info.language.clone(),
        page_count: raw.info.page_count,
        thumbnail: raw
            .info
            .image_links
            .thumbnail
            .clone()
            .or_else(|| raw.info.image_links.small_thumbnail.clone())
            .map(|url| url.replace("http://", "https://")),
        epub_download: download,
        drm: drm || (epub.is_available && epub.acs_token_link.is_some()),
        preview: (raw.access.viewability != "NO_PAGES")
            .then(|| format!("https://play.google.com/books/reader?id={}", raw.id)),
        isbn: raw
            .info
            .industry_identifiers
            .iter()
            .find(|id| id.kind == "ISBN_13")
            .or_else(|| raw.info.industry_identifiers.first())
            .map(|id| id.identifier.clone()),
    }
}

#[derive(Deserialize)]
struct RawShelves {
    #[serde(default)]
    items: Vec<RawShelf>,
}

#[derive(Deserialize)]
struct RawShelf {
    #[serde(default)]
    id: serde_json::Value,
    #[serde(default)]
    title: String,
    #[serde(default)]
    #[serde(rename = "volumeCount")]
    volume_count: Option<u32>,
}

fn parse_shelves(raw: &[u8]) -> Result<Vec<Shelf>> {
    let envelope: RawShelves = serde_json::from_slice(raw)?;
    Ok(envelope
        .items
        .into_iter()
        .map(|shelf| Shelf {
            id: match &shelf.id {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Number(n) => n.to_string(),
                _ => String::new(),
            },
            title: shelf.title,
            volume_count: shelf.volume_count.unwrap_or(0),
        })
        .filter(|shelf| !shelf.id.is_empty())
        .collect())
}

#[cfg(test)]
mod tests;
