# Architecture

## Layers

```
┌─────────────────────────────────────────────────────────────┐
│ playbooks-app                                               │
│   ui · views · components · theme                           │
│   state (jobs, poll, one source of truth)                   │
├─────────────────────────────────────────────────────────────┤
│ playbooks-core                                              │
│   store · model · epub (rbook) · books_api · auth            │
├─────────────────────────────────────────────────────────────┤
│ std fs · rbook · roxmltree · ureq · sha2                    │
└─────────────────────────────────────────────────────────────┘
```

Rules:

- Views read state and return elements. They never touch the network, the filesystem or the store.
- `State` methods mutate the domain; background work runs in `Latest` jobs and lands in `poll`.
- `playbooks-core` knows nothing about Rune. It is testable in a plain unit test.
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
on demand, which keeps a 2,000-chapter book cheap to open.

## XHTML pipeline

```
raw XHTML (rbook resource)
   │  decode named entities (not &amp; — the XML parser owns that)
   ▼
roxmltree
   │  body walk
   ▼
blocks: Heading | Paragraph(kind) | Image
   │  inline <em>/<strong>/<code> become byte-offset InlineSpan
   ▼
views::reader maps spans to rune::Span
```

Malformed documents fall back to a tag stripper rather than failing the chapter. Font-obfuscation
`encryption.xml` is allowed; any other encrypted resource marks the book `drm`.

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

Jobs: import, catalog search, sign-in, shelf sync, EPUB download, cover fetch.

## Files

```
<data>/PlayBooks/
  library.json    version, books, progress, prefs, Google config
  tokens.json     0600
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
