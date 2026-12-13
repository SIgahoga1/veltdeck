use anyhow::{Result, anyhow};
use enigo::{Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};

pub fn move_mouse_rel(dx: i32, dy: i32) -> Result<()> {
    let mut enigo =
        Enigo::new(&Settings::default()).map_err(|e| anyhow!("Enigo init error: {e}"))?;
    enigo
        .move_mouse(dx.clamp(-400, 400), dy.clamp(-400, 400), Coordinate::Rel)
        .map_err(|e| anyhow!("mouse move error: {e}"))?;
    Ok(())
}

pub fn mouse_click(button: &str) -> Result<()> {
    let mut enigo =
        Enigo::new(&Settings::default()).map_err(|e| anyhow!("Enigo init error: {e}"))?;
    let btn = match button.to_ascii_lowercase().as_str() {
        "right" | "r" => Button::Right,
        "middle" | "m" => Button::Middle,
        _ => Button::Left,
    };
    enigo
        .button(btn, Direction::Click)
        .map_err(|e| anyhow!("mouse click error: {e}"))?;
    Ok(())
}

pub fn mouse_scroll(dx: i32, dy: i32) -> Result<()> {
    let mut enigo =
        Enigo::new(&Settings::default()).map_err(|e| anyhow!("Enigo init error: {e}"))?;
    if dy != 0 {
        let _ = enigo.scroll(dy.clamp(-20, 20), Axis::Vertical);
    }
    if dx != 0 {
        let _ = enigo.scroll(dx.clamp(-20, 20), Axis::Horizontal);
    }
    Ok(())
}

pub fn type_text(text: &str) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    let mut enigo =
        Enigo::new(&Settings::default()).map_err(|e| anyhow!("Enigo init error: {e}"))?;
    enigo
        .text(text)
        .map_err(|e| anyhow!("keyboard text error: {e}"))?;
    Ok(())
}

pub fn press_key_name(key_name: &str) -> Result<()> {
    let mut enigo =
        Enigo::new(&Settings::default()).map_err(|e| anyhow!("Enigo init error: {e}"))?;
    let key = match key_name.to_ascii_lowercase().as_str() {
        "enter" | "return" => Key::Return,
        "backspace" => Key::Backspace,
        "tab" => Key::Tab,
        "escape" | "esc" => Key::Escape,
        "space" => Key::Space,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "delete" | "del" => Key::Delete,
        _ => return Err(anyhow!("неизвестная клавиша: {key_name}")),
    };
    enigo
        .key(key, Direction::Click)
        .map_err(|e| anyhow!("key press error: {e}"))?;
    Ok(())
}

#[cfg(windows)]
pub fn get_clipboard_text() -> Option<String> {
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;

    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let result = (|| -> Option<String> {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let hmem = windows::Win32::Foundation::HGLOBAL(h.0);
            let ptr = GlobalLock(hmem) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while len < 65_536 && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let text = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(hmem);
            Some(text)
        })();
        let _ = CloseClipboard();
        result
    }
}

#[cfg(not(windows))]
pub fn get_clipboard_text() -> Option<String> {
    None
}

#[cfg(windows)]
pub fn set_clipboard_text(text: &str) -> Result<()> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GHND, GlobalAlloc, GlobalLock, GlobalUnlock};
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

#[cfg(not(windows))]
pub fn set_clipboard_text(_text: &str) -> Result<()> {
    Ok(())
}
