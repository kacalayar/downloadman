#[cfg(windows)]
pub fn start_clipboard_monitor(app: tauri::AppHandle, state: crate::state::AppState) {
    use crate::state::PendingCapture;
    use crate::windows_ui;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use url::Url;
    use uuid::Uuid;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::DataExchange::{
        AddClipboardFormatListener, CloseClipboard, GetClipboardData, OpenClipboard,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
        TranslateMessage, HWND_MESSAGE, MSG, WM_CLIPBOARDUPDATE, WNDCLASSW,
    };

    const CF_UNICODETEXT: u32 = 13;

    struct Context {
        app: tauri::AppHandle,
        state: crate::state::AppState,
        last_url: String,
    }

    thread_local! {
        static CTX: RefCell<Option<Context>> = const { RefCell::new(None) };
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_CLIPBOARDUPDATE {
            if let Some(text) = read_clipboard_unicode_text(hwnd) {
                CTX.with(|cell| {
                    let mut guard = cell.borrow_mut();
                    let Some(ctx) = guard.as_mut() else { return };
                    let trimmed = text.trim();
                    if trimmed.is_empty() || trimmed == ctx.last_url {
                        return;
                    }
                    let Ok(settings) = ctx.state.manager.get_settings() else {
                        return;
                    };
                    if !settings.clipboard_monitor_enabled {
                        return;
                    }
                    let Ok(parsed) = Url::parse(trimmed) else {
                        return;
                    };
                    if !matches!(parsed.scheme(), "http" | "https") {
                        return;
                    }
                    let path_lower = parsed.path().to_ascii_lowercase();
                    let matches_ext = settings
                        .clipboard_extensions
                        .iter()
                        .any(|ext| path_lower.ends_with(&format!(".{}", ext.to_ascii_lowercase())));
                    if !matches_ext {
                        return;
                    }

                    ctx.last_url = trimmed.to_string();
                    let token = Uuid::new_v4().to_string();
                    ctx.state.insert_capture(PendingCapture {
                        token: token.clone(),
                        url: parsed.to_string(),
                        filename: None,
                        referrer: None,
                        user_agent: None,
                        cookies: None,
                        mime_type: None,
                        content_length: None,
                        headers: BTreeMap::new(),
                        source: "clipboard".to_string(),
                    });
                    let _ = windows_ui::open_new_download_window(&ctx.app, Some(&token));
                });
            }
            return 0;
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    unsafe fn read_clipboard_unicode_text(owner: HWND) -> Option<String> {
        if OpenClipboard(owner) == 0 {
            return None;
        }
        let handle = GetClipboardData(CF_UNICODETEXT);
        let result = if !handle.is_null() {
            let ptr = GlobalLock(handle) as *const u16;
            if !ptr.is_null() {
                let mut len = 0usize;
                while *ptr.add(len) != 0 && len < 8192 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                let text = String::from_utf16_lossy(slice);
                GlobalUnlock(handle);
                Some(text)
            } else {
                None
            }
        } else {
            None
        };
        CloseClipboard();
        result
    }

    std::thread::Builder::new()
        .name("clipboard-listener".to_string())
        .spawn(move || {
            CTX.with(|cell| {
                *cell.borrow_mut() = Some(Context {
                    app,
                    state,
                    last_url: String::new(),
                });
            });

            unsafe {
                let class_name: Vec<u16> = "DownloadManClipboardListener\0".encode_utf16().collect();
                let wc = WNDCLASSW {
                    style: 0,
                    lpfnWndProc: Some(wnd_proc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: std::ptr::null_mut(),
                    hIcon: std::ptr::null_mut(),
                    hCursor: std::ptr::null_mut(),
                    hbrBackground: std::ptr::null_mut(),
                    lpszMenuName: std::ptr::null(),
                    lpszClassName: class_name.as_ptr(),
                };
                RegisterClassW(&wc);

                let hwnd = CreateWindowExW(
                    0,
                    class_name.as_ptr(),
                    class_name.as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                );
                if hwnd.is_null() {
                    return;
                }
                if AddClipboardFormatListener(hwnd) == 0 {
                    return;
                }

                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        })
        .ok();
}

#[cfg(not(windows))]
pub fn start_clipboard_monitor(_app: tauri::AppHandle, _state: crate::state::AppState) {}
