use downloadman_core::{DownloadManager, ManagerEvent};
use tauri::{AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;

/// Forwards throttled engine events to all Tauri webviews and triggers native Windows toasts.
pub fn spawn_event_bridge(app: AppHandle, manager: DownloadManager) {
    let mut rx = manager.subscribe();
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
