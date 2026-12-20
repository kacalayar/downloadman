use downloadman_protocol_ipc::{read_frame, write_frame, BridgeResponse, PIPE_NAME};
use std::fs::OpenOptions;
use std::io;
use std::time::{Duration, Instant};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(6);
const RETRY_INTERVAL: Duration = Duration::from_millis(120);

/// Sends a single framed request to the desktop app's Named Pipe.
/// If the desktop app is not running yet, attempts to launch it once and retries.
pub fn send_request(
    req: &downloadman_protocol_ipc::BridgeRequest,
    launch_if_missing: fn() -> io::Result<()>,
) -> BridgeResponse {
    let deadline = Instant::now() + CONNECT_TIMEOUT;
    let mut launched = false;

    loop {
        match OpenOptions::new().read(true).write(true).open(PIPE_NAME) {
            Ok(mut pipe) => {
                if let Err(err) = write_frame(&mut pipe, req) {
                    return BridgeResponse::Error {
                        message: format!("Failed to send request to DownloadMan: {err}"),
                    };
                }
                return match read_frame::<_, BridgeResponse>(&mut pipe) {
                    Ok(Some(resp)) => resp,
                    Ok(None) => BridgeResponse::Error {
                        message: "DownloadMan closed the IPC pipe without replying".to_string(),
                    },
                    Err(err) => BridgeResponse::Error {
                        message: format!("Failed to read response from DownloadMan: {err}"),
                    },
                };
            }
            Err(err) => {
                if !launched && err.kind() == io::ErrorKind::NotFound {
                    launched = true;
                    let _ = launch_if_missing();
                }

                if Instant::now() >= deadline {
                    return BridgeResponse::Error {
                        message: format!("Could not connect to DownloadMan IPC pipe: {err}"),
                    };
                }
                std::thread::sleep(RETRY_INTERVAL);
            }
        }
    }
}
