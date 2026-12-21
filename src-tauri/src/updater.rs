use downloadman_core::sha256_file_hex;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::time::Duration;

const RELEASES_API_URL: &str =
    "https://api.github.com/repos/kacalayar/downloadman/releases/latest";
const USER_AGENT: &str = "DownloadMan-Updater/0.2";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub update_available: bool,
    pub current_version: String,
    pub latest_version: String,
    pub release_url: String,
    pub release_notes: String,
    pub installer_name: Option<String>,
    pub installer_url: Option<String>,
    pub expected_sha256: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw.trim().trim_start_matches(['v', 'V']);
    let core = clean.split('-').next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

pub fn parse_sha256sums(sums_text: &str, target_filename: &str) -> Option<String> {
    for line in sums_text.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name) = parts.next() else {
            continue;
        };
        let clean_name = name.trim_start_matches('*');
        if clean_name.eq_ignore_ascii_case(target_filename) && hash.len() == 64 {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub async fn check_for_updates() -> Result<UpdateInfo, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let client = Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .get(RELEASES_API_URL)
        .send()
        .await
        .map_err(|e| format!("Failed to reach GitHub Releases: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "GitHub Releases API returned status {}",
            resp.status()
        ));
    }

    let body = resp
        .text()
        .await
        .map_err(|e| format!("Failed to read release metadata: {e}"))?;
    let release: GithubRelease = serde_json::from_str(&body)
        .map_err(|e| format!("Failed to parse release metadata: {e}"))?;

    let latest = release.tag_name.trim_start_matches(['v', 'V']).to_string();
    let available = is_newer_version(&latest, &current);

    let installer = release.assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        lower.ends_with("-setup.exe") && lower.contains("x64")
    });

    let mut expected_sha256 = None;
    if let (Some(inst), Some(sums_asset)) = (
        installer,
        release
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt")),
    ) {
        if let Ok(sums_resp) = client.get(&sums_asset.browser_download_url).send().await {
            if let Ok(text) = sums_resp.text().await {
                expected_sha256 = parse_sha256sums(&text, &inst.name);
            }
        }
    }

    Ok(UpdateInfo {
        update_available: available,
        current_version: current,
        latest_version: latest,
        release_url: release.html_url,
        release_notes: release.body,
        installer_name: installer.map(|a| a.name.clone()),
        installer_url: installer.map(|a| a.browser_download_url.clone()),
        expected_sha256,
    })
}

/// Downloads the verified NSIS installer to `%TEMP%\DownloadMan-Updates`,
/// validates its SHA-256 digest against `SHA256SUMS.txt`, and launches it.
pub async fn download_and_launch_installer(
    installer_url: String,
    installer_name: String,
    expected_sha256: Option<String>,
) -> Result<(), String> {
    let expected = expected_sha256
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| s.len() == 64)
        .ok_or_else(|| {
            "Missing SHA-256 checksum from release; refusing to execute unverified installer."
                .to_string()
        })?;

    if !installer_url.starts_with("https://github.com/kacalayar/downloadman/releases/download/") {
        return Err("Refusing to download update from unexpected origin.".to_string());
    }

    let safe_name = std::path::Path::new(&installer_name)
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Invalid installer filename".to_string())?;
    if !is_valid_installer_name(safe_name) {
        return Err(
            "Refusing to launch update: expected a Windows *-setup.exe installer.".to_string(),
        );
    }

    let temp_dir = std::env::temp_dir().join("DownloadMan-Updates");
    std::fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;
    let installer_path = temp_dir.join(safe_name);

    let client = Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .get(&installer_url)
        .send()
        .await
        .map_err(|e| format!("Failed to download update: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Update download returned HTTP {}", resp.status()));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed reading update installer: {e}"))?;

    let dest = installer_path.clone();
    let actual_sha = tokio::task::spawn_blocking(move || -> Result<String, String> {
        let mut f = std::fs::File::create(&dest).map_err(|e| e.to_string())?;
        f.write_all(&bytes).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
        sha256_file_hex(&dest).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;

    if actual_sha != expected {
        let _ = std::fs::remove_file(&installer_path);
        return Err(format!(
            "SHA-256 verification failed for update installer (expected {expected}, got {actual_sha})"
        ));
    }

    std::process::Command::new(&installer_path)
        .spawn()
        .map_err(|e| format!("Failed to launch update installer: {e}"))?;

    Ok(())
}

pub fn is_valid_installer_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with("-setup.exe") && !lower.contains(['/', '\\'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_installer_filename_extension() {
        assert!(is_valid_installer_name("DownloadMan_0.4.0_x64-setup.exe"));
        assert!(!is_valid_installer_name("evil.bat"));
        assert!(!is_valid_installer_name("payload.exe"));
        assert!(!is_valid_installer_name("../DownloadMan_0.4.0_x64-setup.exe"));
    }

    #[test]
    fn compares_semver_correctly() {
        assert!(is_newer_version("0.2.0", "0.1.2"));
        assert!(is_newer_version("v1.0.0", "0.9.9"));
        assert!(!is_newer_version("0.1.2", "0.1.2"));
        assert!(!is_newer_version("0.1.1", "0.1.2"));
        assert!(is_newer_version("0.2.0-beta.1", "0.1.9"));
    }

    #[test]
    fn parses_sha256sums_lines() {
        let expected = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let text = format!(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  other.zip\n{expected}  DownloadMan_0.2.0_x64-setup.exe\n"
        );
        assert_eq!(
            parse_sha256sums(&text, "DownloadMan_0.2.0_x64-setup.exe").as_deref(),
            Some(expected)
        );
        assert_eq!(parse_sha256sums(&text, "missing.exe"), None);
    }
}
