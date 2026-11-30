# Builds

## Targets

| Device | Target | Status |
| --- | --- | --- |
| macOS Apple Silicon | `aarch64-apple-darwin` | built and rendered here |
| macOS Intel | `x86_64-apple-darwin` | built here |
| Windows x64 | `x86_64-pc-windows-gnu` | built here with mingw-w64 |
| Windows x64 (MSVC) | `x86_64-pc-windows-msvc` | CI |
| Linux x64 | `x86_64-unknown-linux-gnu` | Docker / CI |
| iOS, Android, web | — | not supported (filesystem, dialogs, blocking HTTP) |

Rust 1.99.1 is pinned. Rune is pinned by git revision; do not mix revisions.

## macOS

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin
```

Outputs land in `target/<target>/release/playbooks`.

## Windows (GNU cross-build from macOS)

```sh
brew install mingw-w64
rustup target add x86_64-pc-windows-gnu
export PATH="/opt/homebrew/opt/mingw-w64/bin:$PATH"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
cargo build --release --locked -p playbooks --target x86_64-pc-windows-gnu
```

The MSVC build is what CI produces. The GNU build proves the code and dependencies compile for
Windows; test the resulting `.exe` on a Windows machine before shipping it.

## Linux (Docker from macOS)

```sh
docker run --rm -v "$PWD":/src -w /src rust:1.99.1-bookworm bash -lc '
  apt-get update &&
  apt-get install -y libxkbcommon-dev libwayland-dev libx11-xcb-dev libdbus-1-dev \
    libfontconfig1-dev libssl-dev libasound2-dev libudev-dev pkg-config &&
  cargo build --release --locked -p playbooks --target-dir target/linux'
```

Output: `target/linux/release/playbooks`.

## CI

`.github/workflows/build.yml` runs the same tests and a release build on `macos-14`,
`windows-latest` and `ubuntu-24.04`, and uploads each artifact. Linux jobs install the windowing,
D-Bus, font and audio headers Rune needs.
