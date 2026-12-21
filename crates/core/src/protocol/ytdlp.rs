use crate::categorizer::match_category;
use crate::error::CoreError;
use crate::filename::sanitize_filename;
use crate::models::{
    CategoryRule, DownloadRequest, DownloadSegment, ProbeResult, SegmentState,
};
use crate::protocol::{ActiveTaskContext, DownloadOutcome, ProtocolHandler};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;
use url::Url;

/// Optional header key used to pass a selected `yt-dlp` format selector through `DownloadRequest`.
pub const YTDLP_FORMAT_HEADER: &str = "x-dm-ytdlp-format";

const YTDLP_HOSTS: &[&str] = &[
    "youtube.com",
    "youtu.be",
    "music.youtube.com",
    "vimeo.com",
    "dailymotion.com",
    "twitch.tv",
    "tiktok.com",
    "twitter.com",
    "x.com",
    "facebook.com",
    "instagram.com",
    "reddit.com",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaToolsStatus {
    pub yt_dlp_path: Option<String>,
    pub ffmpeg_path: Option<String>,
    pub yt_dlp_version: Option<String>,
    pub ffmpeg_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaFormatOption {
    pub id: String,
    pub label: String,
    pub ext: String,
    pub height: Option<u64>,
    pub approx_size: Option<u64>,
    pub audio_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaInfo {
    pub title: String,
    pub duration_seconds: Option<u64>,
    pub extractor: Option<String>,
    pub formats: Vec<MediaFormatOption>,
}

#[derive(Debug, Deserialize)]
struct YtDlpJson {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    extractor: Option<String>,
    #[serde(default)]
    formats: Vec<YtDlpRawFormat>,
}

#[derive(Debug, Deserialize)]
struct YtDlpRawFormat {
    #[serde(default)]
    height: Option<u64>,
    #[serde(default)]
    fps: Option<f64>,
    #[serde(default)]
    vcodec: Option<String>,
    #[serde(default)]
    acodec: Option<String>,
    #[serde(default)]
    filesize: Option<u64>,
    #[serde(default)]
    filesize_approx: Option<u64>,
}

/// Returns `true` for supported streaming video site URLs (non-DRM).
pub fn is_ytdlp_site(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = url.host_str().map(|h| h.to_ascii_lowercase()) else {
        return false;
    };
    YTDLP_HOSTS
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

fn find_tool(bin_name: &str) -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        format!("{bin_name}.exe")
    } else {
        bin_name.to_string()
    };

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(&exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local_path = PathBuf::from(local);
        let fallback = local_path.join("DownloadMan").join("tools").join(&exe_name);
        if fallback.is_file() {
            return Some(fallback);
        }
        let winget_links = local_path
            .join("Microsoft")
            .join("WinGet")
            .join("Links")
            .join(&exe_name);
        if winget_links.is_file() {
            return Some(winget_links);
        }
    }

    None
}

fn configure_hidden(cmd: &mut Command) {
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

async fn read_tool_version(path: &Path, flag: &str) -> Option<String> {
    let mut cmd = Command::new(path);
    cmd.arg(flag).stdout(Stdio::piped()).stderr(Stdio::null());
    configure_hidden(&mut cmd);
    let out = tokio::time::timeout(Duration::from_secs(5), cmd.output())
        .await
        .ok()?
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .next()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub async fn detect_media_tools() -> MediaToolsStatus {
    let yt_path = find_tool("yt-dlp");
    let ff_path = find_tool("ffmpeg");

    let yt_ver = match yt_path.as_deref() {
        Some(p) => read_tool_version(p, "--version").await,
        None => None,
    };
    let ff_ver = match ff_path.as_deref() {
        Some(p) => read_tool_version(p, "-version").await,
        None => None,
    };

    MediaToolsStatus {
        yt_dlp_path: yt_path.map(|p| p.to_string_lossy().into_owned()),
        ffmpeg_path: ff_path.map(|p| p.to_string_lossy().into_owned()),
        yt_dlp_version: yt_ver,
        ffmpeg_version: ff_ver,
    }
}

pub async fn probe_media_formats(url: &str) -> Result<MediaInfo, CoreError> {
    let yt_dlp = find_tool("yt-dlp").ok_or_else(|| {
        CoreError::Internal(
            "yt-dlp not found. Install it with: winget install yt-dlp.yt-dlp Gyan.FFmpeg"
                .to_string(),
        )
    })?;
    let has_ffmpeg = find_tool("ffmpeg").is_some();

    let mut cmd = Command::new(yt_dlp);
    cmd.args([
        "-J",
        "--no-playlist",
        "--no-warnings",
        "--extractor-retries",
        "3",
        url,
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    configure_hidden(&mut cmd);

    let out = tokio::time::timeout(Duration::from_secs(30), cmd.output())
        .await
        .map_err(|_| {
            CoreError::Internal("Timed out fetching video formats via yt-dlp".to_string())
        })??;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let msg = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("unknown error");
        return Err(CoreError::Internal(format!("yt-dlp failed: {msg}")));
    }

    let parsed: YtDlpJson = serde_json::from_slice(&out.stdout)?;
    Ok(summarize_media_info(parsed, has_ffmpeg))
}

fn summarize_media_info(raw: YtDlpJson, has_ffmpeg: bool) -> MediaInfo {
    let title = raw.title.unwrap_or_else(|| "video".to_string());
    // Track (best_size, max_fps) per resolution height.
    let mut by_height: std::collections::BTreeMap<u64, (Option<u64>, Option<u64>)> =
        std::collections::BTreeMap::new();
    let mut best_audio_size: Option<u64> = None;

    for f in &raw.formats {
        let has_video = f
            .vcodec
            .as_deref()
            .map(|c| c != "none" && !c.is_empty())
            .unwrap_or(false);
        let has_audio = f
            .acodec
            .as_deref()
            .map(|c| c != "none" && !c.is_empty())
            .unwrap_or(false);
        let size = f.filesize.or(f.filesize_approx);
        let fps = f.fps.map(|v| v.round() as u64).filter(|&v| v > 30);

        // Without ffmpeg, only progressive (video + audio together) streams play with sound.
        if has_video && (has_ffmpeg || has_audio) {
            if let Some(h) = f.height.filter(|&h| h >= 144) {
                let entry = by_height.entry(h).or_insert((None, None));
                if size > entry.0 {
                    entry.0 = size;
                }
                if fps > entry.1 {
                    entry.1 = fps;
                }
            }
        } else if has_audio && !has_video && size > best_audio_size {
            best_audio_size = size;
        }
    }

    // Do NOT restrict source container to `[ext=mp4]` — YouTube delivers 1080p60/1440p/4K
    // primarily as VP9/AV1 WebM + Opus audio; ffmpeg merges them cleanly into `.mp4`.
    let best_selector = if has_ffmpeg {
        "bestvideo+bestaudio/best"
    } else {
        "best[acodec!=none][vcodec!=none]/best"
    };

    let mut formats = vec![MediaFormatOption {
        id: best_selector.to_string(),
        label: if has_ffmpeg {
            "Best Quality (Video + Audio)".to_string()
        } else {
            "Best Progressive (install ffmpeg for 1080p+)".to_string()
        },
        ext: "mp4".to_string(),
        height: None,
        approx_size: None,
        audio_only: false,
    }];

    for (h, (size, fps)) in by_height.into_iter().rev() {
        let selector = if has_ffmpeg {
            format!("bestvideo[height<={h}]+bestaudio/best[height<={h}]/best")
        } else {
            format!("best[height<={h}][acodec!=none][vcodec!=none]/best")
        };
        let fps_tag = match fps {
            Some(v) => format!("{v}fps "),
            None => String::new(),
        };
        let approx_total = size.map(|s| {
            if has_ffmpeg {
                s.saturating_add(best_audio_size.unwrap_or(0))
            } else {
                s
            }
        });
        formats.push(MediaFormatOption {
            id: selector,
            label: format!("{h}p {fps_tag}(MP4)"),
            ext: "mp4".to_string(),
            height: Some(h),
            approx_size: approx_total,
            audio_only: false,
        });
    }

    formats.push(MediaFormatOption {
        id: "bestaudio[ext=m4a]/bestaudio".to_string(),
        label: "Audio Only (M4A)".to_string(),
        ext: "m4a".to_string(),
        height: None,
        approx_size: best_audio_size,
        audio_only: true,
    });

    MediaInfo {
        title,
        duration_seconds: raw.duration.map(|d| d.max(0.0) as u64),
        extractor: raw.extractor,
        formats,
    }
}

/// Parses progress lines emitted by `yt-dlp --newline`, e.g.:
/// `[download]  45.2% of ~120.50MiB at 5.23MiB/s ETA 00:12`
pub fn parse_ytdlp_progress_line(line: &str) -> Option<(f64, Option<u64>)> {
    let rest = line.trim().strip_prefix("[download]")?.trim();
    let pct_end = rest.find('%')?;
    let pct: f64 = rest[..pct_end].trim().parse().ok()?;

    let mut total_bytes: Option<u64> = None;
    if let Some(of_idx) = rest.find(" of ") {
        let after_of = rest[of_idx + 4..].trim().trim_start_matches('~');
        if let Some(size_tok) = after_of.split_whitespace().next() {
            total_bytes = parse_human_bytes(size_tok);
        }
    }

    Some((pct.clamp(0.0, 100.0), total_bytes))
}

fn parse_human_bytes(token: &str) -> Option<u64> {
    let idx = token
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(token.len());
    let num: f64 = token[..idx].parse().ok()?;
    let unit = token[idx..].trim().to_ascii_lowercase();
    let mult = match unit.as_str() {
        "b" | "" => 1.0,
        "kib" => 1024.0,
        "mib" => 1024.0 * 1024.0,
        "gib" => 1024.0 * 1024.0 * 1024.0,
        "kb" => 1000.0,
        "mb" => 1_000_000.0,
        "gb" => 1_000_000_000.0,
        _ => return None,
    };
    Some((num * mult) as u64)
}

#[derive(Clone, Default)]
pub struct YtDlpProtocolHandler;

impl YtDlpProtocolHandler {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait::async_trait]
impl ProtocolHandler for YtDlpProtocolHandler {
    fn scheme_matches(&self, url: &Url) -> bool {
        is_ytdlp_site(url)
    }

    async fn probe(
        &self,
        req: &DownloadRequest,
        categories: &[CategoryRule],
    ) -> Result<ProbeResult, CoreError> {
        let parsed = Url::parse(&req.url).map_err(|e| CoreError::InvalidUrl(e.to_string()))?;
        let info = probe_media_formats(&req.url).await?;
        let is_audio = req
            .headers
            .get(YTDLP_FORMAT_HEADER)
            .map(|f| f.contains("bestaudio") && !f.contains("bestvideo"))
            .unwrap_or(false);
        let ext = if is_audio { "m4a" } else { "mp4" };

        let raw_name = req
            .filename
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("{}.{ext}", info.title));
        let filename = sanitize_filename(&raw_name);
        let mime = if is_audio { "audio/mp4" } else { "video/mp4" };
        let category = match_category(categories, &filename, Some(mime));

        Ok(ProbeResult {
            final_url: parsed.into(),
            filename,
            category_id: category.id.clone(),
            suggested_dir: category.default_dir.clone(),
            total_size: None,
            supports_range: false,
            etag: None,
            last_modified: None,
            mime_type: Some(mime.to_string()),
        })
    }

    async fn run(&self, ctx: ActiveTaskContext) -> Result<DownloadOutcome, CoreError> {
        let yt_dlp = find_tool("yt-dlp").ok_or_else(|| {
            CoreError::Internal(
                "yt-dlp is required for this site. Install it with: winget install yt-dlp.yt-dlp Gyan.FFmpeg"
                    .to_string(),
            )
        })?;
        let ffmpeg = find_tool("ffmpeg");

        let default_selector = if ffmpeg.is_some() {
            "bestvideo+bestaudio/best"
        } else {
            "best[acodec!=none][vcodec!=none]/best"
        };
        let format_selector = ctx
            .record
            .headers
            .get(YTDLP_FORMAT_HEADER)
            .cloned()
            .unwrap_or_else(|| default_selector.to_string());
        let is_audio =
            format_selector.contains("bestaudio") && !format_selector.contains("bestvideo");

        // Download into an isolated temp directory with %(id)s.%(ext)s so ffmpeg never
        // rejects a `.part` output filename during container muxing.
        let tmp_dir = PathBuf::from(format!("{}.ytdlp", ctx.record.part_path));
        std::fs::create_dir_all(&tmp_dir)?;
        let out_template = tmp_dir.join("%(id)s.%(ext)s");

        let mut cmd = Command::new(yt_dlp);
        cmd.arg("--newline")
            .arg("--no-playlist")
            .arg("--retries")
            .arg("5")
            .arg("--fragment-retries")
            .arg("5")
            .arg("--extractor-retries")
            .arg("3")
            .arg("--concurrent-fragments")
            .arg("4")
            .arg("-f")
            .arg(&format_selector)
            .arg("-o")
            .arg(&out_template);

        if let Some(ref_val) = ctx.record.referrer.as_deref().filter(|s| !s.trim().is_empty()) {
            cmd.arg("--referer").arg(ref_val);
        }
        if let Some(ua) = ctx
            .record
            .user_agent
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            cmd.arg("--user-agent").arg(ua);
        }
        if !is_audio && ffmpeg.is_some() {
            cmd.args(["--merge-output-format", "mp4"]);
        }
        if let Some(ff_path) = ffmpeg.as_deref() {
            if let Some(ff_dir) = ff_path.parent() {
                cmd.arg("--ffmpeg-location").arg(ff_dir);
            }
        }

        cmd.arg(&ctx.record.url)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        configure_hidden(&mut cmd);

        let mut child = cmd.spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| CoreError::Internal("failed to capture yt-dlp stdout".to_string()))?;
        let stderr = child.stderr.take();

        // Drain stderr concurrently so a chatty warning stream never fills the Windows pipe buffer.
        let stderr_task = tokio::spawn(async move {
            let mut buf = String::new();
            if let Some(mut s) = stderr {
                let _ = s.read_to_string(&mut buf).await;
            }
            buf
        });

        let mut reader = BufReader::new(stdout).lines();
        let mut latest_total: Option<u64> = ctx.record.total_size;
        let mut latest_downloaded: u64 = 0;

        loop {
            tokio::select! {
                _ = ctx.cancel.cancelled() => {
                    let _ = child.kill().await;
                    let _ = std::fs::remove_dir_all(&tmp_dir);
                    return Err(CoreError::Cancelled);
                }
                line_res = reader.next_line() => {
                    match line_res {
                        Ok(Some(line)) => {
                            if let Some((pct, total_opt)) = parse_ytdlp_progress_line(&line) {
                                if let Some(total) = total_opt {
                                    latest_total = Some(total.max(latest_total.unwrap_or(0)));
                                    ctx.live_state.on_metadata(
                                        latest_total,
                                        false,
                                        None,
                                        None,
                                        Some(ctx.record.url.clone()),
                                    );
                                }
                                if let Some(total) = latest_total {
                                    latest_downloaded = ((pct / 100.0) * total as f64) as u64;
                                    ctx.live_state.on_segments(
                                        vec![DownloadSegment {
                                            seg_index: 0,
                                            start_offset: 0,
                                            current_offset: latest_downloaded,
                                            end_offset: Some(total.saturating_sub(1)),
                                            state: SegmentState::Active,
                                        }],
                                        latest_downloaded,
                                    );
                                }
                            }
                        }
                        Ok(None) => break,
                        Err(err) => {
                            let _ = std::fs::remove_dir_all(&tmp_dir);
                            return Err(CoreError::Io(err));
                        }
                    }
                }
            }
        }

        let status = child.wait().await?;
        let stderr_text = stderr_task.await.unwrap_or_default();

        if !status.success() {
            let _ = std::fs::remove_dir_all(&tmp_dir);
            let detail = stderr_text
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("unknown error");
            return Err(CoreError::Internal(format!(
                "yt-dlp exited with code {}: {detail}",
                status.code().unwrap_or(-1)
            )));
        }

        // Pick the largest completed file inside `tmp_dir` (the merged output) and move it to part_path.
        let best_file = std::fs::read_dir(&tmp_dir)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .max_by_key(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
            .ok_or_else(|| {
                CoreError::Internal("yt-dlp finished without creating an output file".to_string())
            })?;

        let part_path = Path::new(&ctx.record.part_path);
        if let Some(parent) = part_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if part_path.exists() {
            let _ = std::fs::remove_file(part_path);
        }
        std::fs::rename(&best_file, part_path)?;
        let _ = std::fs::remove_dir_all(&tmp_dir);

        let file_len = std::fs::metadata(part_path)
            .map(|m| m.len())
            .unwrap_or(latest_downloaded);

        let final_seg = DownloadSegment {
            seg_index: 0,
            start_offset: 0,
            current_offset: file_len,
            end_offset: Some(file_len.saturating_sub(1)),
            state: SegmentState::Completed,
        };
        Ok(DownloadOutcome {
            total_bytes: file_len,
            segments: vec![final_seg],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_supported_video_sites() {
        assert!(is_ytdlp_site(
            &Url::parse("https://www.youtube.com/watch?v=abc").unwrap()
        ));
        assert!(is_ytdlp_site(&Url::parse("https://youtu.be/abc").unwrap()));
        assert!(is_ytdlp_site(
            &Url::parse("https://vimeo.com/12345").unwrap()
        ));
        assert!(!is_ytdlp_site(
            &Url::parse("https://example.com/file.zip").unwrap()
        ));
        assert!(!is_ytdlp_site(
            &Url::parse("ftp://youtube.com/watch?v=abc").unwrap()
        ));
    }

    #[test]
    fn parses_ytdlp_progress_output() {
        let (pct, total) =
            parse_ytdlp_progress_line("[download]  45.2% of ~10.00MiB at 2.50MiB/s ETA 00:02")
                .unwrap();
        assert!((pct - 45.2).abs() < 0.01);
        assert_eq!(total, Some(10 * 1024 * 1024));
        assert!(parse_ytdlp_progress_line("[Merger] Merging formats").is_none());
    }

    #[test]
    fn summarizes_all_resolutions_without_mp4_only_filter() {
        let raw = YtDlpJson {
            title: Some("Sample 4K".to_string()),
            duration: Some(120.0),
            extractor: Some("youtube".to_string()),
            formats: vec![
                YtDlpRawFormat {
                    height: Some(2160),
                    fps: Some(60.0),
                    vcodec: Some("vp9".to_string()),
                    acodec: Some("none".to_string()),
                    filesize: Some(500_000_000),
                    filesize_approx: None,
                },
                YtDlpRawFormat {
                    height: Some(1080),
                    fps: Some(30.0),
                    vcodec: Some("avc1".to_string()),
                    acodec: Some("none".to_string()),
                    filesize: Some(150_000_000),
                    filesize_approx: None,
                },
                YtDlpRawFormat {
                    height: Some(360),
                    fps: Some(30.0),
                    vcodec: Some("avc1".to_string()),
                    acodec: Some("mp4a".to_string()),
                    filesize: Some(25_000_000),
                    filesize_approx: None,
                },
                YtDlpRawFormat {
                    height: None,
                    fps: None,
                    vcodec: Some("none".to_string()),
                    acodec: Some("opus".to_string()),
                    filesize: Some(5_000_000),
                    filesize_approx: None,
                },
            ],
        };

        let with_ff = summarize_media_info(raw, true);
        assert!(with_ff.formats.iter().any(|f| f.height == Some(2160)));
        assert!(with_ff.formats.iter().any(|f| f.label.contains("2160p 60fps")));
        assert!(with_ff.formats.iter().any(|f| f.height == Some(1080)));
        assert!(with_ff.formats.iter().all(|f| !f.id.contains("[ext=mp4]") || f.audio_only));
    }
}
