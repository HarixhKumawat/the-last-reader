//! EPUB package access, backed by `rbook`.
//!
//! `rbook` owns the archive: container, OPF, metadata, manifest, spine, TOC, cover and
//! resource retrieval. This module adds what a reader needs beyond that — block-level XHTML,
//! DRM detection and a stable chapter list.
//!
//! ```text
//! rbook::Epub ──▶ spine ──▶ ChapterInfo { title, href }
//!      │                          │
//!      │                          ▼
//!      │                   read_resource_str
//!      │                          │
//!      │                    xhtml::parse_chapter
//!      │                          ▼
//!      └── manifest/cover ──▶  Vec<Block>
//! ```

pub(crate) mod entities;
mod pack;
mod xhtml;

use std::io::Cursor;
use std::path::Path;

use crate::error::{Error, Result};

pub(crate) use pack::{is_exploded, pack_directory, read_source};
pub use xhtml::{Block, InlineSpan, TextKind};

/// Where the package's encryption document lives inside the archive.
const ENCRYPTION: &str = "META-INF/encryption.xml";

/// Image extensions that mean a font was merely obfuscated, not DRM-locked.
const FONT_EXTENSIONS: [&str; 4] = ["ttf", "otf", "woff", "woff2"];

/// A parsed chapter header, cheap to hold while the body loads on demand.
#[derive(Clone, Debug, PartialEq)]
pub struct ChapterInfo {
    pub index: usize,
    pub title: String,
    pub href: String,
}

/// A chapter's renderable blocks.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Chapter {
    pub blocks: Vec<Block>,
}

/// Cached metadata, so callers get plain values without rbook lifetimes.
#[derive(Clone, Debug, Default)]
struct Meta {
    title: String,
    authors: Vec<String>,
    language: Option<String>,
    description: Option<String>,
    publisher: Option<String>,
    published: Option<String>,
}

/// One EPUB file. `rbook` holds the archive; chapters parse on demand.
pub struct Epub {
    inner: rbook::Epub,
    meta: Meta,
    chapters: Vec<ChapterInfo>,
    sections: Vec<Section>,
    cover: Option<(Vec<u8>, String)>,
    drm: bool,
}

/// Anchor range for a chapter carved out of a larger XHTML file.
#[derive(Clone, Debug, Default)]
struct Section {
    start: Option<String>,
    end: Option<String>,
}

impl std::fmt::Debug for Epub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Epub")
            .field("title", &self.meta.title)
            .field("chapters", &self.chapters.len())
            .field("drm", &self.drm)
            .finish()
    }
}

impl Epub {
    /// Reads and parses a zipped EPUB, or an unzipped EPUB folder.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::from_bytes(read_source(path)?)
    }

    /// Parses EPUB bytes, as downloaded or imported.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self> {
        // Detect encryption before rbook consumes the buffer. rbook reads content lazily.
        let drm = has_drm(&bytes);
        let inner = rbook::Epub::read(Cursor::new(bytes))
            .map_err(|error| Error::Book(format!("not an EPUB: {error}")))?;

        let meta = read_meta(&inner);
        let (chapters, sections) = read_structure(&inner);
        let cover = read_cover(&inner);

        Ok(Self {
            inner,
            meta,
            chapters,
            sections,
            cover,
            drm,
        })
    }

    pub fn title(&self) -> &str {
        &self.meta.title
    }

    pub fn authors(&self) -> &[String] {
        &self.meta.authors
    }

    pub fn language(&self) -> Option<&str> {
        self.meta.language.as_deref()
    }

    pub fn description(&self) -> Option<&str> {
        self.meta.description.as_deref()
    }

    pub fn publisher(&self) -> Option<&str> {
        self.meta.publisher.as_deref()
    }

    pub fn published(&self) -> Option<&str> {
        self.meta.published.as_deref()
    }

    /// True when the archive encrypts content. Obfuscated fonts alone do not count.
    pub fn is_drm(&self) -> bool {
        self.drm
    }

    pub fn chapters(&self) -> Vec<ChapterInfo> {
        self.chapters.clone()
    }

    /// Loads and converts one spine item into blocks.
    pub fn chapter(&self, index: usize) -> Result<Chapter> {
        let item = self
            .chapters
            .get(index)
            .ok_or_else(|| Error::Book(format!("chapter {index} out of range")))?;
        let html = self.read_text(&item.href)?;
        let section = self.sections.get(index).cloned().unwrap_or_default();
        Ok(Chapter {
            blocks: xhtml::parse_section(
                &html,
                &item.href,
                section.start.as_deref(),
                section.end.as_deref(),
            ),
        })
    }

    /// Reads any archive resource by path.
    pub fn resource(&self, href: &str) -> Result<Vec<u8>> {
        self.inner
            .read_resource_bytes(href)
            .map_err(|error| Error::Book(format!("EPUB resource {href}: {error}")))
    }

    /// Reads a resource and reports its media type from the manifest when known.
    pub fn resource_type(&self, href: &str) -> Option<String> {
        self.entry(href)
            .map(|entry| entry.kind().as_str().to_string())
    }

    /// Cover bytes and a file extension chosen from the media type or path.
    pub fn cover(&self) -> Option<(Vec<u8>, String)> {
        self.cover.clone()
    }

    fn read_text(&self, href: &str) -> Result<String> {
        self.inner
            .read_resource_str(href)
            .map_err(|error| Error::Book(format!("EPUB content {href}: {error}")))
    }

    fn entry(&self, href: &str) -> Option<rbook::epub::manifest::EpubManifestEntry<'_>> {
        self.inner.manifest().iter().find(|entry| {
            let path = entry.href().path().decode();
            path == href
        })
    }
}

fn read_meta(epub: &rbook::Epub) -> Meta {
    let metadata = epub.metadata();
    let title = metadata
        .title()
        .map(|title| clean_text(title.value()))
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| "Untitled".into());

    let authors: Vec<String> = metadata
        .creators()
        .map(|creator| clean_text(creator.value()))
        .filter(|author| !author.is_empty())
        .collect();

    Meta {
        title,
        authors,
        language: metadata
            .language()
            .map(|language| language.value().to_string()),
        description: metadata
            .description()
            .map(|entry| xhtml::plain_text(entry.value())),
        publisher: metadata
            .publishers()
            .next()
            .map(|publisher| clean_text(publisher.value())),
        published: metadata.published().map(|date| date.date().to_string()),
    }
}

fn read_structure(epub: &rbook::Epub) -> (Vec<ChapterInfo>, Vec<Section>) {
    let spine: Vec<(String, String)> = epub
        .spine()
        .iter()
        .filter(|item| item.is_linear())
        .filter_map(|item| item.manifest_entry())
        .filter(|entry| is_readable(entry.media_type()))
        .filter(|entry| !entry.properties().iter().any(|property| property == "nav"))
        .map(|entry| {
            let href = entry.href().path().decode().into_owned();
            (href, String::new())
        })
        .collect();

    if spine.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let labels = toc_labels(epub);
    let targets = toc_targets(epub, &spine, &labels);

    if targets.len() >= spine.len() {
        return sections_from_targets(targets);
    }

    let chapters = spine
        .into_iter()
        .enumerate()
        .map(|(index, (href, _))| ChapterInfo {
            index,
            title: labels
                .get(&href)
                .cloned()
                .unwrap_or_else(|| format!("Chapter {}", index + 1)),
            href,
        })
        .collect::<Vec<_>>();
    let sections = chapters.iter().map(|_| Section::default()).collect();
    (chapters, sections)
}

/// First TOC label for each readable file, for spine-order fallback.
fn toc_labels(epub: &rbook::Epub) -> std::collections::HashMap<String, String> {
    let mut labels = std::collections::HashMap::new();
    let Some(root) = epub.toc().contents() else {
        return labels;
    };

    for entry in root.flatten() {
        let Some(item) = entry.manifest_entry() else {
            continue;
        };
        let href = item.href().path().decode().into_owned();
        let label = clean_text(entry.label());
        if !label.is_empty() {
            labels.entry(href).or_insert(label);
        }
    }
    labels
}

#[derive(Clone)]
struct Target {
    title: String,
    href: String,
    anchor: Option<String>,
}

/// TOC entries that point inside the readable spine. Anchorless parents of anchored
/// children are dropped so a part heading does not duplicate its chapters.
fn toc_targets(
    epub: &rbook::Epub,
    spine: &[(String, String)],
    _labels: &std::collections::HashMap<String, String>,
) -> Vec<Target> {
    let readable: std::collections::HashMap<&str, ()> =
        spine.iter().map(|(href, _)| (href.as_str(), ())).collect();
    let Some(root) = epub.toc().contents() else {
        return Vec::new();
    };

    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for entry in root.flatten() {
        let Some(item) = entry.manifest_entry() else {
            continue;
        };
        let href = item.href().path().decode().into_owned();
        if !readable.contains_key(href.as_str()) {
            continue;
        }

        let title = clean_text(entry.label());
        if title.is_empty() {
            continue;
        }

        let anchor = entry
            .href()
            .and_then(|href| href.fragment())
            .map(decode_fragment)
            .filter(|anchor| !anchor.is_empty());
        if !seen.insert((href.clone(), anchor.clone())) {
            continue;
        }
        found.push(Target {
            title,
            href,
            anchor,
        });
    }

    let mut per_href: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for target in &found {
        *per_href.entry(target.href.clone()).or_default() += 1;
    }

    found
        .into_iter()
        .filter(|target| {
            let count = per_href.get(&target.href).copied().unwrap_or(0);
            !(count > 1 && target.anchor.is_none())
        })
        .collect()
}

fn sections_from_targets(targets: Vec<Target>) -> (Vec<ChapterInfo>, Vec<Section>) {
    let mut chapters = Vec::with_capacity(targets.len());
    let mut sections = Vec::with_capacity(targets.len());
    let mut part: Option<String> = None;

    for (index, target) in targets.iter().enumerate() {
        let end = targets
            .iter()
            .skip(index + 1)
            .find(|next| next.href == target.href)
            .and_then(|next| next.anchor.clone());

        let title = match is_part(&target.title) {
            true => {
                part = Some(target.title.clone());
                target.title.clone()
            }
            false => match &part {
                Some(part) => format!("{part} · {}", target.title),
                None => target.title.clone(),
            },
        };

        chapters.push(ChapterInfo {
            index,
            title,
            href: target.href.clone(),
        });
        sections.push(Section {
            start: target.anchor.clone(),
            end,
        });
    }

    (chapters, sections)
}

fn is_part(title: &str) -> bool {
    let lower = title.to_lowercase();
    lower.starts_with("part ") || lower.starts_with("book ") || lower.starts_with("volume ")
}

fn decode_fragment(fragment: &str) -> String {
    percent_encoding::percent_decode_str(fragment)
        .decode_utf8_lossy()
        .into_owned()
}

fn read_cover(epub: &rbook::Epub) -> Option<(Vec<u8>, String)> {
    let entry = epub.manifest().cover_image()?;
    let bytes = entry.read_bytes().ok()?;
    let ext = match entry.kind().subtype() {
        "jpeg" => "jpg".to_string(),
        subtype if !subtype.is_empty() => subtype.to_string(),
        _ => entry
            .href()
            .path()
            .extension()
            .unwrap_or("jpg")
            .to_lowercase(),
    };
    Some((bytes, ext))
}

fn is_readable(media_type: &str) -> bool {
    matches!(
        media_type,
        "application/xhtml+xml" | "text/html" | "image/svg+xml"
    )
}

/// Checks the encryption document: font obfuscation is normal, anything else is DRM.
fn has_drm(bytes: &[u8]) -> bool {
    use std::io::{Cursor, Read};

    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return false;
    };
    let Ok(mut entry) = archive.by_name(ENCRYPTION) else {
        return false;
    };
    let mut encrypted = Vec::new();
    if entry.read_to_end(&mut encrypted).is_err() {
        return true;
    }

    let text = String::from_utf8_lossy(&encrypted);
    let Ok(doc) = roxmltree::Document::parse(&text) else {
        return true;
    };

    doc.descendants()
        .filter(|n| n.tag_name().name() == "CipherReference")
        .filter_map(|n| n.attribute("URI"))
        .any(|uri| {
            let path = normalize_path(uri);
            let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
            !FONT_EXTENSIONS.contains(&ext.as_str())
        })
}

pub(crate) fn clean_text(text: impl AsRef<str>) -> String {
    let mut out = String::new();
    let mut space = false;
    for ch in text.as_ref().chars() {
        if ch.is_whitespace() {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        out.push(ch);
        space = false;
    }
    out
}

fn parent_dir(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/"),
        None => String::new(),
    }
}

/// Resolves an image href against its chapter, then normalizes it.
pub(crate) fn resolve_href(base_dir: &str, href: &str) -> String {
    let without_fragment = href.split(['#', '?']).next().unwrap_or(href);
    if without_fragment.starts_with('/') {
        return normalize_path(without_fragment);
    }
    normalize_path(&format!("{base_dir}{without_fragment}"))
}

/// Decodes percent escapes, folds `\` into `/` and resolves `.` and `..`.
pub(crate) fn normalize_path(path: &str) -> String {
    let decoded = percent_encoding::percent_decode_str(path)
        .decode_utf8_lossy()
        .into_owned();
    let absolute = decoded.starts_with('/');
    let slashed = decoded.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for part in slashed.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }

    let joined = parts.join("/");
    match absolute {
        true => format!("/{joined}"),
        false => joined,
    }
}

/// A plain description for the book detail panel.
pub fn plain_text(html: &str) -> String {
    xhtml::plain_text(html)
}

#[cfg(test)]
mod tests;
