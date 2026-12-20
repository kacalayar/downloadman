use crate::categorizer::match_category;
use crate::error::CoreError;
use crate::filename::sanitize_filename;
use crate::models::{
    CategoryRule, DownloadRequest, DownloadSegment, ProbeResult, SegmentState,
};
use crate::protocol::{ActiveTaskContext, DownloadOutcome, ProtocolHandler};
use reqwest::header::{HeaderMap, HeaderValue, COOKIE, REFERER, USER_AGENT};
use reqwest::Client;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use url::Url;

const DEFAULT_USER_AGENT: &str = "DownloadMan/0.2 (Windows NT 10.0; Win64; x64)";
const MAX_PLAYLIST_DEPTH: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaylistKind {
    Master { variants: Vec<(u64, Url)> },
    Media { segments: Vec<Url> },
}

/// Parses an HLS `.m3u8` playlist (either master or media) and resolves relative URLs.
pub fn parse_m3u8(base_url: &Url, text: &str) -> Result<PlaylistKind, CoreError> {
    let mut variants: Vec<(u64, Url)> = Vec::new();
    let mut segments: Vec<Url> = Vec::new();
    let mut pending_bandwidth: Option<u64> = None;
    let mut saw_extinf = false;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            pending_bandwidth = parse_bandwidth_attr(rest);
            continue;
        }
        if line.starts_with("#EXTINF:") {
            saw_extinf = true;
            continue;
        }
        if line.starts_with('#') {
            continue;
        }

        let resolved = base_url
            .join(line)
            .map_err(|e| CoreError::InvalidUrl(format!("invalid HLS entry '{line}': {e}")))?;

        if let Some(bw) = pending_bandwidth.take() {
            variants.push((bw, resolved));
        } else if saw_extinf {
            saw_extinf = false;
            segments.push(resolved);
        } else if resolved.path().to_ascii_lowercase().ends_with(".m3u8") {
            variants.push((0, resolved));
        } else {
            segments.push(resolved);
        }
    }

    if !variants.is_empty() {
        Ok(PlaylistKind::Master { variants })
    } else if !segments.is_empty() {
        Ok(PlaylistKind::Media { segments })
    } else {
        Err(CoreError::Internal(
            "HLS playlist contained no playable variants or media segments".to_string(),
        ))
    }
}

fn parse_bandwidth_attr(attrs: &str) -> Option<u64> {
    for part in attrs.split(',') {
        let trimmed = part.trim();
        if let Some(val) = trimmed.strip_prefix("BANDWIDTH=") {
            return val.trim().parse::<u64>().ok();
        }
    }
    Some(0)
}

#[derive(Clone)]
pub struct HlsProtocolHandler {
    client: Client,
}

impl HlsProtocolHandler {
    pub fn new() -> Result<Self, CoreError> {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .tcp_nodelay(true)
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()?;
        Ok(Self { client })
    }

    async fn fetch_media_segments(
        &self,
        start_url: &Url,
        headers: &HeaderMap,
    ) -> Result<(Url, Vec<Url>), CoreError> {
        let mut current = start_url.clone();
        for _ in 0..MAX_PLAYLIST_DEPTH {
            let resp = tokio::time::timeout(
                Duration::from_secs(15),
                self.client.get(current.clone()).headers(headers.clone()).send(),
            )
            .await
            .map_err(|_| CoreError::Internal("timed out fetching HLS playlist".to_string()))??;

            if !resp.status().is_success() {
                return Err(CoreError::HttpStatus {
                    status: resp.status().as_u16(),
                    message: "failed to fetch HLS playlist".to_string(),
                });
            }

            let resolved_url = resp.url().clone();
            let body = resp.text().await?;
            match parse_m3u8(&resolved_url, &body)? {
                PlaylistKind::Media { segments } => return Ok((resolved_url, segments)),
                PlaylistKind::Master { mut variants } => {
                    variants.sort_by_key(|(bw, _)| std::cmp::Reverse(*bw));
                    current = variants[0].1.clone();
                }
            }
        }
        Err(CoreError::Internal(
            "HLS master playlist nested too deeply".to_string(),
        ))
    }
}

#[async_trait::async_trait]
impl ProtocolHandler for HlsProtocolHandler {
    fn scheme_matches(&self, url: &Url) -> bool {
        matches!(url.scheme(), "http" | "https")
            && url.path().to_ascii_lowercase().ends_with(".m3u8")
    }

    async fn probe(
        &self,
        req: &DownloadRequest,
        categories: &[CategoryRule],
    ) -> Result<ProbeResult, CoreError> {
        let parsed = Url::parse(&req.url).map_err(|e| CoreError::InvalidUrl(e.to_string()))?;
        let headers = build_hls_headers(
            &req.headers,
            req.cookies.as_deref(),
            req.referrer.as_deref(),
            req.user_agent.as_deref(),
        );
        let (final_url, segments) = self.fetch_media_segments(&parsed, &headers).await?;

        let raw_name = req
            .filename
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                let base = parsed
                    .path_segments()
                    .and_then(|mut s| s.next_back())
                    .unwrap_or("stream.m3u8");
                let stem = Path::new(base)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("stream");
                format!("{stem}.ts")
            });

        let mut filename = sanitize_filename(&raw_name);
        if Path::new(&filename).extension().is_none() {
            filename.push_str(".ts");
        }

        let category = match_category(categories, &filename, Some("video/mp2t"));

        Ok(ProbeResult {
            final_url: final_url.into(),
            filename,
            category_id: category.id.clone(),
            suggested_dir: category.default_dir.clone(),
            total_size: Some(segments.len() as u64),
            supports_range: false,
            etag: None,
            last_modified: None,
            mime_type: Some("video/mp2t".to_string()),
        })
    }

    async fn run(&self, ctx: ActiveTaskContext) -> Result<DownloadOutcome, CoreError> {
        let target_url = ctx
            .record
            .final_url
            .clone()
            .unwrap_or_else(|| ctx.record.url.clone());
        let parsed = Url::parse(&target_url).map_err(|e| CoreError::InvalidUrl(e.to_string()))?;
        let headers = build_hls_headers(
            &ctx.record.headers,
            ctx.record.cookies.as_deref(),
            ctx.record.referrer.as_deref(),
            ctx.record.user_agent.as_deref(),
        );

        let (_media_url, seg_urls) = self.fetch_media_segments(&parsed, &headers).await?;
        let seg_count = seg_urls.len();

        let live_segs: Arc<Mutex<Vec<DownloadSegment>>> = Arc::new(Mutex::new(
            (0..seg_count)
                .map(|i| DownloadSegment {
                    seg_index: i as u32,
                    start_offset: i as u64,
                    current_offset: i as u64,
                    end_offset: Some(i as u64),
                    state: SegmentState::Pending,
                })
                .collect(),
        ));
        let downloaded_bytes = Arc::new(Mutex::new(0u64));
        let seg_payloads: Arc<Mutex<Vec<Option<Vec<u8>>>>> =
            Arc::new(Mutex::new(vec![None; seg_count]));

        let concurrency = ctx.record.max_connections.clamp(1, 8) as usize;
        let semaphore = Arc::new(Semaphore::new(concurrency));
        let mut join_set: JoinSet<Result<(), CoreError>> = JoinSet::new();

        for (idx, seg_url) in seg_urls.into_iter().enumerate() {
            let permit = semaphore
                .clone()
                .acquire_owned()
                .await
                .map_err(|_| CoreError::Cancelled)?;
            let client = self.client.clone();
            let headers = headers.clone();
            let cancel = ctx.cancel.clone();
            let global_limiter = ctx.global_limiter.clone();
            let task_limiter = ctx.task_limiter.clone();
            let live_segs = Arc::clone(&live_segs);
            let downloaded_bytes = Arc::clone(&downloaded_bytes);
            let seg_payloads = Arc::clone(&seg_payloads);
            let sink = Arc::clone(&ctx.live_state);

            join_set.spawn(async move {
                let _permit = permit;
                if cancel.is_cancelled() {
                    return Err(CoreError::Cancelled);
                }

                {
                    let mut guard = live_segs.lock().expect("hls segs poisoned");
                    guard[idx].state = SegmentState::Active;
                    let snapshot = guard.clone();
                    let bytes = *downloaded_bytes.lock().expect("hls bytes poisoned");
                    drop(guard);
                    sink.on_segments(snapshot, bytes);
                }

                let mut last_err = None;
                let mut data_opt = None;
                for attempt in 0..3u32 {
                    if cancel.is_cancelled() {
                        return Err(CoreError::Cancelled);
                    }
                    let res = tokio::select! {
                        _ = cancel.cancelled() => return Err(CoreError::Cancelled),
                        r = client.get(seg_url.clone()).headers(headers.clone()).send() => r,
                    };
                    match res {
                        Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                            Ok(b) => {
                                data_opt = Some(b.to_vec());
                                break;
                            }
                            Err(e) => last_err = Some(CoreError::Http(e)),
                        },
                        Ok(resp) => {
                            last_err = Some(CoreError::HttpStatus {
                                status: resp.status().as_u16(),
                                message: format!("HLS segment {idx} failed"),
                            });
                        }
                        Err(e) => last_err = Some(CoreError::Http(e)),
                    }
                    tokio::select! {
                        _ = cancel.cancelled() => return Err(CoreError::Cancelled),
                        _ = tokio::time::sleep(Duration::from_millis(500 * u64::from(attempt + 1))) => {}
                    }
                }

                let Some(bytes_vec) = data_opt else {
                    let mut guard = live_segs.lock().expect("hls segs poisoned");
                    guard[idx].state = SegmentState::Failed;
                    let snapshot = guard.clone();
                    let total = *downloaded_bytes.lock().expect("hls bytes poisoned");
                    drop(guard);
                    sink.on_segments(snapshot, total);
                    return Err(last_err
                        .unwrap_or_else(|| CoreError::Internal(format!("segment {idx} failed"))));
                };

                if !global_limiter.acquire(bytes_vec.len(), &cancel).await
                    || !task_limiter.acquire(bytes_vec.len(), &cancel).await
                {
                    return Err(CoreError::Cancelled);
                }

                let added = bytes_vec.len() as u64;
                seg_payloads.lock().expect("payloads poisoned")[idx] = Some(bytes_vec);

                let total_dl = {
                    let mut dl = downloaded_bytes.lock().expect("hls bytes poisoned");
                    *dl += added;
                    *dl
                };
                let snapshot = {
                    let mut guard = live_segs.lock().expect("hls segs poisoned");
                    guard[idx].state = SegmentState::Completed;
                    guard[idx].current_offset = idx as u64 + 1;
                    guard.clone()
                };
                sink.on_segments(snapshot, total_dl);
                Ok(())
            });
        }

        while let Some(res) = join_set.join_next().await {
            match res {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    ctx.cancel.cancel();
                    return Err(e);
                }
                Err(e) => {
                    ctx.cancel.cancel();
                    return Err(CoreError::Internal(format!("HLS task panicked: {e}")));
                }
            }
        }

        // Write segments strictly in playlist order into the single .part output file.
        let part_path = ctx.record.part_path.clone();
        let payloads = std::mem::take(&mut *seg_payloads.lock().expect("payloads poisoned"));
        let total_bytes = tokio::task::spawn_blocking(move || -> Result<u64, CoreError> {
            if let Some(parent) = Path::new(&part_path).parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut file = std::fs::File::create(&part_path)?;
            let mut written = 0u64;
            for chunk in payloads.into_iter().flatten() {
                file.write_all(&chunk)?;
                written += chunk.len() as u64;
            }
            file.sync_data()?;
            Ok(written)
        })
        .await
        .map_err(|e| CoreError::Internal(format!("HLS merge panicked: {e}")))??;

        let final_segments = live_segs.lock().expect("hls segs poisoned").clone();
        Ok(DownloadOutcome {
            total_bytes,
            segments: final_segments,
        })
    }
}

fn build_hls_headers(
    extra: &BTreeMap<String, String>,
    cookies: Option<&str>,
    referrer: Option<&str>,
    user_agent: Option<&str>,
) -> HeaderMap {
    let mut headers = HeaderMap::new();
    let ua = user_agent
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(DEFAULT_USER_AGENT);
    if let Ok(hv) = HeaderValue::from_str(ua) {
        headers.insert(USER_AGENT, hv);
    }
    if let Some(r) = referrer.filter(|s| !s.trim().is_empty()) {
        if let Ok(hv) = HeaderValue::from_str(r) {
            headers.insert(REFERER, hv);
        }
    }
    if let Some(c) = cookies.filter(|s| !s.trim().is_empty()) {
        if let Ok(hv) = HeaderValue::from_str(c) {
            headers.insert(COOKIE, hv);
        }
    }
    for (k, v) in extra {
        if let (Ok(name), Ok(val)) = (
            reqwest::header::HeaderName::from_bytes(k.as_bytes()),
            HeaderValue::from_str(v),
        ) {
            headers.insert(name, val);
        }
    }
    headers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_master_playlist_variants() {
        let base = Url::parse("https://cdn.example.com/video/master.m3u8").unwrap();
        let body = "\
#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360
low/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=2800000,RESOLUTION=1920x1080
high/index.m3u8
";
        let kind = parse_m3u8(&base, body).unwrap();
        match kind {
            PlaylistKind::Master { variants } => {
                assert_eq!(variants.len(), 2);
                assert_eq!(variants[1].0, 2_800_000);
                assert_eq!(
                    variants[1].1.as_str(),
                    "https://cdn.example.com/video/high/index.m3u8"
                );
            }
            _ => panic!("expected Master playlist"),
        }
    }

    #[test]
    fn parses_media_playlist_segments() {
        let base = Url::parse("https://cdn.example.com/video/high/index.m3u8").unwrap();
        let body = "\
#EXTM3U
#EXT-X-TARGETDURATION:6
#EXTINF:6.0,
seg0.ts
#EXTINF:5.5,
seg1.ts
#EXT-X-ENDLIST
";
        let kind = parse_m3u8(&base, body).unwrap();
        match kind {
            PlaylistKind::Media { segments } => {
                assert_eq!(segments.len(), 2);
                assert_eq!(segments[0].as_str(), "https://cdn.example.com/video/high/seg0.ts");
                assert_eq!(segments[1].as_str(), "https://cdn.example.com/video/high/seg1.ts");
            }
            _ => panic!("expected Media playlist"),
        }
    }
}
