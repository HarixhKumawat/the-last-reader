//! Google Drive folder listing and EPUB download.

use serde::Deserialize;
use url::Url;

use super::{Entry, Listing, Request, Response, Wire, ensure_ok, is_epub};
use crate::error::{Error, Result};

pub const FILES: &str = "https://www.googleapis.com/drive/v3/files";
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
const EPUB_MIME: &str = "application/epub+zip";
const PAGE_SIZE: usize = 1_000;
const MAX_ENTRIES: usize = 1_000;

/// Lists one folder. Drive parents are ids; "root" is the signed-in My Drive.
pub fn list<W: Wire>(wire: &W, token: &str, parent: &str) -> Result<Listing> {
    let mut entries = Vec::new();
    let mut page_token: Option<String> = None;

    loop {
        let mut url = Url::parse(FILES).map_err(|error| Error::Http(error.to_string()))?;
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("q", &parent_query(parent))
                .append_pair("pageSize", &PAGE_SIZE.to_string())
                .append_pair("orderBy", "folder,name")
                .append_pair(
                    "fields",
                    "nextPageToken,files(id,name,mimeType,size,modifiedTime)",
                );
            if let Some(token) = &page_token {
                query.append_pair("pageToken", token);
            }
        }

        let response = wire.send(&Request::get(url.as_str()).bearer(token))?;
        let page: Page = serde_json::from_slice(&ensure_ok(response)?.body)?;
        entries.extend(page.files.into_iter().filter_map(entry));

        page_token = page.next_page_token.filter(|token| !token.is_empty());
        if page_token.is_none() || entries.len() >= MAX_ENTRIES {
            break;
        }
    }
    entries.truncate(MAX_ENTRIES);

    Ok(Listing { entries })
}

pub fn download<W: Wire>(wire: &W, token: &str, id: &str) -> Result<Response> {
    let mut url = Url::parse(FILES).map_err(|error| Error::Http(error.to_string()))?;
    url.path_segments_mut()
        .map_err(|_| Error::Http("Drive download URL is not a base".into()))?
        .push(id);
    url.query_pairs_mut().append_pair("alt", "media");

    wire.send(&Request::get(url.as_str()).bearer(token))
}

fn parent_query(parent: &str) -> String {
    let escaped = parent.replace('\\', "\\\\").replace('\'', "\\'");
    format!("'{escaped}' in parents and trashed = false")
}

fn entry(file: File) -> Option<Entry> {
    if file.id.is_empty() || file.name.is_empty() {
        return None;
    }

    let folder = file.mime_type == FOLDER_MIME;
    if !folder && file.mime_type != EPUB_MIME && !is_epub(&file.name) {
        return None;
    }

    Some(Entry {
        id: file.id,
        name: file.name,
        folder,
        size: file.size.and_then(|size| size.parse().ok()),
        modified: file.modified_time,
        link: None,
    })
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Page {
    files: Vec<File>,
    next_page_token: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct File {
    id: String,
    name: String,
    mime_type: String,
    size: Option<String>,
    modified_time: Option<String>,
}
