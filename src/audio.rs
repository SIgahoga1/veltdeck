use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AudioState {
    pub mic_muted: bool,
    pub speaker_muted: bool,
    pub speaker_volume: u8,
}

#[cfg(windows)]
mod win_impl {
    use super::AudioState;
    use anyhow::{Result, anyhow};
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{
        EDataFlow, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eConsole, eRender,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
        RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };
    use windows::core::{GUID, PCWSTR};

    struct ComGuard(bool);
    impl ComGuard {
        fn init() -> Self {
            unsafe {
                let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
                Self(hr.is_ok())
            }
        }
    }
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    fn endpoint_volume(flow: EDataFlow) -> Result<IAudioEndpointVolume> {
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| anyhow!("IMMDeviceEnumerator error: {e}"))?;
            let device = enumerator
                .GetDefaultAudioEndpoint(flow, eConsole)
                .map_err(|e| anyhow!("аудиоустройство не найдено: {e}"))?;
            let volume: IAudioEndpointVolume = device
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| anyhow!("IAudioEndpointVolume error: {e}"))?;
            Ok(volume)
        }
    }

    pub fn get_audio_state() -> AudioState {
        let _com = ComGuard::init();
        let mic_muted = endpoint_volume(eCapture)
            .and_then(|v| unsafe { v.GetMute().map(|b| b.as_bool()).map_err(|e| anyhow!("{e}")) })
            .unwrap_or(false);

        let (speaker_muted, speaker_volume) = match endpoint_volume(eRender) {
            Ok(v) => {
                let muted = unsafe { v.GetMute().map(|b| b.as_bool()).unwrap_or(false) };
                let vol = unsafe {
                    v.GetMasterVolumeLevelScalar()
                        .map(|s| (s.clamp(0.0, 1.0) * 100.0).round() as u8)
                        .unwrap_or(50)
                };
                (muted, vol)
            }
            Err(_) => (false, 50),
        };

        AudioState {
            mic_muted,
            speaker_muted,
            speaker_volume,
        }
    }

    pub fn toggle_mic_mute() -> Result<bool> {
        let _com = ComGuard::init();
        let vol = endpoint_volume(eCapture)?;
        unsafe {
            let current = vol.GetMute().map_err(|e| anyhow!("{e}"))?.as_bool();
            let next = !current;
            vol.SetMute(next, &GUID::zeroed())
                .map_err(|e| anyhow!("не удалось переключить микрофон: {e}"))?;
            Ok(next)
        }
    }

    pub fn toggle_speaker_mute() -> Result<bool> {
        let _com = ComGuard::init();
        let vol = endpoint_volume(eRender)?;
        unsafe {
            let current = vol.GetMute().map_err(|e| anyhow!("{e}"))?.as_bool();
            let next = !current;
            vol.SetMute(next, &GUID::zeroed())
                .map_err(|e| anyhow!("не удалось переключить звук: {e}"))?;
            Ok(next)
        }
    }

    fn wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const APP_VAL: &str = "VeltDeck";

    pub fn is_autostart_enabled() -> bool {
        let subkey = wide_null(RUN_KEY);
        let value = wide_null(APP_VAL);
        unsafe {
            let mut hkey = Default::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                KEY_READ,
                &mut hkey,
            )
            .is_err()
            {
                return false;
            }
            let mut size = 0u32;
            let exists = RegQueryValueExW(
                hkey,
                PCWSTR(value.as_ptr()),
                None,
                None,
                None,
                Some(&mut size),
            )
            .is_ok();
            let _ = RegCloseKey(hkey);
            exists
        }
    }

    pub fn set_autostart(enabled: bool, start_minimized: bool) -> Result<()> {
        let subkey = wide_null(RUN_KEY);
        let value = wide_null(APP_VAL);
        unsafe {
            let mut hkey = Default::default();
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                KEY_SET_VALUE,
                &mut hkey,
            )
            .ok()
            .map_err(|e| anyhow!("ошибка открытия реестра автозапуска: {e}"))?;

            let res = if enabled {
                let exe = std::env::current_exe()
                    .map_err(|e| anyhow!("не удалось определить путь к exe: {e}"))?;
                let quoted = if start_minimized {
                    format!("\"{}\" --minimized", exe.display())
                } else {
                    format!("\"{}\"", exe.display())
                };
                let wide = wide_null(&quoted);
                let bytes: &[u8] =
                    std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                RegSetValueExW(hkey, PCWSTR(value.as_ptr()), Some(0), REG_SZ, Some(bytes))
                    .ok()
                    .map_err(|e| anyhow!("ошибка записи автозапуска: {e}"))
            } else {
                let _ = RegDeleteValueW(hkey, PCWSTR(value.as_ptr()));
                Ok(())
            };

            let _ = RegCloseKey(hkey);
            res
        }
    }
}

pub fn get_audio_state() -> AudioState {
    #[cfg(windows)]
    {
        win_impl::get_audio_state()
    }
    #[cfg(not(windows))]
    {
        AudioState::default()
    }
}

pub fn toggle_mic_mute() -> Result<bool> {
    #[cfg(windows)]
    {
        win_impl::toggle_mic_mute()
    }
    #[cfg(not(windows))]
    {
        Err(anyhow!("доступно только на Windows"))
    }
}

pub fn toggle_speaker_mute() -> Result<bool> {
    #[cfg(windows)]
    {
        win_impl::toggle_speaker_mute()
    }
    #[cfg(not(windows))]
    {
        Err(anyhow!("доступно только на Windows"))
    }
}

pub fn is_autostart_enabled() -> bool {
    #[cfg(windows)]
    {
        win_impl::is_autostart_enabled()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn set_autostart(enabled: bool, start_minimized: bool) -> Result<()> {
    #[cfg(windows)]
    {
        win_impl::set_autostart(enabled, start_minimized)
    }
    #[cfg(not(windows))]
    {
        let _ = (enabled, start_minimized);
        Err(anyhow!("доступно только на Windows"))
    }
}
