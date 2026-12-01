//! Packs an unzipped EPUB folder into one archive.
//!
//! ```text
//! Books/Tide/                  Tide.epub
//!   META-INF/container.xml  ──▶  mimetype (stored first)
//!   OEBPS/content.opf            META-INF/container.xml
//!   OEBPS/chapter.xhtml          OEBPS/content.opf
//!                                OEBPS/chapter.xhtml
//! ```
//!
//! Entry names sort and timestamps stay fixed, so re-importing the same folder
//! yields the same bytes and the content hash deduplicates it.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;

use crate::error::{Error, Result};

/// The file that marks a folder as an unpacked EPUB.
pub(crate) const CONTAINER: &str = "META-INF/container.xml";

const MIMETYPE: &str = "mimetype";
const MIMETYPE_BYTES: &[u8] = b"application/epub+zip";

/// True when `path` is a folder holding an unpacked EPUB.
pub(crate) fn is_exploded(path: impl AsRef<Path>) -> bool {
    let path = path.as_ref();
    path.is_dir() && path.join(CONTAINER).is_file()
}

/// Reads a zipped EPUB, or packs an unpacked folder, into one byte buffer.
pub(crate) fn read_source(path: impl AsRef<Path>) -> Result<Vec<u8>> {
    let path = path.as_ref();
    match path.is_dir() {
        true => pack_directory(path),
        false => Ok(std::fs::read(path)?),
    }
}

/// Packs a folder that contains `META-INF/container.xml`.
pub(crate) fn pack_directory(path: impl AsRef<Path>) -> Result<Vec<u8>> {
    let path = path.as_ref();
    if !is_exploded(path) {
        return Err(Error::Book(
            "not an unzipped EPUB: META-INF/container.xml is missing".into(),
        ));
    }

    let mut files = Vec::new();
    collect(path, path, &mut files)?;
    files.sort_by(|left, right| left.0.cmp(&right.0));

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));

    // The EPUB spec requires the mimetype entry first and uncompressed.
    zip.start_file(MIMETYPE, options(zip::CompressionMethod::Stored))?;
    zip.write_all(MIMETYPE_BYTES)?;

    for (name, source) in files {
        zip.start_file(name, options(zip::CompressionMethod::Deflated))?;
        zip.write_all(&std::fs::read(source)?)?;
    }

    zip.finish()
        .map(|cursor| cursor.into_inner())
        .map_err(|error| Error::Book(format!("could not pack EPUB folder: {error}")))
}

fn options(compression: zip::CompressionMethod) -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(compression)
        .last_modified_time(zip::DateTime::default())
}

/// Collects regular files as `(archive name, disk path)`, depth first.
fn collect(root: &Path, dir: &Path, files: &mut Vec<(String, PathBuf)>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        let name = entry.file_name();
        let name = name.to_string_lossy();

        // Finder and archive tools leave junk that must not change the content hash.
        if name.starts_with('.') || name == "__MACOSX" {
            continue;
        }

        // Symlinks could leave the folder; an EPUB must not depend on them.
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            collect(root, &path, files)?;
            continue;
        }
        if !file_type.is_file() {
            continue;
        }

        let relative = path
            .strip_prefix(root)
            .map_err(|_| Error::Book("EPUB folder walks outside itself".into()))?;
        if relative == Path::new(MIMETYPE) {
            continue;
        }

        let name = relative
            .to_str()
            .ok_or_else(|| Error::Book("EPUB folder has a non-UTF-8 file name".into()))?
            .replace('\\', "/");
        files.push((name, path));
    }

    Ok(())
}
