use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DownloadStatus {
    Queued,
    Probing,
    Downloading,
    Paused,
    Completed,
    Error,
}

impl DownloadStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Probing => "probing",
            Self::Downloading => "downloading",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Error => "error",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "queued" => Self::Queued,
            "probing" => Self::Probing,
            "downloading" => Self::Downloading,
            "paused" => Self::Paused,
            "completed" => Self::Completed,
            "error" => Self::Error,
            _ => Self::Error,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SegmentState {
    Pending,
    Active,
    Completed,
    Failed,
}

impl SegmentState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "pending" => Self::Pending,
            "active" => Self::Active,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            _ => Self::Pending,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadSegment {
    pub seg_index: u32,
    pub start_offset: u64,
    pub current_offset: u64,
    /// Inclusive end offset; `None` only for a single stream with unknown total length.
    pub end_offset: Option<u64>,
    pub state: SegmentState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadRecord {
    pub id: String,
    pub url: String,
    pub final_url: Option<String>,
    pub filename: String,
    pub save_dir: String,
    pub part_path: String,
    pub category_id: String,
    pub queue_id: Option<String>,
    pub protocol: String,
    pub status: DownloadStatus,
    pub total_size: Option<u64>,
    pub downloaded_bytes: u64,
    pub supports_range: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub mime_type: Option<String>,
    pub headers: BTreeMap<String, String>,
    pub cookies: Option<String>,
    pub referrer: Option<String>,
    pub user_agent: Option<String>,
    pub max_connections: u32,
    pub speed_limit_bps: Option<u64>,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadSnapshot {
    pub id: String,
    pub url: String,
    pub filename: String,
    pub save_dir: String,
    pub category_id: String,
    pub queue_id: Option<String>,
    pub status: DownloadStatus,
    pub total_size: Option<u64>,
    pub downloaded_bytes: u64,
    pub speed_bps: u64,
    pub eta_seconds: Option<u64>,
    pub supports_range: bool,
    pub mime_type: Option<String>,
    pub max_connections: u32,
    pub speed_limit_bps: Option<u64>,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    pub segments: Vec<DownloadSegment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadQueue {
    pub id: String,
    pub name: String,
    pub max_concurrent: u32,
    pub speed_limit_bps: Option<u64>,
    pub schedule_enabled: bool,
    pub start_time_hhmm: Option<String>,
    pub stop_time_hhmm: Option<String>,
    /// Bitmask Mon=bit0 .. Sun=bit6 (127 = every day).
    pub active_days: u8,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryRule {
    pub id: String,
    pub name: String,
    pub extensions: Vec<String>,
    pub mime_prefixes: Vec<String>,
    pub default_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadRequest {
    pub url: String,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub save_dir: Option<String>,
    #[serde(default)]
    pub queue_id: Option<String>,
    #[serde(default)]
    pub referrer: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub cookies: Option<String>,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(default)]
    pub content_length: Option<u64>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub max_connections: Option<u32>,
    #[serde(default)]
    pub speed_limit_bps: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeResult {
    pub final_url: String,
    pub filename: String,
    pub category_id: String,
    pub suggested_dir: String,
    pub total_size: Option<u64>,
    pub supports_range: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub mime_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub default_connections: u32,
    pub min_split_bytes: u64,
    pub global_speed_limit_bps: Option<u64>,
    pub use_sparse_files: bool,
    pub clipboard_monitor_enabled: bool,
    pub auto_open_progress_window: bool,
    pub show_new_download_dialog: bool,
    pub minimize_to_tray_on_close: bool,
    pub start_with_windows: bool,
    pub theme: String, // "system" | "light" | "dark"
    #[serde(default = "default_true")]
    pub check_updates_on_startup: bool,
    #[serde(default = "default_none_action")]
    pub after_queue_action: String, // "none" | "sleep" | "shutdown"
    pub base_download_dir: String,
    pub clipboard_extensions: Vec<String>,
}

fn default_true() -> bool {
    true
}

fn default_none_action() -> String {
    "none".to_string()
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            default_connections: 8,
            min_split_bytes: 1024 * 1024, // 1 MiB
            global_speed_limit_bps: None,
            use_sparse_files: true,
            clipboard_monitor_enabled: false,
            auto_open_progress_window: true,
            show_new_download_dialog: true,
            minimize_to_tray_on_close: true,
            start_with_windows: false,
            theme: "system".to_string(),
            check_updates_on_startup: true,
            after_queue_action: "none".to_string(),
            base_download_dir: "Downloads".to_string(),
            clipboard_extensions: vec![
                "zip", "rar", "7z", "tar", "gz", "iso", "exe", "msi", "mp4", "mkv", "mp3", "pdf",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ManagerEvent {
    SnapshotBatch { items: Vec<DownloadSnapshot> },
    Completed { id: String, filename: String, path: String },
    Failed { id: String, filename: String, error: String },
    Removed { id: String },
}
