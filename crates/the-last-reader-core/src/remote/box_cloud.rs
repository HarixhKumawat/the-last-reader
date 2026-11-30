//! Box folder listing and EPUB download. Root is folder `0`.

use serde::Deserialize;
use url::Url;

use super::{Entry, Listing, MAX_ENTRIES, Request, Response, Wire, ensure_ok, is_epub};
use crate::error::{Error, Result};

const API: &str = "https://api.box.com/2.0";
const PAGE_SIZE: usize = 1_000;
const FIELDS: &str = "id,type,name,size,modified_at";

pub fn list<W: Wire>(wire: &W, token: &str, folder: &str) -> Result<Listing> {
    let mut entries = Vec::new();
    let mut offset = 0;

    loop {
        let mut url = Url::parse(&format!("{API}/folders/{folder}/items"))
            .map_err(|error| Error::Http(error.to_string()))?;
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("limit", &PAGE_SIZE.to_string())
                .append_pair("offset", &offset.to_string())
                .append_pair("fields", FIELDS);
        }

        let response = wire.send(&Request::get(url.as_str()).bearer(token))?;
        let page: Page = serde_json::from_slice(&ensure_ok(response)?.body)?;
        let count = page.entries.len();
        entries.extend(page.entries.into_iter().filter_map(entry));
        offset += count;

        if count == 0 || offset >= page.total_count || entries.len() >= MAX_ENTRIES {
            break;
        }
    }
    entries.truncate(MAX_ENTRIES);

    Ok(Listing { entries })
}

pub fn download<W: Wire>(wire: &W, token: &str, id: &str) -> Result<Response> {
    wire.send(&Request::get(format!("{API}/files/{id}/content")).bearer(token))
}

fn entry(item: Item) -> Option<Entry> {
    if item.id.is_empty() || item.name.is_empty() {
        return None;
    }

    let folder = item.kind == "folder";
    if !folder && !is_epub(&item.name) {
        return None;
    }

    Some(Entry {
        id: item.id,
        name: item.name,
        folder,
        size: item.size,
        modified: item.modified_at,
        link: None,
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Page {
    total_count: usize,
    entries: Vec<Item>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Item {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    name: String,
    size: Option<u64>,
    modified_at: Option<String>,
}
