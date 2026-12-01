//! The library on disk.
//!
//! ```text
//! <data>/The Last Reader/
//!   library.json      books, progress, reader prefs, Google config
//!   config.json       OAuth client + API key (0600)
//!   tokens.json       Google tokens (0600)
//!   books/<hash>.epub
//!   covers/<id>.<ext>
//! ```
//!
//! Writes are atomic: a crash leaves the previous library intact.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::epub::Epub;
use crate::error::{Error, Result};
use crate::model::{
    Book, BookId, BookSource, DictionaryConfig, GoogleConfig, Highlight, LIBRARY_VERSION, Library,
    Location, Progress, ReaderPrefs, now_secs,
};
use crate::remote::RemoteConfig;

pub const LIBRARY_FILE: &str = "library.json";
pub const BOOKS_DIR: &str = "books";
pub const COVERS_DIR: &str = "covers";
pub const APP_DIR: &str = "The Last Reader";
pub const LEGACY_APP_DIR: &str = "PlayBooks";

/// Metadata for a book that has no local file yet, or is being imported.
#[derive(Clone, Debug, Default)]
pub struct BookDraft {
    pub title: String,
    pub authors: Vec<String>,
    pub description: Option<String>,
    pub publisher: Option<String>,
    pub published: Option<String>,
    pub language: Option<String>,
    pub page_count: Option<u32>,
    pub drm: bool,
    pub source: BookSource,
    pub google_id: Option<String>,
    pub cover: Option<(Vec<u8>, String)>,
}

/// Result of an import: the stored book and whether it was new.
#[derive(Clone, Debug)]
pub struct Imported {
    pub id: BookId,
    pub added: bool,
}

/// Owns `library.json` and the files beside it.
pub struct Store {
    root: PathBuf,
    library: Library,
}

impl Store {
    /// The platform data folder: `~/Library/Application Support/The Last Reader` on macOS.
    pub fn default_root() -> PathBuf {
        data_dir().join(APP_DIR)
    }

    /// The pre-rename data folder. Kept so an existing shelf survives the rename.
    pub fn legacy_root() -> PathBuf {
        data_dir().join(LEGACY_APP_DIR)
    }

    /// Opens the platform data folder, adopting a `PlayBooks` library on first launch.
    pub fn bootstrap_root() -> PathBuf {
        adopt_root(&Self::default_root(), &Self::legacy_root())
    }

    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        std::fs::create_dir_all(root.join(BOOKS_DIR))?;
        std::fs::create_dir_all(root.join(COVERS_DIR))?;

        let path = root.join(LIBRARY_FILE);
        let library = if path.exists() {
            let text = std::fs::read_to_string(&path)?;
            let library: Library = serde_json::from_str(&text)?;
            if library.version != LIBRARY_VERSION {
                return Err(Error::Book(format!(
                    "library version {} is newer than this app",
                    library.version
                )));
            }
            library
        } else {
            Library::default()
        };

        Ok(Self { root, library })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn library(&self) -> &Library {
        &self.library
    }

    pub fn books(&self) -> &[Book] {
        &self.library.books
    }

    pub fn book(&self, id: &BookId) -> Option<&Book> {
        self.library.book(id)
    }

    pub fn progress(&self, id: &BookId) -> Progress {
        self.library.progress(id)
    }

    pub fn prefs(&self) -> &ReaderPrefs {
        &self.library.prefs
    }

    pub fn google_config(&self) -> &GoogleConfig {
        &self.library.google
    }

    pub fn remote_config(&self) -> &RemoteConfig {
        &self.library.remote
    }

    pub fn dictionary_config(&self) -> &DictionaryConfig {
        &self.library.dictionary
    }

    pub fn highlights(&self, id: &BookId) -> &[Highlight] {
        self.library.highlights(id)
    }

    /// Appends a highlight and returns its index in the book's list.
    pub fn add_highlight(&mut self, id: &BookId, highlight: Highlight) -> Result<usize> {
        let index = self.library.add_highlight(id, highlight);
        self.save()?;
        Ok(index)
    }

    /// Appends highlights in one write and returns the first index.
    pub fn add_highlights(
        &mut self,
        id: &BookId,
        highlights: Vec<Highlight>,
    ) -> Result<Option<usize>> {
        let first = self.library.add_highlights(id, highlights);
        if first.is_some() {
            self.save()?;
        }
        Ok(first)
    }

    pub fn set_highlight_note(&mut self, id: &BookId, index: usize, note: String) -> Result<bool> {
        let changed = self.library.set_highlight_note(id, index, note);
        if changed {
            self.save()?;
        }
        Ok(changed)
    }

    pub fn remove_highlight(&mut self, id: &BookId, index: usize) -> Result<bool> {
        let removed = self.library.remove_highlight(id, index);
        if removed {
            self.save()?;
        }
        Ok(removed)
    }

    pub fn set_prefs(&mut self, prefs: ReaderPrefs) -> Result<()> {
        self.library.prefs = prefs;
        self.save()
    }

    pub fn set_google_config(&mut self, config: GoogleConfig) -> Result<()> {
        self.library.google = config;
        self.save()
    }

    pub fn set_remote_config(&mut self, config: RemoteConfig) -> Result<()> {
        self.library.remote = config;
        self.save()
    }

    pub fn set_dictionary_config(&mut self, config: DictionaryConfig) -> Result<()> {
        self.library.dictionary = config;
        self.save()
    }

    /// Path of a book's EPUB, when it has been downloaded or imported.
    pub fn file_path(&self, book: &Book) -> Option<PathBuf> {
        book.file
            .as_ref()
            .map(|name| self.root.join(BOOKS_DIR).join(name))
    }

    pub fn cover_path(&self, book: &Book) -> Option<PathBuf> {
        book.cover
            .as_ref()
            .map(|name| self.root.join(COVERS_DIR).join(name))
    }

    /// Imports a file or an unzipped EPUB folder, deduplicating by content hash.
    pub fn import_epub(&mut self, path: impl AsRef<Path>) -> Result<Imported> {
        let bytes = crate::epub::read_source(path)?;
        self.import_bytes(bytes)
    }

    /// Imports EPUB bytes from a download or drop.
    pub fn import_bytes(&mut self, bytes: Vec<u8>) -> Result<Imported> {
        let hash = content_id(&bytes);
        if self.library.book(&hash).is_some() {
            return Ok(Imported {
                id: hash,
                added: false,
            });
        }

        let epub = Epub::from_bytes(bytes.clone())?;
        let draft = draft_from_epub(&epub);
        let file_name = format!("{}.epub", file_stem(&hash));
        std::fs::write(self.root.join(BOOKS_DIR).join(&file_name), &bytes)?;

        let cover = draft.cover.as_ref().map(|(bytes, ext)| {
            let name = format!("{}.{ext}", file_stem(&hash));
            (name, bytes.clone())
        });
        if let Some((name, bytes)) = &cover {
            std::fs::write(self.root.join(COVERS_DIR).join(name), bytes)?;
        }

        let book = Book {
            id: hash.clone(),
            title: draft.title,
            authors: draft.authors,
            description: draft.description,
            publisher: draft.publisher,
            published: draft.published,
            language: draft.language,
            page_count: draft.page_count,
            file: Some(file_name),
            cover: cover.map(|(name, _)| name),
            source: BookSource::Imported,
            google_id: None,
            drm: draft.drm,
            added_at: now_secs(),
            opened_at: None,
        };
        self.library.books.push(book);
        self.save()?;
        Ok(Imported {
            id: hash,
            added: true,
        })
    }

    /// Inserts or refreshes a Google Books catalog entry. Local file and progress survive.
    pub fn upsert_catalog(&mut self, volume_id: &str, draft: BookDraft) -> Result<BookId> {
        let existing = self
            .library
            .books
            .iter()
            .position(|b| b.google_id.as_deref() == Some(volume_id));

        let id = match existing {
            Some(index) => {
                let book = &mut self.library.books[index];
                book.title = draft.title;
                book.authors = draft.authors;
                book.description = draft.description;
                book.publisher = draft.publisher;
                book.published = draft.published;
                book.language = draft.language;
                book.page_count = draft.page_count;
                if book.file.is_none() {
                    book.drm = draft.drm;
                }
                book.id.clone()
            }
            None => {
                let id = BookId::google(volume_id);
                self.library.books.push(Book {
                    id: id.clone(),
                    title: draft.title,
                    authors: draft.authors,
                    description: draft.description,
                    publisher: draft.publisher,
                    published: draft.published,
                    language: draft.language,
                    page_count: draft.page_count,
                    file: None,
                    cover: None,
                    source: BookSource::GooglePlay,
                    google_id: Some(volume_id.to_string()),
                    drm: draft.drm,
                    added_at: now_secs(),
                    opened_at: None,
                });
                id
            }
        };

        if let Some((bytes, ext)) = &draft.cover {
            self.write_cover(&id, bytes, ext)?;
        }
        self.save()?;
        Ok(id)
    }

    /// Attaches EPUB bytes to a catalog entry, merging into an identical import when present.
    pub fn attach_file(&mut self, id: &BookId, bytes: Vec<u8>) -> Result<BookId> {
        let epub = Epub::from_bytes(bytes.clone())?;
        let hash = content_id(&bytes);

        // The same file may already sit in the library under its import id.
        if let Some(local) = self.library.books.iter().position(|b| b.id == hash) {
            if self.library.books[local].id == *id {
                return Ok(id.clone());
            }

            let google_id = self.library.book(id).and_then(|b| b.google_id.clone());
            let progress = self.library.progress.get(id).cloned();
            if let Some(book) = self.library.books.get_mut(local) {
                book.google_id = google_id;
                book.drm = epub.is_drm();
            }
            if let Some(progress) = progress {
                self.library.progress.insert(hash.clone(), progress);
            }
            self.library.books.retain(|b| &b.id != id);
            self.library.progress.remove(id);
            self.save()?;
            return Ok(hash);
        }

        let file_name = format!("{}.epub", file_stem(&hash));
        std::fs::write(self.root.join(BOOKS_DIR).join(&file_name), &bytes)?;
        let book = self
            .library
            .book_mut(id)
            .ok_or_else(|| Error::Book(format!("no book with id {id}")))?;
        book.file = Some(file_name);
        book.drm = epub.is_drm();
        if book.title.trim().is_empty() {
            book.title = epub.title().to_string();
        }
        if book.authors.is_empty() {
            book.authors = epub.authors().to_vec();
        }
        self.save()?;
        Ok(id.clone())
    }

    /// Writes a cover downloaded from a catalog thumbnail.
    pub fn save_cover(&mut self, id: &BookId, bytes: &[u8], ext: &str) -> Result<()> {
        self.write_cover(id, bytes, ext)?;
        self.save()
    }

    fn write_cover(&mut self, id: &BookId, bytes: &[u8], ext: &str) -> Result<()> {
        let name = format!("{}.{}", file_stem(id), ext);
        std::fs::write(self.root.join(COVERS_DIR).join(&name), bytes)?;
        if let Some(book) = self.library.book_mut(id) {
            book.cover = Some(name);
        }
        Ok(())
    }

    /// Records a reader position. Percent is the whole-book percentage, 0–100.
    pub fn save_progress(&mut self, id: &BookId, location: Location, percent: f32) -> Result<()> {
        let finished = percent >= 99.5;
        let progress = Progress {
            location,
            percent: percent.clamp(0.0, 100.0),
            finished,
            updated_at: now_secs(),
        };
        self.library.progress.insert(id.clone(), progress);
        self.save()
    }

    pub fn mark_opened(&mut self, id: &BookId) -> Result<()> {
        let now = now_secs();
        if let Some(book) = self.library.book_mut(id) {
            book.opened_at = Some(now);
        }
        self.save()
    }

    pub fn remove(&mut self, id: &BookId) -> Result<()> {
        if let Some(book) = self.library.book(id).cloned() {
            if let Some(path) = self.file_path(&book) {
                let _ = std::fs::remove_file(path);
            }
            if let Some(path) = self.cover_path(&book) {
                let _ = std::fs::remove_file(path);
            }
        }
        self.library.books.retain(|b| &b.id != id);
        self.library.progress.remove(id);
        self.save()
    }

    pub fn save(&self) -> Result<()> {
        let path = self.root.join(LIBRARY_FILE);
        let temp = self.root.join(format!("{LIBRARY_FILE}.tmp"));
        let text = serde_json::to_vec_pretty(&self.library)?;
        std::fs::write(&temp, text)?;
        if std::fs::rename(&temp, &path).is_err() {
            let _ = std::fs::remove_file(&path);
            std::fs::rename(&temp, &path)?;
        }
        restrict(&path)?;
        Ok(())
    }
}

/// The file holds OAuth client credentials and an API key, so owner-only permissions.
#[cfg(unix)]
fn restrict(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}

#[cfg(not(unix))]
fn restrict(_: &Path) -> Result<()> {
    Ok(())
}

fn draft_from_epub(epub: &Epub) -> BookDraft {
    BookDraft {
        title: epub.title().to_string(),
        authors: epub.authors().to_vec(),
        description: epub.description().map(str::to_string),
        publisher: epub.publisher().map(str::to_string),
        published: epub.published().map(str::to_string),
        language: epub.language().map(str::to_string),
        page_count: None,
        drm: epub.is_drm(),
        source: BookSource::Imported,
        google_id: None,
        cover: epub.cover(),
    }
}

/// Content id: the first 32 hex characters of SHA-256. Long enough to never collide here.
fn content_id(bytes: &[u8]) -> BookId {
    let digest = Sha256::digest(bytes);
    let hex = format!("{digest:x}");
    BookId::new(&hex[..32])
}

fn file_stem(id: &BookId) -> String {
    id.as_str().replace(':', "_")
}

fn data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// Moves an old library into the new folder when the new one does not exist yet.
/// A failed rename keeps the old path in use instead of starting with an empty shelf.
fn adopt_root(new: &Path, old: &Path) -> PathBuf {
    if new.exists() || !old.is_dir() {
        return new.to_path_buf();
    }

    match std::fs::rename(old, new) {
        Ok(()) => new.to_path_buf(),
        Err(_) => old.to_path_buf(),
    }
}

#[cfg(test)]
mod tests;
