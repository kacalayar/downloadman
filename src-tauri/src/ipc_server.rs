#[cfg(windows)]
pub fn start_ipc_server(app: tauri::AppHandle, state: crate::state::AppState) {
    use crate::state::PendingCapture;
    use crate::windows_ui;
    use downloadman_core::DownloadRequest;
    use downloadman_protocol_ipc::{
        encode_frame, BridgeRequest, BridgeResponse, MAX_IPC_FRAME_BYTES, PIPE_NAME,
    };
    use std::ffi::c_void;
    use std::io;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::windows::named_pipe::ServerOptions;
    use tracing::{error, warn};
    use uuid::Uuid;

    tauri::async_runtime::spawn(async move {
        let mut first_instance = true;
        loop {
            let mut opts = ServerOptions::new();
            opts.first_pipe_instance(first_instance)
                .reject_remote_clients(true);
            first_instance = false;

            let server = match create_secure_pipe(&opts, PIPE_NAME) {
                Ok(s) => s,
                Err(err) => {
                    error!("failed to create named pipe {PIPE_NAME}: {err}");
                    break;
                }
            };

            if let Err(err) = server.connect().await {
                warn!("named pipe accept error: {err}");
                continue;
            }

            let app = app.clone();
            let state = state.clone();
            tokio::spawn(async move {
                let mut pipe = server;
                loop {
                    let mut len_buf = [0u8; 4];
                    match pipe.read_exact(&mut len_buf).await {
                        Ok(_) => {}
                        Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => break,
                        Err(_) => break,
                    }

                    let len = u32::from_le_bytes(len_buf) as usize;
                    if len > MAX_IPC_FRAME_BYTES {
                        let resp = BridgeResponse::Error {
                            message: "IPC frame too large".to_string(),
                        };
                        if let Ok(frame) = encode_frame(&resp) {
                            let _ = pipe.write_all(&frame).await;
                        }
                        break;
                    }

                    let mut payload = vec![0u8; len];
                    if pipe.read_exact(&mut payload).await.is_err() {
                        break;
                    }

                    let req: BridgeRequest = match serde_json::from_slice(&payload) {
                        Ok(r) => r,
                        Err(err) => {
                            let resp = BridgeResponse::Error {
                                message: format!("Invalid JSON request: {err}"),
                            };
                            if let Ok(frame) = encode_frame(&resp) {
                                let _ = pipe.write_all(&frame).await;
                            }
                            continue;
                        }
                    };

                    let response = match req {
                        BridgeRequest::Ping => BridgeResponse::Pong {
                            version: env!("CARGO_PKG_VERSION").to_string(),
                        },
                        BridgeRequest::CaptureDownload {
                            url,
                            filename,
                            referrer,
                            user_agent,
                            cookies,
                            mime_type,
                            content_length,
                            headers,
                            force_dialog,
                        } => {
                            let show_dialog = force_dialog
                                || state
                                    .manager
                                    .get_settings()
                                    .map(|s| s.show_new_download_dialog)
                                    .unwrap_or(true);

                            if show_dialog {
                                let token = Uuid::new_v4().to_string();
                                state.insert_capture(PendingCapture {
                                    token: token.clone(),
                                    url,
                                    filename,
                                    referrer,
                                    user_agent,
                                    cookies,
                                    mime_type,
                                    content_length,
                                    headers,
                                    source: "browser".to_string(),
                                });
                                let _ = windows_ui::open_new_download_window(&app, Some(&token));
                                BridgeResponse::Accepted { download_id: None }
                            } else {
                                let req = DownloadRequest {
                                    url,
                                    filename,
                                    save_dir: None,
                                    queue_id: None,
                                    referrer,
                                    user_agent,
                                    cookies,
                                    mime_type,
                                    content_length,
                                    headers,
                                    max_connections: None,
                                    speed_limit_bps: None,
                                };
                                match state.manager.add_download(req, true).await {
                                    Ok(snap) => BridgeResponse::Accepted {
                                        download_id: Some(snap.id),
                                    },
                                    Err(err) => BridgeResponse::Error {
                                        message: err.to_string(),
                                    },
                                }
                            }
                        }
                        BridgeRequest::CaptureBatch { items } => {
                            for item in items {
                                let req = DownloadRequest {
                                    url: item.url,
                                    filename: item.filename,
                                    save_dir: None,
                                    queue_id: None,
                                    referrer: item.referrer,
                                    user_agent: None,
                                    cookies: item.cookies,
                                    mime_type: None,
                                    content_length: None,
                                    headers: Default::default(),
                                    max_connections: None,
                                    speed_limit_bps: None,
                                };
                                let _ = state.manager.add_download(req, false).await;
                            }
                            let _ = windows_ui::show_main_window(&app);
                            BridgeResponse::Accepted { download_id: None }
                        }
                    };

                    if let Ok(frame) = encode_frame(&response) {
                        if pipe.write_all(&frame).await.is_err() {
                            break;
                        }
                        let _ = pipe.flush().await;
                    }
                }
            });
        }
    });

    fn create_secure_pipe(
        opts: &ServerOptions,
        name: &str,
    ) -> io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
        use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
        use windows_sys::Win32::Security::Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SDDL_REVISION_1,
        };
        use windows_sys::Win32::Security::{
            GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
            TOKEN_QUERY, TOKEN_USER,
        };
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Err(io::Error::last_os_error());
            }

            let mut needed: u32 = 0;
            GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut needed);
            let mut buf = vec![0u8; needed as usize];
            let ok = GetTokenInformation(
                token,
                TokenUser,
                buf.as_mut_ptr() as *mut c_void,
                needed,
                &mut needed,
            );
            CloseHandle(token);
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }

            let token_user = &*(buf.as_ptr() as *const TOKEN_USER);
            let mut sid_str_ptr: *mut u16 = std::ptr::null_mut();
            if ConvertSidToStringSidW(token_user.User.Sid, &mut sid_str_ptr) == 0 {
                return Err(io::Error::last_os_error());
            }

            // Convert wide null-terminated SID string to Rust String and free immediately.
            let mut len = 0usize;
            while *sid_str_ptr.add(len) != 0 {
                len += 1;
            }
            let sid_slice = std::slice::from_raw_parts(sid_str_ptr, len);
            let sid_string = String::from_utf16_lossy(sid_slice);
            LocalFree(sid_str_ptr as HLOCAL);

            // Grant generic all access strictly to the current user SID (plus SYSTEM).
            let sddl = format!("D:(A;;GA;;;{sid_string})(A;;GA;;;SY)\0");
            let sddl_w: Vec<u16> = sddl.encode_utf16().collect();
            let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl_w.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                std::ptr::null_mut(),
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }

            let mut sa = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd,
                bInheritHandle: 0,
            };

            let pipe_res = opts.create_with_security_attributes_raw(
                name,
                (&mut sa as *mut SECURITY_ATTRIBUTES).cast::<c_void>(),
            );
            LocalFree(sd as HLOCAL);
            pipe_res
        }
    }
}

#[cfg(not(windows))]
pub fn start_ipc_server(_app: tauri::AppHandle, _state: crate::state::AppState) {}
