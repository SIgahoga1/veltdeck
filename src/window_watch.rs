use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ForegroundInfo {
    pub pid: u32,
    pub process_name: String,
    pub exe_stem: String,
    pub window_title: String,
    pub is_fullscreen: bool,
    pub is_likely_game: bool,
}

const KNOWN_GAME_HINTS: &[&str] = &[
    "cs2",
    "dota2",
    "valorant",
    "fortnite",
    "gta5",
    "gtav",
    "cyberpunk2077",
    "eldenring",
    "witcher3",
    "minecraft",
    "javaw",
    "apex",
    "r5apex",
    "pubg",
    "tslgame",
    "overwatch",
    "League of Legends",
    "baldurs",
    "bg3",
    "helldivers2",
    "rustclient",
    "escapefromtarkov",
    "warthunder",
    "aces",
    "worldoftanks",
    "genshin",
    "starrail",
    "zenless",
    "roblox",
    "deadlock",
    "project8",
    "stalker2",
    "rdr2",
    "poe",
    "pathofexile",
];

const NON_GAME_FULLSCREEN: &[&str] = &[
    "explorer",
    "chrome",
    "msedge",
    "firefox",
    "opera",
    "brave",
    "zen",
    "yandex",
    "vlc",
    "mpv",
    "veltdeck",
    "code",
    "cursor",
    "obsidian",
    "wt",
    "windowsterminal",
    "discord",
    "gravecord",
    "telegram",
    "ayugram",
    "yamusic-rs",
    "obs64",
];

pub fn classify_is_game(exe_stem: &str, is_fullscreen: bool) -> bool {
    let lower = exe_stem.to_ascii_lowercase();
    if lower.is_empty() || NON_GAME_FULLSCREEN.iter().any(|n| lower == *n) {
        return false;
    }
    if KNOWN_GAME_HINTS
        .iter()
        .any(|g| lower.contains(&g.to_ascii_lowercase()))
    {
        return true;
    }
    is_fullscreen && !lower.contains("host") && !lower.contains("shell")
}

#[cfg(windows)]
mod win_watch {
    use super::{ForegroundInfo, classify_is_game};
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SW_SHOW,
        SetForegroundWindow, ShowWindow,
    };
    use windows::core::{BOOL, PWSTR};

    fn exe_for_pid(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = vec![0u16; 512];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();
            let _ = CloseHandle(handle);
            if !ok || len == 0 {
                return None;
            }
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            Some(full.rsplit(['\\', '/']).next().unwrap_or(&full).to_string())
        }
    }

    pub fn active_foreground_info() -> Option<ForegroundInfo> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.0.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let process_name = exe_for_pid(pid)?;
            let exe_stem = process_name
                .strip_suffix(".exe")
                .or_else(|| process_name.strip_suffix(".EXE"))
                .unwrap_or(&process_name)
                .to_string();

            let len = GetWindowTextLengthW(hwnd);
            let window_title = if len > 0 {
                let mut buf = vec![0u16; (len + 1) as usize];
                GetWindowTextW(hwnd, &mut buf);
                String::from_utf16_lossy(&buf[..len as usize])
            } else {
                String::new()
            };

            let mut win_rect = RECT::default();
            let is_fullscreen = if GetWindowRect(hwnd, &mut win_rect).is_ok() {
                let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                    let m = mi.rcMonitor;
                    let w_w = win_rect.right - win_rect.left;
                    let w_h = win_rect.bottom - win_rect.top;
                    let m_w = m.right - m.left;
                    let m_h = m.bottom - m.top;
                    w_w >= m_w - 4 && w_h >= m_h - 4
                } else {
                    false
                }
            } else {
                false
            };

            let is_likely_game = classify_is_game(&exe_stem, is_fullscreen);
            Some(ForegroundInfo {
                pid,
                process_name,
                exe_stem,
                window_title,
                is_fullscreen,
                is_likely_game,
            })
        }
    }

    /// Bring an already-running app window to foreground if found (returns true if focused).
    pub fn focus_existing_window(path_or_stem: &str) -> bool {
        let target_stem = std::path::Path::new(path_or_stem.trim())
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(path_or_stem.trim())
            .to_ascii_lowercase();
        if target_stem.is_empty() || target_stem == "update" {
            return false;
        }

        struct State {
            needle: String,
            found: isize,
        }

        unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let st = unsafe { &mut *(lparam.0 as *mut State) };
            if !unsafe { IsWindowVisible(hwnd).as_bool() } {
                return BOOL(1);
            }
            let title_len = unsafe { GetWindowTextLengthW(hwnd) };
            if title_len == 0 {
                return BOOL(1);
            }
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            if let Some(exe) = exe_for_pid(pid) {
                let stem = exe
                    .strip_suffix(".exe")
                    .or_else(|| exe.strip_suffix(".EXE"))
                    .unwrap_or(&exe)
                    .to_ascii_lowercase();
                if stem == st.needle || stem.contains(&st.needle) {
                    st.found = hwnd.0 as isize;
                    return BOOL(0);
                }
            }
            BOOL(1)
        }

        let mut st = State {
            needle: target_stem,
            found: 0,
        };
        let _ = unsafe { EnumWindows(Some(cb), LPARAM(&mut st as *mut _ as isize)) };
        if st.found != 0 {
            let hwnd = HWND(st.found as *mut core::ffi::c_void);
            unsafe {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                } else {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                }
                let _ = SetForegroundWindow(hwnd);
            }
            true
        } else {
            false
        }
    }
}

pub fn active_foreground_info() -> Option<ForegroundInfo> {
    #[cfg(windows)]
    {
        win_watch::active_foreground_info()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn focus_existing_window(path_or_stem: &str) -> bool {
    #[cfg(windows)]
    {
        win_watch::focus_existing_window(path_or_stem)
    }
    #[cfg(not(windows))]
    {
        let _ = path_or_stem;
        false
    }
}
