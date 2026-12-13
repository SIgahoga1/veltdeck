use crate::config::{AudioScene, AudioTarget, VolumeOp};
use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AudioSessionInfo { pub process_name: String, pub display_name: String, pub pid: u32, pub volume: u8, pub muted: bool, pub peak: u8 }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AudioOutputDevice { pub id: String, pub name: String, pub is_default: bool }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MixerSnapshot {
    pub master_volume: u8, pub master_muted: bool, pub mic_volume: u8, pub mic_muted: bool,
    pub mic_peak: u8, pub sessions: Vec<AudioSessionInfo>,
    pub output_devices: Vec<AudioOutputDevice>, pub active_output_name: String,
}

pub fn compute_chatmix_scales(balance: i8) -> (f32, f32) {
    let b = balance.clamp(-100, 100) as f32;
    if b < 0.0 {
        (1.0, (1.0 + b / 100.0).clamp(0.05, 1.0))
    } else if b > 0.0 {
        ((1.0 - b / 100.0).clamp(0.05, 1.0), 1.0)
    } else {
        (1.0, 1.0)
    }
}

#[cfg(windows)]
mod win_audio {
    use super::{AudioOutputDevice, AudioSessionInfo, MixerSnapshot, compute_chatmix_scales};
    use crate::config::{AppAudioLevel, AudioTarget, VolumeOp};
    use crate::util::{
        ComGuard, clean_exe_stem, lock_or_recover, matches_process_name, process_name_for_pid,
        wide_null,
    };
    use anyhow::{Result, anyhow};
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
    use windows::Win32::Media::Audio::{
        DEVICE_STATE_ACTIVE, EDataFlow, ERole, IAudioSessionControl2, IAudioSessionManager2,
        IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eCapture, eCommunications,
        eConsole, eMultimedia, eRender,
    };
    use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
        RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    use windows::core::{GUID, HRESULT, Interface, PCWSTR};

    /// Cached PID -> exe name map (avoids repeated OpenProcess + QueryFullProcessImageNameW per tick).
    static PID_CACHE: OnceLock<Mutex<HashMap<u32, String>>> = OnceLock::new();

    fn cached_pid_name(pid: u32) -> Option<String> {
        let map = PID_CACHE.get_or_init(|| Mutex::new(HashMap::with_capacity(64)));
        {
            let guard = lock_or_recover(map);
            if let Some(name) = guard.get(&pid) {
                return Some(name.clone());
            }
        }
        let resolved = process_name_for_pid(pid)?;
        let mut guard = lock_or_recover(map);
        if guard.len() > 256 {
            guard.clear();
        }
        guard.insert(pid, resolved.clone());
        Some(resolved)
    }

    fn friendly_label(exe: &str) -> String {
        let stem = clean_exe_stem(exe);
        let l = stem.to_ascii_lowercase();
        for (k, v) in [("yamusic", "Яндекс Музыка"), ("gravecord", "Gravecord"), ("vesktop", "Vesktop"), ("discord", "Discord"), ("chrome", "Chrome"), ("msedge", "Edge"), ("firefox", "Firefox"), ("obs64", "OBS Studio")] {
            if l.contains(k) { return v.into(); }
        }
        stem.into()
    }

    fn enumerator() -> Result<IMMDeviceEnumerator> {
        unsafe {
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| anyhow!("IMMDeviceEnumerator error: {e}"))
        }
    }

    fn endpoint_vol(en: &IMMDeviceEnumerator, flow: EDataFlow) -> Result<IAudioEndpointVolume> {
        unsafe {
            let dev = en.GetDefaultAudioEndpoint(flow, eConsole)?;
            Ok(dev.Activate(CLSCTX_ALL, None)?)
        }
    }

    fn list_outputs(en: &IMMDeviceEnumerator) -> (Vec<AudioOutputDevice>, String) {
        let mut out = Vec::new();
        let mut active = String::new();
        unsafe {
            let default_id = en
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()
                .and_then(|d| d.GetId().ok())
                .map(|pw| {
                    let s = pw.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(pw.0 as *const _));
                    s
                })
                .unwrap_or_default();

            let Ok(col) = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
                return (out, active);
            };
            for i in 0..col.GetCount().unwrap_or(0) {
                let Ok(dev) = col.Item(i) else { continue };
                let Ok(pw) = dev.GetId() else { continue };
                let id = pw.to_string().unwrap_or_default();
                CoTaskMemFree(Some(pw.0 as *const _));
                let mut name = format!("Устройство {}", i + 1);
                if let Ok(store) = dev.OpenPropertyStore(STGM_READ)
                    && let Ok(mut pv) = store.GetValue(&PKEY_Device_FriendlyName)
                {
                    let s = pv.to_string();
                    if !s.is_empty() {
                        name = s;
                    }
                    let _ = PropVariantClear(&mut pv);
                }
                let is_default = id == default_id;
                if is_default {
                    active = name.clone();
                }
                out.push(AudioOutputDevice { id, name, is_default });
            }
        }
        (out, active)
    }

    /// Single-pass COM snapshot: fetches master, mic, mic VU peak, active app sessions, and optionally output devices.
    pub fn snapshot(include_sessions: bool, include_devices: bool) -> MixerSnapshot {
        let _com = ComGuard::init();
        let mut snap = MixerSnapshot::default();
        let Ok(en) = enumerator() else { return snap };

        unsafe {
            if let Ok(render_dev) = en.GetDefaultAudioEndpoint(eRender, eConsole) {
                if let Ok(vol) = render_dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    snap.master_muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    snap.master_volume = vol
                        .GetMasterVolumeLevelScalar()
                        .map(|s| (s.clamp(0.0, 1.0) * 100.0).round() as u8)
                        .unwrap_or(50);
                }
                if include_sessions
                    && let Ok(mgr) = render_dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
                    && let Ok(se) = mgr.GetSessionEnumerator()
                {
                    let mut grouped: HashMap<String, AudioSessionInfo> = HashMap::new();
                    for i in 0..se.GetCount().unwrap_or(0) {
                        let Ok(ctrl) = se.GetSession(i) else { continue };
                        let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else { continue };
                        if ctrl2.IsSystemSoundsSession().is_ok() {
                            continue;
                        }
                        let pid = ctrl2.GetProcessId().unwrap_or(0);
                        let Some(exe) = cached_pid_name(pid) else { continue };
                        let Ok(simple) = ctrl.cast::<ISimpleAudioVolume>() else { continue };
                        let volume = simple
                            .GetMasterVolume()
                            .map(|v| (v.clamp(0.0, 1.0) * 100.0).round() as u8)
                            .unwrap_or(100);
                        let muted = simple.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                        let peak = ctrl
                            .cast::<IAudioMeterInformation>()
                            .ok()
                            .and_then(|m| m.GetPeakValue().ok())
                            .map(|p| (p.clamp(0.0, 1.0) * 100.0).round() as u8)
                            .unwrap_or(0);
                        let key = clean_exe_stem(&exe).to_ascii_lowercase();
                        grouped
                            .entry(key)
                            .and_modify(|e| {
                                e.peak = e.peak.max(peak);
                                e.volume = volume;
                                e.muted = e.muted && muted;
                            })
                            .or_insert_with(|| AudioSessionInfo {
                                display_name: friendly_label(&exe),
                                process_name: exe,
                                pid,
                                volume,
                                muted,
                                peak,
                            });
                    }
                    let mut list: Vec<_> = grouped.into_values().collect();
                    list.sort_by_key(|a| a.display_name.to_ascii_lowercase());
                    snap.sessions = list;
                }
            }

            if let Ok(cap_dev) = en.GetDefaultAudioEndpoint(eCapture, eConsole) {
                if let Ok(vol) = cap_dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    snap.mic_muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    snap.mic_volume = vol
                        .GetMasterVolumeLevelScalar()
                        .map(|s| (s.clamp(0.0, 1.0) * 100.0).round() as u8)
                        .unwrap_or(100);
                }
                if !snap.mic_muted
                    && let Ok(meter) = cap_dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)
                {
                    snap.mic_peak = meter
                        .GetPeakValue()
                        .map(|p| (p.clamp(0.0, 1.0) * 100.0).round() as u8)
                        .unwrap_or(0);
                }
            }

            if include_devices {
                let (devs, active) = list_outputs(&en);
                snap.output_devices = devs;
                snap.active_output_name = active;
            }
        }
        snap
    }

    pub fn apply_volume_op(target: &AudioTarget, op: VolumeOp) -> Result<String> {
        let _com = ComGuard::init();
        let en = enumerator()?;
        match target {
            AudioTarget::Master => apply_endpoint_op(&en, eRender, "Звук ПК", op),
            AudioTarget::Mic => apply_endpoint_op(&en, eCapture, "Микрофон", op),
            AudioTarget::ActiveWindow => {
                let proc = unsafe {
                    let hwnd = GetForegroundWindow();
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(hwnd, Some(&mut pid));
                    cached_pid_name(pid)
                }
                .ok_or_else(|| anyhow!("не удалось определить активное окно"))?;
                apply_process_op(&en, &proc, op, None)
            }
            AudioTarget::Process { name } => apply_process_op(&en, name, op, None),
        }
    }

    fn apply_endpoint_op(
        en: &IMMDeviceEnumerator,
        flow: EDataFlow,
        label: &str,
        op: VolumeOp,
    ) -> Result<String> {
        let vol = endpoint_vol(en, flow)?;
        unsafe {
            match op {
                VolumeOp::Delta { delta } => {
                    let cur = vol.GetMasterVolumeLevelScalar().unwrap_or(0.5);
                    let next = (cur + delta as f32 / 100.0).clamp(0.0, 1.0);
                    vol.SetMasterVolumeLevelScalar(next, &GUID::zeroed())?;
                    Ok(format!("{label}: {}%", (next * 100.0).round() as u8))
                }
                VolumeOp::Set { level } => {
                    vol.SetMasterVolumeLevelScalar((level.min(100) as f32) / 100.0, &GUID::zeroed())?;
                    Ok(format!("{label}: {}%", level.min(100)))
                }
                VolumeOp::ToggleMute => {
                    let next = !vol.GetMute()?.as_bool();
                    vol.SetMute(next, &GUID::zeroed())?;
                    Ok(format!("{label}: {}", if next { "выкл" } else { "вкл" }))
                }
            }
        }
    }

    fn apply_process_op(
        en: &IMMDeviceEnumerator,
        query: &str,
        op: VolumeOp,
        explicit_mute: Option<bool>,
    ) -> Result<String> {
        unsafe {
            let render = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let mgr: IAudioSessionManager2 = render.Activate(CLSCTX_ALL, None)?;
            let se = mgr.GetSessionEnumerator()?;
            let mut hits = 0usize;
            let mut last_lbl = friendly_label(query);
            let mut last_val = String::new();

            for i in 0..se.GetCount()? {
                let Ok(ctrl) = se.GetSession(i) else { continue };
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else { continue };
                let Some(exe) = cached_pid_name(ctrl2.GetProcessId().unwrap_or(0)) else { continue };
                if !matches_process_name(&exe, query) {
                    continue;
                }
                let Ok(simple) = ctrl.cast::<ISimpleAudioVolume>() else { continue };
                last_lbl = friendly_label(&exe);

                if let Some(m) = explicit_mute {
                    let _ = simple.SetMute(m, &GUID::zeroed());
                    last_val = if m { "Mute".into() } else { "Вкл".into() };
                } else {
                    match op {
                        VolumeOp::Delta { delta } => {
                            let cur = simple.GetMasterVolume().unwrap_or(0.5);
                            let next = (cur + delta as f32 / 100.0).clamp(0.0, 1.0);
                            let _ = simple.SetMasterVolume(next, &GUID::zeroed());
                            if next > 0.0 {
                                let _ = simple.SetMute(false, &GUID::zeroed());
                            }
                            last_val = format!("{}%", (next * 100.0).round() as u8);
                        }
                        VolumeOp::Set { level } => {
                            let _ = simple.SetMasterVolume((level.min(100) as f32) / 100.0, &GUID::zeroed());
                            last_val = format!("{}%", level.min(100));
                        }
                        VolumeOp::ToggleMute => {
                            let next = !simple.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                            let _ = simple.SetMute(next, &GUID::zeroed());
                            last_val = if next { "Mute".into() } else { "Unmute".into() };
                        }
                    }
                }
                hits += 1;
            }
            if hits == 0 {
                return Err(anyhow!("аудио-сессия '{query}' не активна"));
            }
            Ok(format!("{last_lbl}: {last_val}"))
        }
    }

    pub fn set_process_muted(query: &str, muted: bool) -> Result<String> {
        let _com = ComGuard::init();
        let en = enumerator()?;
        apply_process_op(&en, query, VolumeOp::ToggleMute, Some(muted))
    }

    pub fn apply_levels(levels: &[AppAudioLevel]) -> Result<usize> {
        let _com = ComGuard::init();
        let en = enumerator()?;
        let mut applied = 0usize;
        for item in levels {
            if apply_process_op(&en, &item.process, VolumeOp::Set { level: item.level.min(100) }, None).is_ok() {
                applied += 1;
            }
            if let Some(m) = item.muted {
                let _ = apply_process_op(&en, &item.process, VolumeOp::ToggleMute, Some(m));
            }
        }
        Ok(applied)
    }

    pub fn apply_chatmix(chat_process: &str, balance: i8) -> Result<String> {
        let _com = ComGuard::init();
        let en = enumerator()?;
        let (chat_scale, other_scale) = compute_chatmix_scales(balance);
        unsafe {
            let render = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let mgr: IAudioSessionManager2 = render.Activate(CLSCTX_ALL, None)?;
            let se = mgr.GetSessionEnumerator()?;
            for i in 0..se.GetCount()? {
                let Ok(ctrl) = se.GetSession(i) else { continue };
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else { continue };
                if ctrl2.IsSystemSoundsSession().is_ok() {
                    continue;
                }
                let Some(exe) = cached_pid_name(ctrl2.GetProcessId().unwrap_or(0)) else { continue };
                let Ok(simple) = ctrl.cast::<ISimpleAudioVolume>() else { continue };
                let is_chat = matches_process_name(&exe, chat_process)
                    || matches_process_name(&exe, "gravecord")
                    || matches_process_name(&exe, "discord")
                    || matches_process_name(&exe, "vesktop");
                let _ = simple.SetMasterVolume(if is_chat { chat_scale } else { other_scale }, &GUID::zeroed());
            }
        }
        Ok(format!(
            "ChatMix {balance}: Чат {}% · Игра {}%",
            (chat_scale * 100.0).round() as u8,
            (other_scale * 100.0).round() as u8
        ))
    }

    // Undocumented standard Windows COM IPolicyConfig for 1-tap default output switching.
    const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

    #[repr(C)]
    struct PolicyConfigVtbl {
        _qi: usize,
        _addref: usize,
        release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32,
        _methods: [usize; 10],
        set_default_endpoint: unsafe extern "system" fn(*mut core::ffi::c_void, PCWSTR, ERole) -> HRESULT,
    }
    #[repr(C)]
    struct RawPolicyConfig {
        vtbl: *const PolicyConfigVtbl,
    }

    pub fn switch_output_device(target: Option<&str>) -> Result<String> {
        let _com = ComGuard::init();
        let en = enumerator()?;
        let (devices, _) = list_outputs(&en);
        if devices.is_empty() {
            return Err(anyhow!("активные устройства вывода не найдены"));
        }
        let next = if let Some(q) = target.map(str::trim).filter(|s| !s.is_empty()) {
            let ql = q.to_ascii_lowercase();
            devices
                .iter()
                .find(|d| d.id == q || d.name.to_ascii_lowercase().contains(&ql))
                .ok_or_else(|| anyhow!("устройство вывода '{q}' не найдено"))?
        } else {
            let idx = devices.iter().position(|d| d.is_default).unwrap_or(0);
            &devices[(idx + 1) % devices.len()]
        };

        let wide = wide_null(&next.id);
        unsafe {
            let unk: windows::core::IUnknown = CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL)
                .map_err(|e| anyhow!("IPolicyConfig недоступен: {e}"))?;
            let mut ptr = std::ptr::null_mut();
            if unk.query(&IID_POLICY_CONFIG, &mut ptr).is_err() || ptr.is_null() {
                return Err(anyhow!("IPolicyConfig не поддерживается"));
            }
            let vtbl = &*(*(ptr as *mut RawPolicyConfig)).vtbl;
            let r = (vtbl.set_default_endpoint)(ptr, PCWSTR(wide.as_ptr()), eConsole);
            let _ = (vtbl.set_default_endpoint)(ptr, PCWSTR(wide.as_ptr()), eMultimedia);
            let _ = (vtbl.set_default_endpoint)(ptr, PCWSTR(wide.as_ptr()), eCommunications);
            (vtbl.release)(ptr);
            if r.is_err() {
                return Err(anyhow!("ошибка смены устройства вывода: {r:?}"));
            }
        }
        Ok(format!("Вывод звука → {}", next.name))
    }

    const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const APP_VAL: &str = "VeltDeck";

    pub fn is_autostart_enabled() -> bool {
        let (sub, val) = (wide_null(RUN_KEY), wide_null(APP_VAL));
        unsafe {
            let mut hkey = Default::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), Some(0), KEY_READ, &mut hkey).is_err() {
                return false;
            }
            let mut sz = 0u32;
            let ok = RegQueryValueExW(hkey, PCWSTR(val.as_ptr()), None, None, None, Some(&mut sz)).is_ok();
            let _ = RegCloseKey(hkey);
            ok
        }
    }

    pub fn set_autostart(enabled: bool, start_minimized: bool) -> Result<()> {
        let (sub, val) = (wide_null(RUN_KEY), wide_null(APP_VAL));
        unsafe {
            let mut hkey = Default::default();
            RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), Some(0), KEY_SET_VALUE, &mut hkey)
                .ok()
                .map_err(|e| anyhow!("ошибка открытия реестра автозапуска: {e}"))?;
            let res = if enabled {
                let exe = std::env::current_exe()?;
                let cmd = if start_minimized {
                    format!("\"{}\" --minimized", exe.display())
                } else {
                    format!("\"{}\"", exe.display())
                };
                let wide = wide_null(&cmd);
                let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                RegSetValueExW(hkey, PCWSTR(val.as_ptr()), Some(0), REG_SZ, Some(bytes))
                    .ok()
                    .map_err(|e| anyhow!("ошибка записи автозапуска: {e}"))
            } else {
                let _ = RegDeleteValueW(hkey, PCWSTR(val.as_ptr()));
                Ok(())
            };
            let _ = RegCloseKey(hkey);
            res
        }
    }
}

pub fn snapshot(include_sessions: bool, include_devices: bool) -> MixerSnapshot {
    #[cfg(windows)] { win_audio::snapshot(include_sessions, include_devices) }
    #[cfg(not(windows))] { let _ = (include_sessions, include_devices); MixerSnapshot::default() }
}
pub fn apply_volume_op(target: &AudioTarget, op: VolumeOp) -> Result<String> {
    #[cfg(windows)] { win_audio::apply_volume_op(target, op) }
    #[cfg(not(windows))] { let _ = (target, op); Ok(String::new()) }
}
pub fn toggle_mic_mute() -> Result<bool> {
    let msg = apply_volume_op(&AudioTarget::Mic, VolumeOp::ToggleMute)?;
    Ok(msg.contains("выкл"))
}
pub fn toggle_speaker_mute() -> Result<bool> {
    let msg = apply_volume_op(&AudioTarget::Master, VolumeOp::ToggleMute)?;
    Ok(msg.contains("выкл"))
}
pub fn set_process_muted(query: &str, muted: bool) -> Result<String> {
    #[cfg(windows)] { win_audio::set_process_muted(query, muted) }
    #[cfg(not(windows))] { let _ = (query, muted); Ok(String::new()) }
}
pub fn apply_audio_scene(scene: &AudioScene) -> Result<String> {
    #[cfg(windows)]
    {
        let n = win_audio::apply_levels(&scene.levels)?;
        Ok(format!("Аудио-сцена «{}» применена ({n} активн.)", scene.name))
    }
    #[cfg(not(windows))] { let _ = scene; Ok(String::new()) }
}
pub fn apply_chatmix(chat_process: &str, balance: i8) -> Result<String> {
    #[cfg(windows)] { win_audio::apply_chatmix(chat_process, balance) }
    #[cfg(not(windows))] { let _ = (chat_process, balance); Ok(String::new()) }
}
pub fn switch_output_device(target: Option<&str>) -> Result<String> {
    #[cfg(windows)] { win_audio::switch_output_device(target) }
    #[cfg(not(windows))] { let _ = target; Ok(String::new()) }
}
pub fn is_autostart_enabled() -> bool {
    #[cfg(windows)] { win_audio::is_autostart_enabled() }
    #[cfg(not(windows))] { false }
}
pub fn set_autostart(enabled: bool, start_minimized: bool) -> Result<()> {
    #[cfg(windows)] { win_audio::set_autostart(enabled, start_minimized) }
    #[cfg(not(windows))] { let _ = (enabled, start_minimized); Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chatmix_scales_balance_accurately() {
        assert_eq!(compute_chatmix_scales(0), (1.0, 1.0));
        let (c, g) = compute_chatmix_scales(-60);
        assert!((c - 1.0).abs() < 1e-3 && (g - 0.4).abs() < 1e-2);
        let (c2, g2) = compute_chatmix_scales(50);
        assert!((c2 - 0.5).abs() < 1e-2 && (g2 - 1.0).abs() < 1e-3);
    }
}
