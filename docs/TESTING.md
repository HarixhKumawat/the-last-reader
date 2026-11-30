# Testing

## Suites

```sh
cargo test
```

45 tests, no network:

| Area | Tests | What they pin |
| --- | --- | --- |
| EPUB | 12 | container/OPF, metadata, spine, TOC, spans, quotes, lists, images, entities, covers, DRM vs font obfuscation, malformed fallback, path resolution |
| Store | 9 | import, content dedupe, reopen, prefs, finished, removal, catalog upsert, merge, covers, continue-reading |
| Google Books | 6 | search, DRM links, bearer, shelf ids, bad JSON, library dedupe |
| OAuth | 8 | PKCE URL, redirect parsing, state check, code exchange, refresh, token file mode, loopback |
| App UI | 10 | cover → detail → reader, chapter keys, filters, progress save/restore, scroll fraction, prefs persistence, catalog add, image decode, percent math |

The UI tests build the real view for a 1180×780 window, seed a temporary library, click elements by
key through `rune::Runtime`, and assert the resulting state.

## Headless renders

```sh
export PLAYBOOKS_HOME=target/demo-library PLAYBOOKS_DEMO=1

cargo run -p playbooks -- --snap target/library.png --at 8
cargo run -p playbooks -- --snap target/reader.png --scene illustration --at 10
cargo run -p playbooks -- --snap target/detail.png --scene detail --theme light --at 4
cargo run -p playbooks -- --snap target/settings.png --scene settings --theme light
cargo run -p playbooks -- --snap target/search.png --scene search --theme light
cargo run -p playbooks -- --tree target/tree.json --scene reader
```

`--at` is required for image work: covers and chapter illustrations decode on worker threads, so a
first-frame snapshot shows the typographic fallback and alt text.

`--tree` dumps element rects, text styles and accessibility bounds. Use it to verify a layout rather
than eyeballing a PNG.

Scenes: `reader`, `illustration`, `detail`, `search`, `settings`, `prefs`, `toc`.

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

## Failure injection

- `PLAYBOOKS_HOME=/root/forbidden` → fatal page with path and retry.
- Corrupt `library.json` → fatal page (by design; no silent reset).
- `PLAYBOOKS_DEMO=1` with a non-empty library seeds nothing.
- API without a key → search shows the HTTP 429 banner.
