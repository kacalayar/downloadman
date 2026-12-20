# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :--- |
| `0.1.x` (latest) | :white_check_mark: |
| Older pre-releases | :x: |

## Reporting a Vulnerability

**Please do not report security vulnerabilities through public GitHub issues.**

Instead, use **GitHub Private Vulnerability Reporting** (`Security` tab → *Report a vulnerability*). Please include:

- A clear description of the vulnerability and potential impact
- Steps to reproduce or a minimal proof-of-concept
- Affected DownloadMan version, Windows version, and browser version (if applicable)

We aim to acknowledge reports within **72 hours** and share a remediation timeline within **7 days**.

## Security Areas of Focus

Because DownloadMan interacts with local browser sessions and the Windows filesystem, we treat the following areas as high priority:

1. **Named Pipe IPC (`\\.\pipe\downloadman-ipc`)** — Restricted via a Windows DACL to the current user's SID; all frames are strictly capped at `MAX_IPC_FRAME_BYTES` (1 MiB).
2. **Sensitive Browser Headers (`Cookies`, `Authorization`, `Referer`)** — Passed strictly over local IPC, never written to application logs.
3. **Filename & Path Sanitization** — All server-supplied filenames (`Content-Disposition` / URL paths) are sanitized against path traversal (`..`, drive letters, UNC paths), illegal Windows characters, and reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1-9`, `LPT1-9`).
4. **TLS Verification** — HTTPS downloads use `reqwest` with `rustls-tls` certificate validation enabled by default.
5. **No Admin Privileges Required** — NSIS installer writes Native Messaging host keys under `HKCU` rather than `HKLM`.
