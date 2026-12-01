//! A folder on this computer: iCloud Drive, an external disk or a mounted NAS share.

use std::path::{Path, PathBuf};

use super::{Entry, Folder, FolderConfig, MAX_ENTRIES, Response, is_epub};
use crate::epub::{is_exploded, pack_directory};
use crate::error::{Error, Result};

pub fn root(config: &FolderConfig) -> Result<Folder> {
    let path = canonical_dir(&config.path)?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.display().to_string());

    Ok(Folder {
        id: path.to_string_lossy().into_owned(),
        name,
    })
}

pub fn list(config: &FolderConfig, folder: &str) -> Result<super::Listing> {
    let root = canonical_dir(&config.path)?;
    let dir = PathBuf::from(folder);
    let dir = std::fs::canonicalize(&dir)
        .map_err(|_| Error::Http("that folder is no longer available".into()))?;
    if !dir.starts_with(&root) {
        return Err(Error::Http(
            "the folder points outside the configured source".into(),
        ));
    }

    // The source may be one unpacked book rather than a shelf of books.
    if is_exploded(&dir) {
        return Ok(super::Listing {
            entries: vec![book_entry(&dir, None)],
        });
    }

    let mut entries = Vec::new();
    for item in std::fs::read_dir(&dir)? {
        let item = item?;
        let name = item.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }

        let metadata = item.metadata()?;
        let exploded = is_exploded(item.path());
        if metadata.is_dir() && !exploded {
            entries.push(Entry {
                id: item.path().to_string_lossy().into_owned(),
                name,
                folder: true,
                size: None,
                modified: None,
                link: None,
            });
        } else if exploded || is_epub(&name) {
            let size = metadata.is_file().then_some(metadata.len());
            entries.push(book_entry(&item.path(), size));
        }

        if entries.len() >= MAX_ENTRIES {
            break;
        }
    }

    Ok(super::Listing { entries })
}

/// An unpacked book looks like a folder on disk but imports like a file.
fn book_entry(path: &Path, size: Option<u64>) -> Entry {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.display().to_string());

    Entry {
        id: path.to_string_lossy().into_owned(),
        name,
        folder: false,
        size,
        modified: None,
        link: None,
    }
}

pub fn download(config: &FolderConfig, entry: &Entry) -> Result<Response> {
    let root = canonical_dir(&config.path)?;
    let path = std::fs::canonicalize(&entry.id)
        .map_err(|_| Error::Http("that book is no longer available".into()))?;
    if !path.starts_with(&root) {
        return Err(Error::Http(
            "the book points outside the configured source".into(),
        ));
    }

    let body = match path.is_dir() {
        true if is_exploded(&path) => pack_directory(&path)?,
        true => {
            return Err(Error::Http("that folder is not an unpacked EPUB".into()));
        }
        false if path.is_file() => std::fs::read(path)?,
        false => {
            return Err(Error::Http("that book is no longer available".into()));
        }
    };

    Ok(Response { status: 200, body })
}

fn canonical_dir(raw: &str) -> Result<PathBuf> {
    let path = expand(raw)?;
    let path = std::fs::canonicalize(&path)
        .map_err(|_| Error::Http("choose a folder that exists".into()))?;
    match path.is_dir() {
        true => Ok(path),
        false => Err(Error::Http("that path is not a folder".into())),
    }
}

fn expand(raw: &str) -> Result<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(Error::Http("choose a folder first".into()));
    }

    if raw == "~" {
        return dirs::home_dir().ok_or_else(|| Error::Http("no home folder".into()));
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        return dirs::home_dir()
            .map(|home| home.join(rest))
            .ok_or_else(|| Error::Http("no home folder".into()));
    }

    Ok(Path::new(raw).to_path_buf())
}
