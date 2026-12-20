use crate::state::AppState;
use crate::windows_ui;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show DownloadMan", true, None::<&str>)?;
    let add_url = MenuItem::with_id(app, "add_url", "Add New URL...", true, None::<&str>)?;
    let pause_all = MenuItem::with_id(app, "pause_all", "Pause All Downloads", true, None::<&str>)?;

    let limit_off = MenuItem::with_id(app, "limit_off", "Unlimited", true, None::<&str>)?;
    let limit_1m = MenuItem::with_id(app, "limit_1m", "1 MB/s", true, None::<&str>)?;
    let limit_5m = MenuItem::with_id(app, "limit_5m", "5 MB/s", true, None::<&str>)?;
    let limit_10m = MenuItem::with_id(app, "limit_10m", "10 MB/s", true, None::<&str>)?;
    let speed_menu = Submenu::with_items(
        app,
        "Speed Limiter",
        true,
        &[&limit_off, &limit_1m, &limit_5m, &limit_10m],
    )?;

    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit DownloadMan", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[&show, &add_url, &sep1, &pause_all, &speed_menu, &sep2, &quit],
    )?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("DownloadMan")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let state = app.state::<AppState>();
            match event.id.as_ref() {
                "show" => {
                    let _ = windows_ui::show_main_window(app);
                }
                "add_url" => {
                    // Spawn off the UI thread to prevent WebView2 window creation deadlock on Windows.
                    let handle = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = windows_ui::open_new_download_window(&handle, None);
                    });
                }
                "pause_all" => {
                    let _ = state.manager.pause_all();
                }
                "limit_off" => {
                    let _ = state.manager.set_global_speed_limit(None);
                }
                "limit_1m" => {
                    let _ = state.manager.set_global_speed_limit(Some(1024 * 1024));
                }
                "limit_5m" => {
                    let _ = state.manager.set_global_speed_limit(Some(5 * 1024 * 1024));
                }
                "limit_10m" => {
                    let _ = state.manager.set_global_speed_limit(Some(10 * 1024 * 1024));
                }
                "quit" => {
                    let mgr = state.manager.clone();
                    let handle = app.clone();
                    tauri::async_runtime::spawn(async move {
                        mgr.shutdown().await;
                        handle.exit(0);
                    });
                }
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = windows_ui::show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}
