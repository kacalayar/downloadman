use crate::categorizer::match_category;
use crate::error::CoreError;
use crate::filename::sanitize_filename;
use crate::models::{
    CategoryRule, DownloadRequest, DownloadSegment, ProbeResult, SegmentState,
};
use crate::protocol::{build_common_headers, ActiveTaskContext, DownloadOutcome, ProtocolHandler};
use reqwest::header::HeaderMap;
use reqwest::Client;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use url::Url;

const MAX_PLAYLIST_DEPTH: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaylistKind {
    Master { variants: Vec<(u64, Url)> },
    Media { segments: Vec<Url> },
}

/// Parses an HLS `.m3u8` playlist (either master or media) and resolves relative URLs.
/// Rejects encrypted streams (`#EXT-X-KEY:METHOD=...` other than `NONE`).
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
        if let Some(key_attrs) = line.strip_prefix("#EXT-X-KEY:") {
            let method = extract_attr(key_attrs, "METHOD").unwrap_or("NONE");
            if !method.eq_ignore_ascii_case("NONE") {
                return Err(CoreError::Internal(format!(
                    "Encrypted HLS streams ({method}) are not supported"
                )));
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            pending_bandwidth = extract_attr(rest, "BANDWIDTH").and_then(|v| v.parse().ok()).or(Some(0));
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

fn extract_attr<'a>(attrs: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key}=");
    for part in attrs.split(',') {
        let trimmed = part.trim();
        if let Some(val) = trimmed.strip_prefix(&prefix) {
            return Some(val.trim().trim_matches('"'));
        }
    }
    None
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
        let headers = build_common_headers(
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
        let headers = build_common_headers(
            &ctx.record.headers,
            ctx.record.cookies.as_deref(),
            ctx.record.referrer.as_deref(),
            ctx.record.user_agent.as_deref(),
        );

        let (_media_url, seg_urls) = self.fetch_media_segments(&parsed, &headers).await?;
        let seg_count = seg_urls.len();

        // Stream segments directly to disk under `<part_path>.hls/` so RAM stays bounded
        // and paused downloads keep already-fetched segments.
        let seg_dir = PathBuf::from(format!("{}.hls", ctx.record.part_path));
        std::fs::create_dir_all(&seg_dir)?;

        let mut initial_bytes = 0u64;
        let initial_segs: Vec<DownloadSegment> = (0..seg_count)
            .map(|i| {
                let seg_file = seg_dir.join(format!("{i:06}.ts"));
                if let Ok(meta) = std::fs::metadata(&seg_file) {
                    if meta.len() > 0 {
                        initial_bytes += meta.len();
                        return DownloadSegment {
                            seg_index: i as u32,
                            start_offset: i as u64,
                            current_offset: i as u64 + 1,
                            end_offset: Some(i as u64),
                            state: SegmentState::Completed,
                        };
                    }
                }
                DownloadSegment {
                    seg_index: i as u32,
                    start_offset: i as u64,
                    current_offset: i as u64,
                    end_offset: Some(i as u64),
                    state: SegmentState::Pending,
                }
            })
            .collect();

        let live_segs = Arc::new(Mutex::new(initial_segs));
        let downloaded_bytes = Arc::new(Mutex::new(initial_bytes));

        let concurrency = ctx.record.max_connections.clamp(1, 8) as usize;
        let semaphore = Arc::new(Semaphore::new(concurrency));
        let mut join_set: JoinSet<Result<(), CoreError>> = JoinSet::new();

        for (idx, seg_url) in seg_urls.into_iter().enumerate() {
            let seg_file = seg_dir.join(format!("{idx:06}.ts"));
            if std::fs::metadata(&seg_file).map(|m| m.len() > 0).unwrap_or(false) {
                continue;
            }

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
                let dest = seg_file.clone();
                tokio::task::spawn_blocking(move || -> Result<(), CoreError> {
                    let tmp = dest.with_extension("ts.tmp");
                    std::fs::write(&tmp, &bytes_vec)?;
                    std::fs::rename(&tmp, &dest)?;
                    Ok(())
                })
                .await
                .map_err(|e| CoreError::Internal(format!("HLS segment write panicked: {e}")))??;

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

        // Always drain every sibling task before returning so none linger in background.
        let mut first_err: Option<CoreError> = None;
        while let Some(res) = join_set.join_next().await {
            match res {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    if first_err.is_none() {
                        first_err = Some(e);
                        ctx.cancel.cancel();
                    }
                }
                Err(e) => {
                    if first_err.is_none() {
                        first_err = Some(CoreError::Internal(format!("HLS task panicked: {e}")));
                        ctx.cancel.cancel();
                    }
                }
            }
        }

        if let Some(err) = first_err {
            return Err(err);
        }

        // Stream-concatenate numbered temp segment files in order into the final .part file.
        let part_path = ctx.record.part_path.clone();
        let seg_dir_for_merge = seg_dir.clone();
        let total_bytes = tokio::task::spawn_blocking(move || -> Result<u64, CoreError> {
            if let Some(parent) = Path::new(&part_path).parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out = std::fs::File::create(&part_path)?;
            let mut buf = vec![0u8; 256 * 1024];
            let mut written = 0u64;
            for i in 0..seg_count {
                let mut seg_file = std::fs::File::open(seg_dir_for_merge.join(format!("{i:06}.ts")))?;
                loop {
                    let n = seg_file.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    out.write_all(&buf[..n])?;
                    written += n as u64;
                }
            }
            out.sync_data()?;
            let _ = std::fs::remove_dir_all(&seg_dir_for_merge);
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

    #[test]
    fn rejects_encrypted_hls_playlist() {
        let base = Url::parse("https://cdn.example.com/video/enc.m3u8").unwrap();
        let body = "\
#EXTM3U
#EXT-X-KEY:METHOD=AES-128,URI=\"https://cdn.example.com/key\"
#EXTINF:6.0,
seg0.ts
";
        let err = parse_m3u8(&base, body).expect_err("AES-128 must be rejected");
        assert!(err.to_string().contains("Encrypted HLS"));
    }
}
