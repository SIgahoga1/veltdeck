use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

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

pub fn allow_real_quit() { ALLOW_QUIT.store(true, Ordering::SeqCst); }
pub fn should_allow_quit() -> bool { ALLOW_QUIT.load(Ordering::SeqCst) }
pub fn is_main_window_visible() -> bool { WINDOW_VISIBLE.load(Ordering::Relaxed) }

#[cfg(windows)]
mod win_tray {
    use super::{TrayCommand, TrayStatus, WINDOW_VISIBLE};
    use crate::util::wide_null;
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
        GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, HICON, ICONINFO, IsWindow,
        IsWindowVisible, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage,
        RegisterClassW, SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
        TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage,
        WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_COMMAND, WM_DESTROY, WM_LBUTTONDBLCLK,
        WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
    };
    use windows::core::{BOOL, PCWSTR};

    const WM_TRAY: u32 = WM_APP + 101;
    const WM_UPD: u32 = WM_APP + 102;
    const WM_END: u32 = WM_APP + 103;
    const CMD_TOGGLE: usize = 1001;
    const CMD_CLIP: usize = 1002;
    const CMD_REPLAY: usize = 1003;
    const CMD_REC: usize = 1004;
    const CMD_MIC: usize = 1005;
    const CMD_QUIT: usize = 1099;

    static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
    static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
    static STATUS: AtomicU8 = AtomicU8::new(0);
    static CB: OnceLock<Arc<dyn Fn(TrayCommand) + Send + Sync>> = OnceLock::new();

    unsafe fn make_icon(status: u8) -> HICON {
        const S: i32 = 32;
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: S, biHeight: -S, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let cbmp = unsafe { CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap_or_default() };
        if !bits.is_null() {
            let px = unsafe { std::slice::from_raw_parts_mut(bits as *mut u32, (S * S) as usize) };
            let dot = match status { 2 => 0xFFEF_4444, 1 => 0xFF10_B981, _ => 0xFF63_66F1 };
            for y in 0..S {
                for x in 0..S {
                    let dx = (7 - x).max(0).max(x - (S - 8));
                    let dy = (7 - y).max(0).max(y - (S - 8));
                    let d2 = dx * dx + dy * dy;
                    if d2 > 49 { px[(y * S + x) as usize] = 0; continue; }
                    let mut col = if x <= 1 || x >= S - 2 || y <= 1 || y >= S - 2 || d2 >= 36 { 0xFF63_66F1 } else { 0xFF18_1B24 };
                    if (8..=23).contains(&y) {
                        let t = (y - 8) as f32 / 15.0;
                        let xf = x as f32;
                        if (xf - (8.5 + t * 7.5)).abs() <= 1.55 || (xf - (23.5 - t * 7.5)).abs() <= 1.55 { col = 0xFFF8_FAFC; }
                    }
                    if status > 0 && (x - 25).pow(2) + (y - 7).pow(2) <= 20 { col = dot; }
                    px[(y * S + x) as usize] = col;
                }
            }
        }
        let mbmp = unsafe { CreateBitmap(S, S, 1, 1, None) };
        let hicon = unsafe { CreateIconIndirect(&ICONINFO { fIcon: BOOL(1), xHotspot: 0, yHotspot: 0, hbmMask: mbmp, hbmColor: cbmp }).unwrap_or_default() };
        let _ = unsafe { DeleteObject(HGDIOBJ(cbmp.0)) };
        let _ = unsafe { DeleteObject(HGDIOBJ(mbmp.0)) };
        hicon
    }

    fn find_main_hwnd() -> Option<HWND> {
        let cached = MAIN_HWND.load(Ordering::Relaxed);
        if cached != 0 {
            let h = HWND(cached as *mut _);
            if unsafe { IsWindow(Some(h)).as_bool() } {
                return Some(h);
            }
            MAIN_HWND.store(0, Ordering::Relaxed);
        }
        struct St { pid: u32, tray: isize, found: isize }
        unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
            let st = unsafe { &mut *(lp.0 as *mut St) };
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            if pid != st.pid || hwnd.0 as isize == st.tray { return BOOL(1); }
            let len = unsafe { GetWindowTextLengthW(hwnd) };
            if len > 0 {
                let mut buf = vec![0u16; (len + 1) as usize];
                unsafe { GetWindowTextW(hwnd, &mut buf) };
                if String::from_utf16_lossy(&buf[..len as usize]).contains("VeltDeck") {
                    st.found = hwnd.0 as isize;
                    return BOOL(0);
                }
            }
            BOOL(1)
        }
        let mut st = St { pid: unsafe { GetCurrentProcessId() }, tray: TRAY_HWND.load(Ordering::Relaxed), found: 0 };
        let _ = unsafe { EnumWindows(Some(cb), LPARAM(&mut st as *mut _ as isize)) };
        if st.found != 0 {
            MAIN_HWND.store(st.found, Ordering::Relaxed);
            Some(HWND(st.found as *mut _))
        } else {
            None
        }
    }

    pub fn hide_main_window() -> bool {
        if let Some(h) = find_main_hwnd() {
            unsafe { let _ = ShowWindow(h, SW_HIDE); }
            WINDOW_VISIBLE.store(false, Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    fn toggle_window() {
        if let Some(h) = find_main_hwnd() {
            if unsafe { IsWindowVisible(h).as_bool() } {
                hide_main_window();
            } else {
                unsafe {
                    let _ = ShowWindow(h, SW_RESTORE);
                    let _ = ShowWindow(h, SW_SHOW);
                    let _ = SetForegroundWindow(h);
                }
                WINDOW_VISIBLE.store(true, Ordering::Relaxed);
            }
        }
    }

    unsafe fn nid(hwnd: HWND, hicon: HICON, st: u8) -> NOTIFYICONDATAW {
        let mut d = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd, uID: 1, uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY, hIcon: hicon, ..Default::default()
        };
        let tip = match st {
            2 => "VeltDeck v2.0 — Идёт запись экрана",
            1 => "VeltDeck v2.0 — Instant Replay активен",
            _ => "VeltDeck v2.0 — Нажмите открыть / свернуть",
        };
        let w = wide_null(tip);
        let n = w.len().min(d.szTip.len());
        d.szTip[..n].copy_from_slice(&w[..n]);
        d
    }

    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        let emit = |c| { if let Some(cb) = CB.get() { cb(c); } };
        match msg {
            WM_TRAY => {
                match (lp.0 & 0xFFFF) as u32 {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => { toggle_window(); emit(TrayCommand::ToggleWindow); }
                    WM_RBUTTONUP => {
                        if let Ok(menu) = unsafe { CreatePopupMenu() } {
                            let items: &[(usize, &str)] = &[
                                (CMD_TOGGLE, if super::is_main_window_visible() { "Свернуть в трей" } else { "Открыть VeltDeck" }),
                                (0, ""),
                                (CMD_CLIP, "Сделать клип (Instant Replay)"),
                                (CMD_REPLAY, "Буфер Replay: Вкл / Выкл"),
                                (CMD_REC, "Запись экрана: Старт / Стоп"),
                                (CMD_MIC, "Микрофон: Вкл / Выкл"),
                                (0, ""),
                                (CMD_QUIT, "Выход из VeltDeck"),
                            ];
                            for &(id, txt) in items {
                                if id == 0 { let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()) }; }
                                else { let w = wide_null(txt); let _ = unsafe { AppendMenuW(menu, MF_STRING, id, PCWSTR(w.as_ptr())) }; }
                            }
                            let mut pt = POINT::default();
                            let _ = unsafe { GetCursorPos(&mut pt) };
                            let _ = unsafe { SetForegroundWindow(hwnd) };
                            let _ = unsafe { TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON, pt.x, pt.y, Some(0), hwnd, None) };
                            let _ = unsafe { DestroyMenu(menu) };
                        }
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                match wp.0 & 0xFFFF {
                    CMD_TOGGLE => { toggle_window(); emit(TrayCommand::ToggleWindow); }
                    CMD_CLIP => emit(TrayCommand::SaveClip),
                    CMD_REPLAY => emit(TrayCommand::ToggleReplay),
                    CMD_REC => emit(TrayCommand::ToggleRecord),
                    CMD_MIC => emit(TrayCommand::ToggleMic),
                    CMD_QUIT => { super::allow_real_quit(); emit(TrayCommand::Quit); }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_UPD => {
                let st = STATUS.load(Ordering::Relaxed);
                let ic = unsafe { make_icon(st) };
                let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid(hwnd, ic, st)) };
                let _ = unsafe { DestroyIcon(ic) };
                LRESULT(0)
            }
            WM_END | WM_DESTROY => {
                let d = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() };
                let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &d) };
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        }
    }

    pub fn start(cb: Arc<dyn Fn(TrayCommand) + Send + Sync>) {
        let _ = CB.set(cb);
        let _ = std::thread::Builder::new().name("veltdeck-tray".into()).spawn(|| unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let cls = wide_null("VeltDeckTrayMsgWin");
            let _ = RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wnd_proc), hInstance: hinst.into(), lpszClassName: PCWSTR(cls.as_ptr()), ..Default::default() });
            let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), PCWSTR(cls.as_ptr()), PCWSTR(cls.as_ptr()), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, Some(hinst.into()), None) else { return };
            TRAY_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
            let ic = make_icon(0);
            let _ = Shell_NotifyIconW(NIM_ADD, &nid(hwnd, ic, 0));
            let _ = DestroyIcon(ic);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
    }

    pub fn set_status(s: TrayStatus) {
        let next = match s { TrayStatus::Idle => 0, TrayStatus::ReplayActive => 1, TrayStatus::Recording => 2 };
        if STATUS.swap(next, Ordering::Relaxed) != next {
            let raw = TRAY_HWND.load(Ordering::Relaxed);
            if raw != 0 {
                let _ = unsafe { PostMessageW(Some(HWND(raw as *mut _)), WM_UPD, WPARAM(0), LPARAM(0)) };
            }
        }
    }

    pub fn shutdown() {
        let raw = TRAY_HWND.load(Ordering::Relaxed);
        if raw != 0 {
            let _ = unsafe { PostMessageW(Some(HWND(raw as *mut _)), WM_END, WPARAM(0), LPARAM(0)) };
        }
    }
}

pub fn start(cb: Arc<dyn Fn(TrayCommand) + Send + Sync>) {
    #[cfg(windows)] win_tray::start(cb);
    #[cfg(not(windows))] let _ = cb;
}
pub fn set_status(s: TrayStatus) {
    #[cfg(windows)] win_tray::set_status(s);
    #[cfg(not(windows))] let _ = s;
}
pub fn hide_main_window() -> bool {
    #[cfg(windows)] { win_tray::hide_main_window() }
    #[cfg(not(windows))] { false }
}
pub fn shutdown() {
    #[cfg(windows)] win_tray::shutdown();
}
