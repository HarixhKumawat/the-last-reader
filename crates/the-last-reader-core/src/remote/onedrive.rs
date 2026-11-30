//! OneDrive folder listing and EPUB download through Microsoft Graph.

use serde::Deserialize;
use serde_json::Value;
use url::Url;

use super::{Entry, Listing, Request, Response, Wire, ensure_ok, is_epub};
use crate::error::{Error, Result};

const GRAPH: &str = "https://graph.microsoft.com/v1.0/me/drive";
const EPUB_MIME: &str = "application/epub+zip";
const PAGE_SIZE: usize = 200;
const MAX_ENTRIES: usize = 1_000;

pub fn list<W: Wire>(wire: &W, token: &str, folder: &str) -> Result<Listing> {
    let mut entries = Vec::new();
    let mut url = children_url(folder)?;

    loop {
        let response = wire.send(&Request::get(&url).bearer(token))?;
        let page: Page = serde_json::from_slice(&ensure_ok(response)?.body)?;
        entries.extend(page.value.into_iter().filter_map(entry));

        match page.next_link.filter(|link| !link.is_empty()) {
            Some(link) if entries.len() < MAX_ENTRIES => url = link,
            _ => break,
        }
    }
    entries.truncate(MAX_ENTRIES);

    Ok(Listing { entries })
}

pub fn download<W: Wire>(wire: &W, token: &str, entry: &Entry) -> Result<Response> {
    if let Some(link) = &entry.link {
        return wire.send(&Request::get(link));
    }

    let url = format!("{GRAPH}/items/{}/content", entry.id);
    wire.send(&Request::get(url).bearer(token))
}

fn children_url(folder: &str) -> Result<String> {
    let mut url = Url::parse(GRAPH).map_err(|error| Error::Http(error.to_string()))?;
    {
        let mut path = url
            .path_segments_mut()
            .map_err(|_| Error::Http("Graph URL is not a base".into()))?;
        match folder {
            "" | "root" => {
                path.push("root");
            }
            id => {
                path.push("items");
                path.push(id);
            }
        }
        path.push("children");
    }
    url.query_pairs_mut()
        .append_pair(
            "$select",
            "id,name,size,lastModifiedDateTime,folder,file,@microsoft.graph.downloadUrl",
        )
        .append_pair("$top", &PAGE_SIZE.to_string());

    Ok(url.into())
}

fn entry(item: Item) -> Option<Entry> {
    if item.id.is_empty() || item.name.is_empty() {
        return None;
    }

    let folder = item.folder.is_some();
    let epub = item
        .file
        .as_ref()
        .is_some_and(|file| file.mime_type == EPUB_MIME)
        || is_epub(&item.name);
    if !folder && !epub {
        return None;
    }

    Some(Entry {
        id: item.id,
        name: item.name,
        folder,
        size: item.size,
        modified: item.last_modified,
        link: item.download_url,
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Page {
    value: Vec<Item>,
    #[serde(rename = "@odata.nextLink")]
    next_link: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Item {
    id: String,
    name: String,
    size: Option<u64>,
    #[serde(rename = "lastModifiedDateTime")]
    last_modified: Option<String>,
    folder: Option<Value>,
    file: Option<FileFacet>,
    #[serde(rename = "@microsoft.graph.downloadUrl")]
    download_url: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct FileFacet {
    mime_type: String,
}
