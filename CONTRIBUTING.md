# Contributing to DownloadMan

Thank you for your interest in contributing to **DownloadMan**! Every bug report, feature suggestion, documentation improvement, and pull request helps make the project better.

## Code of Conduct

By participating in this project, you agree to abide by the [Code of Conduct](./CODE_OF_CONDUCT.md).

## Getting Started

### Prerequisites (Windows)

1. **Rust toolchain** (`stable-x86_64-pc-windows-msvc`, 1.80+): https://rustup.rs/
2. **Visual Studio 2022 Build Tools** with the *Desktop development with C++* workload.
3. **Node.js LTS (20+)** and **pnpm (9+)**.
4. **WebView2 Runtime** (pre-installed on Windows 11).

### Local Development

```powershell
# Clone your fork and install JS dependencies
git clone https://github.com/<your-username>/downloadman.git
cd downloadman
pnpm install

# Build the Native Messaging Host bridge
cargo build -p downloadman-nmh-bridge

# Run the Tauri app in dev mode (hot-reloads React UI)
pnpm tauri dev

# Build browser extensions (outputs extension/dist/chrome and extension/dist/firefox)
pnpm ext:build
```

### Testing a Browser Extension Locally

1. Run `pnpm ext:build`.
2. Build `downloadman-host.exe` (`cargo build --release -p downloadman-nmh-bridge`).
3. Copy `packaging/hosts/com.downloadman.host.chrome.json.in` (or `.firefox.json.in`), replace `__HOST_PATH__` with the JSON-escaped absolute path to `downloadman-host.exe`, and register it under:
   - Chrome: `HKCU\Software\Google\Chrome\NativeMessagingHosts\com.downloadman.host`
   - Edge: `HKCU\Software\Microsoft\Edge\NativeMessagingHosts\com.downloadman.host`
   - Brave: `HKCU\Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\com.downloadman.host`
   - Firefox: `HKCU\Software\Mozilla\NativeMessagingHosts\com.downloadman.host`
4. Load `extension/dist/chrome` as an unpacked extension in Chrome/Edge, or `extension/dist/firefox/manifest.json` in `about:debugging`.

## Checks Before Opening a PR

Please run the same checks enforced by GitHub Actions CI:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm typecheck
pnpm lint
pnpm build
pnpm ext:build
```

## Commit & PR Guidelines

- Follow **[Conventional Commits](https://www.conventionalcommits.org/)** (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`, `ci:`).
- Keep PRs focused on a single logical change.
- Add or update unit/integration tests for any behavior change in `crates/core` or `crates/nmh-bridge`.
- Include screenshots or short screen recordings for UI changes.
- Flag any change to IPC message contracts (`crates/protocol-ipc`), SQLite schema migrations, or NSIS registry hooks clearly in the PR description.

## Reporting Bugs & Requesting Features

Use the structured issue templates under `.github/ISSUE_TEMPLATE/` so maintainers have the exact Windows version, browser version, and reproduction steps needed.
