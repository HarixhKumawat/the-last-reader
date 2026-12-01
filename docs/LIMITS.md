# Limits

Read this before calling the app a Play Books replacement. It is not one.

## No Play Books API

Google publishes no API for Play Books libraries, purchases, reading positions, highlights or
notes. The closest documented surface is the Books API's `mylibrary` shelves. It can list volumes
that the account can access and sometimes offers an EPUB download for free/public-domain titles.
It is not the Play Books shelf, and Google can change or restrict it.

Consequences:

- Library sync shows what the Books API exposes, not necessarily every Play Books purchase.
- Reading progress is local. It does not sync to Google or another device.
- Highlights, notes, bookmarks and dictionary lookups are not implemented.

## DRM

Most purchased Play Books are encrypted with Adobe ACS or Google's own wrapping. This app:

- Detects content encryption and marks the book `DRM`.
- Refuses to open it and offers **Open in Play Books**.
- Never strips DRM.

Free catalog EPUBs without `acsTokenLink` download and read normally.

## EPUB only

- No PDF. Play Books sells PDFs; this reader does not rasterize them.
- No MOBI, AZW, CBZ or audiobooks. `rbook` parses EPUB 2 and 3 only; these formats need another
  parser.
- A zipped `.epub` and an unzipped EPUB folder both import. The folder is packed into a normal
  `.epub` copy in the library; the source folder is not modified.
- Fixed-layout EPUBs render as reflowable text. Comics and children's books will look wrong.
- Complex CSS is ignored: floats, absolute positioning, multi-column, custom fonts.
- SVG images are decoded when possible; SVG **text** is not rendered by Rune's decoder.
- MathML and footnotes are read as plain text.
- Line-broken OCR conversions are merged into readable paragraphs with a heuristic. It can merge
  poetry or deliberately short paragraphs in badly converted files.
- Remote HTML imports keep text and headings but do not fetch remote images.

## Reading scope

- One column, Latin-first typography. Font fallback handles other scripts, but bidi and vertical
  text are not tuned.
- No two-page spread, no pagination mode, no text-to-speech, no search inside a book.
- Chapter navigation is spine order; a malformed EPUB may expose odd chapter titles.

## Annotations and dictionary

- Highlights and notes live in `library.json` beside the book. They do not sync to Google or
  another device, and there is no export yet.
- A highlight belongs to one chapter and block. Editing the EPUB file in place can move its byte
  range; re-importing the book may leave old highlights pointing at different words.
- Four colours; a note attaches to a highlight. There are no freehand margin notes or drawings.
- Define looks up the first word of the selection. It needs the network.
- The Merriam-Webster free key allows 1,000 lookups a day, non-commercial use, two reference
  works. Without a key the keyless `dictionaryapi.dev` entry answers; coverage and quality differ.

## Sources

- Google Drive, OneDrive, Dropbox, Box, pCloud and Yandex Disk are read-only and need your own app
  registrations.
- WebDAV, HTTP directories, OPDS 1.2 catalogs, S3-compatible buckets and local folders are also
  read-only.
- Browsing is one folder, bucket or catalog at a time, capped at 1,000 entries. There is no
  recursive crawl, watcher or two-way sync.
- OPDS 2.0 JSON feeds, search forms and borrow or purchase links are not supported.
- S3 uses `ListObjectsV2`; the IAM policy needs `s3:ListBucket` and `s3:GetObject`.
- pCloud tokens do not expire. Yandex tokens refresh automatically.
- A local folder path that resolves outside the configured folder is refused.
- A downloaded book is a local copy; removing it does not touch the remote file.
- Only EPUB files and unzipped EPUB folders are listed. PDFs, DRM-locked files and other formats are
  hidden.

## Authentication

- You must own the OAuth client and API key. Each cloud connector also needs its own cloud project
  or app registration.
- Desktop OAuth uses a loopback redirect. A firewall that blocks `127.0.0.1:8976` breaks sign-in.
- Tokens are stored in `0600` JSON files, not the OS keychain. `library.json` (client ids, secrets,
  API key, server passwords, S3 keys) is also `0600`. Use HTTPS for a server with Basic credentials.
- Google may require app verification for wider distribution. Personal test users are fine.
- A server link on another origin is refused, so a stray external link cannot receive the Basic
  credential.

## Network

- Import, reading, progress and covers work offline.
- Catalog search, sync, cloud connectors and downloads need the network.
- A missing API key usually means `429`, not a friendly empty result.

## Platform

- Primary target is macOS (Apple Silicon, Metal); Intel macOS compiles. Linux x64 and Windows x64
  build on native CI runners. No iOS, Android or web target.
- System dark mode chooses the UI palette. Reader paper is independent.
- Brightness dims the app, not the display. A monitor's own brightness keys still control the panel.
- Full screen is requested when a book opens only if enabled in Settings; closing the reader exits it.
- Native file dialogs use Rune's `native-file-dialog` feature; drag and drop is a fallback.

## Data

- The library is a JSON file plus EPUBs and covers. Back it up by copying the folder. An existing
  `PlayBooks` folder is moved to `The Last Reader` on first launch.
- No database migration beyond the version check; a newer `library.json` refuses to open rather
  than corrupt.
- Removing a book deletes its EPUB, cover and progress. Chapter image cache may remain.
