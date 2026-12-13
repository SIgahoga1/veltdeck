use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    ToggleWindow,
    SaveClip,
    ToggleReplay,
    ToggleRecord,
    ToggleMic,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayStatus {
    Idle,
    ReplayActive,
    Recording,
}

static ALLOW_QUIT: AtomicBool = AtomicBool::new(false);
static WINDOW_VISIBLE: AtomicBool = AtomicBool::new(true);

pub fn allow_real_quit() {
    ALLOW_QUIT.store(true, Ordering::SeqCst);
}

pub fn should_allow_quit() -> bool {
    ALLOW_QUIT.load(Ordering::SeqCst)
}

pub fn is_main_window_visible() -> bool {
    WINDOW_VISIBLE.load(Ordering::Relaxed)
}

#[cfg(windows)]
mod win_tray {
    use super::{TrayCommand, TrayStatus, WINDOW_VISIBLE};
    use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering};
    use std::sync::{Arc, OnceLock};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
        DeleteObject, HGDIOBJ,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
        Shell_NotifyIconW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyIcon, DestroyMenu, DispatchMessageW, EnumWindows, GetCursorPos, GetMessageW,
        GetWindowLongW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, HICON,
        ICONINFO, IsWindowVisible, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage,
        RegisterClassW, SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
        TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage,
        WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_COMMAND, WM_DESTROY, WM_LBUTTONDBLCLK,
        WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
    };
    use windows::core::{BOOL, PCWSTR};

    const WM_TRAY_ICON: u32 = WM_APP + 101;
    const WM_TRAY_UPDATE_ICON: u32 = WM_APP + 102;
    const WM_TRAY_DESTROY: u32 = WM_APP + 103;

    const CMD_TOGGLE_WIN: usize = 1001;
    const CMD_SAVE_CLIP: usize = 1002;
    const CMD_TOGGLE_REPLAY: usize = 1003;
    const CMD_TOGGLE_RECORD: usize = 1004;
    const CMD_TOGGLE_MIC: usize = 1005;
    const CMD_QUIT: usize = 1099;

    static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
    static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
    static TRAY_STATUS: AtomicU8 = AtomicU8::new(0);
    static CALLBACK: OnceLock<Arc<dyn Fn(TrayCommand) + Send + Sync>> = OnceLock::new();

    fn wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn status_to_u8(s: TrayStatus) -> u8 {
        match s {
            TrayStatus::Idle => 0,
            TrayStatus::ReplayActive => 1,
            TrayStatus::Recording => 2,
        }
    }

    /// Create a crisp 32x32 programmatic HICON with a rounded Indigo tile, "V" mark, and status dot.
    unsafe fn create_status_hicon(status: u8) -> HICON {
        const SIZE: i32 = 32;
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE,
            biHeight: -SIZE, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };

        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let color_bmp = unsafe {
            CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                .unwrap_or_default()
        };

        if !bits.is_null() {
            let pixels =
                unsafe { std::slice::from_raw_parts_mut(bits as *mut u32, (SIZE * SIZE) as usize) };
            // BGRA little-endian
            let bg_color: u32 = 0xFF18_1B24; // Calm dark obsidian
            let border_color: u32 = 0xFF63_66F1; // Indigo accent
            let fg_color: u32 = 0xFFF8_FAFC; // Crisp white
            let dot_color: u32 = match status {
                2 => 0xFFEF_4444, // Recording red
                1 => 0xFF10_B981, // Replay active emerald
                _ => 0xFF63_66F1, // Idle indigo
            };

            for y in 0..SIZE {
                for x in 0..SIZE {
                    let idx = (y * SIZE + x) as usize;
                    // Rounded square mask (radius 7)
                    let dx = if x < 7 {
                        7 - x
                    } else if x > SIZE - 8 {
                        x - (SIZE - 8)
                    } else {
                        0
                    };
                    let dy = if y < 7 {
                        7 - y
                    } else if y > SIZE - 8 {
                        y - (SIZE - 8)
                    } else {
                        0
                    };
                    let dist2 = dx * dx + dy * dy;
                    if dist2 > 49 {
                        pixels[idx] = 0x0000_0000;
                        continue;
                    }
                    let is_border = x <= 1 || x >= SIZE - 2 || y <= 1 || y >= SIZE - 2 || dist2 >= 36;
                    let mut col = if is_border { border_color } else { bg_color };

                    // Draw clean geometric "V" glyph in center
                    if (8..=23).contains(&y) {
                        let t = (y - 8) as f32 / 15.0; // 0..1
                        let left_x = 8.5 + t * 7.5;
                        let right_x = 23.5 - t * 7.5;
                        let xf = x as f32;
                        if (xf - left_x).abs() <= 1.55 || (xf - right_x).abs() <= 1.55 {
                            col = fg_color;
                        }
                    }

                    // Top-right status dot (radius 4.5 at 25, 7)
                    if status > 0 {
                        let sdx = x - 25;
                        let sdy = y - 7;
                        if sdx * sdx + sdy * sdy <= 20 {
                            col = dot_color;
                        }
                    }

                    // Convert ARGB -> BGRA
                    let a = (col >> 24) & 0xFF;
                    let r = (col >> 16) & 0xFF;
                    let g = (col >> 8) & 0xFF;
                    let b = col & 0xFF;
                    pixels[idx] = (a << 24) | (r << 16) | (g << 8) | b;
                }
            }
        }

        let mask_bmp = unsafe { CreateBitmap(SIZE, SIZE, 1, 1, None) };
        let icon_info = ICONINFO {
            fIcon: BOOL(1),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let hicon = unsafe { CreateIconIndirect(&icon_info).unwrap_or_default() };
        let _ = unsafe { DeleteObject(HGDIOBJ(color_bmp.0)) };
        let _ = unsafe { DeleteObject(HGDIOBJ(mask_bmp.0)) };
        hicon
    }

    pub fn find_main_gpui_window() -> Option<HWND> {
        let cached = MAIN_HWND.load(Ordering::Relaxed);
        if cached != 0 {
            return Some(HWND(cached as *mut core::ffi::c_void));
        }

        struct SearchState {
            pid: u32,
            tray_hwnd: isize,
            found: isize,
        }

        unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let state = unsafe { &mut *(lparam.0 as *mut SearchState) };
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            if pid != state.pid || hwnd.0 as isize == state.tray_hwnd {
                return BOOL(1);
            }
            let title_len = unsafe { GetWindowTextLengthW(hwnd) };
            if title_len > 0 {
                let mut buf = vec![0u16; (title_len + 1) as usize];
                unsafe { GetWindowTextW(hwnd, &mut buf) };
                let title = String::from_utf16_lossy(&buf[..title_len as usize]);
                if title.contains("VeltDeck") {
                    state.found = hwnd.0 as isize;
                    return BOOL(0);
                }
            }
            // Fallback: check top-level visible window belonging to our PID
            if state.found == 0 && unsafe { IsWindowVisible(hwnd).as_bool() } {
                let style = unsafe { GetWindowLongW(hwnd, windows::Win32::UI::WindowsAndMessaging::GWL_STYLE) };
                if style != 0 {
                    state.found = hwnd.0 as isize;
                }
            }
            BOOL(1)
        }

        let mut state = SearchState {
            pid: unsafe { GetCurrentProcessId() },
            tray_hwnd: TRAY_HWND.load(Ordering::Relaxed),
            found: 0,
        };
        let _ = unsafe { EnumWindows(Some(enum_cb), LPARAM(&mut state as *mut _ as isize)) };
        if state.found != 0 {
            MAIN_HWND.store(state.found, Ordering::Relaxed);
            Some(HWND(state.found as *mut core::ffi::c_void))
        } else {
            None
        }
    }

    pub fn hide_main_window() {
        if let Some(hwnd) = find_main_gpui_window() {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            WINDOW_VISIBLE.store(false, Ordering::Relaxed);
        }
    }

    pub fn show_main_window() {
        if let Some(hwnd) = find_main_gpui_window() {
            unsafe {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
            }
            WINDOW_VISIBLE.store(true, Ordering::Relaxed);
        }
    }

    pub fn toggle_main_window() {
        if let Some(hwnd) = find_main_gpui_window() {
            let vis = unsafe { IsWindowVisible(hwnd).as_bool() };
            if vis {
                hide_main_window();
            } else {
                show_main_window();
            }
        }
    }

    fn emit(cmd: TrayCommand) {
        if let Some(cb) = CALLBACK.get() {
            cb(cmd);
        }
    }

    unsafe fn build_nid(hwnd: HWND, hicon: HICON, status: u8) -> NOTIFYICONDATAW {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_ICON,
            hIcon: hicon,
            ..Default::default()
        };
        let tip = match status {
            2 => "VeltDeck v2.0 — Идёт запись экрана",
            1 => "VeltDeck v2.0 — Instant Replay активен",
            _ => "VeltDeck v2.0 — Нажмите чтобы открыть / свернуть",
        };
        let wide = wide_null(tip);
        let len = wide.len().min(nid.szTip.len());
        nid.szTip[..len].copy_from_slice(&wide[..len]);
        nid
    }

    unsafe fn show_context_menu(hwnd: HWND) {
        let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
            return;
        };
        let vis = super::is_main_window_visible();
        let toggle_label = if vis {
            "Свернуть VeltDeck в трей"
        } else {
            "Открыть VeltDeck"
        };
        let items: &[(usize, &str)] = &[
            (CMD_TOGGLE_WIN, toggle_label),
            (0, ""),
            (CMD_SAVE_CLIP, "Сделать клип (Instant Replay)"),
            (CMD_TOGGLE_REPLAY, "Буфер Replay: Вкл / Выкл"),
            (CMD_TOGGLE_RECORD, "Запись экрана: Старт / Стоп"),
            (CMD_TOGGLE_MIC, "Микрофон: Вкл / Выкл"),
            (0, ""),
            (CMD_QUIT, "Выход из VeltDeck"),
        ];

        for &(id, text) in items {
            if id == 0 {
                let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()) };
            } else {
                let w = wide_null(text);
                let _ = unsafe { AppendMenuW(menu, MF_STRING, id, PCWSTR(w.as_ptr())) };
            }
        }

        let mut pt = POINT::default();
        let _ = unsafe { GetCursorPos(&mut pt) };
        let _ = unsafe { SetForegroundWindow(hwnd) };
        let _ = unsafe {
            TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                Some(0),
                hwnd,
                None,
            )
        };
        let _ = unsafe { DestroyMenu(menu) };
    }

    unsafe extern "system" fn tray_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_TRAY_ICON => {
                let ev = (lparam.0 & 0xFFFF) as u32;
                if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                    toggle_main_window();
                    emit(TrayCommand::ToggleWindow);
                } else if ev == WM_RBUTTONUP {
                    unsafe { show_context_menu(hwnd) };
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                let cmd_id = wparam.0 & 0xFFFF;
                match cmd_id {
                    CMD_TOGGLE_WIN => {
                        toggle_main_window();
                        emit(TrayCommand::ToggleWindow);
                    }
                    CMD_SAVE_CLIP => emit(TrayCommand::SaveClip),
                    CMD_TOGGLE_REPLAY => emit(TrayCommand::ToggleReplay),
                    CMD_TOGGLE_RECORD => emit(TrayCommand::ToggleRecord),
                    CMD_TOGGLE_MIC => emit(TrayCommand::ToggleMic),
                    CMD_QUIT => {
                        super::allow_real_quit();
                        emit(TrayCommand::Quit);
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_TRAY_UPDATE_ICON => {
                let st = TRAY_STATUS.load(Ordering::Relaxed);
                let hicon = unsafe { create_status_hicon(st) };
                let nid = unsafe { build_nid(hwnd, hicon, st) };
                let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
                let _ = unsafe { DestroyIcon(hicon) };
                LRESULT(0)
            }
            WM_TRAY_DESTROY => {
                let nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: hwnd,
                    uID: 1,
                    ..Default::default()
                };
                let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            WM_DESTROY => {
                let nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: hwnd,
                    uID: 1,
                    ..Default::default()
                };
                let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    pub fn start(callback: Arc<dyn Fn(TrayCommand) + Send + Sync>) {
        let _ = CALLBACK.set(callback);
        std::thread::Builder::new()
            .name("veltdeck-tray".into())
            .spawn(|| unsafe {
                let hinstance = GetModuleHandleW(None).unwrap_or_default();
                let class_name = wide_null("VeltDeckTrayMsgWin");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(tray_wnd_proc),
                    hInstance: hinstance.into(),
                    lpszClassName: PCWSTR(class_name.as_ptr()),
                    ..Default::default()
                };
                let _ = RegisterClassW(&wc);

                let Ok(hwnd) = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    PCWSTR(class_name.as_ptr()),
                    PCWSTR(class_name.as_ptr()),
                    WINDOW_STYLE(0),
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    Some(hinstance.into()),
                    None,
                ) else {
                    return;
                };

                TRAY_HWND.store(hwnd.0 as isize, Ordering::SeqCst);

                let hicon = create_status_hicon(0);
                let nid = build_nid(hwnd, hicon, 0);
                let _ = Shell_NotifyIconW(NIM_ADD, &nid);
                let _ = DestroyIcon(hicon);

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            })
            .ok();
    }

    pub fn set_status(status: TrayStatus) {
        let next = status_to_u8(status);
        let prev = TRAY_STATUS.swap(next, Ordering::Relaxed);
        if prev != next {
            let raw = TRAY_HWND.load(Ordering::Relaxed);
            if raw != 0 {
                let hwnd = HWND(raw as *mut core::ffi::c_void);
                let _ = unsafe { PostMessageW(Some(hwnd), WM_TRAY_UPDATE_ICON, WPARAM(0), LPARAM(0)) };
            }
        }
    }

    pub fn shutdown() {
        let raw = TRAY_HWND.load(Ordering::Relaxed);
        if raw != 0 {
            let hwnd = HWND(raw as *mut core::ffi::c_void);
            let _ = unsafe { PostMessageW(Some(hwnd), WM_TRAY_DESTROY, WPARAM(0), LPARAM(0)) };
        }
    }
}

pub fn start(callback: Arc<dyn Fn(TrayCommand) + Send + Sync>) {
    #[cfg(windows)]
    win_tray::start(callback);
    #[cfg(not(windows))]
    let _ = callback;
}

pub fn set_status(status: TrayStatus) {
    #[cfg(windows)]
    win_tray::set_status(status);
    #[cfg(not(windows))]
    let _ = status;
}

pub fn hide_main_window() {
    #[cfg(windows)]
    win_tray::hide_main_window();
}

pub fn shutdown() {
    #[cfg(windows)]
    win_tray::shutdown();
}

static _PLACEHOLDER: OnceLock<()> = OnceLock::new();
