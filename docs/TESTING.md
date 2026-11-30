# Testing

## Suites

```sh
cargo test
```

78 tests, no network:

| Area | Tests | What they pin |
| --- | --- | --- |
| EPUB | 14 | container/OPF, metadata, spine, TOC, spans, quotes, lists, images, entities, covers, DRM vs font obfuscation, malformed fallback, path resolution |
| Store | 9 | import, content dedupe, reopen, prefs, finished, removal, catalog upsert, merge, covers, continue-reading |
| Google Books | 6 | search, DRM links, bearer, shelf ids, bad JSON, library dedupe |
| HTML import | 2 | title, one-page EPUB, malformed HTML |
| OAuth | 8 | PKCE URL, redirect parsing, state check, code exchange, refresh, token file mode, loopback |
| Connectors | 21 | Drive/Graph/Dropbox payloads and pagination, downloads, WebDAV, autoindex, Basic auth, origin guard, PKCE forms, token vault, config persistence |
| App UI | 18 | cover → reader, chapters, filters, progress/scroll restore, brightness keys, full screen prefs, server dialog/import, images, percent math, Sources save, server browse/import, browser rows, escape order |

The UI tests build the real view for a 1180×740 window, seed a temporary library, click elements by
key through `rune::Runtime`, and assert the resulting state.

## Headless renders

```sh
export PLAYBOOKS_HOME=target/demo-library PLAYBOOKS_DEMO=1

cargo run -p playbooks -- --snap target/library.png --at 8
cargo run -p playbooks -- --snap target/reader.png --scene illustration --at 10
cargo run -p playbooks -- --snap target/detail.png --scene detail --theme light --at 4
cargo run -p playbooks -- --snap target/settings.png --scene settings --theme light
cargo run -p playbooks -- --snap target/search.png --scene search --theme light
cargo run -p playbooks -- --snap target/server.png --scene url --theme light
cargo run -p playbooks -- --snap target/sources.png --scene sources --theme light
cargo run -p playbooks -- --snap target/browse.png --scene browse --theme light
cargo run -p playbooks -- --snap target/dim.png --scene dim
cargo run -p playbooks -- --tree target/tree.json --scene reader
```

`--at` is required for image work: covers and chapter illustrations decode on worker threads, so a
first-frame snapshot shows the typographic fallback and alt text.

`--tree` dumps element rects, text styles and accessibility bounds. Use it to verify a layout rather
than eyeballing a PNG.

Scenes: `reader`, `illustration`, `detail`, `search`, `settings`, `sources`, `browse`, `prefs`,
`toc`, `url`, `dim`.

Keyboard check: `--script` with three `{"type":"key","name":"Down"}` events leaves the footer at
`Light 85%`.

The upstream fixture `crates/playbooks-core/tests/fixtures/rbook-example.epub` is parsed in tests.
A real line-broken edition was checked with:

```sh
cargo run -p playbooks-core --example epub_info -- /path/to/the-idiot.epub
```

It reports 50 chapters, 0 empty sections and multi-sentence paragraphs.

## Manual checklist

1. Launch without `PLAYBOOKS_HOME`; empty state shows Import, Search and Read a sample.
2. Read a sample; text, chapter arrows, contents, Aa and progress work.
3. Quit, relaunch; Continue reading resumes the same chapter and fraction.
4. Import an EPUB with a cover; it appears on the shelf, detail shows metadata.
5. Drop an EPUB on the window; same result.
6. Enter fullscreen or resize to 920×620; no horizontal overflow.
7. Settings: change font size and paper; preview and reader follow; relaunch keeps them.
8. Google: complete [GOOGLE_SETUP.md](GOOGLE_SETUP.md), sign in, sync. Shelf count increases.
9. Download a free catalog EPUB; Read becomes enabled and works offline after disabling the network.
10. Open a DRM volume; Read is absent, Play Books link works.
11. Open Contents; the reading column shrinks, no clipping, at 920×620 too.
12. In the reader, ↓/↑ dim and brighten; ⌘↓ moves one point; at 8% one more press reaches 0%.
13. Enable Full screen in Settings; opening a book hides the window chrome, closing restores it.
14. From URL: serve an HTML page locally (`python3 -m http.server`) and import it.
15. Sources: connect Drive, OneDrive or Dropbox with your app registration; browse a folder and add
    an EPUB. Disconnect removes the token.
16. Server directory: serve a folder (`python3 -m http.server`), browse it from Sources, add an
    EPUB. A WebDAV folder follows the same path.

## Failure injection

- `PLAYBOOKS_HOME=/root/forbidden` → fatal page with path and retry.
- Corrupt `library.json` → fatal page (by design; no silent reset).
- `PLAYBOOKS_DEMO=1` with a non-empty library seeds nothing.
- API without a key → search shows the HTTP 429 banner.
