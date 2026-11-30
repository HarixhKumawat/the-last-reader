//! Server folders: WebDAV PROPFIND first, then a plain HTTP directory index.
//!
//! ```text
//! list(folder) ──PROPFIND──▶ 207 Multi-Status ──▶ WebDAV entries
//!       │                          │ not 207
//!       └────────GET autoindex ◀───┘
//! ```
//!
//! Both formats are reduced to folders and EPUB links. Only URLs on the configured origin
//! are kept, so a Basic credential never travels to a third-party link.

use std::collections::HashSet;

use html5ever::ParseOpts;
use html5ever::tendril::TendrilSink;
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use roxmltree::Document;
use url::Url;

use super::{
    Entry, Folder, Listing, Request, Response, ServerConfig, Wire, basic_auth, ensure_ok, is_epub,
};
use crate::error::{Error, Result};

const MAX_ENTRIES: usize = 1_000;

pub fn root(config: &ServerConfig) -> Result<Folder> {
    let url = dir_url(config.url.trim())?;
    let name = display_name(&url);
    Ok(Folder {
        id: url.into(),
        name,
    })
}

pub fn list<W: Wire>(wire: &W, config: &ServerConfig, folder: &str) -> Result<Listing> {
    let url = dir_url(folder)?;
    let auth = basic_auth(config);

    // A server without WebDAV answers 405, 501 or 403; any non-207 reply falls back to its index.
    if let Ok(probe) = wire.send(&authorized(Request::propfind(url.as_str()), &auth))
        && probe.status == 207
    {
        return parse_dav(&probe.body, &url);
    }

    let response = wire.send(&authorized(Request::get(url.as_str()), &auth))?;
    parse_index(&ensure_ok(response)?.body, &url)
}

pub fn download<W: Wire>(wire: &W, config: &ServerConfig, entry: &Entry) -> Result<Response> {
    let raw = entry.link.as_deref().unwrap_or(&entry.id);
    let url = Url::parse(raw).map_err(|error| Error::Http(error.to_string()))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Error::Http(
            "the download carried its own credentials".into(),
        ));
    }
    let base = dir_url(config.url.trim())?;
    if !same_origin(&base, &url) {
        return Err(Error::Http(
            "the download points outside the configured server".into(),
        ));
    }

    wire.send(&authorized(Request::get(url.as_str()), &basic_auth(config)))
}

fn dir_url(raw: &str) -> Result<Url> {
    let mut url = Url::parse(raw)
        .map_err(|_| Error::Http("enter an http:// or https:// folder URL".into()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::Http(
            "enter an http:// or https:// folder URL".into(),
        ));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Error::Http(
            "put the user and password in their own fields".into(),
        ));
    }

    if !url.path().ends_with('/') {
        url = trailing_slash(url);
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

fn display_name(url: &Url) -> String {
    use percent_encoding::percent_decode_str;
    let host = url.host_str().unwrap_or("Server");
    let path = percent_decode_str(url.path()).decode_utf8_lossy();
    let path = path.trim_matches('/');
    match path.is_empty() {
        true => host.to_string(),
        false => format!("{host}/{path}"),
    }
}

fn authorized(request: Request, auth: &Option<String>) -> Request {
    match auth {
        Some(value) => request.header("Authorization", value),
        None => request,
    }
}

fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
}

fn parse_dav(body: &[u8], base: &Url) -> Result<Listing> {
    let text = String::from_utf8_lossy(body);
    let document = Document::parse(&text)?;
    let own = path_key(base);
    let mut entries = Vec::new();
    let mut seen = HashSet::new();

    for response in document
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "response")
    {
        if entries.len() >= MAX_ENTRIES {
            break;
        }
        let Some(href) = descendant_text(response, "href") else {
            continue;
        };
        let Ok(url) = resolve(base, &href) else {
            continue;
        };
        if path_key(&url) == own || !same_origin(base, &url) {
            continue;
        }

        let folder = response
            .descendants()
            .any(|node| node.tag_name().name() == "collection");
        let name = descendant_text(response, "displayname")
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| file_name(&url));
        let name = name.trim_end_matches('/').to_string();
        if name.is_empty() || (!folder && !is_epub(&name) && !is_epub(url.path())) {
            continue;
        }

        let url = match folder {
            true => folder_url(url),
            false => clean_url(url),
        };
        if !seen.insert(url.to_string()) {
            continue;
        }

        entries.push(Entry {
            id: url.to_string(),
            name,
            folder,
            size: descendant_text(response, "getcontentlength").and_then(|size| size.parse().ok()),
            modified: descendant_text(response, "getlastmodified"),
            link: (!folder).then(|| url.to_string()),
        });
    }

    Ok(Listing { entries })
}

fn parse_index(body: &[u8], base: &Url) -> Result<Listing> {
    let text = String::from_utf8_lossy(body);
    let document: RcDom =
        html5ever::parse_document(RcDom::default(), ParseOpts::default()).one(text.as_ref());
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    walk_anchors(&document.document, base, &mut entries, &mut seen);
    Ok(Listing { entries })
}

fn walk_anchors(node: &Handle, base: &Url, entries: &mut Vec<Entry>, seen: &mut HashSet<String>) {
    if entries.len() >= MAX_ENTRIES {
        return;
    }
    for child in node.children.borrow().iter() {
        if let NodeData::Element { name, attrs, .. } = &child.data {
            if name.local.as_ref() == "a"
                && let Some(href) = attr(attrs, "href")
            {
                add_anchor(&href, child, base, entries, seen);
            }
            walk_anchors(child, base, entries, seen);
        }
    }
}

fn add_anchor(
    href: &str,
    anchor: &Handle,
    base: &Url,
    entries: &mut Vec<Entry>,
    seen: &mut HashSet<String>,
) {
    if entries.len() >= MAX_ENTRIES {
        return;
    }
    let href = href.trim();
    if href.is_empty() || href.starts_with('#') || href.starts_with('?') {
        return;
    }

    let Ok(url) = resolve(base, href) else {
        return;
    };
    if !same_origin(base, &url) || !url.path().starts_with(base.path()) || url.path() == base.path()
    {
        return;
    }

    let folder = href.ends_with('/') || url.path().ends_with('/');
    let name = anchor_text(anchor);
    let name = match name.is_empty() {
        true => file_name(&url),
        false => name,
    };
    let name = name.trim_end_matches('/').to_string();
    if name.is_empty() || name == ".." || (!folder && !is_epub(&name) && !is_epub(url.path())) {
        return;
    }

    let url = match folder {
        true => folder_url(url),
        false => clean_url(url),
    };
    if !seen.insert(url.to_string()) {
        return;
    }

    entries.push(Entry {
        id: url.to_string(),
        name,
        folder,
        size: None,
        modified: None,
        link: (!folder).then(|| url.to_string()),
    });
}

fn resolve(base: &Url, href: &str) -> Result<Url> {
    let url = match Url::parse(href) {
        Ok(url) => url,
        Err(_) => base
            .join(href)
            .map_err(|error| Error::Http(format!("bad link: {error}")))?,
    };
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::Http("unsupported link".into()));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Error::Http("a link carried its own credentials".into()));
    }
    Ok(url)
}

fn clean_url(mut url: Url) -> Url {
    url.set_fragment(None);
    url
}

fn folder_url(mut url: Url) -> Url {
    if !url.path().ends_with('/') {
        url = trailing_slash(url);
    }
    clean_url(url)
}

fn trailing_slash(mut url: Url) -> Url {
    if let Ok(mut segments) = url.path_segments_mut() {
        segments.push("");
    }
    url
}

fn path_key(url: &Url) -> String {
    use percent_encoding::percent_decode_str;
    let path = percent_decode_str(url.path()).decode_utf8_lossy();
    let path = path.trim_end_matches('/');
    format!(
        "{}://{}{}{path}",
        url.scheme(),
        url.host_str().unwrap_or_default(),
        url.port()
            .map(|port| format!(":{port}"))
            .unwrap_or_default()
    )
}

fn file_name(url: &Url) -> String {
    use percent_encoding::percent_decode_str;
    let last = url
        .path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("");
    percent_decode_str(last).decode_utf8_lossy().to_string()
}

fn descendant_text(node: roxmltree::Node<'_, '_>, name: &str) -> Option<String> {
    node.descendants()
        .find(|child| child.is_element() && child.tag_name().name() == name)
        .and_then(|child| child.text())
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

fn anchor_text(node: &Handle) -> String {
    let mut out = String::new();
    collect_text(node, &mut out);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn collect_text(node: &Handle, out: &mut String) {
    for child in node.children.borrow().iter() {
        match &child.data {
            NodeData::Text { contents } => out.push_str(&contents.borrow()),
            NodeData::Element { .. } => collect_text(child, out),
            _ => {}
        }
    }
}

fn attr(attrs: &std::cell::RefCell<Vec<html5ever::Attribute>>, key: &str) -> Option<String> {
    attrs
        .borrow()
        .iter()
        .find(|attr| attr.name.local.as_ref() == key)
        .map(|attr| attr.value.to_string())
}
