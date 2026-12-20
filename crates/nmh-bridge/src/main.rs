mod launcher;
mod pipe_client;

use downloadman_protocol_ipc::{read_frame, write_frame, BridgeRequest, BridgeResponse};
use std::io::{self, BufReader, BufWriter};

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());

    loop {
        let frame = match read_frame::<_, BridgeRequest>(&mut reader) {
            Ok(Some(req)) => req,
            Ok(None) => break, // Browser closed stdin cleanly.
            Err(err) => {
                let _ = write_frame(
                    &mut writer,
                    &BridgeResponse::Error {
                        message: format!("Invalid Native Messaging frame: {err}"),
                    },
                );
                break;
            }
        };

        let response = pipe_client::send_request(&frame, launcher::launch_main_app);
        if write_frame(&mut writer, &response).is_err() {
            break;
        }
    }
}
