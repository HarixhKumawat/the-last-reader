//! Library domain: books, reading progress and reader preferences.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::remote::RemoteConfig;

/// Seconds since the Unix epoch. Library files sort and expire by this.
pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

/// Stable identity of a book: a content hash for imports, `g:<volume>` for catalog entries.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BookId(String);

impl BookId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn google(volume_id: &str) -> Self {
        Self(format!("g:{volume_id}"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BookId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where a book came from. Catalog entries have metadata only until downloaded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BookSource {
    #[default]
    Imported,
    GooglePlay,
}

/// A book in the library. File and cover names are relative to their store folders.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Book {
    pub id: BookId,
    pub title: String,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub publisher: Option<String>,
    #[serde(default)]
    pub published: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub page_count: Option<u32>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub source: BookSource,
    #[serde(default)]
    pub google_id: Option<String>,
    #[serde(default)]
    pub drm: bool,
    #[serde(default)]
    pub added_at: i64,
    #[serde(default)]
    pub opened_at: Option<i64>,
}

impl Book {
    pub fn author_line(&self) -> String {
        match self.authors.as_slice() {
            [] => "Unknown author".into(),
            [one] => one.clone(),
            [first, rest @ ..] => format!("{first} and {}", rest.join(", ")),
        }
    }

    pub fn is_downloaded(&self) -> bool {
        self.file.is_some()
    }
}

/// A place in a book: chapter index plus how far down that chapter's viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Location {
    pub chapter: usize,
    pub fraction: f32,
}

/// A passage the reader marked, keyed by chapter, block and byte range.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Highlight {
    pub chapter: usize,
    pub block: usize,
    pub start: usize,
    pub end: usize,
    pub text: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub color: HighlightColor,
    #[serde(default)]
    pub created_at: i64,
}

/// Highlight tint, named for the paper colours it sits on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HighlightColor {
    #[default]
    Gold,
    Rose,
    Sage,
    Sky,
}

/// Merriam-Webster is optional; without a key, lookups use the free dictionary API.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DictionaryConfig {
    #[serde(default)]
    pub merriam_key: String,
}

impl DictionaryConfig {
    pub fn is_configured(&self) -> bool {
        !self.merriam_key.trim().is_empty()
    }
}

/// Reading state for one book.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    #[serde(flatten)]
    pub location: Location,
    #[serde(default)]
    pub percent: f32,
    #[serde(default)]
    pub finished: bool,
    #[serde(default)]
    pub updated_at: i64,
}

impl Progress {
    pub fn percent_label(&self) -> String {
        if self.finished {
            return "Finished".into();
        }

        if self.percent <= 0.0 {
            return "Not started".into();
        }

        format!("{}% read", self.percent.round() as u32)
    }
}

/// Reading theme. Sepia is the Play Books default and the reason it is first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReaderTheme {
    #[default]
    Sepia,
    Light,
    Dark,
}

/// Reader preferences, persisted with the library.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReaderPrefs {
    #[serde(default)]
    pub theme: ReaderTheme,
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    #[serde(default = "default_line_height")]
    pub line_height: f32,
    /// App-level screen dimming, 0–100. 100 is undimmed.
    #[serde(default = "default_brightness")]
    pub brightness: f32,
    /// Enter full screen when a book opens.
    #[serde(default)]
    pub auto_full_screen: bool,
}

pub const MIN_FONT_SIZE: f32 = 14.0;
pub const MAX_FONT_SIZE: f32 = 30.0;
pub const FONT_STEP: f32 = 1.0;
pub const MIN_BRIGHTNESS: f32 = 0.0;
pub const MAX_BRIGHTNESS: f32 = 100.0;
pub const BRIGHTNESS_STEP: f32 = 5.0;
pub const BRIGHTNESS_FINE_STEP: f32 = 1.0;
pub const BRIGHTNESS_FLOOR: f32 = 10.0;
pub const BRIGHTNESS_DIM: f32 = 0.95;

fn default_font_size() -> f32 {
    20.0
}

fn default_line_height() -> f32 {
    1.7
}

fn default_brightness() -> f32 {
    MAX_BRIGHTNESS
}

impl Default for ReaderPrefs {
    fn default() -> Self {
        Self {
            theme: ReaderTheme::default(),
            font_size: default_font_size(),
            line_height: default_line_height(),
            brightness: default_brightness(),
            auto_full_screen: false,
        }
    }
}

/// Google sign-in parameters. The user supplies their own OAuth client, because Google does
/// not hand desktop apps a Play Books scope.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GoogleConfig {
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "default_port")]
    pub port: u16,
}

pub const DEFAULT_PORT: u16 = 8976;

fn default_port() -> u16 {
    DEFAULT_PORT
}

impl GoogleConfig {
    pub fn is_configured(&self) -> bool {
        !self.client_id.trim().is_empty() && !self.client_secret.trim().is_empty()
    }

    pub fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}/oauth2callback", self.port)
    }
}

/// Library file format version, checked on load.
pub const LIBRARY_VERSION: u32 = 1;

/// On-disk library.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Library {
    pub version: u32,
    #[serde(default)]
    pub books: Vec<Book>,
    #[serde(default)]
    pub progress: std::collections::BTreeMap<BookId, Progress>,
    #[serde(default)]
    pub prefs: ReaderPrefs,
    #[serde(default)]
    pub google: GoogleConfig,
    #[serde(default)]
    pub remote: RemoteConfig,
    #[serde(default)]
    pub annotations: std::collections::BTreeMap<BookId, Vec<Highlight>>,
    #[serde(default)]
    pub dictionary: DictionaryConfig,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            version: LIBRARY_VERSION,
            books: Vec::new(),
            progress: std::collections::BTreeMap::new(),
            prefs: ReaderPrefs::default(),
            google: GoogleConfig::default(),
            remote: RemoteConfig::default(),
            annotations: std::collections::BTreeMap::new(),
            dictionary: DictionaryConfig::default(),
        }
    }
}

impl Library {
    pub fn book(&self, id: &BookId) -> Option<&Book> {
        self.books.iter().find(|b| &b.id == id)
    }

    pub fn book_mut(&mut self, id: &BookId) -> Option<&mut Book> {
        self.books.iter_mut().find(|b| &b.id == id)
    }

    pub fn progress(&self, id: &BookId) -> Progress {
        self.progress.get(id).cloned().unwrap_or_default()
    }

    pub fn finished_count(&self) -> usize {
        self.books
            .iter()
            .filter(|b| self.progress(&b.id).finished)
            .count()
    }

    pub fn highlights(&self, id: &BookId) -> &[Highlight] {
        self.annotations
            .get(id)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// Appends a highlight and returns its index in the book's list.
    pub fn add_highlight(&mut self, id: &BookId, highlight: Highlight) -> usize {
        let list = self.annotations.entry(id.clone()).or_default();
        list.push(highlight);
        list.len() - 1
    }

    /// Appends highlights and returns the first index, or `None` for an empty batch.
    pub fn add_highlights(&mut self, id: &BookId, highlights: Vec<Highlight>) -> Option<usize> {
        if highlights.is_empty() {
            return None;
        }
        let list = self.annotations.entry(id.clone()).or_default();
        let first = list.len();
        list.extend(highlights);
        Some(first)
    }

    pub fn set_highlight_note(&mut self, id: &BookId, index: usize, note: String) -> bool {
        let Some(highlight) = self
            .annotations
            .get_mut(id)
            .and_then(|list| list.get_mut(index))
        else {
            return false;
        };
        highlight.note = note;
        true
    }

    pub fn remove_highlight(&mut self, id: &BookId, index: usize) -> bool {
        let Some(list) = self.annotations.get_mut(id) else {
            return false;
        };
        if index >= list.len() {
            return false;
        }
        list.remove(index);
        if list.is_empty() {
            self.annotations.remove(id);
        }
        true
    }

    /// Most recently opened book with a file, for the Continue reading card.
    pub fn continue_reading(&self) -> Option<&Book> {
        self.books
            .iter()
            .filter(|b| b.file.is_some() && b.opened_at.is_some())
            .filter(|b| !self.progress(&b.id).finished)
            .max_by_key(|b| b.opened_at)
    }
}
