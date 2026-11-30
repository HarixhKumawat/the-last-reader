//! OPDS 1.2 catalogs: Atom navigation, EPUB acquisition links and `rel=next` paging.
//!
//! Calibre-Web, Calibre's content server, Standard Ebooks and Project Gutenberg all publish
//! this shape. OPDS 2.0 JSON feeds are not supported.

use roxmltree::{Document, Node};
use url::Url;

use super::{
    Entry, Folder, Listing, MAX_ENTRIES, Request, Response, ServerConfig, Wire, basic_auth,
    ensure_ok, same_origin,
};
use crate::error::{Error, Result};

const ATOM: &str = "application/atom+xml";
const EPUB: &str = "application/epub+zip";
const ACQUISITION: &str = "opds-spec.org/acquisition";

pub fn root(config: &ServerConfig) -> Result<Folder> {
    let url = catalog_url(&config.url)?;
    let host = url.host_str().unwrap_or("Catalog");
    let path = url.path().trim_matches('/');
    let name = match path.is_empty() {
        true => host.to_string(),
        false => format!("{host}/{path}"),
    };

    Ok(Folder {
        id: url.into(),
        name,
    })
}

pub fn list<W: Wire>(wire: &W, config: &ServerConfig, folder: &str) -> Result<Listing> {
    let base = catalog_url(&config.url)?;
    let mut url = catalog_url(folder)?;
    let auth = basic_auth(config);
    let mut entries = Vec::new();

    loop {
        let mut request = Request::get(url.as_str());
        if let Some(value) = &auth
            && same_origin(&base, &url)
        {
            request = request.header("Authorization", value);
        }

        let response = wire.send(&request)?;
        let page = parse_feed(&ensure_ok(response)?.body, &url)?;
        entries.extend(page.entries);
        if entries.len() >= MAX_ENTRIES {
            break;
        }

        match page.next {
            Some(next) => url = next,
            None => break,
        }
    }
    entries.truncate(MAX_ENTRIES);

    Ok(Listing { entries })
}

pub fn download<W: Wire>(wire: &W, config: &ServerConfig, entry: &Entry) -> Result<Response> {
    let base = catalog_url(&config.url)?;
    let raw = entry.link.as_deref().unwrap_or(&entry.id);
    let url = Url::parse(raw).map_err(|error| Error::Http(error.to_string()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::Http(
            "the catalog returned a non-HTTP book link".into(),
        ));
    }

    let mut request = Request::get(url.as_str());
    if let Some(value) = basic_auth(config)
        && same_origin(&base, &url)
    {
        request = request.header("Authorization", value);
    }

    wire.send(&request)
}

fn catalog_url(raw: &str) -> Result<Url> {
    let url = Url::parse(raw.trim())
        .map_err(|_| Error::Http("enter an http:// or https:// OPDS URL".into()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::Http("enter an http:// or https:// OPDS URL".into()));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Error::Http(
            "put the user and password in their own fields".into(),
        ));
    }
    Ok(url)
}

fn parse_feed(body: &[u8], base: &Url) -> Result<Page> {
    let text = String::from_utf8_lossy(body);
    let document = Document::parse(&text)
        .map_err(|_| Error::Http("this URL is not an OPDS 1.2 Atom feed".into()))?;
    let root = document.root_element();
    if root.tag_name().name() != "feed" {
        return Err(Error::Http("this URL is not an OPDS 1.2 Atom feed".into()));
    }

    let entries = children(root, "entry")
        .into_iter()
        .filter_map(|entry| read_entry(entry, base))
        .collect();

    let next = children(root, "link")
        .into_iter()
        .find(|link| attr(*link, "rel") == Some("next"))
        .and_then(|link| resolve(base, attr(link, "href")));

    Ok(Page { entries, next })
}

fn read_entry(entry: Node, base: &Url) -> Option<Entry> {
    let title = child_text(entry, "title")?.trim().to_string();
    if title.is_empty() {
        return None;
    }

    let updated = child_text(entry, "updated").map(|value| value.trim().to_string());
    let links = children(entry, "link");

    if let Some(link) = links.iter().find(|link| is_epub_acquisition(**link)) {
        let href = resolve(base, attr(*link, "href"))?;
        let size = attr(*link, "length").and_then(|value| value.parse().ok());
        return Some(Entry {
            id: href.to_string(),
            name: title,
            folder: false,
            size,
            modified: updated,
            link: Some(href.to_string()),
        });
    }

    let navigation = links.iter().find(|link| is_navigation(**link))?;
    let href = resolve(base, attr(*navigation, "href"))?;
    Some(Entry {
        id: href.to_string(),
        name: title,
        folder: true,
        size: None,
        modified: updated,
        link: None,
    })
}

fn is_epub_acquisition(link: Node) -> bool {
    let rel = attr(link, "rel").unwrap_or_default();
    let kind = attr(link, "type")
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim();
    rel.contains(ACQUISITION) && kind.eq_ignore_ascii_case(EPUB)
}

fn is_navigation(link: Node) -> bool {
    attr(link, "rel") == Some("subsection")
        && attr(link, "type")
            .unwrap_or_default()
            .trim()
            .starts_with(ATOM)
}

fn resolve(base: &Url, href: Option<&str>) -> Option<Url> {
    let href = href?.trim();
    if href.is_empty() {
        return None;
    }
    let url = Url::parse(href).or_else(|_| base.join(href)).ok()?;
    matches!(url.scheme(), "http" | "https").then_some(url)
}

fn children<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Vec<Node<'a, 'input>> {
    node.children()
        .filter(|child| child.is_element() && child.tag_name().name() == name)
        .collect()
}

fn child_text<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    children(node, name)
        .into_iter()
        .find_map(|child| child.text())
}

fn attr<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attribute(name)
}

struct Page {
    entries: Vec<Entry>,
    next: Option<Url>,
}
