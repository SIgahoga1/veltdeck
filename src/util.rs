use anyhow::{Context, Result};
use std::path::Path;
use std::process::Command;
use std::sync::{Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Poison-safe lock helpers — eliminate all runtime `.unwrap()` panics on locks.
pub fn lock_or_recover<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn read_or_recover<T>(l: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    l.read().unwrap_or_else(|e| e.into_inner())
}

pub fn write_or_recover<T>(l: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    l.write().unwrap_or_else(|e| e.into_inner())
}

/// Crash-safe atomic file write (write `.tmp` in same directory, then rename).
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|s| s.to_str()).unwrap_or("dat")
    ));
    std::fs::write(&tmp, data).with_context(|| format!("failed to write {}", tmp.display()))?;
    if std::fs::rename(&tmp, path).is_err() {
        // Windows rename can fail if destination is momentarily locked; fall back to copy + cleanup.
        std::fs::write(path, data)
            .with_context(|| format!("failed to persist {}", path.display()))?;
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(())
}

/// Spawn a hidden child process command on Windows (no flashing console window).
pub fn hidden_cmd(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// Expand `%VAR%` environment placeholders cleanly (used for exe icons and paths).
pub fn expand_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var = &after[..end];
            if !var.is_empty()
                && let Ok(val) = std::env::var(var)
            {
                out.push_str(&val);
            } else {
                out.push('%');
                out.push_str(var);
                out.push('%');
            }
            rest = &after[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

pub fn clean_exe_stem(name: &str) -> &str {
    let base = name.rsplit(['\\', '/']).next().unwrap_or(name).trim();
    base.strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".EXE"))
        .unwrap_or(base)
}

/// Strict normalized process match (avoids false positives on tiny strings like "wt").
pub fn matches_process_name(session_exe: &str, query: &str) -> bool {
    let s = clean_exe_stem(session_exe).to_ascii_lowercase();
    let q = clean_exe_stem(query).to_ascii_lowercase();
    if q.is_empty() || s.is_empty() {
        return false;
    }
    s == q || (q.len() >= 3 && s.contains(&q)) || (s.len() >= 3 && q.contains(&s))
}

#[cfg(windows)]
pub fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Single centralized RAII COM guard (only uninitializes when `CoInitializeEx` succeeded).
#[cfg(windows)]
pub struct ComGuard(bool);

#[cfg(windows)]
impl ComGuard {
    pub fn init() -> Self {
        unsafe {
            let hr = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            );
            Self(hr.is_ok())
        }
    }
}

#[cfg(windows)]
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

/// Resolve PID -> executable basename cleanly (used by audio mixer & window watcher).
#[cfg(windows)]
pub fn process_name_for_pid(pid: u32) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::core::PWSTR;

    if pid <= 4 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 320];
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_matcher_prevents_short_false_positives() {
        assert!(matches_process_name("yamusic-rs.exe", "yamusic-rs"));
        assert!(matches_process_name("Gravecord.exe", "gravecord"));
        assert!(matches_process_name("wt.exe", "wt"));
        assert!(!matches_process_name("software.exe", "wt"));
        assert!(!matches_process_name("chrome.exe", ""));
    }

    #[test]
    fn poison_safe_lock_recovers_after_thread_panic() {
        let m = std::sync::Arc::new(Mutex::new(42u32));
        let mc = m.clone();
        let _ = std::thread::spawn(move || {
            let mut g = mc.lock().unwrap();
            *g = 99;
            panic!("simulated panic while holding lock");
        }).join();
        assert_eq!(*lock_or_recover(&m), 99);
    }

    #[test]
    fn atomic_write_persists_cleanly() {
        let dir = std::env::temp_dir().join("veltdeck_atomic_test");
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("test.toml");
        write_atomic(&file, b"hello = 1\n").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "hello = 1\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
