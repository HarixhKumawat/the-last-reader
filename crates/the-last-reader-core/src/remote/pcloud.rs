//! pCloud folder listing and EPUB download.
//!
//! pCloud has US and EU data centres. The OAuth redirect reports the account's host;
//! every API call must use that host, so the host travels inside [`Tokens`].

use serde::Deserialize;
use url::Url;

use super::{Entry, Listing, MAX_ENTRIES, Request, Response, Wire, ensure_ok, is_epub};
use crate::auth::Tokens;
use crate::error::{Error, Result};

pub const DEFAULT_HOST: &str = "api.pcloud.com";

pub fn list<W: Wire>(wire: &W, tokens: &Tokens, folder: &str) -> Result<Listing> {
    let mut url = api_url(tokens, "listfolder")?;
    url.query_pairs_mut().append_pair("folderid", folder);

    let response = wire.send(&Request::get(url.as_str()).bearer(&tokens.access_token))?;
    let page: Page = serde_json::from_slice(&ensure_ok(response)?.body)?;
    ensure_code(page.result, page.error.as_deref())?;

    let entries = page
        .metadata
        .and_then(|metadata| metadata.contents)
        .unwrap_or_default()
        .into_iter()
        .filter_map(entry)
        .take(MAX_ENTRIES)
        .collect();

    Ok(Listing { entries })
}

pub fn download<W: Wire>(wire: &W, tokens: &Tokens, id: &str) -> Result<Response> {
    let mut url = api_url(tokens, "getfilelink")?;
    url.query_pairs_mut().append_pair("fileid", id);

    let response = wire.send(&Request::get(url.as_str()).bearer(&tokens.access_token))?;
    let link: Link = serde_json::from_slice(&ensure_ok(response)?.body)?;
    ensure_code(link.result, link.error.as_deref())?;

    let host = link
        .hosts
        .first()
        .map(String::as_str)
        .filter(|host| !host.is_empty())
        .ok_or_else(|| Error::Http("pCloud returned no download host".into()))?;
    let host = match host.contains("://") {
        true => host.to_string(),
        false => format!("https://{host}"),
    };
    let path = match link.path.starts_with('/') {
        true => link.path,
        false => format!("/{}", link.path),
    };
    let url =
        Url::parse(&format!("{host}{path}")).map_err(|error| Error::Http(error.to_string()))?;

    wire.send(&Request::get(url.as_str()))
}

fn api_url(tokens: &Tokens, method: &str) -> Result<Url> {
    let host = tokens.api_host.as_deref().unwrap_or(DEFAULT_HOST);
    Url::parse(&format!("https://{host}/{method}")).map_err(|error| Error::Http(error.to_string()))
}

fn ensure_code(result: i64, error: Option<&str>) -> Result<()> {
    match result {
        0 => Ok(()),
        _ => Err(Error::Http(
            error
                .map(str::to_string)
                .unwrap_or_else(|| format!("pCloud error {result}")),
        )),
    }
}

fn entry(item: Item) -> Option<Entry> {
    if item.name.is_empty() {
        return None;
    }

    let folder = item.isfolder.unwrap_or(false);
    if !folder && !is_epub(&item.name) {
        return None;
    }

    let id = match folder {
        true => item.folderid?,
        false => item.fileid?,
    };

    Some(Entry {
        id: id.to_string(),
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
    result: i64,
    error: Option<String>,
    metadata: Option<Metadata>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Metadata {
    contents: Option<Vec<Item>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Item {
    name: String,
    isfolder: Option<bool>,
    folderid: Option<u64>,
    fileid: Option<u64>,
    size: Option<u64>,
    modified: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Link {
    result: i64,
    error: Option<String>,
    hosts: Vec<String>,
    path: String,
}
