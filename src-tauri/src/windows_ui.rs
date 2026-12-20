use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

static NEW_DL_SEQ: AtomicU64 = AtomicU64::new(1);

pub fn show_main_window(app: &AppHandle) -> tauri::Result<()> {
    if let Some(win) = app.get_webview_window("main") {
        win.show()?;
        win.unminimize()?;
        win.set_focus()?;
    }
    Ok(())
}

pub fn open_new_download_window(app: &AppHandle, token: Option<&str>) -> tauri::Result<()> {
    let url = match token {
        Some(t) => format!("index.html?view=new-download&token={t}"),
        None => "index.html?view=new-download".to_string(),
    };

    // If a manual dialog (no token) is already open, simply focus it.
    if token.is_none() {
        if let Some(existing) = app.get_webview_window("new-download") {
            existing.show()?;
            existing.unminimize()?;
            existing.set_focus()?;
            return Ok(());
        }
    }

    // Use a unique label for token-backed dialogs so rapid browser captures never collide
    // with a still-closing window label on Windows WebView2.
    let label = if token.is_some() {
        format!("new-download-{}", NEW_DL_SEQ.fetch_add(1, Ordering::Relaxed))
    } else {
        "new-download".to_string()
    };

    WebviewWindowBuilder::new(app, &label, WebviewUrl::App(url.into()))
        .title("New Download — DownloadMan")
        .inner_size(560.0, 440.0)
        .min_inner_size(480.0, 380.0)
        .resizable(true)
        .center()
        .always_on_top(true)
        .focused(true)
        .build()?;
    Ok(())
}

pub fn open_progress_window(app: &AppHandle, id: &str, filename: &str) -> tauri::Result<()> {
    // Sanitize Tauri window label: alphanumeric + '-' + '_' only.
    let safe_id: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let label = format!("progress-{safe_id}");

    if let Some(existing) = app.get_webview_window(&label) {
        existing.show()?;
        existing.unminimize()?;
        existing.set_focus()?;
        return Ok(());
    }

    let url = format!("index.html?view=progress&id={id}");
    WebviewWindowBuilder::new(app, &label, WebviewUrl::App(url.into()))
        .title(format!("{filename} — DownloadMan"))
        .inner_size(540.0, 340.0)
        .min_inner_size(440.0, 280.0)
        .resizable(true)
        .center()
        .focused(true)
        .build()?;
    Ok(())
}
