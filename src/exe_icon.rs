use std::collections::HashMap;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

static ICON_CACHE: OnceLock<RwLock<HashMap<String, Vec<u8>>>> = OnceLock::new();

fn cache() -> &'static RwLock<HashMap<String, Vec<u8>>> {
    ICON_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

pub fn make_icon_key(exe_path: &str) -> String {
    let stem = Path::new(exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("app");
    stem.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

pub fn get_cached_icon(key: &str) -> Option<Vec<u8>> {
    cache().read().ok()?.get(key).cloned()
}

/// Extract and cache the native icon from an `.exe` file as a transparent PNG.
pub fn extract_and_cache_icon(exe_path: &str) -> Option<String> {
    let path = Path::new(exe_path.trim());
    if !path.exists() {
        return None;
    }
    let key = make_icon_key(exe_path);
    if key.is_empty() {
        return None;
    }
    if get_cached_icon(&key).is_some() {
        return Some(key);
    }

    #[cfg(windows)]
    {
        if let Some(png_bytes) = win_icon::extract_png_from_exe(path) {
            if let Ok(mut guard) = cache().write() {
                guard.insert(key.clone(), png_bytes);
            }
            return Some(key);
        }
    }
    None
}

#[cfg(windows)]
mod win_icon {
    use std::path::Path;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GetDIBits, GetObjectW, HGDIOBJ,
    };
    use windows::Win32::UI::Shell::ExtractIconExW;
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
    use windows::core::PCWSTR;

    pub fn extract_png_from_exe(path: &Path) -> Option<Vec<u8>> {
        let wide: Vec<u16> = path
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let mut large = HICON::default();
            let count = ExtractIconExW(PCWSTR(wide.as_ptr()), 0, Some(&mut large), None, 1);
            if count == 0 || large.0.is_null() {
                return None;
            }

            let mut info = ICONINFO::default();
            let ok = GetIconInfo(large, &mut info).is_ok();
            let _ = DestroyIcon(large);
            if !ok || info.hbmColor.0.is_null() {
                if !info.hbmMask.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
                }
                return None;
            }

            let mut bmp = BITMAP::default();
            let got = GetObjectW(
                HGDIOBJ(info.hbmColor.0),
                std::mem::size_of::<BITMAP>() as i32,
                Some(&mut bmp as *mut _ as *mut core::ffi::c_void),
            );
            if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
                let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
                let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
                return None;
            }

            let w = bmp.bmWidth as u32;
            let h = bmp.bmHeight as u32;
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            };

            let mut bgra = vec![0u8; (w * h * 4) as usize];
            let hdc = CreateCompatibleDC(None);
            let lines = GetDIBits(
                hdc,
                info.hbmColor,
                0,
                h,
                Some(bgra.as_mut_ptr() as *mut core::ffi::c_void),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            let _ = DeleteDC(hdc);
            let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
            let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));

            if lines == 0 {
                return None;
            }

            // Convert BGRA -> RGBA and fix legacy 0-alpha icons
            let any_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
            let mut rgba = Vec::with_capacity(bgra.len());
            for px in bgra.chunks_exact(4) {
                let a = if any_alpha {
                    px[3]
                } else if px[0] == 0 && px[1] == 0 && px[2] == 0 {
                    0
                } else {
                    255
                };
                rgba.extend_from_slice(&[px[2], px[1], px[0], a]);
            }

            let mut out = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut out, w, h);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                let mut writer = encoder.write_header().ok()?;
                writer.write_image_data(&rgba).ok()?;
            }
            Some(out)
        }
    }
}
