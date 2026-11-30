//! Dropbox folder listing and EPUB download through its JSON API.

use serde::Deserialize;
use serde_json::json;

use super::{Entry, Listing, Request, Response, Wire, ensure_ok, is_epub};
use crate::error::{Error, Result};

const LIST: &str = "https://api.dropboxapi.com/2/files/list_folder";
const CONTINUE: &str = "https://api.dropboxapi.com/2/files/list_folder/continue";
const DOWNLOAD: &str = "https://content.dropboxapi.com/2/files/download";
const PAGE_SIZE: usize = 500;
const MAX_ENTRIES: usize = 1_000;

pub fn list<W: Wire>(wire: &W, token: &str, path: &str) -> Result<Listing> {
    let body = serde_json::to_vec(&json!({
        "path": path,
        "recursive": false,
        "include_deleted": false,
        "limit": PAGE_SIZE,
    }))?;
    let mut entries = Vec::new();
    let mut page: Page = post(wire, token, LIST, body)?;

    loop {
        entries.extend(page.entries.into_iter().filter_map(entry));
        if !page.has_more || page.cursor.is_empty() || entries.len() >= MAX_ENTRIES {
            break;
        }

        let body = serde_json::to_vec(&json!({ "cursor": page.cursor }))?;
        page = post(wire, token, CONTINUE, body)?;
    }
    entries.truncate(MAX_ENTRIES);

    Ok(Listing { entries })
}

pub fn download<W: Wire>(wire: &W, token: &str, path: &str) -> Result<Response> {
    let arg = serde_json::to_string(&json!({ "path": path }))?;
    wire.send(
        &Request::post(DOWNLOAD, Vec::new())
            .bearer(token)
            .header("Dropbox-API-Arg", arg)
            .header("Content-Type", "application/octet-stream"),
    )
}

fn post<W: Wire>(wire: &W, token: &str, url: &str, body: Vec<u8>) -> Result<Page> {
    let response = wire.send(
        &Request::post(url, body)
            .bearer(token)
            .header("Content-Type", "application/json"),
    )?;
    serde_json::from_slice(&ensure_ok(response)?.body).map_err(Error::from)
}

fn entry(item: Item) -> Option<Entry> {
    let path = item.path_lower.or(item.path_display)?;
    if path.is_empty() || item.name.is_empty() {
        return None;
    }

    let folder = item.tag == "folder";
    if !folder && !is_epub(&item.name) {
        return None;
    }

    Some(Entry {
        id: path,
        name: item.name,
        folder,
        size: item.size,
        modified: item.client_modified,
        link: None,
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Page {
    entries: Vec<Item>,
    cursor: String,
    has_more: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Item {
    #[serde(rename = ".tag")]
    tag: String,
    name: String,
    path_lower: Option<String>,
    path_display: Option<String>,
    size: Option<u64>,
    client_modified: Option<String>,
}
