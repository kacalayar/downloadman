use percent_encoding::percent_decode_str;
use std::path::{Path, PathBuf};
use url::Url;

const MAX_FILENAME_CHARS: usize = 180;

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Determines the best filename using priority:
/// 1. `Content-Disposition` (RFC 5987 `filename*=` preferred over `filename=`)
/// 2. Explicit hint (e.g. from browser extension)
/// 3. URL path segment (percent-decoded)
/// 4. Fallback `download.<ext>` derived from `mime_type`
pub fn resolve_filename(
    url: &Url,
    content_disposition: Option<&str>,
    hint: Option<&str>,
    mime_type: Option<&str>,
) -> String {
    let candidate = content_disposition
        .and_then(parse_content_disposition)
        .or_else(|| hint.map(str::to_string).filter(|s| !s.trim().is_empty()))
        .or_else(|| filename_from_url(url))
        .unwrap_or_else(|| "download".to_string());

    let mut sanitized = sanitize_filename(&candidate);

    // Append a guessed extension only when there is no extension yet.
    if Path::new(&sanitized).extension().is_none() {
        if let Some(ext) = mime_type.and_then(extension_from_mime) {
            sanitized.push('.');
            sanitized.push_str(ext);
        }
    }

    sanitized
}

/// Parses RFC 5987 (`filename*=UTF-8''...`) and classic (`filename="..."` or unquoted) values.
pub fn parse_content_disposition(header: &str) -> Option<String> {
    let mut plain: Option<String> = None;

    for part in header.split(';') {
        let trimmed = part.trim();
        let Some((key, raw_value)) = trimmed.split_once('=') else {
            continue;
        };
        let key_lower = key.trim().to_ascii_lowercase();
        let value = raw_value.trim();

        if key_lower == "filename*" {
            // Format: charset'lang'percent-encoded-value
            let encoded = value
                .splitn(3, '\'')
                .nth(2)
                .unwrap_or(value)
                .trim_matches('"');
            let decoded = percent_decode_str(encoded).decode_utf8_lossy().into_owned();
            if !decoded.trim().is_empty() {
                return Some(decoded);
            }
        } else if key_lower == "filename" {
            let unquoted = value.trim_matches('"').replace("\\\"", "\"");
            let decoded = percent_decode_str(&unquoted).decode_utf8_lossy().into_owned();
            if !decoded.trim().is_empty() {
                plain = Some(decoded);
            }
        }
    }

    plain
}

fn filename_from_url(url: &Url) -> Option<String> {
    let mut segments = url.path_segments()?;
    let last = segments.next_back()?.trim();
    if last.is_empty() {
        return None;
    }
    let decoded = percent_decode_str(last).decode_utf8_lossy().into_owned();
    if decoded.trim().is_empty() {
        None
    } else {
        Some(decoded)
    }
}

fn extension_from_mime(mime_type: &str) -> Option<&'static str> {
    let essence = mime_type.split(';').next()?.trim().to_ascii_lowercase();
    if essence.is_empty() || essence == "application/octet-stream" {
        return None;
    }
    mime_guess::get_mime_extensions_str(&essence)
        .and_then(|exts| exts.first().copied())
}

/// Sanitizes a server- or user-provided filename for safe storage on Windows NTFS.
/// Prevents path traversal, removes illegal characters, avoids trailing dots/spaces,
/// and prefixes reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`).
pub fn sanitize_filename(raw: &str) -> String {
    // Strip any directory components (both POSIX and Windows separators).
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(raw)
        .trim();

    let mut out = String::with_capacity(base.len());
    for ch in base.chars() {
        let illegal = matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            || (ch as u32) < 32;
        if illegal {
            out.push('_');
        } else {
            out.push(ch);
        }
    }

    let trimmed = out.trim_matches(|c| c == ' ' || c == '.');
    let mut clean = if trimmed.is_empty() || trimmed == ".." {
        "download".to_string()
    } else {
        trimmed.to_string()
    };

    // Enforce max length while preserving file extension when possible.
    if clean.chars().count() > MAX_FILENAME_CHARS {
        let path = Path::new(&clean);
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !ext.is_empty() && ext.len() < 20 {
            let max_stem = MAX_FILENAME_CHARS.saturating_sub(ext.len() + 1);
            let stem: String = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("download")
                .chars()
                .take(max_stem)
                .collect();
            clean = format!("{stem}.{ext}");
        } else {
            clean = clean.chars().take(MAX_FILENAME_CHARS).collect();
        }
    }

    // Check Windows reserved device names against the stem (case-insensitive).
    let stem_upper = Path::new(&clean)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&clean)
        .to_ascii_uppercase();
    if WINDOWS_RESERVED_NAMES.contains(&stem_upper.as_str()) {
        clean.insert(0, '_');
    }

    clean
}

/// Returns a non-colliding destination path inside `dir`, e.g. `file (1).zip`, `file (2).zip`.
pub fn deduplicate_path(dir: &Path, filename: &str) -> PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }

    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    let ext = path.extension().and_then(|s| s.to_str());

    for n in 1..10_000u32 {
        let name = match ext {
            Some(e) if !e.is_empty() => format!("{stem} ({n}).{e}"),
            _ => format!("{stem} ({n})"),
        };
        let next = dir.join(name);
        if !next.exists() {
            return next;
        }
    }

    dir.join(format!("{}-{}", uuid::Uuid::new_v4(), filename))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rfc5987_utf8_filename() {
        let header = "attachment; filename=\"fallback.pdf\"; filename*=UTF-8''laporan%20final%202026.pdf";
        assert_eq!(
            parse_content_disposition(header).as_deref(),
            Some("laporan final 2026.pdf")
        );
    }

    #[test]
    fn sanitizes_windows_reserved_and_illegal_chars() {
        assert_eq!(sanitize_filename("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_filename("NUL"), "_NUL");
        assert_eq!(sanitize_filename(r"..\..\evil\a:b?c*.zip"), "a_b_c_.zip");
        assert_eq!(sanitize_filename("   ...  "), "download");
        assert_eq!(sanitize_filename("report.pdf."), "report.pdf");
    }
}
