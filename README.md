# The Last Reader

An unofficial, local-first Google Play Books client for macOS, Windows and Linux, built with
[Rune](https://github.com/anomalyco/rune) and [rbook](https://github.com/DevinSterling/rbook).

![Library](docs/images/library-dark.png)

![Reader](docs/images/reader-sepia.png)

![Notes](docs/images/reader-notes.png)

![Dictionary](docs/images/reader-define.png)

![Contents](docs/images/reader-toc.png)

![Server import](docs/images/server-light.png)

![Sources](docs/images/sources-light.png)

![Browse](docs/images/browse-light.png)

A real, line-broken EPUB edition after HTML5 parsing and TOC-anchor slicing:

![The Idiot](docs/images/toc-idiot.png)

## What works

- **Import** EPUBs by picker, file or folder drop, `⌘O`, or `⇧⌘O` for an unzipped folder. A zipped
  EPUB and an unzipped EPUB folder both work; folders are packed into a normal `.epub` copy.
- **Read** with Literata, adjustable size and line height, three papers (sepia, light, night),
  chapter-aware contents, inline illustrations, app brightness (↑/↓, ⌘ for 1%), and optional
  full screen while reading.
- **Save progress** every 2.5 seconds and on exit; reopen lands on the same chapter and scroll
  position. Finished books are marked at the end.
- **Mark** a passage in four colours, attach a note, and revisit both from the Notes panel.
- **Define** a word from a selection with `⌘D`: Merriam-Webster when a free key is set, otherwise
  the keyless dictionary API.
- **Read from a server**: paste an EPUB URL or an HTML page; an HTML page becomes a book.
- **Browse connected sources**:
  - Cloud accounts: Google Drive, OneDrive, Dropbox, Box, pCloud and Yandex Disk.
  - Servers and storage: WebDAV or HTTP directories, plus S3-compatible buckets (AWS, R2, B2,
    MinIO, Wasabi).
  - Catalogs: OPDS 1.2 feeds from Calibre-Web, Calibre, Standard Ebooks and similar.
  - This computer: any local folder, including iCloud Drive and mounted disks. Unzipped EPUB
    folders appear as books.
- **Download** free, unencrypted EPUBs from the Google Books catalog for offline reading.
- **Sign in** with your own Google OAuth desktop client, **sync** the Books API "My Library"
  shelves, and open DRM-locked purchases in Play Books.
- **Search** locally by title or author; search the Google Books catalog by title, author or ISBN.

Five original demo books ship in the binary. `THE_LAST_READER_DEMO=1` seeds them.

## Run

Rust 1.99.1 is pinned in `rust-toolchain.toml`.

```sh
cargo run -p the-last-reader
```

First launch opens an empty shelf. Press **Import EPUB**, **Read a sample**, or open Settings to
connect Google.

Rune is pre-release and pinned by revision in `Cargo.toml`, together with the patched crates it
requires. Keep every Rune line and patch at the same `rev` when bumping.

```sh
# demo shelf in a throwaway library
THE_LAST_READER_HOME=target/demo-library THE_LAST_READER_DEMO=1 cargo run -p the-last-reader

# move the library elsewhere
THE_LAST_READER_HOME=/path/to/library cargo run -p the-last-reader
```

The library lives in the platform data folder (`~/Library/Application Support/The Last Reader` on
macOS). On first launch, an existing `PlayBooks` folder is moved into place. The old
`PLAYBOOKS_HOME` and `PLAYBOOKS_DEMO` variables still work as fallbacks.

## Google setup

Google offers no Play Books API. This app uses the **Books API** and its "My Library" shelves,
which need an OAuth client and an API key that belong to you. See
[docs/GOOGLE_SETUP.md](docs/GOOGLE_SETUP.md).

Without credentials the app is a complete offline EPUB reader.

## Sources

Every connector is read-only: browse one folder or catalog, then import an EPUB. Setup steps for
each provider, including app registrations and S3 policies, are in
[docs/CONNECTORS.md](docs/CONNECTORS.md).

## Tests

```sh
cargo test
```

112 tests: EPUB/HTML parsing, unzipped-folder packing, anchor slicing, library persistence, Google
payloads, OAuth/PKCE, cloud connectors, OPDS, S3 SigV4, local folders, server directories,
annotations, dictionary replies, and headless UI interaction with a real store.

Headless render checks:

```sh
THE_LAST_READER_HOME=target/demo-library THE_LAST_READER_DEMO=1 \
  cargo run -p the-last-reader -- --snap target/library.png --at 8
```

`--at` matters: covers and chapter images decode off thread.

## Layout

```
crates/the-last-reader-core/  domain, rbook EPUB engine, folder packing, dictionary, HTML import,
                              Google Books client, OAuth, store, Drive/OneDrive/Dropbox/Box/pCloud/
                              Yandex, WebDAV, OPDS, S3, local folders
crates/the-last-reader-app/   Rune UI, state, background jobs, tests
assets/                       Inter, Literata, demo EPUBs
docs/                         architecture, Google setup, connectors, limits, testing, builds
.skills/rune/                 maintained skill for Rune
.skills/rbook/                maintained skill for EPUB packaging
.skills/the-last-reader/      maintained skill for this app
DESIGN_APP.md                 palette, type, layout, interaction
```

## Platforms

macOS (Apple Silicon and Intel), Windows x64 and Linux x64 are the desktop targets.
`.github/workflows/build.yml` is a manual debug build. Tagging `v*` triggers
`.github/workflows/release.yml`, which runs the tests and publishes macOS arm64/Intel, Windows x64
and Linux x64 archives on a GitHub Release. Ordinary pushes do not run a workflow.

iOS and web are not targets: the app uses ordinary filesystem paths, native file dialogs and blocking
HTTP, which those sandboxes do not provide as-is. Build commands and artifact paths:
[docs/BUILD.md](docs/BUILD.md).

## Limits

The short version: **EPUB 2/3 only, zipped or unzipped, no DRM, no PDF, no annotations sync.**
Google publishes no Play Books library or reading-progress API, so purchases and reading state stay
in Google's app. Connectors need your own cloud app registrations and copy files on demand rather
than syncing a folder. Details: [docs/LIMITS.md](docs/LIMITS.md),
[docs/CONNECTORS.md](docs/CONNECTORS.md).

## Credits

Rune, MIT. rbook, Apache-2.0. html5ever and markup5ever, MIT/Apache-2.0. Inter and Literata, SIL
Open Font License. Demo stories and art were written for this project. See
[THIRD_PARTY.md](THIRD_PARTY.md).
