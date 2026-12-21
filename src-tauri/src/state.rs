use downloadman_core::DownloadManager;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const CAPTURE_TTL: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingCapture {
    pub token: String,
    pub url: String,
    pub filename: Option<String>,
    pub referrer: Option<String>,
    pub user_agent: Option<String>,
    pub cookies: Option<String>,
    pub mime_type: Option<String>,
    pub content_length: Option<u64>,
    pub headers: BTreeMap<String, String>,
    pub source: String, // "browser" | "clipboard" | "manual"
}

struct StoredCapture {
    capture: PendingCapture,
    inserted_at: Instant,
}

#[derive(Clone)]
pub struct AppState {
    pub manager: DownloadManager,
    pending_captures: Arc<Mutex<HashMap<String, StoredCapture>>>,
}

impl AppState {
    pub fn new(manager: DownloadManager) -> Self {
        Self {
            manager,
            pending_captures: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn insert_capture(&self, capture: PendingCapture) {
        let mut map = self
            .pending_captures
            .lock()
            .expect("pending_captures poisoned");
        let now = Instant::now();
        // Evict abandoned captures (e.g. popup closed via OS X button) so cookies never leak in RAM.
        map.retain(|_, v| now.duration_since(v.inserted_at) < CAPTURE_TTL);
        map.insert(
            capture.token.clone(),
            StoredCapture {
                capture,
                inserted_at: now,
            },
        );
    }

    pub fn take_capture(&self, token: &str) -> Option<PendingCapture> {
        self.pending_captures
            .lock()
            .expect("pending_captures poisoned")
            .remove(token)
            .map(|s| s.capture)
    }

    pub fn get_capture(&self, token: &str) -> Option<PendingCapture> {
        self.pending_captures
            .lock()
            .expect("pending_captures poisoned")
            .get(token)
            .map(|s| s.capture.clone())
    }
}
