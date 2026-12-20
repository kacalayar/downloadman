use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use thiserror::Error;

/// Windows Named Pipe endpoint shared between `downloadman-host.exe` and the desktop app.
pub const PIPE_NAME: &str = r"\\.\pipe\downloadman-ipc";

/// Native Messaging host identifier registered under `HKCU\Software\...\NativeMessagingHosts`.
pub const NATIVE_HOST_NAME: &str = "com.downloadman.host";

/// Hard upper bound for a single framed JSON message (1 MiB).
pub const MAX_IPC_FRAME_BYTES: usize = 1024 * 1024;

#[derive(Debug, Error)]
pub enum IpcError {
    #[error("IPC frame exceeds maximum allowed size ({0} bytes)")]
    FrameTooLarge(usize),
    #[error("I/O error during IPC framing: {0}")]
    Io(#[from] io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BridgeRequest {
    Ping,
    CaptureDownload {
        url: String,
        #[serde(default)]
        filename: Option<String>,
        #[serde(default)]
        referrer: Option<String>,
        #[serde(default)]
        user_agent: Option<String>,
        #[serde(default)]
        cookies: Option<String>,
        #[serde(default)]
        mime_type: Option<String>,
        #[serde(default)]
        content_length: Option<u64>,
        #[serde(default)]
        headers: BTreeMap<String, String>,
        #[serde(default)]
        force_dialog: bool,
    },
    CaptureBatch {
        items: Vec<BridgeCaptureItem>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BridgeCaptureItem {
    pub url: String,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub referrer: Option<String>,
    #[serde(default)]
    pub cookies: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BridgeResponse {
    Pong { version: String },
    Accepted { download_id: Option<String> },
    Error { message: String },
}

/// Reads a single 4-byte little-endian length-prefixed JSON frame.
/// Returns `Ok(None)` on clean EOF before reading the length header.
pub fn read_frame<R: Read, T: for<'de> Deserialize<'de>>(reader: &mut R) -> Result<Option<T>, IpcError> {
    let mut len_buf = [0u8; 4];
    match reader.read_exact(&mut len_buf) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(err) => return Err(IpcError::Io(err)),
    }

    let len = u32::from_le_bytes(len_buf) as usize;
    if len > MAX_IPC_FRAME_BYTES {
        return Err(IpcError::FrameTooLarge(len));
    }

    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload)?;
    let msg = serde_json::from_slice::<T>(&payload)?;
    Ok(Some(msg))
}

/// Writes a single 4-byte little-endian length-prefixed JSON frame and flushes.
pub fn write_frame<W: Write, T: Serialize>(writer: &mut W, value: &T) -> Result<(), IpcError> {
    let payload = serde_json::to_vec(value)?;
    if payload.len() > MAX_IPC_FRAME_BYTES {
        return Err(IpcError::FrameTooLarge(payload.len()));
    }

    let len = payload.len() as u32;
    writer.write_all(&len.to_le_bytes())?;
    writer.write_all(&payload)?;
    writer.flush()?;
    Ok(())
}

/// Async framing helpers for Tokio streams (e.g. Windows Named Pipes).
pub fn encode_frame<T: Serialize>(value: &T) -> Result<Vec<u8>, IpcError> {
    let payload = serde_json::to_vec(value)?;
    if payload.len() > MAX_IPC_FRAME_BYTES {
        return Err(IpcError::FrameTooLarge(payload.len()));
    }
    let mut out = Vec::with_capacity(4 + payload.len());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn roundtrip_capture_download_frame() {
        let mut headers = BTreeMap::new();
        headers.insert("Accept-Language".to_string(), "en-US,en;q=0.9".to_string());

        let req = BridgeRequest::CaptureDownload {
            url: "https://example.com/archive.zip".to_string(),
            filename: Some("archive.zip".to_string()),
            referrer: Some("https://example.com/".to_string()),
            user_agent: Some("Mozilla/5.0".to_string()),
            cookies: Some("session=abc123".to_string()),
            mime_type: Some("application/zip".to_string()),
            content_length: Some(1_048_576),
            headers,
            force_dialog: true,
        };

        let mut buf = Vec::new();
        write_frame(&mut buf, &req).expect("write_frame should succeed");

        let mut cursor = Cursor::new(buf);
        let decoded: BridgeRequest = read_frame(&mut cursor)
            .expect("read_frame should succeed")
            .expect("expected Some frame");

        assert_eq!(req, decoded);
    }

    #[test]
    fn rejects_oversized_frame_header() {
        let oversized = (MAX_IPC_FRAME_BYTES as u32) + 1;
        let mut cursor = Cursor::new(oversized.to_le_bytes());
        let err = read_frame::<_, BridgeRequest>(&mut cursor).expect_err("should reject oversized frame");
        assert!(matches!(err, IpcError::FrameTooLarge(_)));
    }

    #[test]
    fn returns_none_on_clean_eof() {
        let mut cursor = Cursor::new(Vec::<u8>::new());
        let decoded: Option<BridgeResponse> = read_frame(&mut cursor).expect("eof should be Ok(None)");
        assert!(decoded.is_none());
    }
}
