pub mod hls;
pub mod http;
pub mod ytdlp;

use crate::error::CoreError;
use crate::limiter::SpeedLimiter;
use crate::models::{CategoryRule, DownloadRecord, DownloadRequest, DownloadSegment, ProbeResult};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use url::Url;

/// Shared callback state passed to a running protocol task.
pub struct ActiveTaskContext {
    pub record: DownloadRecord,
    pub initial_segments: Vec<DownloadSegment>,
    pub min_split_bytes: u64,
    pub use_sparse_files: bool,
    pub global_limiter: SpeedLimiter,
    pub task_limiter: SpeedLimiter,
    pub cancel: CancellationToken,
    pub live_state: Arc<dyn LiveProgressSink>,
}

/// Receives real-time updates from a protocol engine without coupling it to SQLite or Tauri.
pub trait LiveProgressSink: Send + Sync {
    fn on_metadata(&self, total_size: Option<u64>, supports_range: bool, etag: Option<String>, last_modified: Option<String>, final_url: Option<String>);
    fn on_segments(&self, segments: Vec<DownloadSegment>, downloaded_bytes: u64);
    fn on_reset(&self);
}

/// Modular protocol abstraction so future engines (HLS/DASH, BitTorrent) plug in cleanly.
#[async_trait::async_trait]
pub trait ProtocolHandler: Send + Sync {
    fn scheme_matches(&self, url: &Url) -> bool;

    async fn probe(
        &self,
        req: &DownloadRequest,
        categories: &[CategoryRule],
    ) -> Result<ProbeResult, CoreError>;

    async fn run(&self, ctx: ActiveTaskContext) -> Result<DownloadOutcome, CoreError>;
}

/// Summary returned when a protocol task finishes all segments cleanly.
#[derive(Debug, Clone)]
pub struct DownloadOutcome {
    pub total_bytes: u64,
    pub segments: Vec<DownloadSegment>,
}
