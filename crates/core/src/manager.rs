use crate::categorizer::match_category;
use crate::db::Repository;
use crate::error::CoreError;
use crate::filename::{deduplicate_path, sanitize_filename};
use crate::limiter::SpeedLimiter;
use crate::models::{
    AppSettings, CategoryRule, DownloadQueue, DownloadRecord, DownloadRequest, DownloadSegment,
    DownloadSnapshot, DownloadStatus, ManagerEvent, ProbeResult,
};
use crate::protocol::hls::HlsProtocolHandler;
use crate::protocol::http::HttpProtocolHandler;
use crate::protocol::ytdlp::YtDlpProtocolHandler;
use crate::protocol::{ActiveTaskContext, LiveProgressSink, ProtocolHandler};
use crate::queue::is_queue_schedule_active;
use chrono::{Local, Utc};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};
use url::Url;
use uuid::Uuid;

struct ActiveEntry {
    cancel: CancellationToken,
    limiter: SpeedLimiter,
    state: Arc<LiveState>,
}

struct LiveState {
    segments: Mutex<Vec<DownloadSegment>>,
    downloaded_bytes: Mutex<u64>,
    total_size: Mutex<Option<u64>>,
    supports_range: Mutex<bool>,
    etag: Mutex<Option<String>>,
    last_modified: Mutex<Option<String>>,
    final_url: Mutex<Option<String>>,
    reset_requested: Mutex<bool>,
    dirty: Mutex<bool>,
    speed_sample: Mutex<(Instant, u64, u64)>, // (last_time, last_bytes, current_bps)
}

impl LiveState {
    fn new(rec: &DownloadRecord, segments: Vec<DownloadSegment>) -> Self {
        Self {
            segments: Mutex::new(segments),
            downloaded_bytes: Mutex::new(rec.downloaded_bytes),
            total_size: Mutex::new(rec.total_size),
            supports_range: Mutex::new(rec.supports_range),
            etag: Mutex::new(rec.etag.clone()),
            last_modified: Mutex::new(rec.last_modified.clone()),
            final_url: Mutex::new(rec.final_url.clone()),
            reset_requested: Mutex::new(false),
            dirty: Mutex::new(false),
            speed_sample: Mutex::new((Instant::now(), rec.downloaded_bytes, 0)),
        }
    }

    fn current_speed_bps(&self) -> u64 {
        let now = Instant::now();
        let current_bytes = *self.downloaded_bytes.lock().expect("dl bytes poisoned");
        let mut sample = self.speed_sample.lock().expect("speed sample poisoned");
        let elapsed = now.duration_since(sample.0).as_secs_f64();
        if elapsed >= 0.35 {
            let delta = current_bytes.saturating_sub(sample.1) as f64;
            let instant_bps = (delta / elapsed) as u64;
            // Smooth speed reading with mild exponential moving average.
            sample.2 = if sample.2 == 0 {
                instant_bps
            } else {
                ((sample.2 as f64) * 0.4 + (instant_bps as f64) * 0.6) as u64
            };
            sample.0 = now;
            sample.1 = current_bytes;
        }
        sample.2
    }

    fn take_dirty(&self) -> bool {
        let mut dirty = self.dirty.lock().expect("dirty mutex poisoned");
        let was = *dirty;
        *dirty = false;
        was
    }
}

impl LiveProgressSink for LiveState {
    fn on_metadata(
        &self,
        total_size: Option<u64>,
        supports_range: bool,
        etag: Option<String>,
        last_modified: Option<String>,
        final_url: Option<String>,
    ) {
        *self.total_size.lock().expect("total_size poisoned") = total_size;
        *self.supports_range.lock().expect("supports_range poisoned") = supports_range;
        *self.etag.lock().expect("etag poisoned") = etag;
        *self.last_modified.lock().expect("last_modified poisoned") = last_modified;
        *self.final_url.lock().expect("final_url poisoned") = final_url;
        *self.dirty.lock().expect("dirty poisoned") = true;
    }

    fn on_segments(&self, segments: Vec<DownloadSegment>, downloaded_bytes: u64) {
        *self.segments.lock().expect("segments poisoned") = segments;
        *self.downloaded_bytes.lock().expect("dl bytes poisoned") = downloaded_bytes;
        *self.dirty.lock().expect("dirty poisoned") = true;
    }

    fn on_reset(&self) {
        *self.reset_requested.lock().expect("reset poisoned") = true;
        *self.downloaded_bytes.lock().expect("dl bytes poisoned") = 0;
        *self.dirty.lock().expect("dirty poisoned") = true;
    }
}

/// Central orchestrator owning the SQLite repository, protocol handlers, active tasks,
/// hierarchical speed limiter, scheduler loop, and broadcast event stream.
#[derive(Clone)]
pub struct DownloadManager {
    repo: Repository,
    handlers: Arc<Vec<Arc<dyn ProtocolHandler>>>,
    global_limiter: SpeedLimiter,
    active: Arc<Mutex<HashMap<String, ActiveEntry>>>,
    events: broadcast::Sender<ManagerEvent>,
    shutdown: CancellationToken,
}

impl DownloadManager {
    pub fn open(db_path: &Path, base_download_dir: &Path) -> Result<Self, CoreError> {
        let repo = Repository::open(db_path, base_download_dir)?;
        repo.recover_interrupted_downloads()?;
        let settings = repo.load_settings()?;

        // Register specific handlers (yt-dlp sites, HLS streams) before generic HTTP.
        let ytdlp_handler = Arc::new(YtDlpProtocolHandler::new());
        let hls_handler = Arc::new(HlsProtocolHandler::new()?);
        let http_handler = Arc::new(HttpProtocolHandler::new()?);
        let handlers: Vec<Arc<dyn ProtocolHandler>> =
            vec![ytdlp_handler, hls_handler, http_handler];
        let (events, _) = broadcast::channel(256);

        let manager = Self {
            repo,
            handlers: Arc::new(handlers),
            global_limiter: SpeedLimiter::new(settings.global_speed_limit_bps),
            active: Arc::new(Mutex::new(HashMap::new())),
            events,
            shutdown: CancellationToken::new(),
        };

        manager.spawn_background_loops();
        Ok(manager)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ManagerEvent> {
        self.events.subscribe()
    }

    pub fn repo(&self) -> &Repository {
        &self.repo
    }

    fn handler_for(&self, raw_url: &str) -> Result<Arc<dyn ProtocolHandler>, CoreError> {
        let parsed = Url::parse(raw_url).map_err(|e| CoreError::InvalidUrl(e.to_string()))?;
        self.handlers
            .iter()
            .find(|h| h.scheme_matches(&parsed))
            .cloned()
            .ok_or_else(|| CoreError::UnsupportedScheme(parsed.scheme().to_string()))
    }

    pub async fn probe(&self, req: &DownloadRequest) -> Result<ProbeResult, CoreError> {
        let handler = self.handler_for(&req.url)?;
        let categories = self.repo.list_categories()?;
        handler.probe(req, &categories).await
    }

    pub async fn add_download(
        &self,
        req: DownloadRequest,
        start_now: bool,
    ) -> Result<DownloadSnapshot, CoreError> {
        let settings = self.repo.load_settings()?;
        let categories = self.repo.list_categories()?;

        let probe = match self.probe(&req).await {
            Ok(p) => Some(p),
            Err(err) => {
                warn!("probe failed for {}; proceeding with minimal metadata: {err}", req.url);
                None
            }
        };

        let parsed = Url::parse(&req.url).map_err(|e| CoreError::InvalidUrl(e.to_string()))?;
        let raw_name = req
            .filename
            .as_deref()
            .or_else(|| probe.as_ref().map(|p| p.filename.as_str()))
            .unwrap_or("download");
        let filename = sanitize_filename(raw_name);
        let mime_type = probe
            .as_ref()
            .and_then(|p| p.mime_type.clone())
            .or_else(|| req.mime_type.clone());

        let category = match_category(&categories, &filename, mime_type.as_deref());
        let save_dir = req
            .save_dir
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| category.default_dir.clone());
        std::fs::create_dir_all(&save_dir)?;

        let id = Uuid::new_v4().to_string();
        let part_path = PathBuf::from(&save_dir)
            .join(format!("{filename}.{}.part", &id[..8]))
            .to_string_lossy()
            .into_owned();

        let rec = DownloadRecord {
            id: id.clone(),
            url: parsed.to_string(),
            final_url: probe.as_ref().map(|p| p.final_url.clone()),
            filename,
            save_dir,
            part_path,
            category_id: category.id.clone(),
            queue_id: req.queue_id.or_else(|| Some("main".to_string())),
            protocol: parsed.scheme().to_string(),
            status: DownloadStatus::Queued,
            total_size: probe
                .as_ref()
                .and_then(|p| p.total_size)
                .or(req.content_length),
            downloaded_bytes: 0,
            supports_range: probe.as_ref().map(|p| p.supports_range).unwrap_or(false),
            etag: probe.as_ref().and_then(|p| p.etag.clone()),
            last_modified: probe.as_ref().and_then(|p| p.last_modified.clone()),
            mime_type,
            headers: req.headers,
            cookies: req.cookies,
            referrer: req.referrer,
            user_agent: req.user_agent,
            max_connections: req
                .max_connections
                .unwrap_or(settings.default_connections)
                .clamp(1, 32),
            speed_limit_bps: req.speed_limit_bps,
            error_message: None,
            created_at: Utc::now().timestamp(),
            completed_at: None,
        };

        self.repo.insert_download(&rec)?;

        if start_now {
            self.start_download(&id).await?;
        }

        self.get_snapshot(&id)
    }

    pub async fn start_download(&self, id: &str) -> Result<(), CoreError> {
        let mut rec = self
            .repo
            .get_download(id)?
            .ok_or_else(|| CoreError::NotFound(id.to_string()))?;

        if rec.status == DownloadStatus::Completed {
            return Ok(());
        }

        {
            let active = self.active.lock().expect("active mutex poisoned");
            if active.contains_key(id) {
                return Ok(());
            }
        }

        let handler = self.handler_for(rec.final_url.as_deref().unwrap_or(&rec.url))?;
        let settings = self.repo.load_settings()?;
        let segments = self.repo.list_segments(id)?;

        rec.status = DownloadStatus::Downloading;
        rec.error_message = None;
        self.repo.set_download_status(id, DownloadStatus::Downloading, None)?;

        let cancel = CancellationToken::new();
        let task_limiter = SpeedLimiter::new(rec.speed_limit_bps);
        let live_state = Arc::new(LiveState::new(&rec, segments.clone()));

        {
            let mut active = self.active.lock().expect("active mutex poisoned");
            active.insert(
                id.to_string(),
                ActiveEntry {
                    cancel: cancel.clone(),
                    limiter: task_limiter.clone(),
                    state: Arc::clone(&live_state),
                },
            );
        }

        let manager = self.clone();
        let download_id = id.to_string();
        let min_split_bytes = settings.min_split_bytes;
        let use_sparse_files = settings.use_sparse_files;
        let global_limiter = self.global_limiter.clone();
        let mut current_segments = segments;
        let mut current_cancel = cancel;
        let mut restarted_once = false;

        tokio::spawn(async move {
            loop {
                let sink = Arc::clone(&live_state) as Arc<dyn LiveProgressSink>;
                let ctx = ActiveTaskContext {
                    record: rec.clone(),
                    initial_segments: std::mem::take(&mut current_segments),
                    min_split_bytes,
                    use_sparse_files,
                    global_limiter: global_limiter.clone(),
                    task_limiter: task_limiter.clone(),
                    cancel: current_cancel.clone(),
                    live_state: sink,
                };

                let result = handler.run(ctx).await;

                if matches!(result, Err(CoreError::ResourceChanged)) && !restarted_once {
                    restarted_once = true;
                    rec.total_size = *live_state.total_size.lock().expect("poisoned");
                    rec.supports_range = *live_state.supports_range.lock().expect("poisoned");
                    rec.etag = live_state.etag.lock().expect("poisoned").clone();
                    rec.last_modified = live_state.last_modified.lock().expect("poisoned").clone();
                    rec.final_url = live_state.final_url.lock().expect("poisoned").clone();
                    rec.downloaded_bytes = 0;
                    let _ = manager.repo.update_download_record(&rec);
                    let _ = manager.repo.replace_segments(&download_id, &[], 0);
                    current_segments = Vec::new();
                    // Mint a fresh CancellationToken so the restarted task isn't immediately cancelled.
                    current_cancel = CancellationToken::new();
                    if let Some(entry) = manager
                        .active
                        .lock()
                        .expect("active mutex poisoned")
                        .get_mut(&download_id)
                    {
                        entry.cancel = current_cancel.clone();
                    }
                    continue;
                }

                // Remove active handle first so status changes reflect cleanly.
                manager
                    .active
                    .lock()
                    .expect("active mutex poisoned")
                    .remove(&download_id);

                let (latest_segments, latest_bytes) = {
                    let s = live_state.segments.lock().expect("segments poisoned").clone();
                    let b = *live_state.downloaded_bytes.lock().expect("dl bytes poisoned");
                    (s, b)
                };

                let _ = manager
                    .repo
                    .replace_segments(&download_id, &latest_segments, latest_bytes);

                match result {
                    Ok(outcome) => {
                        let final_path =
                            deduplicate_path(Path::new(&rec.save_dir), &rec.filename);
                        let final_name = final_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(&rec.filename)
                            .to_string();

                        let part = Path::new(&rec.part_path);
                        let rename_res = tokio::fs::rename(part, &final_path).await;
                        if let Err(err) = rename_res {
                            error!(id = %download_id, "failed to rename .part file: {err}");
                            let _ = manager.repo.set_download_status(
                                &download_id,
                                DownloadStatus::Error,
                                Some(&format!("Failed to finalize file: {err}")),
                            );
                            let _ = manager.events.send(ManagerEvent::Failed {
                                id: download_id,
                                filename: rec.filename,
                                error: err.to_string(),
                            });
                            break;
                        }

                        if let Ok(Some(mut updated)) = manager.repo.get_download(&download_id) {
                            updated.filename = final_name.clone();
                            updated.status = DownloadStatus::Completed;
                            updated.total_size = Some(outcome.total_bytes);
                            updated.downloaded_bytes = outcome.total_bytes;
                            updated.error_message = None;
                            updated.completed_at = Some(Utc::now().timestamp());
                            let _ = manager.repo.update_download_record(&updated);
                        }

                        info!(id = %download_id, path = %final_path.display(), "download completed");
                        let _ = manager.events.send(ManagerEvent::Completed {
                            id: download_id,
                            filename: final_name,
                            path: final_path.to_string_lossy().into_owned(),
                        });
                    }
                    Err(CoreError::Cancelled) => {
                        let _ = manager.repo.set_download_status(
                            &download_id,
                            DownloadStatus::Paused,
                            None,
                        );
                    }
                    Err(err) => {
                        let msg = err.to_string();
                        warn!(id = %download_id, "download failed: {msg}");
                        let _ = manager.repo.set_download_status(
                            &download_id,
                            DownloadStatus::Error,
                            Some(&msg),
                        );
                        let _ = manager.events.send(ManagerEvent::Failed {
                            id: download_id,
                            filename: rec.filename,
                            error: msg,
                        });
                    }
                }
                break;
            }
        });

        Ok(())
    }

    pub fn pause_download(&self, id: &str) -> Result<(), CoreError> {
        let entry = self
            .active
            .lock()
            .expect("active mutex poisoned")
            .get(id)
            .map(|e| e.cancel.clone());
        if let Some(cancel) = entry {
            cancel.cancel();
        } else {
            self.repo.pause_download_if_active(id)?;
        }
        Ok(())
    }

    pub fn pause_all(&self) -> Result<(), CoreError> {
        let cancels: Vec<CancellationToken> = self
            .active
            .lock()
            .expect("active mutex poisoned")
            .values()
            .map(|e| e.cancel.clone())
            .collect();
        for cancel in cancels {
            cancel.cancel();
        }
        Ok(())
    }

    pub async fn delete_download(&self, id: &str, delete_file: bool) -> Result<(), CoreError> {
        let _ = self.pause_download(id);
        // Wait briefly for the cancelled worker to release its file handle before deleting files.
        for _ in 0..30 {
            let still_active = self
                .active
                .lock()
                .expect("active mutex poisoned")
                .contains_key(id);
            if !still_active {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }

        let rec = self.repo.get_download(id)?;
        self.repo.delete_download(id)?;

        if let Some(rec) = rec {
            let part = Path::new(&rec.part_path);
            if part.exists() {
                let _ = tokio::fs::remove_file(part).await;
            }
            // Remove any HLS/yt-dlp temp directories left alongside the .part file.
            for suffix in [".hls", ".ytdlp"] {
                let dir = PathBuf::from(format!("{}{suffix}", rec.part_path));
                if dir.is_dir() {
                    let _ = tokio::fs::remove_dir_all(dir).await;
                }
            }
            if delete_file {
                let completed = Path::new(&rec.save_dir).join(&rec.filename);
                if completed.exists() {
                    let _ = tokio::fs::remove_file(completed).await;
                }
            }
        }

        let _ = self.events.send(ManagerEvent::Removed { id: id.to_string() });
        Ok(())
    }

    pub async fn refresh_download_url(
        &self,
        id: &str,
        new_url: String,
        headers: Option<std::collections::BTreeMap<String, String>>,
        cookies: Option<String>,
    ) -> Result<(), CoreError> {
        let _ = self.pause_download(id);
        let mut rec = self
            .repo
            .get_download(id)?
            .ok_or_else(|| CoreError::NotFound(id.to_string()))?;

        let parsed = Url::parse(&new_url).map_err(|e| CoreError::InvalidUrl(e.to_string()))?;
        rec.url = parsed.to_string();
        rec.final_url = None;
        if let Some(h) = headers {
            rec.headers = h;
        }
        if cookies.is_some() {
            rec.cookies = cookies;
        }
        rec.error_message = None;
        rec.status = DownloadStatus::Paused;
        self.repo.update_download_record(&rec)?;
        Ok(())
    }

    pub fn set_global_speed_limit(&self, bps: Option<u64>) -> Result<(), CoreError> {
        self.global_limiter.set_limit(bps);
        let mut settings = self.repo.load_settings()?;
        settings.global_speed_limit_bps = bps;
        self.repo.save_settings(&settings)?;
        Ok(())
    }

    pub fn set_download_speed_limit(&self, id: &str, bps: Option<u64>) -> Result<(), CoreError> {
        self.repo.set_download_speed_limit(id, bps)?;
        if let Some(entry) = self.active.lock().expect("active poisoned").get(id) {
            entry.limiter.set_limit(bps);
        }
        Ok(())
    }

    pub fn get_settings(&self) -> Result<AppSettings, CoreError> {
        self.repo.load_settings()
    }

    pub fn update_settings(&self, settings: AppSettings) -> Result<(), CoreError> {
        self.global_limiter.set_limit(settings.global_speed_limit_bps);
        self.repo.save_settings(&settings)
    }

    pub fn list_queues(&self) -> Result<Vec<DownloadQueue>, CoreError> {
        self.repo.list_queues()
    }

    pub fn upsert_queue(&self, queue: &DownloadQueue) -> Result<(), CoreError> {
        self.repo.upsert_queue(queue)
    }

    pub fn list_categories(&self) -> Result<Vec<CategoryRule>, CoreError> {
        self.repo.list_categories()
    }

    pub fn get_snapshot(&self, id: &str) -> Result<DownloadSnapshot, CoreError> {
        let rec = self
            .repo
            .get_download(id)?
            .ok_or_else(|| CoreError::NotFound(id.to_string()))?;
        let segs = if rec.status == DownloadStatus::Completed {
            Vec::new()
        } else {
            self.repo.list_segments(&rec.id).unwrap_or_default()
        };
        Ok(self.build_snapshot(&rec, segs))
    }

    pub fn list_snapshots(&self) -> Result<Vec<DownloadSnapshot>, CoreError> {
        let recs = self.repo.list_downloads()?;
        let mut all_segments = self.repo.list_all_segments().unwrap_or_default();
        Ok(recs
            .iter()
            .map(|r| {
                let segs = if r.status == DownloadStatus::Completed {
                    Vec::new()
                } else {
                    all_segments.remove(&r.id).unwrap_or_default()
                };
                self.build_snapshot(r, segs)
            })
            .collect())
    }

    fn build_snapshot(
        &self,
        rec: &DownloadRecord,
        fallback_segments: Vec<DownloadSegment>,
    ) -> DownloadSnapshot {
        let live = self
            .active
            .lock()
            .expect("active poisoned")
            .get(&rec.id)
            .map(|e| Arc::clone(&e.state));

        let (downloaded, total, speed, segments, supports_range) = match live {
            Some(state) => {
                // Bind each field in its own statement so every MutexGuard drops immediately
                // before `current_speed_bps()` re-acquires `downloaded_bytes`.
                let dl = *state.downloaded_bytes.lock().expect("dl bytes poisoned");
                let tot = *state.total_size.lock().expect("total_size poisoned");
                let spd = state.current_speed_bps();
                let segs = state.segments.lock().expect("segments poisoned").clone();
                let rng = *state.supports_range.lock().expect("supports_range poisoned");
                (dl, tot, spd, segs, rng)
            }
            None => (
                rec.downloaded_bytes,
                rec.total_size,
                0,
                fallback_segments,
                rec.supports_range,
            ),
        };

        let eta_seconds = match (total, speed) {
            (Some(t), s) if s > 0 && t > downloaded => Some((t - downloaded) / s),
            _ => None,
        };

        DownloadSnapshot {
            id: rec.id.clone(),
            url: rec.url.clone(),
            filename: rec.filename.clone(),
            save_dir: rec.save_dir.clone(),
            category_id: rec.category_id.clone(),
            queue_id: rec.queue_id.clone(),
            status: rec.status,
            total_size: total,
            downloaded_bytes: downloaded,
            speed_bps: speed,
            eta_seconds,
            supports_range,
            mime_type: rec.mime_type.clone(),
            max_connections: rec.max_connections,
            speed_limit_bps: rec.speed_limit_bps,
            error_message: rec.error_message.clone(),
            created_at: rec.created_at,
            completed_at: rec.completed_at,
            segments,
        }
    }

    pub async fn shutdown(&self) {
        self.shutdown.cancel();
        let _ = self.pause_all();
        tokio::time::sleep(Duration::from_millis(250)).await;
    }

    fn spawn_background_loops(&self) {
        // 1. Periodic UI snapshot emitter (~10 Hz when active or changed, idle otherwise).
        let emit_mgr = self.clone();
        let emit_cancel = self.shutdown.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_millis(120));
            let mut last_signature: u64 = 0;
            loop {
                tokio::select! {
                    _ = emit_cancel.cancelled() => break,
                    _ = ticker.tick() => {
                        if let Ok(items) = emit_mgr.list_snapshots() {
                            use std::hash::{Hash, Hasher};
                            let mut hasher = std::collections::hash_map::DefaultHasher::new();
                            let has_active = items.iter().any(|i| {
                                matches!(i.status, DownloadStatus::Downloading | DownloadStatus::Probing)
                            });
                            items.len().hash(&mut hasher);
                            for i in &items {
                                i.id.hash(&mut hasher);
                                i.status.as_str().hash(&mut hasher);
                                i.downloaded_bytes.hash(&mut hasher);
                                i.total_size.hash(&mut hasher);
                                i.speed_bps.hash(&mut hasher);
                                i.error_message.hash(&mut hasher);
                                i.filename.hash(&mut hasher);
                            }
                            let sig = hasher.finish();
                            if has_active || sig != last_signature {
                                last_signature = sig;
                                let _ = emit_mgr.events.send(ManagerEvent::SnapshotBatch { items });
                            }
                        }
                    }
                }
            }
        });

        // 2. Crash-safe SQLite checkpoint loop (every 2 seconds).
        let ckpt_mgr = self.clone();
        let ckpt_cancel = self.shutdown.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(2));
            loop {
                tokio::select! {
                    _ = ckpt_cancel.cancelled() => break,
                    _ = ticker.tick() => {
                        let snapshot_targets: Vec<(String, Arc<LiveState>)> = ckpt_mgr
                            .active
                            .lock()
                            .expect("active poisoned")
                            .iter()
                            .map(|(k, v)| (k.clone(), Arc::clone(&v.state)))
                            .collect();

                        for (id, state) in snapshot_targets {
                            if state.take_dirty() {
                                let segs = state.segments.lock().expect("segments poisoned").clone();
                                let bytes = *state.downloaded_bytes.lock().expect("dl poisoned");
                                let _ = ckpt_mgr.repo.replace_segments(&id, &segs, bytes);
                            }
                        }
                    }
                }
            }
        });

        // 3. Queue & scheduler loop (every 15 seconds).
        let sched_mgr = self.clone();
        let sched_cancel = self.shutdown.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(15));
            loop {
                tokio::select! {
                    _ = sched_cancel.cancelled() => break,
                    _ = ticker.tick() => {
                        let Ok(queues) = sched_mgr.repo.list_queues() else { continue };
                        let Ok(downloads) = sched_mgr.repo.list_downloads() else { continue };
                        let now = Local::now();

                        for queue in queues {
                            let active_allowed = is_queue_schedule_active(&queue, now);
                            let in_queue: Vec<&DownloadRecord> = downloads
                                .iter()
                                .filter(|d| d.queue_id.as_deref() == Some(queue.id.as_str()))
                                .collect();

                            let active_count = in_queue
                                .iter()
                                .filter(|d| d.status == DownloadStatus::Downloading)
                                .count();

                            if !active_allowed {
                                for dl in in_queue.iter().filter(|d| d.status == DownloadStatus::Downloading) {
                                    let _ = sched_mgr.pause_download(&dl.id);
                                }
                                continue;
                            }

                            if active_count < queue.max_concurrent as usize {
                                let slots = queue.max_concurrent as usize - active_count;
                                for dl in in_queue
                                    .iter()
                                    .filter(|d| d.status == DownloadStatus::Queued)
                                    .take(slots)
                                {
                                    let _ = sched_mgr.start_download(&dl.id).await;
                                }
                            }
                        }
                    }
                }
            }
        });
    }
}
