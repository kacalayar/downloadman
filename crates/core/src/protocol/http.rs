use crate::categorizer::match_category;
use crate::disk::SparsePartWriter;
use crate::error::CoreError;
use crate::filename::resolve_filename;
use crate::models::{
    CategoryRule, DownloadRecord, DownloadRequest, DownloadSegment, ProbeResult, SegmentState,
};
use crate::protocol::{ActiveTaskContext, DownloadOutcome, ProtocolHandler};
use futures_util::StreamExt;
use reqwest::header::{
    HeaderMap, HeaderName, HeaderValue, ACCEPT_ENCODING, ACCEPT_RANGES, CONTENT_DISPOSITION,
    CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, COOKIE, ETAG, IF_RANGE, LAST_MODIFIED, RANGE,
    REFERER, USER_AGENT,
};
use reqwest::{Client, StatusCode};
use std::collections::BTreeMap;
use std::path::Path;
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::JoinSet;
use tracing::{debug, warn};
use url::Url;

const DEFAULT_USER_AGENT: &str = "DownloadMan/0.1 (Windows NT 10.0; Win64; x64)";
const WRITE_BATCH_BYTES: usize = 256 * 1024;
const MAX_RETRY_ATTEMPTS: u32 = 5;

#[derive(Clone)]
pub struct HttpProtocolHandler {
    client: Client,
}

impl HttpProtocolHandler {
    pub fn new() -> Result<Self, CoreError> {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .pool_max_idle_per_host(32)
            .tcp_nodelay(true)
            .redirect(reqwest::redirect::Policy::limited(15))
            .build()?;
        Ok(Self { client })
    }
}

/// Internal segment entry separating claimed offset from durably written offset.
#[derive(Debug, Clone)]
struct LiveSegment {
    seg_index: u32,
    start_offset: u64,
    /// Next byte offset to claim from HTTP stream.
    claimed_offset: u64,
    /// Highest contiguous byte offset flushed to the `.part` file.
    flushed_offset: u64,
    /// Inclusive upper bound; `None` only for unknown-length single stream.
    end_offset: Option<u64>,
    state: SegmentState,
}

impl LiveSegment {
    fn to_public(&self) -> DownloadSegment {
        DownloadSegment {
            seg_index: self.seg_index,
            start_offset: self.start_offset,
            current_offset: self.flushed_offset,
            end_offset: self.end_offset,
            state: self.state,
        }
    }

    fn remaining_claimable(&self) -> u64 {
        match self.end_offset {
            Some(end) if self.claimed_offset <= end => end - self.claimed_offset + 1,
            _ => 0,
        }
    }
}

struct Coordinator {
    segments: Mutex<Vec<LiveSegment>>,
    next_index: Mutex<u32>,
    min_split_bytes: u64,
    max_connections: u32,
}

impl Coordinator {
    fn new(initial: Vec<DownloadSegment>, min_split_bytes: u64, max_connections: u32) -> Self {
        let mut max_idx = 0u32;
        let live: Vec<LiveSegment> = initial
            .into_iter()
            .map(|s| {
                max_idx = max_idx.max(s.seg_index + 1);
                LiveSegment {
                    seg_index: s.seg_index,
                    start_offset: s.start_offset,
                    claimed_offset: s.current_offset,
                    flushed_offset: s.current_offset,
                    end_offset: s.end_offset,
                    state: if s.state == SegmentState::Completed {
                        SegmentState::Completed
                    } else {
                        SegmentState::Pending
                    },
                }
            })
            .collect();

        Self {
            segments: Mutex::new(live),
            next_index: Mutex::new(max_idx),
            min_split_bytes: min_split_bytes.max(64 * 1024),
            max_connections: max_connections.max(1),
        }
    }

    fn snapshot(&self) -> (Vec<DownloadSegment>, u64) {
        let guard = self.segments.lock().expect("coordinator mutex poisoned");
        let mut downloaded = 0u64;
        let public: Vec<DownloadSegment> = guard
            .iter()
            .map(|s| {
                downloaded += s.flushed_offset.saturating_sub(s.start_offset);
                s.to_public()
            })
            .collect();
        (public, downloaded)
    }

    fn take_pending_or_steal(&self) -> Option<(usize, u64, Option<u64>)> {
        let mut guard = self.segments.lock().expect("coordinator mutex poisoned");

        // 1. Prefer any pending (unstarted or paused) segment first.
        for (pos, seg) in guard.iter_mut().enumerate() {
            if seg.state == SegmentState::Pending {
                if let Some(end) = seg.end_offset {
                    if seg.claimed_offset > end {
                        seg.state = SegmentState::Completed;
                        continue;
                    }
                }
                seg.state = SegmentState::Active;
                return Some((pos, seg.claimed_offset, seg.end_offset));
            }
        }

        // 2. Dynamic work stealing: bisect the active segment with the largest remaining bytes.
        let mut best: Option<(usize, u64)> = None;
        for (pos, seg) in guard.iter().enumerate() {
            if seg.state == SegmentState::Active {
                let rem = seg.remaining_claimable();
                if rem >= 2 * self.min_split_bytes && best.map(|(_, b)| rem > b).unwrap_or(true) {
                    best = Some((pos, rem));
                }
            }
        }

        let (victim_pos, rem) = best?;
        let new_start = guard[victim_pos].claimed_offset + rem / 2;
        let old_end = guard[victim_pos].end_offset?;
        if new_start == 0 || new_start > old_end {
            return None;
        }

        // Shrink victim upper bound first so its worker stops strictly before `new_start`.
        guard[victim_pos].end_offset = Some(new_start - 1);

        let mut next_idx = self.next_index.lock().expect("next_index mutex poisoned");
        let seg_index = *next_idx;
        *next_idx += 1;

        let pos = guard.len();
        guard.push(LiveSegment {
            seg_index,
            start_offset: new_start,
            claimed_offset: new_start,
            flushed_offset: new_start,
            end_offset: Some(old_end),
            state: SegmentState::Active,
        });

        let _ = self.max_connections;
        Some((pos, new_start, Some(old_end)))
    }

    /// Reserves up to `chunk_len` bytes from the segment's current upper bound.
    /// Returns `(write_offset, bytes_to_take, reached_end)`.
    fn claim_bytes(&self, pos: usize, chunk_len: usize) -> (u64, usize, bool) {
        let mut guard = self.segments.lock().expect("coordinator mutex poisoned");
        let Some(seg) = guard.get_mut(pos) else {
            return (0, 0, true);
        };
        let write_offset = seg.claimed_offset;

        match seg.end_offset {
            Some(end) => {
                if write_offset > end {
                    return (write_offset, 0, true);
                }
                let allowed = (end - write_offset + 1).min(chunk_len as u64) as usize;
                seg.claimed_offset += allowed as u64;
                let done = seg.claimed_offset > end;
                (write_offset, allowed, done)
            }
            None => {
                seg.claimed_offset += chunk_len as u64;
                (write_offset, chunk_len, false)
            }
        }
    }

    fn advance_flushed(&self, pos: usize, new_flushed_offset: u64) {
        let mut guard = self.segments.lock().expect("coordinator mutex poisoned");
        let Some(seg) = guard.get_mut(pos) else {
            return;
        };
        if new_flushed_offset > seg.flushed_offset {
            seg.flushed_offset = new_flushed_offset;
        }
    }

    fn finish_segment(&self, pos: usize, state: SegmentState) {
        let mut guard = self.segments.lock().expect("coordinator mutex poisoned");
        let Some(seg) = guard.get_mut(pos) else {
            return;
        };
        if state == SegmentState::Completed {
            if let Some(end) = seg.end_offset {
                seg.flushed_offset = end + 1;
                seg.claimed_offset = end + 1;
            }
        } else if seg.state == SegmentState::Active {
            // Rewind claimed offset to durable flushed offset so resume restarts cleanly.
            seg.claimed_offset = seg.flushed_offset;
        }
        seg.state = state;
    }

    fn all_completed(&self) -> bool {
        let guard = self.segments.lock().expect("coordinator mutex poisoned");
        !guard.is_empty() && guard.iter().all(|s| s.state == SegmentState::Completed)
    }

    fn reset_single_stream(&self, total_size: Option<u64>) {
        let mut guard = self.segments.lock().expect("coordinator mutex poisoned");
        guard.clear();
        guard.push(LiveSegment {
            seg_index: 0,
            start_offset: 0,
            claimed_offset: 0,
            flushed_offset: 0,
            end_offset: total_size.and_then(|n| n.checked_sub(1)),
            state: SegmentState::Pending,
        });
    }
}

#[async_trait::async_trait]
impl ProtocolHandler for HttpProtocolHandler {
    fn scheme_matches(&self, url: &Url) -> bool {
        matches!(url.scheme(), "http" | "https")
    }

    async fn probe(
        &self,
        req: &DownloadRequest,
        categories: &[CategoryRule],
    ) -> Result<ProbeResult, CoreError> {
        let parsed = Url::parse(&req.url).map_err(|e| CoreError::InvalidUrl(e.to_string()))?;
        if !self.scheme_matches(&parsed) {
            return Err(CoreError::UnsupportedScheme(parsed.scheme().to_string()));
        }

        let headers = build_request_headers(
            &req.headers,
            req.cookies.as_deref(),
            req.referrer.as_deref(),
            req.user_agent.as_deref(),
        );

        let mut total_size = req.content_length;
        let mut supports_range = false;
        let mut etag: Option<String> = None;
        let mut last_modified: Option<String> = None;
        let mut content_disposition: Option<String> = None;
        let mut mime_type = req.mime_type.clone();
        let mut final_url = parsed.clone();

        // 1. Try HEAD first (cheap, avoids transferring body).
        let head_res = tokio::time::timeout(
            Duration::from_secs(10),
            self.client.head(parsed.clone()).headers(headers.clone()).send(),
        )
        .await;

        let mut need_range_probe = true;
        if let Ok(Ok(resp)) = head_res {
            if resp.status().is_success() {
                final_url = resp.url().clone();
                let resp_headers = resp.headers();
                if let Some(len) = parse_content_length(resp_headers) {
                    total_size = Some(len);
                }
                supports_range = header_str(resp_headers, ACCEPT_RANGES)
                    .map(|v| v.eq_ignore_ascii_case("bytes"))
                    .unwrap_or(false);
                etag = header_str(resp_headers, ETAG).map(String::from);
                last_modified = header_str(resp_headers, LAST_MODIFIED).map(String::from);
                content_disposition =
                    header_str(resp_headers, CONTENT_DISPOSITION).map(String::from);
                if let Some(ct) = header_str(resp_headers, CONTENT_TYPE) {
                    mime_type = Some(ct.to_string());
                }
                if total_size.is_some() && supports_range {
                    need_range_probe = false;
                }
            }
        }

        // 2. Fallback GET Range: bytes=0-0 verifies true 206 support and catches servers blocking HEAD.
        if need_range_probe {
            let mut probe_headers = headers;
            probe_headers.insert(RANGE, HeaderValue::from_static("bytes=0-0"));
            if let Ok(Ok(resp)) = tokio::time::timeout(
                Duration::from_secs(10),
                self.client.get(final_url.clone()).headers(probe_headers).send(),
            )
            .await
            {
                if resp.status() == StatusCode::PARTIAL_CONTENT || resp.status().is_success() {
                    final_url = resp.url().clone();
                    let resp_headers = resp.headers();
                    if resp.status() == StatusCode::PARTIAL_CONTENT {
                        supports_range = true;
                        if let Some(total) = parse_content_range_total(resp_headers) {
                            total_size = Some(total);
                        }
                    } else if let Some(len) = parse_content_length(resp_headers) {
                        total_size = Some(len);
                    }
                    if etag.is_none() {
                        etag = header_str(resp_headers, ETAG).map(String::from);
                    }
                    if last_modified.is_none() {
                        last_modified = header_str(resp_headers, LAST_MODIFIED).map(String::from);
                    }
                    if content_disposition.is_none() {
                        content_disposition =
                            header_str(resp_headers, CONTENT_DISPOSITION).map(String::from);
                    }
                    if mime_type.is_none() {
                        if let Some(ct) = header_str(resp_headers, CONTENT_TYPE) {
                            mime_type = Some(ct.to_string());
                        }
                    }
                }
                // Drop response immediately without reading the body.
                drop(resp);
            }
        }

        let filename = resolve_filename(
            &final_url,
            content_disposition.as_deref(),
            req.filename.as_deref(),
            mime_type.as_deref(),
        );
        let category = match_category(categories, &filename, mime_type.as_deref());

        Ok(ProbeResult {
            final_url: final_url.into(),
            filename,
            category_id: category.id.clone(),
            suggested_dir: category.default_dir.clone(),
            total_size,
            supports_range,
            etag,
            last_modified,
            mime_type,
        })
    }

    async fn run(&self, ctx: ActiveTaskContext) -> Result<DownloadOutcome, CoreError> {
        let target_url = ctx
            .record
            .final_url
            .clone()
            .unwrap_or_else(|| ctx.record.url.clone());
        let parsed_url =
            Url::parse(&target_url).map_err(|e| CoreError::InvalidUrl(e.to_string()))?;

        let writer = SparsePartWriter::open(
            Path::new(&ctx.record.part_path),
            ctx.record.total_size,
            ctx.use_sparse_files,
        )?;

        let initial_segments = if !ctx.initial_segments.is_empty() {
            ctx.initial_segments.clone()
        } else {
            build_initial_segments(
                ctx.record.total_size,
                ctx.record.supports_range,
                ctx.record.max_connections,
                ctx.min_split_bytes,
            )
        };

        let coordinator = Arc::new(Coordinator::new(
            initial_segments,
            ctx.min_split_bytes,
            ctx.record.max_connections,
        ));

        let (initial_snap, initial_bytes) = coordinator.snapshot();
        ctx.live_state.on_segments(initial_snap, initial_bytes);

        let worker_count = if ctx.record.supports_range && ctx.record.total_size.is_some() {
            ctx.record.max_connections.max(1) as usize
        } else {
            1
        };

        let base_headers = build_request_headers(
            &ctx.record.headers,
            ctx.record.cookies.as_deref(),
            ctx.record.referrer.as_deref(),
            ctx.record.user_agent.as_deref(),
        );

        let mut join_set: JoinSet<Result<(), CoreError>> = JoinSet::new();
        for worker_id in 0..worker_count {
            let client = self.client.clone();
            let url = parsed_url.clone();
            let headers = base_headers.clone();
            let coordinator = Arc::clone(&coordinator);
            let writer = writer.clone();
            let global_limiter = ctx.global_limiter.clone();
            let task_limiter = ctx.task_limiter.clone();
            let cancel = ctx.cancel.clone();
            let live_state = Arc::clone(&ctx.live_state);
            let record_meta = ctx.record.clone();

            join_set.spawn(async move {
                loop {
                    if cancel.is_cancelled() {
                        return Err(CoreError::Cancelled);
                    }
                    let Some((pos, start, end)) = coordinator.take_pending_or_steal() else {
                        return Ok(());
                    };

                    debug!(worker_id, pos, start, ?end, "worker claimed segment");
                    let res = download_segment_with_retry(
                        &client,
                        &url,
                        &headers,
                        &record_meta,
                        pos,
                        start,
                        &coordinator,
                        &writer,
                        &global_limiter,
                        &task_limiter,
                        &cancel,
                        &live_state,
                    )
                    .await;

                    match res {
                        Ok(()) => {
                            coordinator.finish_segment(pos, SegmentState::Completed);
                            let (segs, dl) = coordinator.snapshot();
                            live_state.on_segments(segs, dl);
                        }
                        Err(CoreError::Cancelled) => {
                            coordinator.finish_segment(pos, SegmentState::Pending);
                            let (segs, dl) = coordinator.snapshot();
                            live_state.on_segments(segs, dl);
                            return Err(CoreError::Cancelled);
                        }
                        Err(CoreError::ResourceChanged) => {
                            cancel.cancel();
                            return Err(CoreError::ResourceChanged);
                        }
                        Err(err) => {
                            coordinator.finish_segment(pos, SegmentState::Failed);
                            let (segs, dl) = coordinator.snapshot();
                            live_state.on_segments(segs, dl);
                            return Err(err);
                        }
                    }
                }
            });
        }

        let mut first_err: Option<CoreError> = None;
        while let Some(joined) = join_set.join_next().await {
            match joined {
                Ok(Ok(())) => {}
                Ok(Err(CoreError::ResourceChanged)) => {
                    first_err = Some(CoreError::ResourceChanged);
                    ctx.cancel.cancel();
                }
                Ok(Err(CoreError::Cancelled)) => {
                    if first_err.is_none() {
                        first_err = Some(CoreError::Cancelled);
                    }
                }
                Ok(Err(err)) => {
                    if first_err.is_none() {
                        first_err = Some(err);
                        ctx.cancel.cancel();
                    }
                }
                Err(join_err) => {
                    if first_err.is_none() {
                        first_err = Some(CoreError::Internal(format!("worker panic: {join_err}")));
                        ctx.cancel.cancel();
                    }
                }
            }
        }

        // Flush OS file buffers whether completing or pausing cleanly.
        writer.sync().await?;

        if let Some(err) = first_err {
            return Err(err);
        }

        if !coordinator.all_completed() {
            return Err(CoreError::Internal("download ended with incomplete segments".to_string()));
        }

        let (final_segments, total_bytes) = coordinator.snapshot();
        Ok(DownloadOutcome {
            total_bytes,
            segments: final_segments,
        })
    }
}

#[allow(clippy::too_many_arguments)]
async fn download_segment_with_retry(
    client: &Client,
    url: &Url,
    base_headers: &HeaderMap,
    record: &DownloadRecord,
    pos: usize,
    initial_start: u64,
    coordinator: &Coordinator,
    writer: &SparsePartWriter,
    global_limiter: &crate::limiter::SpeedLimiter,
    task_limiter: &crate::limiter::SpeedLimiter,
    cancel: &tokio_util::sync::CancellationToken,
    live_state: &Arc<dyn crate::protocol::LiveProgressSink>,
) -> Result<(), CoreError> {
    let mut attempt = 0u32;
    let mut resume_from = initial_start;

    loop {
        if cancel.is_cancelled() {
            return Err(CoreError::Cancelled);
        }

        let current_end = {
            let guard = coordinator.segments.lock().expect("coordinator mutex poisoned");
            let Some(seg) = guard.get(pos) else {
                return Err(CoreError::ResourceChanged);
            };
            seg.end_offset
        };

        if let Some(end) = current_end {
            if resume_from > end {
                return Ok(());
            }
        }

        let mut req_headers = base_headers.clone();
        let requested_range = record.supports_range && (resume_from > 0 || current_end.is_some());
        if requested_range {
            let range_val = match current_end {
                Some(end) => format!("bytes={resume_from}-{end}"),
                None => format!("bytes={resume_from}-"),
            };
            if let Ok(hv) = HeaderValue::from_str(&range_val) {
                req_headers.insert(RANGE, hv);
            }
            // Validate unchanged representation when resuming an existing partial file.
            if resume_from > 0 {
                if let Some(validator) = record.etag.as_deref().or(record.last_modified.as_deref()) {
                    if let Ok(hv) = HeaderValue::from_str(validator) {
                        req_headers.insert(IF_RANGE, hv);
                    }
                }
            }
        }

        let resp_res = tokio::select! {
            _ = cancel.cancelled() => return Err(CoreError::Cancelled),
            res = client.get(url.clone()).headers(req_headers).send() => res,
        };

        let resp = match resp_res {
            Ok(r) => r,
            Err(err) => {
                attempt += 1;
                if attempt >= MAX_RETRY_ATTEMPTS {
                    return Err(CoreError::Http(err));
                }
                let backoff = Duration::from_secs(2u64.pow(attempt.min(4)).min(30));
                warn!(attempt, ?backoff, "HTTP send failed, retrying");
                tokio::select! {
                    _ = cancel.cancelled() => return Err(CoreError::Cancelled),
                    _ = tokio::time::sleep(backoff) => continue,
                }
            }
        };

        let status = resp.status();

        // If we asked for Range > 0 and server replied 200 OK, the resource changed or range is unsupported.
        if requested_range && resume_from > 0 && status == StatusCode::OK {
            let new_total = parse_content_length(resp.headers());
            let new_etag = header_str(resp.headers(), ETAG).map(String::from);
            let new_lm = header_str(resp.headers(), LAST_MODIFIED).map(String::from);

            writer.reset(new_total).await?;
            coordinator.reset_single_stream(new_total);
            live_state.on_reset();
            live_state.on_metadata(new_total, false, new_etag, new_lm, Some(resp.url().to_string()));
            return Err(CoreError::ResourceChanged);
        }

        if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
            attempt += 1;
            if attempt >= MAX_RETRY_ATTEMPTS {
                return Err(CoreError::HttpStatus {
                    status: status.as_u16(),
                    message: status.canonical_reason().unwrap_or("server error").to_string(),
                });
            }
            let backoff = Duration::from_secs(2u64.pow(attempt.min(4)).min(30));
            tokio::select! {
                _ = cancel.cancelled() => return Err(CoreError::Cancelled),
                _ = tokio::time::sleep(backoff) => continue,
            }
        }

        if !status.is_success() {
            return Err(CoreError::HttpStatus {
                status: status.as_u16(),
                message: status.canonical_reason().unwrap_or("request rejected").to_string(),
            });
        }

        // Update total size if server provided it on a previously unknown-length download.
        if record.total_size.is_none() {
            let discovered = parse_content_range_total(resp.headers())
                .or_else(|| parse_content_length(resp.headers()));
            if let Some(total) = discovered {
                live_state.on_metadata(
                    Some(total),
                    record.supports_range,
                    header_str(resp.headers(), ETAG).map(String::from),
                    header_str(resp.headers(), LAST_MODIFIED).map(String::from),
                    Some(resp.url().to_string()),
                );
            }
        }

        // Reset retry counter once streaming begins cleanly.
        attempt = 0;

        let mut stream = resp.bytes_stream();
        let mut batch_buf: Vec<u8> = Vec::with_capacity(WRITE_BATCH_BYTES);
        let mut batch_start: u64 = resume_from;

        loop {
            let next_item = tokio::select! {
                _ = cancel.cancelled() => {
                    if !batch_buf.is_empty() {
                        let len = batch_buf.len() as u64;
                        writer.write_at(batch_start, std::mem::take(&mut batch_buf)).await?;
                        coordinator.advance_flushed(pos, batch_start + len);
                    }
                    return Err(CoreError::Cancelled);
                }
                item = stream.next() => item,
            };

            let chunk = match next_item {
                Some(Ok(bytes)) => bytes,
                Some(Err(err)) => {
                    // Flush bytes already received before retrying from exact durable offset.
                    if !batch_buf.is_empty() {
                        let len = batch_buf.len() as u64;
                        writer.write_at(batch_start, std::mem::take(&mut batch_buf)).await?;
                        coordinator.advance_flushed(pos, batch_start + len);
                        resume_from = batch_start + len;
                    }
                    attempt += 1;
                    if attempt >= MAX_RETRY_ATTEMPTS {
                        return Err(CoreError::Http(err));
                    }
                    let backoff = Duration::from_secs(2u64.pow(attempt.min(4)).min(30));
                    warn!(attempt, ?backoff, "stream interrupted, retrying segment");
                    tokio::select! {
                        _ = cancel.cancelled() => return Err(CoreError::Cancelled),
                        _ = tokio::time::sleep(backoff) => break,
                    }
                }
                None => {
                    if !batch_buf.is_empty() {
                        let len = batch_buf.len() as u64;
                        writer.write_at(batch_start, std::mem::take(&mut batch_buf)).await?;
                        coordinator.advance_flushed(pos, batch_start + len);
                    }
                    return Ok(());
                }
            };

            if chunk.is_empty() {
                continue;
            }

            let (write_pos, take, reached_end) = coordinator.claim_bytes(pos, chunk.len());
            if take == 0 {
                if !batch_buf.is_empty() {
                    let len = batch_buf.len() as u64;
                    writer.write_at(batch_start, std::mem::take(&mut batch_buf)).await?;
                    coordinator.advance_flushed(pos, batch_start + len);
                }
                return Ok(());
            }

            if !global_limiter.acquire(take, cancel).await
                || !task_limiter.acquire(take, cancel).await
            {
                if !batch_buf.is_empty() {
                    let len = batch_buf.len() as u64;
                    writer.write_at(batch_start, std::mem::take(&mut batch_buf)).await?;
                    coordinator.advance_flushed(pos, batch_start + len);
                }
                return Err(CoreError::Cancelled);
            }

            if batch_buf.is_empty() {
                batch_start = write_pos;
            }
            batch_buf.extend_from_slice(&chunk[..take]);
            resume_from = write_pos + take as u64;

            if batch_buf.len() >= WRITE_BATCH_BYTES || reached_end {
                let len = batch_buf.len() as u64;
                writer.write_at(batch_start, std::mem::take(&mut batch_buf)).await?;
                coordinator.advance_flushed(pos, batch_start + len);

                let (segs, dl) = coordinator.snapshot();
                live_state.on_segments(segs, dl);
            }

            if reached_end {
                return Ok(());
            }
        }
    }
}

pub fn build_initial_segments(
    total_size: Option<u64>,
    supports_range: bool,
    max_connections: u32,
    min_split_bytes: u64,
) -> Vec<DownloadSegment> {
    let min_split = min_split_bytes.max(64 * 1024);

    let Some(total) = total_size else {
        return vec![DownloadSegment {
            seg_index: 0,
            start_offset: 0,
            current_offset: 0,
            end_offset: None,
            state: SegmentState::Pending,
        }];
    };

    if total == 0 {
        return vec![DownloadSegment {
            seg_index: 0,
            start_offset: 0,
            current_offset: 0,
            end_offset: Some(0),
            state: SegmentState::Completed,
        }];
    }

    if !supports_range || total < 2 * min_split || max_connections <= 1 {
        return vec![DownloadSegment {
            seg_index: 0,
            start_offset: 0,
            current_offset: 0,
            end_offset: Some(total - 1),
            state: SegmentState::Pending,
        }];
    }

    let max_by_size = (total / min_split).max(1) as u32;
    let count = max_connections.min(max_by_size).min(32);
    let chunk = total / u64::from(count);

    let mut segments = Vec::with_capacity(count as usize);
    for i in 0..count {
        let start = u64::from(i) * chunk;
        let end = if i + 1 == count {
            total - 1
        } else {
            (u64::from(i) + 1) * chunk - 1
        };
        segments.push(DownloadSegment {
            seg_index: i,
            start_offset: start,
            current_offset: start,
            end_offset: Some(end),
            state: SegmentState::Pending,
        });
    }
    segments
}

fn build_request_headers(
    extra: &BTreeMap<String, String>,
    cookies: Option<&str>,
    referrer: Option<&str>,
    user_agent: Option<&str>,
) -> HeaderMap {
    let mut headers = HeaderMap::new();
    // Always request uncompressed bytes so Content-Length and Range offsets match 1:1.
    headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));

    let ua = user_agent
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(DEFAULT_USER_AGENT);
    if let Ok(hv) = HeaderValue::from_str(ua) {
        headers.insert(USER_AGENT, hv);
    }

    if let Some(ref_val) = referrer.filter(|s| !s.trim().is_empty()) {
        if let Ok(hv) = HeaderValue::from_str(ref_val) {
            headers.insert(REFERER, hv);
        }
    }

    if let Some(cookie_val) = cookies.filter(|s| !s.trim().is_empty()) {
        if let Ok(hv) = HeaderValue::from_str(cookie_val) {
            headers.insert(COOKIE, hv);
        }
    }

    for (k, v) in extra {
        let lower = k.to_ascii_lowercase();
        if matches!(lower.as_str(), "host" | "content-length" | "accept-encoding" | "range") {
            continue;
        }
        if let (Ok(name), Ok(val)) = (HeaderName::from_str(k), HeaderValue::from_str(v)) {
            headers.insert(name, val);
        }
    }

    headers
}

fn header_str(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

fn parse_content_length(headers: &HeaderMap) -> Option<u64> {
    header_str(headers, CONTENT_LENGTH)?.trim().parse::<u64>().ok()
}

fn parse_content_range_total(headers: &HeaderMap) -> Option<u64> {
    let val = header_str(headers, CONTENT_RANGE)?;
    let total = val.rsplit('/').next()?.trim();
    if total == "*" {
        None
    } else {
        total.parse::<u64>().ok()
    }
}
