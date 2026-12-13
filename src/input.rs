use crate::config::MediaCommand;
use anyhow::Result;
use std::path::Path;

#[cfg(windows)]
mod win_input {
    use crate::config::MediaCommand;
    use anyhow::{Result, anyhow};
    use std::path::Path;
    use windows::Win32::Foundation::{HANDLE, HGLOBAL, POINT};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GHND, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
        KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_HWHEEL,
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
        MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL,
        MOUSEINPUT, SendInput, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END,
        VK_ESCAPE, VK_F1, VK_HOME, VK_LEFT, VK_LWIN, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE,
        VK_MEDIA_PREV_TRACK, VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE,
        VK_TAB, VK_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP, VkKeyScanW,
    };
    use windows::Win32::UI::Shell::DROPFILES;

    #[inline]
    fn send(inputs: &[INPUT]) -> Result<()> {
        if inputs.is_empty() {
            return Ok(());
        }
        let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent == 0 {
            return Err(anyhow!("SendInput failed"));
        }
        Ok(())
    }

    #[inline]
    fn kb_vk(vk: VIRTUAL_KEY, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    #[inline]
    fn mouse_ev(dx: i32, dy: i32, data: u32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: data,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    /// Zero-allocation ~2µs relative mouse move (replaces spawning Enigo per move!).
    pub fn move_mouse_rel(dx: i32, dy: i32) -> Result<()> {
        send(&[mouse_ev(dx.clamp(-400, 400), dy.clamp(-400, 400), 0, MOUSEEVENTF_MOVE)])
    }

    pub fn mouse_click(button: &str) -> Result<()> {
        let (down, up) = match button.to_ascii_lowercase().as_str() {
            "right" | "r" => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            "middle" | "m" => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
            _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        };
        send(&[mouse_ev(0, 0, 0, down), mouse_ev(0, 0, 0, up)])
    }

    pub fn mouse_scroll(dx: i32, dy: i32) -> Result<()> {
        let mut evs = Vec::with_capacity(2);
        if dy != 0 {
            evs.push(mouse_ev(0, 0, (dy.clamp(-20, 20) * 120) as u32, MOUSEEVENTF_WHEEL));
        }
        if dx != 0 {
            evs.push(mouse_ev(0, 0, (dx.clamp(-20, 20) * 120) as u32, MOUSEEVENTF_HWHEEL));
        }
        send(&evs)
    }

    /// Layout-independent Unicode typing (works seamlessly for Russian Cyrillic + Emoji + ASCII).
    pub fn type_text(text: &str) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        let mut evs = Vec::with_capacity(text.len() * 2);
        for unit in text.encode_utf16() {
            for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
                evs.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VIRTUAL_KEY(0),
                            wScan: unit,
                            dwFlags: flags,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                });
            }
        }
        send(&evs)
    }

    pub fn parse_vk(token: &str) -> Result<VIRTUAL_KEY> {
        let lower = token.trim().to_ascii_lowercase();
        let vk = match lower.as_str() {
            "ctrl" | "control" => VK_CONTROL,
            "alt" => VK_MENU,
            "shift" => VK_SHIFT,
            "win" | "meta" | "super" | "cmd" => VK_LWIN,
            "enter" | "return" => VK_RETURN,
            "esc" | "escape" => VK_ESCAPE,
            "space" => VK_SPACE,
            "tab" => VK_TAB,
            "backspace" | "bksp" => VK_BACK,
            "del" | "delete" => VK_DELETE,
            "home" => VK_HOME,
            "end" => VK_END,
            "pgup" | "pageup" => VK_PRIOR,
            "pgdn" | "pagedown" => VK_NEXT,
            "up" => VK_UP,
            "down" => VK_DOWN,
            "left" => VK_LEFT,
            "right" => VK_RIGHT,
            s if s.starts_with('f') && s.len() <= 3 => {
                let n: u16 = s[1..].parse().map_err(|_| anyhow!("неизвестная клавиша: '{token}'"))?;
                if (1..=24).contains(&n) {
                    VIRTUAL_KEY(VK_F1.0 + (n - 1))
                } else {
                    return Err(anyhow!("неизвестная клавиша: '{token}'"));
                }
            }
            _ => {
                let mut chars = lower.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) if c.is_ascii_alphanumeric() => {
                        VIRTUAL_KEY(c.to_ascii_uppercase() as u16)
                    }
                    (Some(c), None) => {
                        let scan = unsafe { VkKeyScanW(c as u16) };
                        if scan == -1 {
                            return Err(anyhow!("неизвестная клавиша: '{token}'"));
                        }
                        VIRTUAL_KEY((scan & 0xFF) as u16)
                    }
                    _ => return Err(anyhow!("неизвестная клавиша: '{token}'")),
                }
            }
        };
        Ok(vk)
    }

    pub fn parse_hotkey_vks(spec: &str) -> Result<Vec<VIRTUAL_KEY>> {
        let vks: Result<Vec<_>> = spec
            .split('+')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(parse_vk)
            .collect();
        let vks = vks?;
        if vks.is_empty() {
            return Err(anyhow!("пустая комбинация клавиш"));
        }
        Ok(vks)
    }

    pub fn trigger_hotkey(spec: &str) -> Result<()> {
        let vks = parse_hotkey_vks(spec)?;
        let mut evs = Vec::with_capacity(vks.len() * 2);
        for &k in &vks {
            evs.push(kb_vk(k, false));
        }
        for &k in vks.iter().rev() {
            evs.push(kb_vk(k, true));
        }
        send(&evs)
    }

    pub fn trigger_media(cmd: MediaCommand) -> Result<()> {
        let vk = match cmd {
            MediaCommand::PlayPause => VK_MEDIA_PLAY_PAUSE,
            MediaCommand::NextTrack => VK_MEDIA_NEXT_TRACK,
            MediaCommand::PrevTrack => VK_MEDIA_PREV_TRACK,
            MediaCommand::VolumeUp => VK_VOLUME_UP,
            MediaCommand::VolumeDown => VK_VOLUME_DOWN,
            MediaCommand::VolumeMute => VK_VOLUME_MUTE,
        };
        send(&[kb_vk(vk, false), kb_vk(vk, true)])
    }

    pub fn get_clipboard_text() -> Option<String> {
        const CF_UNICODETEXT: u32 = 13;
        unsafe {
            OpenClipboard(None).ok()?;
            let res = (|| {
                let h = GetClipboardData(CF_UNICODETEXT).ok()?;
                let hmem = HGLOBAL(h.0);
                let ptr = GlobalLock(hmem) as *const u16;
                if ptr.is_null() {
                    return None;
                }
                let mut len = 0usize;
                while len < 65_536 && *ptr.add(len) != 0 {
                    len += 1;
                }
                let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                let _ = GlobalUnlock(hmem);
                Some(text)
            })();
            let _ = CloseClipboard();
            res
        }
    }

    pub fn set_clipboard_text(text: &str) -> Result<()> {
        const CF_UNICODETEXT: u32 = 13;
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let hmem = GlobalAlloc(GHND, wide.len() * 2)?;
            let ptr = GlobalLock(hmem) as *mut u16;
            if ptr.is_null() {
                return Err(anyhow!("GlobalLock failed"));
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(hmem);
            OpenClipboard(None)?;
            let _ = EmptyClipboard();
            let res = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hmem.0)));
            let _ = CloseClipboard();
            res.map_err(|e| anyhow!("SetClipboardData failed: {e}"))?;
        }
        Ok(())
    }

    pub fn copy_file_to_clipboard(path: &Path) -> Result<()> {
        const CF_HDROP: u32 = 15;
        let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let s = abs.to_string_lossy();
        let clean = s.strip_prefix(r"\\?\").unwrap_or(&s);
        let mut wide: Vec<u16> = clean.encode_utf16().collect();
        wide.extend_from_slice(&[0, 0]);
        let hdr = std::mem::size_of::<DROPFILES>();
        unsafe {
            let hmem = GlobalAlloc(GHND, hdr + wide.len() * 2)?;
            let ptr = GlobalLock(hmem);
            if ptr.is_null() {
                return Err(anyhow!("GlobalLock failed"));
            }
            std::ptr::write(ptr as *mut DROPFILES, DROPFILES {
                pFiles: hdr as u32,
                pt: POINT { x: 0, y: 0 },
                fNC: false.into(),
                fWide: true.into(),
            });
            std::ptr::copy_nonoverlapping(wide.as_ptr(), (ptr as *mut u8).add(hdr) as *mut u16, wide.len());
            let _ = GlobalUnlock(hmem);
            OpenClipboard(None)?;
            let _ = EmptyClipboard();
            let res = SetClipboardData(CF_HDROP, Some(HANDLE(hmem.0)));
            let _ = CloseClipboard();
            res.map_err(|e| anyhow!("SetClipboardData(CF_HDROP) failed: {e}"))?;
        }
        Ok(())
    }
}

pub fn move_mouse_rel(dx: i32, dy: i32) -> Result<()> {
    #[cfg(windows)] { win_input::move_mouse_rel(dx, dy) }
    #[cfg(not(windows))] { let _ = (dx, dy); Ok(()) }
}
pub fn mouse_click(button: &str) -> Result<()> {
    #[cfg(windows)] { win_input::mouse_click(button) }
    #[cfg(not(windows))] { let _ = button; Ok(()) }
}
pub fn mouse_scroll(dx: i32, dy: i32) -> Result<()> {
    #[cfg(windows)] { win_input::mouse_scroll(dx, dy) }
    #[cfg(not(windows))] { let _ = (dx, dy); Ok(()) }
}
pub fn type_text(text: &str) -> Result<()> {
    #[cfg(windows)] { win_input::type_text(text) }
    #[cfg(not(windows))] { let _ = text; Ok(()) }
}
pub fn trigger_hotkey(spec: &str) -> Result<()> {
    #[cfg(windows)] { win_input::trigger_hotkey(spec) }
    #[cfg(not(windows))] { let _ = spec; Ok(()) }
}
pub fn trigger_media(cmd: MediaCommand) -> Result<()> {
    #[cfg(windows)] { win_input::trigger_media(cmd) }
    #[cfg(not(windows))] { let _ = cmd; Ok(()) }
}
pub fn press_key_name(key: &str) -> Result<()> {
    trigger_hotkey(key)
}
pub fn get_clipboard_text() -> Option<String> {
    #[cfg(windows)] { win_input::get_clipboard_text() }
    #[cfg(not(windows))] { None }
}
pub fn set_clipboard_text(text: &str) -> Result<()> {
    #[cfg(windows)] { win_input::set_clipboard_text(text) }
    #[cfg(not(windows))] { let _ = text; Ok(()) }
}
pub fn copy_file_to_clipboard(path: &Path) -> Result<()> {
    #[cfg(windows)] { win_input::copy_file_to_clipboard(path) }
    #[cfg(not(windows))] { let _ = path; Ok(()) }
}

#[cfg(all(test, windows))]
mod tests {
    use super::win_input::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_F10, VK_MENU, VK_SHIFT};

    #[test]
    fn hotkey_parser_maps_standard_combos() {
        assert_eq!(parse_hotkey_vks("Alt+F10").unwrap(), vec![VK_MENU, VK_F10]);
        assert_eq!(parse_hotkey_vks("Ctrl + Shift + M").unwrap(), vec![VK_CONTROL, VK_SHIFT, windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(b'M' as u16)]);
        assert!(parse_hotkey_vks("").is_err());
        assert!(parse_hotkey_vks("F99").is_err());
    }
}
