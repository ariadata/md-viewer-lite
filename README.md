<p align="center">
  <img src="icons/logo.png" alt="MD Viewer Lite" width="220">
</p>

<h1 align="center">MD Viewer Lite</h1>

<p align="center">
  Offline Markdown viewer for Windows
</p>

[![CI](https://github.com/ariadata/md-viewer-lite/actions/workflows/ci.yml/badge.svg)](https://github.com/ariadata/md-viewer-lite/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/ariadata/md-viewer-lite)](https://github.com/ariadata/md-viewer-lite/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)

An offline Markdown viewer built with Rust, Tauri 2, and WebView2. Markdown is rendered in Rust. The first public release is **1.0.0**.

- Opens `.md` and `.markdown` files, including drag and drop
- Tabs, recent files, and an optional table of contents
- Watches the open file and reloads when it changes on disk
- Bidirectional RTL/LTR text
- Code highlighting and Mermaid diagrams, loaded only when the document needs them
- Remote images are not loaded

## Download

Latest Windows build: [github.com/ariadata/md-viewer-lite/releases/latest](https://github.com/ariadata/md-viewer-lite/releases/latest)

| File | Download |
| --- | --- |
| Installer | [MD-Viewer-Lite-x64-setup.exe](https://github.com/ariadata/md-viewer-lite/releases/latest/download/MD-Viewer-Lite-x64-setup.exe) |
| Portable | [md-viewer-lite.exe](https://github.com/ariadata/md-viewer-lite/releases/latest/download/md-viewer-lite.exe) |
| Checksums | [SHA256SUMS.txt](https://github.com/ariadata/md-viewer-lite/releases/latest/download/SHA256SUMS.txt) |

Older builds stay on the [Releases](https://github.com/ariadata/md-viewer-lite/releases) page.

## Install

The installer is per-user and does not need administrator rights. It writes to `%LOCALAPPDATA%\MD Viewer Lite`. Uninstall with `uninstall.exe` in that folder, or from the Windows Apps list.

If WebView2 is missing, the installer runs the bundled Microsoft bootstrapper and downloads the runtime. Windows asks you to confirm MD Viewer Lite as the default app for `.md` and `.markdown`.

## Build

Windows prerequisites:

- Rust with the MSVC toolchain
- Node.js, used only to run the Tauri CLI at build time
- WebView2 Runtime

```powershell
.\build.ps1
```

Or:

```bat
build.cmd
```

Output:

- Portable executable: `target\release\md-viewer-lite.exe`
- NSIS installer: `target\release\bundle\nsis\`

## Run

```powershell
.\target\release\md-viewer-lite.exe
.\target\release\md-viewer-lite.exe .\README.md
.\target\release\md-viewer-lite.exe -new-window .\README.md
```

Development:

```powershell
npx --yes @tauri-apps/cli@2 dev
```

Tests:

```bash
cargo test
cargo check
```

Every pull request and every push to `main` runs `cargo test`. The installer is built only when a version tag is pushed.

## Releases

Push a tag that matches the version in `Cargo.toml` and `tauri.conf.json`, for example `v1.0.0`. The release workflow builds on `windows-latest` and attaches these files:

- `MD-Viewer-Lite_1.0.0_x64-setup.exe`
- `MD-Viewer-Lite-x64-setup.exe`
- `md-viewer-lite.exe`
- `SHA256SUMS.txt`

`MD-Viewer-Lite-x64-setup.exe` is the stable installer name used by the latest-download links.

The GitHub release is created as a draft so the notes can be edited before it is published.

## Settings

Settings live in `%APPDATA%\md-viewer-lite\settings.json`. Logs are written to `%APPDATA%\md-viewer-lite\md-viewer-lite.log`.

## Contributors

- [Mehrdad Amini](https://github.com/pcmehrdad)
- [Mostafa Moeini](https://github.com/mostafamoeini)

## License

[MIT](LICENSE)
