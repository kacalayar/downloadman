use crate::native_host;
use crate::state::{AppState, PendingCapture};
use crate::updater::{self, UpdateInfo};
use crate::windows_ui;
use downloadman_core::{
    compute_file_checksum, detect_media_tools, expand_url_pattern, probe_media_formats,
    AppSettings, CategoryRule, ChecksumResult, DownloadQueue, DownloadRequest, DownloadSnapshot,
    MediaInfo, MediaToolsStatus, ProbeResult,
};
use std::collections::BTreeMap;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt as AutostartExt;
use tauri_plugin_opener::OpenerExt;

#[tauri::command]
pub async fn probe_url(
    state: State<'_, AppState>,
    request: DownloadRequest,
) -> Result<ProbeResult, String> {
    state
        .manager
        .probe(&request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_download(
    app: AppHandle,
    state: State<'_, AppState>,
    request: DownloadRequest,
    start_now: bool,
    capture_token: Option<String>,
) -> Result<DownloadSnapshot, String> {
    if let Some(token) = capture_token.as_deref() {
        let _ = state.take_capture(token);
    }

    let snap = state
        .manager
        .add_download(request, start_now)
        .await
        .map_err(|e| e.to_string())?;

    if start_now {
        let auto_open = state
            .manager
            .get_settings()
            .map(|s| s.auto_open_progress_window)
            .unwrap_or(false);
        if auto_open {
            let _ = windows_ui::open_progress_window(&app, &snap.id, &snap.filename);
        }
    }

    Ok(snap)
}

#[tauri::command]
pub async fn start_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.manager.start_download(&id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pause_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.manager.pause_download(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pause_all(state: State<'_, AppState>) -> Result<(), String> {
    state.manager.pause_all().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_download(
    state: State<'_, AppState>,
    id: String,
    delete_file: bool,
) -> Result<(), String> {
    state
        .manager
        .delete_download(&id, delete_file)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn refresh_download_url(
    state: State<'_, AppState>,
    id: String,
    new_url: String,
    headers: Option<BTreeMap<String, String>>,
    cookies: Option<String>,
) -> Result<(), String> {
    state
        .manager
        .refresh_download_url(&id, new_url, headers, cookies)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_downloads(state: State<'_, AppState>) -> Result<Vec<DownloadSnapshot>, String> {
    state.manager.list_snapshots().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_download_detail(state: State<'_, AppState>, id: String) -> Result<DownloadSnapshot, String> {
    state.manager.get_snapshot(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_queues(state: State<'_, AppState>) -> Result<Vec<DownloadQueue>, String> {
    state.manager.list_queues().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn upsert_queue(state: State<'_, AppState>, queue: DownloadQueue) -> Result<(), String> {
    state.manager.upsert_queue(&queue).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_categories(state: State<'_, AppState>) -> Result<Vec<CategoryRule>, String> {
    state.manager.list_categories().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_global_speed_limit(state: State<'_, AppState>, bps: Option<u64>) -> Result<(), String> {
    state
        .manager
        .set_global_speed_limit(bps)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_download_speed_limit(
    state: State<'_, AppState>,
    id: String,
    bps: Option<u64>,
) -> Result<(), String> {
    state
        .manager
        .set_download_speed_limit(&id, bps)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    state.manager.get_settings().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<(), String> {
    let autostart = app.autolaunch();
    if settings.start_with_windows {
        let _ = autostart.enable();
    } else {
        let _ = autostart.disable();
    }

    state
        .manager
        .update_settings(settings)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_pending_capture(
    state: State<'_, AppState>,
    token: String,
) -> Option<PendingCapture> {
    state.get_capture(&token)
}

#[tauri::command]
pub fn discard_pending_capture(state: State<'_, AppState>, token: String) {
    let _ = state.take_capture(&token);
}

#[tauri::command]
pub async fn open_new_download_window(app: AppHandle, token: Option<String>) -> Result<(), String> {
    // MUST be async on Windows to avoid deadlocking WebView2's main UI thread.
    windows_ui::open_new_download_window(&app, token.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_progress_window(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    // MUST be async on Windows to avoid deadlocking WebView2's main UI thread.
    let title = state
        .manager
        .get_snapshot(&id)
        .map(|s| s.filename)
        .unwrap_or_else(|_| "Download".to_string());
    windows_ui::open_progress_window(&app, &id, &title).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_file(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    let rec = state
        .manager
        .repo()
        .get_download(&id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Download not found".to_string())?;
    let path = std::path::PathBuf::from(&rec.save_dir).join(&rec.filename);
    app.opener()
        .open_path(path.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn reveal_in_explorer(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let rec = state
        .manager
        .repo()
        .get_download(&id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Download not found".to_string())?;
    let path = std::path::PathBuf::from(&rec.save_dir).join(&rec.filename);
    app.opener()
        .reveal_item_in_dir(path)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn expand_batch_pattern(pattern: String) -> Result<Vec<String>, String> {
    expand_url_pattern(&pattern).map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
pub struct BatchCreateResult {
    pub added: usize,
    pub failed: usize,
    pub first_error: Option<String>,
}

#[tauri::command]
pub async fn create_batch_downloads(
    state: State<'_, AppState>,
    urls: Vec<String>,
    save_dir: Option<String>,
    queue_id: Option<String>,
    max_connections: Option<u32>,
) -> Result<BatchCreateResult, String> {
    let mut added = 0usize;
    let mut failed = 0usize;
    let mut first_error: Option<String> = None;
    for url in urls {
        let trimmed = url.trim().to_string();
        if trimmed.is_empty() {
            continue;
        }
        let req = DownloadRequest {
            url: trimmed,
            filename: None,
            save_dir: save_dir.clone(),
            queue_id: queue_id.clone(),
            referrer: None,
            user_agent: None,
            cookies: None,
            mime_type: None,
            content_length: None,
            headers: BTreeMap::new(),
            max_connections,
            speed_limit_bps: None,
        };
        match state.manager.add_download(req, false).await {
            Ok(_) => added += 1,
            Err(err) => {
                failed += 1;
                if first_error.is_none() {
                    first_error = Some(err.to_string());
                }
            }
        }
    }
    Ok(BatchCreateResult {
        added,
        failed,
        first_error,
    })
}

#[tauri::command]
pub async fn verify_checksum(
    state: State<'_, AppState>,
    id: String,
    algorithm: String,
    expected: Option<String>,
) -> Result<ChecksumResult, String> {
    let rec = state
        .manager
        .repo()
        .get_download(&id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Download not found".to_string())?;
    let path = std::path::PathBuf::from(&rec.save_dir).join(&rec.filename);
    tokio::task::spawn_blocking(move || {
        compute_file_checksum(&path, &algorithm, expected.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn check_for_updates() -> Result<UpdateInfo, String> {
    updater::check_for_updates().await
}

#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    state: State<'_, AppState>,
    installer_url: String,
    installer_name: String,
    expected_sha256: Option<String>,
) -> Result<(), String> {
    updater::download_and_launch_installer(installer_url, installer_name, expected_sha256).await?;
    let mgr = state.manager.clone();
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        mgr.shutdown().await;
        handle.exit(0);
    });
    Ok(())
}

#[tauri::command]
pub fn cancel_power_action() -> Result<(), String> {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("shutdown")
            .args(["/a"])
            .spawn();
    }
    Ok(())
}

#[tauri::command]
pub async fn get_media_tools_status() -> Result<MediaToolsStatus, String> {
    Ok(detect_media_tools().await)
}

#[tauri::command]
pub async fn probe_media_formats_cmd(url: String) -> Result<MediaInfo, String> {
    probe_media_formats(&url).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn is_video_site(url: String) -> bool {
    url::Url::parse(url.trim())
        .map(|u| downloadman_core::is_ytdlp_site(&u))
        .unwrap_or(false)
}

#[tauri::command]
pub async fn register_native_host(app: AppHandle) -> Result<String, String> {
    use tauri::Manager;
    let data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| downloadman_core::system_downloads_dir().join(".downloadman"));
    native_host::register_native_messaging_hosts(&data_dir)
}
