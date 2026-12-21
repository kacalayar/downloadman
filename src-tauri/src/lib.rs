mod clipboard;
mod commands;
mod events;
mod ipc_server;
mod native_host;
mod state;
mod tray;
mod updater;
mod windows_ui;

use downloadman_core::{system_downloads_dir, DownloadManager};
use state::AppState;
use tauri::{Manager, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Write panic details to AppData so release builds (windows_subsystem = "windows")
    // leave a clear diagnostic file if an unexpected crash ever occurs.
    std::panic::set_hook(Box::new(|info| {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let dir = std::path::PathBuf::from(appdata).join("com.downloadman.app");
            let _ = std::fs::create_dir_all(&dir);
            let msg = format!("[panic] {info}\n");
            let _ = std::fs::write(dir.join("crash.log"), msg);
        }
    }));

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "downloadman=info,downloadman_core=info".into()),
        )
        .init();

    let start_minimized = std::env::args().any(|arg| arg == "--minimized");

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            let _ = windows_ui::show_main_window(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| system_downloads_dir().join(".downloadman"));
            let db_path = data_dir.join("downloadman.db");
            let base_downloads = system_downloads_dir();

            // Run DownloadManager::open inside Tauri's Tokio runtime so background
            // tokio::spawn loops (snapshot emitter, SQLite checkpoint, scheduler) attach cleanly.
            let manager = tauri::async_runtime::block_on(async move {
                DownloadManager::open(&db_path, &base_downloads)
            })
            .map_err(Box::<dyn std::error::Error>::from)?;
            let state = AppState::new(manager.clone());
            app.manage(state.clone());

            tray::setup_tray(app.handle())?;
            events::spawn_event_bridge(app.handle().clone(), manager);
            ipc_server::start_ipc_server(app.handle().clone(), state.clone());
            clipboard::start_clipboard_monitor(app.handle().clone(), state);

            // Auto-register Native Messaging Host manifests & HKCU registry keys on startup
            // so Chrome/Edge/Brave & Firefox connect seamlessly even after portable moves/updates.
            if let Err(err) = native_host::register_native_messaging_hosts(&data_dir) {
                tracing::warn!("native messaging host auto-registration skipped: {err}");
            }

            if start_minimized {
                if let Some(main_win) = app.get_webview_window("main") {
                    let _ = main_win.hide();
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let minimize = window
                        .app_handle()
                        .try_state::<AppState>()
                        .and_then(|s| s.manager.get_settings().ok())
                        .map(|s| s.minimize_to_tray_on_close)
                        .unwrap_or(true);
                    if minimize {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::probe_url,
            commands::create_download,
            commands::start_download,
            commands::pause_download,
            commands::pause_all,
            commands::delete_download,
            commands::refresh_download_url,
            commands::list_downloads,
            commands::get_download_detail,
            commands::list_queues,
            commands::upsert_queue,
            commands::list_categories,
            commands::set_global_speed_limit,
            commands::set_download_speed_limit,
            commands::get_settings,
            commands::update_settings,
            commands::get_pending_capture,
            commands::discard_pending_capture,
            commands::open_new_download_window,
            commands::open_progress_window,
            commands::open_file,
            commands::reveal_in_explorer,
            commands::expand_batch_pattern,
            commands::create_batch_downloads,
            commands::verify_checksum,
            commands::check_for_updates,
            commands::install_update,
            commands::cancel_power_action,
            commands::get_media_tools_status,
            commands::probe_media_formats_cmd,
            commands::is_video_site,
            commands::register_native_host,
        ])
        .run(tauri::generate_context!())
        .expect("error while running DownloadMan");
}
