//! Yandex Disk folder listing and EPUB download.

use serde::Deserialize;
use url::Url;

use super::{Entry, Listing, MAX_ENTRIES, Request, Response, Wire, ensure_ok, is_epub};
use crate::error::{Error, Result};

const API: &str = "https://cloud-api.yandex.net/v1/disk";
const PAGE_SIZE: usize = 1_000;

pub fn list<W: Wire>(wire: &W, token: &str, folder: &str) -> Result<Listing> {
    let mut entries = Vec::new();
    let mut offset = 0u64;

    loop {
        let mut url = Url::parse(&format!("{API}/resources"))
            .map_err(|error| Error::Http(error.to_string()))?;
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("path", folder)
                .append_pair("limit", &PAGE_SIZE.to_string())
                .append_pair("offset", &offset.to_string());
        }

        let response = wire.send(&Request::get(url.as_str()).oauth(token))?;
        let page: Page = serde_json::from_slice(&ensure_ok(response)?.body)?;
        let embedded = page.embedded.unwrap_or_default();
        let count = embedded.items.len();
        entries.extend(embedded.items.into_iter().filter_map(entry));
        offset += count as u64;

        if count == 0 || offset >= embedded.total || entries.len() >= MAX_ENTRIES {
            break;
        }
    }
    entries.truncate(MAX_ENTRIES);

    Ok(Listing { entries })
}

pub fn download<W: Wire>(wire: &W, token: &str, entry: &Entry) -> Result<Response> {
    if let Some(link) = &entry.link {
        return wire.send(&Request::get(link));
    }

    let mut url = Url::parse(&format!("{API}/resources/download"))
        .map_err(|error| Error::Http(error.to_string()))?;
    url.query_pairs_mut().append_pair("path", &entry.id);

    let response = wire.send(&Request::get(url.as_str()).oauth(token))?;
    let link: Link = serde_json::from_slice(&ensure_ok(response)?.body)?;
    let href = Url::parse(&link.href).map_err(|error| Error::Http(error.to_string()))?;
    if !matches!(href.scheme(), "http" | "https") {
        return Err(Error::Http(
            "Yandex returned a non-HTTP download link".into(),
        ));
    }

    wire.send(&Request::get(href.as_str()))
}

fn entry(item: Item) -> Option<Entry> {
    if item.name.is_empty() || item.path.is_empty() {
        return None;
    }

    let folder = item.kind == "dir";
    if !folder && !is_epub(&item.name) {
        return None;
    }

    Some(Entry {
        id: item.path,
        name: item.name,
        folder,
        size: item.size,
        modified: item.modified,
        link: None,
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Page {
    #[serde(rename = "_embedded")]
    embedded: Option<Embedded>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Embedded {
    items: Vec<Item>,
    total: u64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Item {
    name: String,
    path: String,
    #[serde(rename = "type")]
    kind: String,
    size: Option<u64>,
    modified: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Link {
    href: String,
}
