# Architecture

## Layers

```
┌──────────────────────────────────────────────────────────────┐
│ the-last-reader-app                                          │
│   ui · views · components · theme                            │
│   state (jobs, poll, one source of truth)                    │
├──────────────────────────────────────────────────────────────┤
│ the-last-reader-core                                         │
│   store · model · epub (rbook) · books_api · auth · remote   │
├──────────────────────────────────────────────────────────────┤
│ std fs · rbook · html5ever · ureq · sha2 · hmac              │
└──────────────────────────────────────────────────────────────┘
```

Rules:

- Views read state and return elements. They never touch the network, the filesystem or the store.
- `State` methods mutate the domain; background work runs in `Latest` jobs and lands in `poll`.
- `the-last-reader-core` knows nothing about Rune. It is testable in a plain unit test.
- File names and JSON live in `store`; the UI sees `Book`, `Progress` and `ReaderPrefs`.

Rune itself is the renderer, layout engine, text stack and window shell. There is no HTML, no
web view, no Electron.

## Read path

```
open_detail(id)
      │
      ▼
open_reader(id) ──▶ Store::file_path ──▶ Epub::open
                                            │
                              rbook::Epub ──┤ package, metadata, spine, TOC, cover
                                            ▼
                                    Epub::chapter(index)
                                            │
                                  rbook read_str → Vec<Block>
                                            │
                                            ▼
                        Reader { blocks, chapters, Live scroll }
                                            │
                         views::reader ──▶ Rune elements
```

`Epub` wraps `rbook::Epub`, which owns the archive and parses EPUB 2 and 3. Chapter bodies parse
on demand, which keeps a 2,000-chapter book cheap to open. An unzipped EPUB folder is packed into a
normal archive at import, so the library stores one `.epub` either way.

```text
folder/META-INF/container.xml ──▶ epub::pack_directory ──▶ deterministic ZIP ──▶ .epub
```

## Chapter structure

`rbook` gives the spine and the TOC. A TOC entry may point at a fragment inside a large XHTML file,
so chapters are built from **TOC targets**, not spine files:

```
TOC entry ──▶ (href, #anchor, title)
                   │
       group by href, drop anchorless parents
                   │
            section = [anchor, next anchor)
                   │
            parse only that block range
```

If the TOC is too small (parts only), the spine is the fallback. This is why a 9-file edition of *The
Idiot* becomes 50 readable chapters instead of 9 files or 1 giant blob.

## XHTML pipeline

```
raw HTML/XHTML (rbook resource)
   │  html5ever (HTML5, forgiving)
   ▼
RcDom body walk
   │  headings, paragraphs, blockquotes, lists, images
   │  inline <em>/<strong>/<code> → byte-offset InlineSpan
   ▼
blocks: Heading | Paragraph(kind) | Image
   │  all-bold short paragraph → Heading
   │  line-per-paragraph OCR → merge into ~420-char paragraphs
   ▼
views::reader maps spans to rune::Span
```

Strict XML parsing was the wrong tool: one unclosed `<p>` or bare `&nbsp;` turned a whole chapter
into stripped text. Font-obfuscation `encryption.xml` is allowed; any other encrypted resource marks
the book `drm`.

## Server import

```
URL ──▶ ureq GET ──▶ starts with PK? ──yes──▶ Store::import_bytes
                            │no
                            ▼
                    html_import::epub_from_html
                    (title, raw page → one-chapter EPUB)
```

Remote HTML images are not fetched; text and headings are. An HTML page gets a synthetic OPF, nav,
spine and `dc:source` with the URL.

## Connected shelves

```
Sources page ──connect──▶ OAuth consent ──loopback──▶ tokens (remote-tokens.json)
     │                                                        │
     └──browse──▶ provider folder listing ◀───────────────────┘
                        │
                    EPUB row ──download──▶ Store::import_bytes
```

`remote` splits into one parser per provider: Drive JSON, Graph JSON, Dropbox JSON, Box JSON,
pCloud JSON, Yandex Disk JSON, WebDAV or HTML, OPDS Atom, S3 XML and a local filesystem walk.
`Provider::auth()` decides whether a source uses OAuth, an HTTP endpoint, SigV4 or the filesystem.

Cloud signing reuses the loopback listener from `auth` with provider-specific authorize and token
endpoints. Google, Box, pCloud and Yandex require a client secret; Microsoft and Dropbox use PKCE
public clients. pCloud reports its US or EU API host in the redirect, so `Tokens.api_host` carries
it beside the access token. Tokens refresh 60 seconds before expiry and are written back after
each job. pCloud tokens have no expiry.

The server connector tries `PROPFIND Depth: 1` and parses WebDAV Multi-Status with roxmltree. Any
non-207 answer falls back to `GET` and the directory index is parsed with html5ever. Both parsers
keep folders and `.epub` links from the configured origin only. A Basic credential is attached per
request and never follows a foreign link.

The OPDS connector parses Atom navigation (`rel=subsection`), EPUB acquisitions and `rel=next`.
Basic credentials apply to the catalog's origin only; a CDN book link gets no credential. The S3
connector signs `ListObjectsV2` and `GetObject` with SigV4, follows continuation tokens and uses
virtual-hosted URLs for AWS or path-style URLs for compatible hosts. The local-folder connector
canonicalizes the configured root and refuses a book path outside it.

Browsing is one folder at a time; a row press pushes a folder or downloads an EPUB. The download
job imports through the same `Store` path as a picker import, so deduplication, covers and
progress behave identically.

## Reader chrome

- Top bar reserves a macOS traffic-light band (`TITLEBAR_INSET`), or zero in full screen.
- Contents is an in-flow 300 pt panel on the left. Notes is a 310 pt panel on the right. Both
  shrink the reading column instead of covering it.
- Brightness is an app-level black overlay above the reader: 0–100 in prefs, 5 pt steps,
  1 pt with ⌘, and a 10-point jump at the floor. Desktop OS brightness is not exposed portably.
- Full screen follows `ReaderPrefs::auto_full_screen`; opening requests it, closing exits.

## Annotations and dictionary

```
selectable text ──▶ TextSelection { key: "block-N", byte range }
                              │ release (not while dragging)
                              ▼
                    Selection { chapter, block, range }
                              │ colour dot / Note
                              ▼
                    library.json annotations
                              │
                    TextHighlight on each block
```

- Each paragraph text carries a `block-<index>` key. The selection group maps a Rune
  `SelectedText` back to that block; byte ranges are validated against the block's text before
  a highlight is stored.
- A selection spanning paragraphs becomes one highlight per block. A note attaches to the first.
- Marks paint behind the text with `TextHighlight`; they never split runs or reflow prose.
- The Notes panel is the index: chapter label, excerpt, note, Go and Edit. Go jumps to the
  chapter and estimates the block's scroll fraction.
- Define takes the first word of the selection. `dictionary::lookup` tries Merriam-Webster when a
  key is configured, then falls back to `dictionaryapi.dev`. Replies flatten to `Definition`
  (phonetic, part of speech, senses, example, etymology, source).

## Progress

A position is `(chapter index, fraction of that chapter's scroll range)`.

```
reader_scroll ──on_scroll_offset──▶ Live<[offset, max]>
                                         │
                       poll every 2.5 s  ▼
             fraction = offset / max
             percent  = (chapter + fraction) / chapters × 100
                                         │
                                   library.json
```

Restore reverses it: the reader mounts at the saved chapter, waits for the scroll range, then
issues one instant `Tx::scroll_to`. A finished book is 100% and shows in the Finished filter.

## Import path

```
picker / drop / ⌘O        Google download link
        │                        │
        ▼                        ▼
   ImportInput::Path       Latest download job
        │                        │
        └────────┬───────────────┘
                 ▼
          Store::import/attach
                 │ sha256 content id
                 ├─ books/<hash>.epub
                 ├─ covers/<id>.<ext>
                 └─ library.json
```

Imports deduplicate by content hash. Attaching an EPUB to a catalog entry merges it into an
existing import of the same bytes, keeping progress and the Google id.

## Google path

```
Settings (client id, secret, key, port)
        │
        ▼
auth::sign_in ──▶ browser ──▶ 127.0.0.1:8976/oauth2callback
        │                              │ code + state + PKCE
        ▼                              ▼
   tokens.json (0600)  ◀──── token endpoint
        │
        ▼
Books API /mylibrary/bookshelves
        │
        ├─ volumes ──▶ Store::upsert_catalog
        └─ thumbnail ──▶ cover job ──▶ Store::save_cover
```

`Client::library` walks every shelf and deduplicates by volume id. Access tokens refresh 60 s
before expiry; the refresh token is kept when Google omits a new one.

## Background jobs

`rune::Latest<T>` runs closures on a shared worker pool and wakes the window. `poll` takes each
finished result, mutates `State` or the store, and returns `true` when a repaint is needed. This
keeps blocking HTTP and file parsing off the UI thread, and makes stale answers impossible.

Jobs: import, catalog search, sign-in, shelf sync, EPUB download, cover fetch, connector sign-in,
source listing, remote EPUB download, dictionary lookup.

## Files

```
<data>/The Last Reader/
  library.json    version, books, progress, annotations, prefs, dictionary and connector config (0600)
  tokens.json     0600, Google Books
  remote-tokens.json  0600, Drive/OneDrive/Dropbox/Box/pCloud/Yandex
  books/          <hash>.epub
  covers/         <id>.<ext>
  cache/<book>/   chapter images extracted for the decoder
```

`library.json` writes to a temporary file, renames, then restricts the result to `0600`; a crash
cannot truncate the shelf and credentials stay owner-only.

## Known trade-offs

- The whole EPUB sits in memory. Fine for books; not for scanned 1 GB PDFs (unsupported).
- Generated covers are drawn by the UI when an EPUB has no cover image. Rune's SVG decoder does
  not load text, so cover art with typography should arrive as a raster image.
- Google's "My Library" is the closest documented surface to Play Books. It is not Play Books.
- Sources copy one EPUB at a time; there is no watcher, recursive crawl or two-way sync.
- OPDS 2.0 JSON, Calibre's `metadata.db` and S3 presigned links are not supported.
