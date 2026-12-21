# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.1] - 2026-12-21

### Changed
- Redesigned top toolbar to a clean IDM-inspired **icon-only layout** (color-coded 36×36 action buttons with tooltips & `aria-label`, grouped dividers, zero text wrapping) and fixed the search box width so it never collapses.
- Removed hardcoded version label from sidebar subtitle (`Rust Engine`).

## [0.4.0] - 2026-12-21

### Fixed (Ponytail Audit Hardening)
- **HLS engine**: rejects encrypted `#EXT-X-KEY` playlists (`METHOD != NONE`) instead of saving unreadable files; streams segments directly to `<part>.hls/` temp files (bounded RAM + resume support); drains all sibling tasks on error.
- **HTTP engine**: resets retry counter only after real payload bytes arrive (prevents infinite 0-byte retry loop); removes dead `Coordinator.max_connections`; shares `build_common_headers()` across HTTP and HLS.
- **Manager & SQLite**: `delete_download` waits for active worker exit and cleans `.hls`/`.ytdlp` temp folders; `pause_download` never overwrites `completed` rows; `list_snapshots` fetches segments in a single batch query (eliminates N+1).
- **Security & hygiene**: updater validates `*-setup.exe` filename; `pending_captures` evicts abandoned entries (>10 min TTL) so cookies never leak; NSIS uninstall cleans `%APPDATA%\com.downloadman.app\hosts\`; removed unused `packaging/hosts/*.json.in` templates; propagated `rust-version.workspace = true`.
- **UI & Extension**: delete confirmation dialog for unfinished downloads; **Open Release** fallback link when `SHA256SUMS.txt` is unavailable; batch download reports per-URL failures; `is_video_site` single source of truth from Rust; extension pushes sniffed media via `tabs.sendMessage` instead of polling every tab every 2.5s.
- **Tests**: added unit tests for encrypted HLS rejection, concurrent `SparsePartWriter::write_at` offset integrity, and updater installer extension validation.

## [0.3.2] - 2026-12-21

### Fixed
- **Fixed unclickable toolbar & sidebar buttons when download list is non-empty**: moved `ToolbarBtn` and `NavItem` to module scope (inline components were unmounting/remounting on every 10 Hz snapshot tick and swallowing clicks!) and made snapshot emitting skip idle ticks in `manager.rs`.
- **Upgraded `yt-dlp` YouTube format detection & downloading**:
  - Removed restrictive `[ext=mp4]` source filter so **4K/2160p, 1440p, 1080p60, VP9, AV1, and Opus** streams are all detected and merged cleanly into MP4 when `ffmpeg` is available.
  - Added ffmpeg-aware progressive fallback selector when `ffmpeg` is not installed so videos never download without audio.
  - Isolated temp directory output (`%(id)s.%(ext)s`) so `ffmpeg` never rejects `.part` filenames during muxing.
  - Added concurrent `stderr` draining (prevents Windows 64 KiB pipe deadlock) and surfaces real `yt-dlp` error lines.
  - Added `--retries 5 --fragment-retries 5 --extractor-retries 3 --concurrent-fragments 4`, `--referer`, and `--user-agent`.
- Added `/live/` detection on YouTube in `extension/src/content.js`.
- Added anti-regression checks in `scripts/verify-app.mjs` for inline components inside `Toolbar.tsx` and `Sidebar.tsx`.

## [0.3.1] - 2026-12-20

### Fixed
- Fixed browser extension showing **Disconnected** in Chrome/Edge/Brave by embedding a fixed public RSA-2048 `"key"` in `extension/manifests/chrome.json` (permanent ID: `knleigknhccnfafjpjeginlhkijbcbgk`) and updating `hooks.nsh` + host templates.
- Added automatic `HKCU` Native Messaging Host registration on startup (`src-tauri/src/native_host.rs`) and a **Repair Link** button in Settings.
- Displayed exact native messaging error details inside the extension popup when disconnected.

## [0.3.0] - 2026-12-20

### Added
- **Floating "Download with DownloadMan" Video Button** (`extension/src/content.js`) + `webRequest.onHeadersReceived` sniffer for `.mp4`/`.webm`/`.m3u8` streams and YouTube/Vimeo/Twitch/Dailymotion watch pages in both Chrome and Firefox extensions.
- **Optional `yt-dlp` + `ffmpeg` Video Handler** (`crates/core/src/protocol/ytdlp.rs`) implementing `ProtocolHandler` with live progress parsing, cancellation, and hidden console execution on Windows.
- **Quality / Resolution Picker** in *New Download* dialog for YouTube & supported streaming sites (`Best MP4`, `1080p`, `720p`, `Audio Only M4A`).
- **`yt-dlp` & `ffmpeg` Status Panel** in Settings with one-line `winget install yt-dlp.yt-dlp Gyan.FFmpeg` hint.

### Fixed
- Fixed `If-Range` ETag mismatch restart reusing the cancelled `CancellationToken` (now cancels sibling workers cleanly and mints a fresh token on restart).

## [0.2.0] - 2026-12-20

### Added
- **SHA-256 Verified Auto-Updater** via GitHub Releases (`check_for_updates` & `install_update`) with startup check toggle and in-app *Update Now* banner (no code-signing secret required).
- **HLS (`.m3u8`) Video Stream Downloader** (`HlsProtocolHandler`) with master/media playlist parser, highest-bandwidth variant auto-selection, concurrent segment download, and ordered `.ts` output.
- **Batch URL Pattern Importer** (`https://example.com/file[001-010].zip`, optional step `[:step]`, max 500 URLs) with live preview modal.
- **Streaming Checksum Verifier** (`SHA-256` & `MD5`) directly in the completed download detail panel.
- **Auto-Shutdown / Sleep on Queue Completion** option in Settings with cancelable 60-second shutdown banner (`shutdown /a`).

### Fixed
- Fixed `SpeedLimiter` token-bucket livelock under Windows timer jitter by reserving tokens cleanly (allowing brief negative balance).
- Fixed panic in `Coordinator` when `If-Range` ETag mismatch calls `reset_single_stream()` while another worker finishes its stale segment index.

## [0.1.2] - 2026-12-20

### Fixed
- Fixed blank/frozen/uncloseable *New Download* & *Progress* popup windows on Windows caused by creating `WebviewWindow` synchronously on the UI thread (`open_new_download_window`, `open_progress_window`, and tray `add_url` handler).
- Prevented window label collisions during rapid browser captures (`new-download-*` unique labels + `capabilities/default.json` wildcard).
- Added React `ErrorBoundary`, `try/catch` error reporting, and `Escape` close shortcut to popup windows.

### Added
- 5 new end-to-end Rust core integration scenarios (`HEAD` 405 fallback, `If-Range` ETag mismatch clean restart, speed limiter throttling, URL refresh & delete cleanup, SQLite settings/queue persistence).
- Automated static guard & extension scenario suite (`scripts/verify-app.mjs`) in CI covering WebView2 UI-thread deadlock checks, Tokio runtime setup check, frontend/backend IPC command parity, capabilities coverage, and 12 `shouldIntercept()` browser extension cases.

## [0.1.1] - 2026-12-20

### Fixed
- Fixed instant crash on startup caused by calling `DownloadManager::open` (which spawns Tokio background tasks) outside Tauri's async runtime context.
- Added lightweight panic logger writing to `%APPDATA%\com.downloadman.app\crash.log` for release builds.

## [0.1.0] - 2026-12-20

### Added
- Rust workspace with `downloadman-protocol-ipc`, `downloadman-core`, `downloadman-nmh-bridge`, and Tauri v2 desktop shell.
- Dynamic multi-segment HTTP/HTTPS download engine with work stealing, `If-Range` (`ETag`/`Last-Modified`) resume validation, and exponential backoff retries.
- Single `.part` NTFS sparse file writer using positional `seek_write` I/O (zero merge freeze).
- SQLite persistence (WAL mode) for downloads, segments, queues, categories, and settings.
- Hierarchical token-bucket speed limiter (global and per-download).
- Automatic folder categorization and Windows filename sanitization (RFC 5987 + reserved device names).
- Shared Manifest V3 browser extension for Chrome/Edge/Brave and Firefox + Native Messaging Host bridge over user-SID-restricted Windows Named Pipe.
- Multi-window React 19 + TypeScript UI (Main window with virtualized table & live Segment Map Bar, New Download dialog, Progress window, Settings & Scheduler dialogs).
- System tray integration, native Windows clipboard listener, and Dark / Light / System themes.
- NSIS installer hooks for automatic `HKCU` Native Messaging Host registration/cleanup.
- GitHub Actions CI/CD pipelines (`ci.yml`, `release.yml`), issue/PR templates, Dependabot, and open-source documentation.
