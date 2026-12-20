use downloadman_core::DownloadManager;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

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

#[derive(Clone)]
pub struct AppState {
    pub manager: DownloadManager,
    pub pending_captures: Arc<Mutex<HashMap<String, PendingCapture>>>,
}

impl AppState {
    pub fn new(manager: DownloadManager) -> Self {
        Self {
            manager,
            pending_captures: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn insert_capture(&self, capture: PendingCapture) {
        self.pending_captures
            .lock()
            .expect("pending_captures poisoned")
            .insert(capture.token.clone(), capture);
    }

    pub fn take_capture(&self, token: &str) -> Option<PendingCapture> {
        self.pending_captures
            .lock()
            .expect("pending_captures poisoned")
            .remove(token)
    }

    pub fn get_capture(&self, token: &str) -> Option<PendingCapture> {
        self.pending_captures
            .lock()
            .expect("pending_captures poisoned")
            .get(token)
            .cloned()
    }
}
