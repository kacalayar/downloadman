# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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
