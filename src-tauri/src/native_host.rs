use serde_json::json;
use std::path::{Path, PathBuf};

pub const CHROME_EXTENSION_ID: &str = "knleigknhccnfafjpjeginlhkijbcbgk";
pub const FIREFOX_EXTENSION_ID: &str = "downloadman@local.dev";
pub const NATIVE_HOST_NAME: &str = "com.downloadman.host";

fn find_host_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let candidates = [
        dir.join("resources").join("downloadman-host.exe"),
        dir.join("downloadman-host.exe"),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

/// Writes Native Messaging host manifests and registers `HKCU` registry keys for
/// Chrome, Edge, Brave, and Firefox (no administrator privileges required).
pub fn register_native_messaging_hosts(app_data_dir: &Path) -> Result<String, String> {
    let host_exe = find_host_exe().ok_or_else(|| {
        "downloadman-host.exe not found in application directory".to_string()
    })?;

    let hosts_dir = app_data_dir.join("hosts");
    std::fs::create_dir_all(&hosts_dir).map_err(|e| e.to_string())?;

    let host_path_str = host_exe.to_string_lossy().into_owned();
    let chrome_manifest = json!({
        "name": NATIVE_HOST_NAME,
        "description": "DownloadMan Native Messaging Host (Chromium browsers)",
        "path": host_path_str,
        "type": "stdio",
        "allowed_origins": [
            format!("chrome-extension://{CHROME_EXTENSION_ID}/")
        ]
    });
    let firefox_manifest = json!({
        "name": NATIVE_HOST_NAME,
        "description": "DownloadMan Native Messaging Host (Mozilla Firefox)",
        "path": host_path_str,
        "type": "stdio",
        "allowed_extensions": [FIREFOX_EXTENSION_ID]
    });

    let chrome_path = hosts_dir.join(format!("{NATIVE_HOST_NAME}.chrome.json"));
    let firefox_path = hosts_dir.join(format!("{NATIVE_HOST_NAME}.firefox.json"));

    std::fs::write(
        &chrome_path,
        serde_json::to_string_pretty(&chrome_manifest).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(
        &firefox_path,
        serde_json::to_string_pretty(&firefox_manifest).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let chrome_str = chrome_path.to_string_lossy().into_owned();
        let firefox_str = firefox_path.to_string_lossy().into_owned();
        let entries = [
            (
                format!(r"HKCU\Software\Google\Chrome\NativeMessagingHosts\{NATIVE_HOST_NAME}"),
                chrome_str.as_str(),
            ),
            (
                format!(r"HKCU\Software\Microsoft\Edge\NativeMessagingHosts\{NATIVE_HOST_NAME}"),
                chrome_str.as_str(),
            ),
            (
                format!(
                    r"HKCU\Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\{NATIVE_HOST_NAME}"
                ),
                chrome_str.as_str(),
            ),
            (
                format!(r"HKCU\Software\Mozilla\NativeMessagingHosts\{NATIVE_HOST_NAME}"),
                firefox_str.as_str(),
            ),
        ];

        for (key, value) in entries {
            let status = std::process::Command::new("reg")
                .args(["add", &key, "/ve", "/t", "REG_SZ", "/d", value, "/f"])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| format!("Failed to invoke reg.exe: {e}"))?;
            if !status.success() {
                return Err(format!("Failed to write registry key {key}"));
            }
        }
    }

    Ok(format!(
        "Registered Native Messaging Host for Chrome/Edge/Brave ({CHROME_EXTENSION_ID}) and Firefox ({FIREFOX_EXTENSION_ID})"
    ))
}
