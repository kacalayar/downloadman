use downloadman_core::{DownloadManager, DownloadRequest, DownloadStatus};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn deterministic_payload(len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut state: u64 = 0x1234_5678_9ABC_DEF0;
    for _ in 0..len {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        out.push((state >> 33) as u8);
    }
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

struct MockServerConfig {
    data: Arc<Vec<u8>>,
    supports_range: bool,
    include_content_length: bool,
    reject_head_405: bool,
    etag: Arc<std::sync::Mutex<String>>,
    swap_etag_on_resume: Arc<AtomicBool>,
    content_disposition: Option<String>,
    chunk_delay_ms: u64,
}

async fn start_mock_server(cfg: Arc<MockServerConfig>) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mock server");
    let addr = listener.local_addr().expect("local addr");
    let base_url = format!("http://{addr}");

    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let cfg = Arc::clone(&cfg);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let Ok(n) = socket.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let raw = String::from_utf8_lossy(&buf[..n]);
                let mut lines = raw.split("\r\n");
                let Some(req_line) = lines.next() else {
                    return;
                };
                let mut parts = req_line.split_whitespace();
                let method = parts.next().unwrap_or("GET");
                let path = parts.next().unwrap_or("/");

                let mut range_hdr: Option<String> = None;
                let mut if_range_hdr: Option<String> = None;
                for line in lines {
                    if line.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        if k.eq_ignore_ascii_case("range") {
                            range_hdr = Some(v.trim().to_string());
                        } else if k.eq_ignore_ascii_case("if-range") {
                            if_range_hdr = Some(v.trim().to_string());
                        }
                    }
                }

                // HLS master/media/segment endpoints for stream integration test.
                if path == "/hls/master.m3u8" {
                    let body = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1000000\nmedia.m3u8\n";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                    return;
                }
                if path == "/hls/media.m3u8" {
                    let body = "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2.0,\nseg0.ts\n#EXTINF:2.0,\nseg1.ts\n#EXT-X-ENDLIST\n";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                    return;
                }
                if path == "/hls/seg0.ts" || path == "/hls/seg1.ts" {
                    let mid = cfg.data.len() / 2;
                    let slice = if path.ends_with("seg0.ts") {
                        &cfg.data[..mid]
                    } else {
                        &cfg.data[mid..]
                    };
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        slice.len()
                    );
                    if socket.write_all(head.as_bytes()).await.is_ok() {
                        let _ = socket.write_all(slice).await;
                    }
                    return;
                }

                // Simulate servers that reject HEAD with 405 Method Not Allowed.
                if method == "HEAD" && cfg.reject_head_405 {
                    let resp = "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = socket.write_all(resp.as_bytes()).await;
                    return;
                }

                // Redirect endpoint tests 302 -> /file.bin
                if path == "/redirect" {
                    let resp = "HTTP/1.1 302 Found\r\nLocation: /file.bin\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = socket.write_all(resp.as_bytes()).await;
                    return;
                }

                let total = cfg.data.len();
                let mut etag = cfg.etag.lock().expect("etag lock").clone();

                // Check If-Range mismatch simulation.
                let if_range_mismatch = match (&if_range_hdr, &range_hdr) {
                    (Some(client_etag), Some(r)) if r != "bytes=0-0" => client_etag != &etag,
                    _ => false,
                };

                if cfg.swap_etag_on_resume.swap(false, Ordering::SeqCst) {
                    etag = "\"v2-changed\"".to_string();
                    *cfg.etag.lock().expect("etag lock") = etag.clone();
                }

                let mut status_line = "HTTP/1.1 200 OK";
                let mut slice_start = 0usize;
                let mut slice_end = total.saturating_sub(1);
                let mut extra_headers = String::new();

                if cfg.supports_range && !if_range_mismatch {
                    extra_headers.push_str("Accept-Ranges: bytes\r\n");
                    if let Some(r) = range_hdr.as_deref() {
                        if let Some(spec) = r.strip_prefix("bytes=") {
                            let (s_str, e_str) = spec.split_once('-').unwrap_or((spec, ""));
                            if let Ok(s) = s_str.parse::<usize>() {
                                let e = e_str
                                    .parse::<usize>()
                                    .unwrap_or(total.saturating_sub(1))
                                    .min(total.saturating_sub(1));
                                if s <= e && s < total {
                                    status_line = "HTTP/1.1 206 Partial Content";
                                    slice_start = s;
                                    slice_end = e;
                                    extra_headers.push_str(&format!(
                                        "Content-Range: bytes {slice_start}-{slice_end}/{total}\r\n"
                                    ));
                                }
                            }
                        }
                    }
                }

                extra_headers.push_str(&format!("ETag: {etag}\r\n"));
                if let Some(cd) = &cfg.content_disposition {
                    extra_headers.push_str(&format!("Content-Disposition: {cd}\r\n"));
                }

                let body_len = if total == 0 {
                    0
                } else {
                    slice_end - slice_start + 1
                };

                let len_header = if cfg.include_content_length || status_line.contains("206") {
                    format!("Content-Length: {body_len}\r\n")
                } else {
                    String::new()
                };

                let head = format!(
                    "{status_line}\r\nContent-Type: application/octet-stream\r\n{len_header}{extra_headers}Connection: close\r\n\r\n"
                );
                if socket.write_all(head.as_bytes()).await.is_err() {
                    return;
                }

                if method == "HEAD" || body_len == 0 {
                    return;
                }

                let mut pos = slice_start;
                while pos <= slice_end {
                    let end = (pos + 32 * 1024 - 1).min(slice_end);
                    if socket.write_all(&cfg.data[pos..=end]).await.is_err() {
                        return;
                    }
                    pos = end + 1;
                    if cfg.chunk_delay_ms > 0 {
                        tokio::time::sleep(Duration::from_millis(cfg.chunk_delay_ms)).await;
                    }
                }
            });
        }
    });

    (base_url, handle)
}

async fn wait_for_status(
    mgr: &DownloadManager,
    id: &str,
    target: DownloadStatus,
    timeout: Duration,
) -> downloadman_core::DownloadSnapshot {
    let deadline = Instant::now() + timeout;
    loop {
        let snap = mgr.get_snapshot(id).expect("snapshot should exist");
        if snap.status == target {
            return snap;
        }
        if snap.status == DownloadStatus::Error && target != DownloadStatus::Error {
            panic!("download entered error state unexpectedly: {:?}", snap.error_message);
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for status {target:?}; last={:?}, bytes={}/{:?}, segs={:?}",
            snap.status,
            snap.downloaded_bytes,
            snap.total_size,
            snap.segments
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

fn req_for(url: String, save_dir: &Path, conns: u32) -> DownloadRequest {
    DownloadRequest {
        url,
        filename: None,
        save_dir: Some(save_dir.to_string_lossy().into_owned()),
        queue_id: Some("main".to_string()),
        referrer: None,
        user_agent: None,
        cookies: None,
        mime_type: None,
        content_length: None,
        headers: BTreeMap::new(),
        max_connections: Some(conns),
        speed_limit_bps: None,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dynamic_splitting_integrity() {
    let tmp = TempDir::new().expect("tempdir");
    let data = Arc::new(deterministic_payload(4 * 1024 * 1024));
    let expected_hash = sha256_hex(&data);

    let cfg = Arc::new(MockServerConfig {
        data,
        supports_range: true,
        include_content_length: true,
        reject_head_405: false,
        etag: Arc::new(std::sync::Mutex::new("\"v1\"".to_string())),
        swap_etag_on_resume: Arc::new(AtomicBool::new(false)),
        content_disposition: None,
        chunk_delay_ms: 0,
    });
    let (base_url, server) = start_mock_server(cfg).await;
    eprintln!("[t1] server up at {base_url}");

    let mgr = DownloadManager::open(&tmp.path().join("db.sqlite"), tmp.path()).expect("open mgr");
    eprintln!("[t1] manager opened");
    let snap = tokio::time::timeout(
        Duration::from_secs(15),
        mgr.add_download(req_for(format!("{base_url}/payload.bin"), tmp.path(), 8), true),
    )
    .await
    .expect("add_download timed out after 15s")
    .expect("add download");
    eprintln!("[t1] download added id={} total={:?}", snap.id, snap.total_size);

    let done = wait_for_status(&mgr, &snap.id, DownloadStatus::Completed, Duration::from_secs(20)).await;
    eprintln!("[t1] completed {}", done.filename);
    let saved = std::fs::read(tmp.path().join(&done.filename)).expect("read final file");
    assert_eq!(sha256_hex(&saved), expected_hash);

    mgr.shutdown().await;
    server.abort();
    eprintln!("[t1] done");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pause_resume_persistence() {
    let tmp = TempDir::new().expect("tempdir");
    let data = Arc::new(deterministic_payload(4 * 1024 * 1024));
    let expected_hash = sha256_hex(&data);

    let cfg = Arc::new(MockServerConfig {
        data,
        supports_range: true,
        include_content_length: true,
        reject_head_405: false,
        etag: Arc::new(std::sync::Mutex::new("\"v1\"".to_string())),
        swap_etag_on_resume: Arc::new(AtomicBool::new(false)),
        content_disposition: None,
        chunk_delay_ms: 15,
    });
    let (base_url, server) = start_mock_server(cfg).await;
    eprintln!("[t2] server up at {base_url}");
    let db_path = tmp.path().join("resume.sqlite");

    // Start, let partial bytes accumulate, pause, and drop manager completely.
    let id = {
        let mgr = DownloadManager::open(&db_path, tmp.path()).expect("open mgr 1");
        let snap = mgr
            .add_download(req_for(format!("{base_url}/resume.bin"), tmp.path(), 4), true)
            .await
            .expect("add");
        eprintln!("[t2] started id={}", snap.id);
        tokio::time::sleep(Duration::from_millis(180)).await;
        mgr.pause_download(&snap.id).expect("pause");
        eprintln!("[t2] pause requested");
        let paused = wait_for_status(&mgr, &snap.id, DownloadStatus::Paused, Duration::from_secs(5)).await;
        eprintln!("[t2] paused bytes={}", paused.downloaded_bytes);
        assert!(paused.downloaded_bytes > 0, "expected partial progress before pause");
        mgr.shutdown().await;
        snap.id
    };

    // Reopen brand new manager from the same SQLite DB and resume to completion.
    eprintln!("[t2] reopening manager");
    let mgr2 = DownloadManager::open(&db_path, tmp.path()).expect("open mgr 2");
    mgr2.start_download(&id).await.expect("resume");
    let done = wait_for_status(&mgr2, &id, DownloadStatus::Completed, Duration::from_secs(20)).await;
    eprintln!("[t2] resumed complete");
    let saved = std::fs::read(tmp.path().join(&done.filename)).expect("read resumed file");
    assert_eq!(sha256_hex(&saved), expected_hash);

    mgr2.shutdown().await;
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_no_range_unknown_length_fallback() {
    let tmp = TempDir::new().expect("tempdir");
    let data = Arc::new(deterministic_payload(512 * 1024));
    let expected_hash = sha256_hex(&data);

    let cfg = Arc::new(MockServerConfig {
        data,
        supports_range: false,
        include_content_length: false,
        reject_head_405: false,
        etag: Arc::new(std::sync::Mutex::new("\"norng\"".to_string())),
        swap_etag_on_resume: Arc::new(AtomicBool::new(false)),
        content_disposition: None,
        chunk_delay_ms: 0,
    });
    let (base_url, server) = start_mock_server(cfg).await;
    eprintln!("[t3] server up at {base_url}");

    let mgr = DownloadManager::open(&tmp.path().join("db.sqlite"), tmp.path()).expect("open mgr");
    let snap = mgr
        .add_download(req_for(format!("{base_url}/stream.bin"), tmp.path(), 8), true)
        .await
        .expect("add");
    eprintln!("[t3] added id={} supports_range={}", snap.id, snap.supports_range);
    assert!(!snap.supports_range);

    let done = wait_for_status(&mgr, &snap.id, DownloadStatus::Completed, Duration::from_secs(15)).await;
    eprintln!("[t3] completed");
    let saved = std::fs::read(tmp.path().join(&done.filename)).expect("read streamed file");
    assert_eq!(sha256_hex(&saved), expected_hash);

    mgr.shutdown().await;
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_redirect_and_rfc5987_filename() {
    let tmp = TempDir::new().expect("tempdir");
    let data = Arc::new(deterministic_payload(128 * 1024));
    let expected_hash = sha256_hex(&data);

    let cfg = Arc::new(MockServerConfig {
        data,
        supports_range: true,
        include_content_length: true,
        reject_head_405: false,
        etag: Arc::new(std::sync::Mutex::new("\"redir\"".to_string())),
        swap_etag_on_resume: Arc::new(AtomicBool::new(false)),
        content_disposition: Some(
            "attachment; filename=\"fallback.bin\"; filename*=UTF-8''laporan%20final.pdf".to_string(),
        ),
        chunk_delay_ms: 0,
    });
    let (base_url, server) = start_mock_server(cfg).await;
    eprintln!("[t4] server up at {base_url}");

    let mgr = DownloadManager::open(&tmp.path().join("db.sqlite"), tmp.path()).expect("open mgr");
    let snap = mgr
        .add_download(req_for(format!("{base_url}/redirect"), tmp.path(), 4), true)
        .await
        .expect("add");
    eprintln!("[t4] added id={} filename={}", snap.id, snap.filename);
    assert_eq!(snap.filename, "laporan final.pdf");

    let done = wait_for_status(&mgr, &snap.id, DownloadStatus::Completed, Duration::from_secs(15)).await;
    eprintln!("[t4] completed");
    let saved = std::fs::read(tmp.path().join(&done.filename)).expect("read redirected file");
    assert_eq!(sha256_hex(&saved), expected_hash);

    mgr.shutdown().await;
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_head_405_fallback_to_get_range() {
    let tmp = TempDir::new().expect("tempdir");
    let data = Arc::new(deterministic_payload(512 * 1024));
    let expected_hash = sha256_hex(&data);

    let cfg = Arc::new(MockServerConfig {
        data,
        supports_range: true,
        include_content_length: true,
        reject_head_405: true,
        etag: Arc::new(std::sync::Mutex::new("\"h405\"".to_string())),
        swap_etag_on_resume: Arc::new(AtomicBool::new(false)),
        content_disposition: None,
        chunk_delay_ms: 0,
    });
    let (base_url, server) = start_mock_server(cfg).await;

    let mgr = DownloadManager::open(&tmp.path().join("db.sqlite"), tmp.path()).expect("open mgr");
    let snap = mgr
        .add_download(req_for(format!("{base_url}/nohead.bin"), tmp.path(), 4), true)
        .await
        .expect("add");
    assert!(snap.supports_range, "GET Range: bytes=0-0 fallback should detect range support");
    assert_eq!(snap.total_size, Some(512 * 1024));

    let done = wait_for_status(&mgr, &snap.id, DownloadStatus::Completed, Duration::from_secs(15)).await;
    let saved = std::fs::read(tmp.path().join(&done.filename)).expect("read file");
    assert_eq!(sha256_hex(&saved), expected_hash);

    mgr.shutdown().await;
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_if_range_etag_mismatch_restarts_cleanly() {
    let tmp = TempDir::new().expect("tempdir");
    let data = Arc::new(deterministic_payload(3 * 1024 * 1024));
    let expected_hash = sha256_hex(&data);
    let swap_flag = Arc::new(AtomicBool::new(false));

    let cfg = Arc::new(MockServerConfig {
        data,
        supports_range: true,
        include_content_length: true,
        reject_head_405: false,
        etag: Arc::new(std::sync::Mutex::new("\"v1\"".to_string())),
        swap_etag_on_resume: Arc::clone(&swap_flag),
        content_disposition: None,
        chunk_delay_ms: 12,
    });
    let (base_url, server) = start_mock_server(cfg).await;

    let mgr = DownloadManager::open(&tmp.path().join("etag.sqlite"), tmp.path()).expect("open mgr");
    let snap = mgr
        .add_download(req_for(format!("{base_url}/etag.bin"), tmp.path(), 2), true)
        .await
        .expect("add");

    tokio::time::sleep(Duration::from_millis(160)).await;
    mgr.pause_download(&snap.id).expect("pause");
    let paused = wait_for_status(&mgr, &snap.id, DownloadStatus::Paused, Duration::from_secs(5)).await;
    assert!(paused.downloaded_bytes > 0);

    // Next request sees ETag swapped -> server returns 200 OK -> engine restarts cleanly.
    swap_flag.store(true, Ordering::SeqCst);
    mgr.start_download(&snap.id).await.expect("resume");
    let done = wait_for_status(&mgr, &snap.id, DownloadStatus::Completed, Duration::from_secs(25)).await;
    let saved = std::fs::read(tmp.path().join(&done.filename)).expect("read restarted file");
    assert_eq!(sha256_hex(&saved), expected_hash);

    mgr.shutdown().await;
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_speed_limiter_throttling() {
    let tmp = TempDir::new().expect("tempdir");
    let data = Arc::new(deterministic_payload(512 * 1024));
    let expected_hash = sha256_hex(&data);

    let cfg = Arc::new(MockServerConfig {
        data,
        supports_range: true,
        include_content_length: true,
        reject_head_405: false,
        etag: Arc::new(std::sync::Mutex::new("\"lim\"".to_string())),
        swap_etag_on_resume: Arc::new(AtomicBool::new(false)),
        content_disposition: None,
        chunk_delay_ms: 0,
    });
    let (base_url, server) = start_mock_server(cfg).await;

    let mgr = DownloadManager::open(&tmp.path().join("lim.sqlite"), tmp.path()).expect("open mgr");
    let mut req = req_for(format!("{base_url}/limited.bin"), tmp.path(), 1);
    req.speed_limit_bps = Some(512 * 1024); // 512 KiB/s
    let started = Instant::now();
    let snap = mgr.add_download(req, true).await.expect("add limited");
    let done = wait_for_status(&mgr, &snap.id, DownloadStatus::Completed, Duration::from_secs(15)).await;
    let elapsed = started.elapsed();

    let saved = std::fs::read(tmp.path().join(&done.filename)).expect("read limited file");
    assert_eq!(sha256_hex(&saved), expected_hash);
    assert!(
        elapsed >= Duration::from_millis(250),
        "expected throttling delay, completed in {elapsed:?}"
    );

    mgr.shutdown().await;
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_delete_download_and_refresh_url() {
    let tmp = TempDir::new().expect("tempdir");
    let data = Arc::new(deterministic_payload(256 * 1024));
    let expected_hash = sha256_hex(&data);

    let cfg = Arc::new(MockServerConfig {
        data,
        supports_range: true,
        include_content_length: true,
        reject_head_405: false,
        etag: Arc::new(std::sync::Mutex::new("\"ref\"".to_string())),
        swap_etag_on_resume: Arc::new(AtomicBool::new(false)),
        content_disposition: None,
        chunk_delay_ms: 0,
    });
    let (base_url, server) = start_mock_server(cfg).await;

    let mgr = DownloadManager::open(&tmp.path().join("ops.sqlite"), tmp.path()).expect("open mgr");
    let snap = mgr
        .add_download(req_for(format!("{base_url}/old.bin"), tmp.path(), 2), false)
        .await
        .expect("add paused/queued");
    mgr.refresh_download_url(&snap.id, format!("{base_url}/new.bin"), None, None)
        .await
        .expect("refresh url");
    mgr.start_download(&snap.id).await.expect("start after refresh");

    let done = wait_for_status(&mgr, &snap.id, DownloadStatus::Completed, Duration::from_secs(15)).await;
    let final_path = tmp.path().join(&done.filename);
    assert_eq!(sha256_hex(&std::fs::read(&final_path).expect("read")), expected_hash);

    mgr.delete_download(&snap.id, true).await.expect("delete");
    assert!(mgr.get_snapshot(&snap.id).is_err(), "deleted item must not exist");
    assert!(!final_path.exists(), "delete_file=true should remove completed file");

    mgr.shutdown().await;
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_settings_and_queue_persistence() {
    let tmp = TempDir::new().expect("tempdir");
    let db_path = tmp.path().join("persist.sqlite");

    {
        let mgr = DownloadManager::open(&db_path, tmp.path()).expect("open mgr 1");
        let mut settings = mgr.get_settings().expect("get settings");
        settings.default_connections = 16;
        settings.clipboard_monitor_enabled = true;
        settings.theme = "dark".to_string();
        mgr.update_settings(settings).expect("save settings");

        let mut queues = mgr.list_queues().expect("list queues");
        queues[0].max_concurrent = 5;
        queues[0].schedule_enabled = true;
        queues[0].start_time_hhmm = Some("02:00".to_string());
        queues[0].stop_time_hhmm = Some("05:00".to_string());
        mgr.upsert_queue(&queues[0]).expect("upsert queue");
        mgr.shutdown().await;
    }

    let mgr2 = DownloadManager::open(&db_path, tmp.path()).expect("open mgr 2");
    let s2 = mgr2.get_settings().expect("reload settings");
    assert_eq!(s2.default_connections, 16);
    assert!(s2.clipboard_monitor_enabled);
    assert_eq!(s2.theme, "dark");

    let q2 = mgr2.list_queues().expect("reload queues");
    assert_eq!(q2[0].max_concurrent, 5);
    assert!(q2[0].schedule_enabled);
    assert_eq!(q2[0].start_time_hhmm.as_deref(), Some("02:00"));
    mgr2.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_hls_master_playlist_download_integrity() {
    let tmp = TempDir::new().expect("tempdir");
    let data = Arc::new(deterministic_payload(64 * 1024));
    let expected_hash = sha256_hex(&data);

    let cfg = Arc::new(MockServerConfig {
        data,
        supports_range: false,
        include_content_length: true,
        reject_head_405: false,
        etag: Arc::new(std::sync::Mutex::new("\"hls\"".to_string())),
        swap_etag_on_resume: Arc::new(AtomicBool::new(false)),
        content_disposition: None,
        chunk_delay_ms: 0,
    });
    let (base_url, server) = start_mock_server(cfg).await;

    let mgr = DownloadManager::open(&tmp.path().join("hls.sqlite"), tmp.path()).expect("open mgr");
    let snap = mgr
        .add_download(req_for(format!("{base_url}/hls/master.m3u8"), tmp.path(), 2), true)
        .await
        .expect("add hls");
    assert!(snap.filename.ends_with(".ts"), "expected .ts filename, got {}", snap.filename);

    let done = wait_for_status(&mgr, &snap.id, DownloadStatus::Completed, Duration::from_secs(15)).await;
    let saved = std::fs::read(tmp.path().join(&done.filename)).expect("read hls output");
    assert_eq!(sha256_hex(&saved), expected_hash);

    mgr.shutdown().await;
    server.abort();
}
