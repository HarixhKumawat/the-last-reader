# Third-party notices

## html5ever and markup5ever

HTML5 parsing and reference DOM, https://github.com/servo/html5ever,
MIT OR Apache-2.0.

## Rune

UI framework, https://github.com/anomalyco/rune, MIT.
Pinned at `33cf66c732ce38e3d3b0de5395bdc584c776d9bb`.

## rbook

EPUB 2/3 parsing, https://github.com/DevinSterling/rbook, Apache License 2.0.
Version 0.7.13. `crates/the-last-reader-core/tests/fixtures/rbook-example.epub` is its upstream test fixture.

## Inter

UI typeface, https://github.com/rsms/inter, SIL Open Font License 1.1.
Files: `assets/fonts/Inter-Regular.ttf`, `Inter-Medium.ttf`, `Inter-SemiBold.ttf`.

## Literata

Reading typeface, Google Fonts, SIL Open Font License 1.1.
Files: `assets/fonts/Literata-Variable.ttf`, `Literata-Italic-Variable.ttf`.

## Demo library

`assets/demo/*.epub`, `assets/sample.epub`, the stories and the illustration were written and drawn
for this project. They are released under the same MIT licence as the code.

## Rust dependencies

See `Cargo.lock`. Direct dependencies: `serde`, `serde_json`, `roxmltree`, `zip`, `ureq`, `dirs`,
`sha2`, `hmac`, `percent-encoding`, `url`, `base64`, `getrandom`, `tempfile`.
