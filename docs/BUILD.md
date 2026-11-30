# Builds and releases

Releases are built by GitHub Actions on native runners. No cross-compilers.

| Artifact | Runner | Target |
| --- | --- | --- |
| `the-last-reader-<tag>-macos-arm64.tar.gz` | `macos-15` | `aarch64-apple-darwin` |
| `the-last-reader-<tag>-macos-intel.tar.gz` | `macos-15` | `x86_64-apple-darwin` |
| `the-last-reader-<tag>-windows-x64.zip` | `windows-latest` | `x86_64-pc-windows-msvc` |
| `the-last-reader-<tag>-linux-x64.tar.gz` | `ubuntu-24.04` | `x86_64-unknown-linux-gnu` |

## Release

```sh
git tag -a v0.1.0 -m "The Last Reader 0.1.0"
git push origin v0.1.0
```

`.github/workflows/release.yml` runs the tests once on Ubuntu, then builds all four artifacts and
publishes a GitHub Release with generated notes. It runs only on `v*` tags. Ordinary pushes and pull
requests do not run a workflow. `.github/workflows/build.yml` is manual (`workflow_dispatch`) for a
debug build on all three runners.

## Local development

Rust 1.99.1 is pinned. The normal build is:

```sh
cargo build --release -p the-last-reader
cargo run -p the-last-reader
cargo test
```

macOS arm64, macOS Intel and Windows GNU builds were verified on the development host during
development. They are not the release artifacts; releases come from the workflow above.

## Linux runtime

A Linux binary links XKB dynamically and uses the usual desktop stack. Minimal packages:

```sh
libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libx11-6 libx11-xcb1
libxcursor1 libxrandr2 libxi6 libxinerama1 libxcb1 libxcb-render0
libxcb-shape0 libxcb-xfixes0 libxcb-xkb1 libdbus-1-3 libfontconfig1
libasound2 libudev1 libvulkan1 libgl1 libegl1
```

## Supported devices

- macOS Apple Silicon and Intel
- Windows x64
- Linux x64

iOS, Android and web are not targets: the app uses ordinary filesystem paths, native file dialogs
and blocking HTTP, which those sandboxes do not provide as-is.
