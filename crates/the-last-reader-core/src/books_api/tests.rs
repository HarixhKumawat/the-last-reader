//! API parsing and request-shape tests with a fake transport.

use std::sync::{Arc, Mutex};

use super::*;

#[derive(Default)]
struct Fake {
    response: Vec<u8>,
    calls: Arc<Mutex<Vec<Call>>>,
}

#[derive(Clone, Debug)]
struct Call {
    url: String,
    bearer: Option<String>,
}

impl Fake {
    fn reply(body: &str) -> Self {
        Self {
            response: body.as_bytes().to_vec(),
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl Http for Fake {
    fn get(&self, url: &str, bearer: Option<&str>) -> Result<Vec<u8>> {
        self.calls.lock().unwrap().push(Call {
            url: url.into(),
            bearer: bearer.map(str::to_string),
        });
        Ok(self.response.clone())
    }

    fn post_form(&self, url: &str, _: &[(&str, &str)]) -> Result<Vec<u8>> {
        self.calls.lock().unwrap().push(Call {
            url: url.into(),
            bearer: None,
        });
        Ok(self.response.clone())
    }
}

const SEARCH: &str = r#"{
  "kind": "books#volumes",
  "totalItems": 2,
  "items": [
    {
      "id": "free1",
      "volumeInfo": {
        "title": "A Free Book",
        "authors": ["Public Domain"],
        "description": "Readable.",
        "publishedDate": "1899",
        "language": "en",
        "pageCount": 120,
        "imageLinks": {"thumbnail": "http://books.google.com/cover.jpg"},
        "industryIdentifiers": [{"type": "ISBN_13", "identifier": "9780000000001"}]
      },
      "accessInfo": {
        "epub": {"isAvailable": true, "downloadLink": "https://example.com/free.epub"},
        "viewability": "ALL_PAGES"
      }
    },
    {
      "id": "locked1",
      "volumeInfo": {"title": "A Locked Book", "authors": ["Seller"]},
      "accessInfo": {
        "epub": {
          "isAvailable": true,
          "downloadLink": "https://example.com/locked.epub",
          "acsTokenLink": "https://example.com/locked.acsm"
        },
        "viewability": "PARTIAL"
      }
    }
  ]
}"#;

#[test]
fn parses_search_results_and_marks_drm() {
    let fake = Fake::reply(SEARCH);
    let calls = fake.calls.clone();
    let client = Client::new(fake, "KEY");
    let volumes = client.search("free books").unwrap();

    assert_eq!(volumes.len(), 2);
    let free = &volumes[0];
    assert_eq!(free.title, "A Free Book");
    assert_eq!(free.authors, ["Public Domain"]);
    assert!(free.is_readable());
    assert_eq!(
        free.thumbnail.as_deref(),
        Some("https://books.google.com/cover.jpg")
    );
    assert_eq!(free.isbn.as_deref(), Some("9780000000001"));
    assert_eq!(free.draft().source, BookSource::GooglePlay);

    let locked = &volumes[1];
    assert!(locked.drm);
    assert!(!locked.is_readable());
    assert_eq!(
        locked.epub_download, None,
        "DRM links are never offered as downloads"
    );

    let calls = calls.lock().unwrap();
    assert!(calls[0].url.contains("q=free+books"), "{}", calls[0].url);
    assert!(calls[0].url.contains("key=KEY"));
}

#[test]
fn passes_the_bearer_token_to_private_shelves() {
    let fake = Fake::reply(SEARCH);
    let calls = fake.calls.clone();
    let client = Client::new(fake, "");

    client.shelves("TOKEN").unwrap();
    let calls = calls.lock().unwrap();
    assert_eq!(calls[0].bearer.as_deref(), Some("TOKEN"));
    assert!(calls[0].url.ends_with("/mylibrary/bookshelves"));
    assert!(!calls[0].url.contains("key="));
}

#[test]
fn parses_numeric_and_string_shelf_ids() {
    let fake = Fake::reply(
        r#"{"items":[
            {"id": 4, "title": "Purchased", "volumeCount": 12},
            {"id": "5", "title": "To Read"}
        ]}"#,
    );
    let shelves = Client::new(fake, "").shelves("T").unwrap();
    assert_eq!(shelves[0].id, "4");
    assert_eq!(shelves[0].volume_count, 12);
    assert_eq!(shelves[1].id, "5");
    assert_eq!(shelves[1].volume_count, 0);
}

#[test]
fn rejects_bad_payloads_instead_of_panicking() {
    let client = Client::new(Fake::reply("not json"), "");
    assert!(client.search("x").is_err());
}

#[test]
fn empty_search_makes_no_request() {
    let fake = Fake::reply(SEARCH);
    let calls = fake.calls.clone();
    assert!(Client::new(fake, "").search("  ").unwrap().is_empty());
    assert!(calls.lock().unwrap().is_empty());
}

struct Router;

impl Http for Router {
    fn get(&self, url: &str, _: Option<&str>) -> Result<Vec<u8>> {
        let body = if url.contains("/bookshelves/1/volumes") {
            r#"{"items":[{"id":"a","volumeInfo":{"title":"A"}}]}"#
        } else if url.contains("/bookshelves/2/volumes") {
            r#"{"items":[{"id":"a","volumeInfo":{"title":"A"}},{"id":"b","volumeInfo":{"title":"B"}}]}"#
        } else if url.contains("/mylibrary/bookshelves") {
            r#"{"items":[{"id":1,"title":"Purchased"},{"id":2,"title":"To Read"}]}"#
        } else {
            "{}"
        };
        Ok(body.as_bytes().to_vec())
    }

    fn post_form(&self, _: &str, _: &[(&str, &str)]) -> Result<Vec<u8>> {
        Ok(Vec::new())
    }
}

#[test]
fn library_fetch_deduplicates_across_shelves() {
    let fetched = Client::new(Router, "").library("T").unwrap();
    assert_eq!(fetched.shelves.len(), 2);
    assert_eq!(fetched.volumes.len(), 2, "book a is on both shelves");
    assert_eq!(fetched.volumes[0].title, "A");
    assert_eq!(fetched.volumes[1].title, "B");
}
