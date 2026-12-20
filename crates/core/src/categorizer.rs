use crate::models::CategoryRule;
use std::path::{Path, PathBuf};

/// Builds the default IDM-style category rules rooted under `base_download_dir`.
pub fn default_categories(base_download_dir: &Path) -> Vec<CategoryRule> {
    let dir = |sub: &str| base_download_dir.join(sub).to_string_lossy().into_owned();
    let list = |items: &[&str]| items.iter().map(|s| (*s).to_string()).collect();

    vec![
        CategoryRule {
            id: "compressed".to_string(),
            name: "Compressed".to_string(),
            extensions: list(&["zip", "rar", "7z", "tar", "gz", "bz2", "xz", "zst", "iso"]),
            mime_prefixes: list(&[
                "application/zip",
                "application/x-rar",
                "application/x-7z",
                "application/gzip",
                "application/x-tar",
            ]),
            default_dir: dir("Compressed"),
        },
        CategoryRule {
            id: "documents".to_string(),
            name: "Documents".to_string(),
            extensions: list(&[
                "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "md", "epub", "csv",
            ]),
            mime_prefixes: list(&[
                "application/pdf",
                "application/msword",
                "application/vnd.openxmlformats",
                "text/plain",
            ]),
            default_dir: dir("Documents"),
        },
        CategoryRule {
            id: "music".to_string(),
            name: "Music".to_string(),
            extensions: list(&["mp3", "flac", "wav", "aac", "ogg", "m4a", "opus", "wma"]),
            mime_prefixes: list(&["audio/"]),
            default_dir: dir("Music"),
        },
        CategoryRule {
            id: "video".to_string(),
            name: "Video".to_string(),
            extensions: list(&["mp4", "mkv", "webm", "avi", "mov", "wmv", "flv", "m4v"]),
            mime_prefixes: list(&["video/"]),
            default_dir: dir("Video"),
        },
        CategoryRule {
            id: "programs".to_string(),
            name: "Programs".to_string(),
            extensions: list(&["exe", "msi", "msix", "appx", "dmg", "deb", "rpm", "apk"]),
            mime_prefixes: list(&[
                "application/x-msdownload",
                "application/x-msi",
                "application/vnd.microsoft.portable-executable",
            ]),
            default_dir: dir("Programs"),
        },
        CategoryRule {
            id: "general".to_string(),
            name: "General".to_string(),
            extensions: vec![],
            mime_prefixes: vec![],
            default_dir: base_download_dir.to_string_lossy().into_owned(),
        },
    ]
}

/// Resolves the best matching category rule for a filename + optional MIME type.
pub fn match_category<'a>(
    rules: &'a [CategoryRule],
    filename: &str,
    mime_type: Option<&str>,
) -> &'a CategoryRule {
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());

    if let Some(ext) = ext.as_deref() {
        if let Some(rule) = rules
            .iter()
            .find(|r| r.id != "general" && r.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)))
        {
            return rule;
        }
    }

    if let Some(mime) = mime_type.map(|m| m.split(';').next().unwrap_or(m).trim().to_ascii_lowercase()) {
        if let Some(rule) = rules.iter().find(|r| {
            r.id != "general"
                && r.mime_prefixes
                    .iter()
                    .any(|prefix| mime.starts_with(&prefix.to_ascii_lowercase()))
        }) {
            return rule;
        }
    }

    rules
        .iter()
        .find(|r| r.id == "general")
        .unwrap_or(&rules[0])
}

/// Computes a sensible default user Downloads directory path.
pub fn system_downloads_dir() -> PathBuf {
    #[cfg(windows)]
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        return PathBuf::from(profile).join("Downloads");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join("Downloads");
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}
