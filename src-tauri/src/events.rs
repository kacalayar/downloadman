use downloadman_core::{DownloadManager, DownloadStatus, ManagerEvent};
use tauri::{AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;

/// Forwards throttled engine events to all Tauri webviews and triggers native Windows toasts.
pub fn spawn_event_bridge(app: AppHandle, manager: DownloadManager) {
    let mut rx = manager.subscribe();
    let mgr_for_power = manager.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(event) => match event {
                    ManagerEvent::SnapshotBatch { items } => {
                        let _ = app.emit("downloads:snapshot", items);
                    }
                    ManagerEvent::Completed { id, filename, path } => {
                        let _ = app.emit(
                            "downloads:completed",
                            serde_json::json!({ "id": id, "filename": filename, "path": path }),
                        );
                        let _ = app
                            .notification()
                            .builder()
                            .title("Download Complete")
                            .body(filename)
                            .show();

                        maybe_trigger_after_queue_action(&app, &mgr_for_power);
                    }
                    ManagerEvent::Failed {
                        id,
                        filename,
                        error,
                    } => {
                        let _ = app.emit(
                            "downloads:failed",
                            serde_json::json!({ "id": id, "filename": filename, "error": error }),
                        );
                        let _ = app
                            .notification()
                            .builder()
                            .title("Download Failed")
                            .body(format!("{filename}: {error}"))
                            .show();
                    }
                    ManagerEvent::Removed { id } => {
                        let _ = app.emit("downloads:removed", serde_json::json!({ "id": id }));
                    }
                },
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

fn maybe_trigger_after_queue_action(app: &AppHandle, manager: &DownloadManager) {
    let Ok(settings) = manager.get_settings() else {
        return;
    };
    if settings.after_queue_action == "none" {
        return;
    }
    let Ok(items) = manager.list_snapshots() else {
        return;
    };
    let still_pending = items.iter().any(|i| {
        matches!(
            i.status,
            DownloadStatus::Downloading | DownloadStatus::Queued | DownloadStatus::Probing
        )
    });
    if still_pending {
        return;
    }

    let action = settings.after_queue_action;
    let _ = app.emit("power:scheduled", serde_json::json!({ "action": action }));
    #[cfg(windows)]
    {
        if action == "shutdown" {
            let _ = std::process::Command::new("shutdown")
                .args(["/s", "/t", "60", "/c", "DownloadMan queue finished"])
                .spawn();
        } else if action == "sleep" {
            let _ = std::process::Command::new("rundll32.exe")
                .args(["powrprof.dll,SetSuspendState", "0,1,0"])
                .spawn();
        }
    }
}
