# DownloadMan

[![CI](https://github.com/kacalayar/downloadman/actions/workflows/ci.yml/badge.svg)](https://github.com/kacalayar/downloadman/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/kacalayar/downloadman?include_prereleases)](https://github.com/kacalayar/downloadman/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](./LICENSE-MIT)
[![Platform: Windows 10/11](https://img.shields.io/badge/platform-Windows%2010%2F11-0078D6.svg)](#requirements)

A fast, modern, open-source **Windows download manager inspired by IDM (Internet Download Manager)**, built with a **Rust** async download engine and **Tauri v2 + React/TypeScript**.

> **Status:** Active development (`v0.3.0`). Please report issues via [GitHub Issues](https://github.com/kacalayar/downloadman/issues).

---

## Highlights

- **Dynamic Multi-Segment Engine (Rust)** — Splits downloads across up to 32 parallel HTTP/HTTPS connections and dynamically steals work from the slowest active segment to maximize bandwidth.
- **Single `.part` File (Zero Merge Freeze)** — Uses NTFS sparse files and positional `seek_write` I/O instead of separate chunk files. Finishing a 20 GB download is an instant file rename with no 2× disk space overhead.
- **Crash-Safe Pause & Resume** — Persists segment offsets in SQLite (WAL mode) every 2 seconds and on pause/shutdown. Uses `If-Range` (`ETag` / `Last-Modified`) checks so corrupted resumes never happen.
- **Browser Extension Bridge (Chrome/Edge/Brave & Firefox)** — Shared Manifest V3 extension communicates with a lightweight Rust Native Messaging Host (`downloadman-host.exe`) over a user-SID-restricted Windows Named Pipe, forwarding `Cookies`, `Referer`, and `User-Agent` — and auto-launching the desktop app if closed.
- **Classic IDM Workflow, Modern Windows 11 UI** — *New Download* popup dialog, optional *Download Progress* window with a live **Segment Map Bar** & speed sparkline, system tray persistence, and native Windows toast notifications.
- **Daily Productivity** — Queues & scheduler, hierarchical token-bucket speed limiter (global & per-download), automatic folder categorization, native Windows clipboard URL listener, and Dark / Light / System themes.

## Architecture

```mermaid
flowchart LR
    EXT["Browser Extension (MV3)\nChrome / Edge / Brave / Firefox"] <-->|"Native Messaging\n4-byte LE JSON"| NMH["downloadman-host.exe\n(Rust Bridge)"]
    NMH <-->|"Windows Named Pipe\nUser-SID ACL"| APP["DownloadMan Desktop\n(Tauri v2 + React)"]
    APP --> CORE["downloadman-core\nHTTP Engine • Work Stealing • Limiter"]
    CORE --> DISK["SparsePartWriter\nSingle .part + seek_write"]
    CORE --> DB["SQLite (WAL)\nResume State • Queues • Settings"]
```

| Crate / Package | Role |
| :--- | :--- |
| `crates/protocol-ipc` | Shared `serde` message contract for Native Messaging & Named Pipe IPC |
| `crates/core` | Modular `ProtocolHandler` trait, dynamic HTTP splitter, disk writer, token-bucket limiter, SQLite, queue & scheduler |
| `crates/nmh-bridge` | Tiny standalone `downloadman-host.exe` Native Messaging Host with desktop auto-launch |
| `src-tauri` | Tauri v2 desktop shell, Named Pipe server, tray, native clipboard monitor, multi-window manager |
| `src/` | React 19 + TypeScript + Tailwind CSS UI (virtualized table, live segment visualizer, popups) |
| `extension/` | Shared MV3 browser extension producing `dist/chrome` and `dist/firefox` |
| `packaging/` | NSIS post-install/uninstall registry hooks & Native Messaging host manifest templates |

## Requirements

- **Windows 10 (1809+) or Windows 11** (x64)
- **WebView2 Runtime** (pre-installed on Windows 11 and most Windows 10 systems)

## Installation (Users)

1. Download the latest `DownloadMan_<version>_x64-setup.exe` and browser extension ZIP from the [Releases](https://github.com/kacalayar/downloadman/releases) page (or from the latest successful **GitHub Actions** CI workflow run artifacts).
2. Run the NSIS installer. It automatically registers the Native Messaging Host under `HKCU` for **Chrome**, **Edge**, **Brave**, and **Firefox** (no admin prompt required).
3. Install the browser extension:
   - **Chrome / Edge / Brave**: Open `chrome://extensions`, enable *Developer mode*, click *Load unpacked*, and select the extracted `downloadman-extension-chrome` folder.
   - **Firefox**: Open `about:debugging#/runtime/this-firefox`, click *Load Temporary Add-on...*, and select `manifest.json` from the extracted `downloadman-extension-firefox` folder.

> Verify downloads using the `SHA256SUMS.txt` file attached to each release.

## Building from Source

### Prerequisites

- [Rust](https://rustup.rs/) (`stable-x86_64-pc-windows-msvc`, Rust 1.80+)
- Visual Studio 2022 Build Tools (*Desktop development with C++* + Windows SDK)
- [Node.js](https://nodejs.org/) LTS (20+) and [pnpm](https://pnpm.io/) (9+)

### Commands

```powershell
# Install frontend dependencies
pnpm install

# Run Rust format, lint, and full test suite (includes mock HTTP server)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Typecheck, lint, and build the frontend & browser extensions
pnpm typecheck
pnpm lint
pnpm build
pnpm ext:build

# Build desktop app + NSIS installer (build the host binary first)
cargo build --release -p downloadman-nmh-bridge
Copy-Item target\release\downloadman-host.exe src-tauri\resources\downloadman-host.exe -Force
pnpm tauri build
```

## Roadmap

- [x] **v0.1 (MVP Core)** — Multi-segment HTTP/HTTPS engine, single `.part` sparse file writer, SQLite resume, queues & scheduler, speed limiter, clipboard monitor, tray, Chrome & Firefox MV3 bridge, NSIS installer, GitHub CI/CD.
- [x] **v0.2** — HLS (`.m3u8`) video stream downloader (master/media playlists), SHA-256/MD5 checksum verifier, batch URL pattern importer (`file[001-100].zip`), auto-shutdown/sleep on queue completion, and **SHA-256-verified GitHub Releases auto-updater**.
- [x] **v0.3** — Browser extension floating *"Download with DownloadMan"* button + `webRequest` media sniffer (Chrome & Firefox) and optional **`yt-dlp` + `ffmpeg`** YouTube/streaming video integration with resolution picker.
- [ ] **v0.4** — Signed Windows binaries (Authenticode), DASH (`.mpd`) support, and store-published browser extensions.

## Contributing

Contributions are welcome! Please read [CONTRIBUTING.md](./CONTRIBUTING.md) and our [Code of Conduct](./CODE_OF_CONDUCT.md) before opening a pull request.

## Security

Please report security vulnerabilities privately as described in [SECURITY.md](./SECURITY.md).

## License

Dual-licensed under either of:

- **Apache License, Version 2.0** ([LICENSE-APACHE](./LICENSE-APACHE))
- **MIT License** ([LICENSE-MIT](./LICENSE-MIT))

at your option.
