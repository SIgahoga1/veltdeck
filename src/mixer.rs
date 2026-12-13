use crate::config::{AudioScene, AudioTarget, VolumeOp};
use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AudioSessionInfo {
    pub process_name: String,
    pub display_name: String,
    pub pid: u32,
    pub volume: u8,
    pub muted: bool,
    pub peak: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MixerSnapshot {
    pub master_volume: u8,
    pub master_muted: bool,
    pub mic_volume: u8,
    pub mic_muted: bool,
    pub mic_peak: u8,
    pub sessions: Vec<AudioSessionInfo>,
    pub output_devices: Vec<AudioOutputDevice>,
    pub active_output_name: String,
}

pub fn compute_chatmix_scales(balance: i8) -> (f32, f32) {
    let b = balance.clamp(-100, 100) as f32;
    if b < 0.0 {
        // Favor chat: chat=1.0, others drop linearly
        let other = (1.0 + b / 100.0).clamp(0.05, 1.0);
        (1.0, other)
    } else if b > 0.0 {
        // Favor game/other: others=1.0, chat drops linearly
        let chat = (1.0 - b / 100.0).clamp(0.05, 1.0);
        (chat, 1.0)
    } else {
        (1.0, 1.0)
    }
}

#[cfg(windows)]
mod win_mixer {
    use super::{AudioOutputDevice, AudioSessionInfo, MixerSnapshot, compute_chatmix_scales};
    use crate::config::{AppAudioLevel, AudioTarget, VolumeOp};
    use anyhow::{Result, anyhow};
    use std::collections::HashMap;
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Foundation::{CloseHandle, HWND};
    use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
    use windows::Win32::Media::Audio::{
        DEVICE_STATE_ACTIVE, EDataFlow, ERole, IAudioSessionControl2, IAudioSessionManager2,
        IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eCapture, eCommunications,
        eConsole, eMultimedia, eRender,
    };
    use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize, STGM_READ,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    use windows::core::{GUID, HRESULT, Interface, PCWSTR, PWSTR};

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

    pub fn process_name_for_pid(pid: u32) -> Option<String> {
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
            let file = full.rsplit(['\\', '/']).next().unwrap_or(&full);
            Some(file.to_string())
        }
    }

    pub fn foreground_process_name() -> Option<String> {
        unsafe {
            let hwnd: HWND = GetForegroundWindow();
            if hwnd.0.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            process_name_for_pid(pid)
        }
    }

    fn clean_stem(exe: &str) -> String {
        exe.strip_suffix(".exe")
            .or_else(|| exe.strip_suffix(".EXE"))
            .unwrap_or(exe)
            .to_string()
    }

    fn friendly_app_label(exe: &str) -> String {
        let stem = clean_stem(exe);
        let lower = stem.to_ascii_lowercase();
        if lower.contains("yamusic") {
            return "Яндекс Музыка".into();
        }
        if lower.contains("gravecord") {
            return "Gravecord".into();
        }
        if lower.contains("vesktop") {
            return "Vesktop".into();
        }
        if lower.contains("discord") {
            return "Discord".into();
        }
        if lower.contains("telegram") || lower.contains("ayugram") {
            return stem;
        }
        if lower.contains("chrome") {
            return "Chrome".into();
        }
        if lower.contains("msedge") {
            return "Edge".into();
        }
        if lower.contains("firefox") {
            return "Firefox".into();
        }
        if lower.contains("opera") {
            return "Opera".into();
        }
        if lower.contains("obs64") {
            return "OBS Studio".into();
        }
        stem
    }

    fn matches_process(session_exe: &str, target: &str) -> bool {
        let s = clean_stem(session_exe).to_ascii_lowercase();
        let t = clean_stem(target.trim()).to_ascii_lowercase();
        if t.is_empty() {
            return false;
        }
        s == t || s.contains(&t) || t.contains(&s)
    }

    fn default_endpoint_volume(flow: EDataFlow) -> Result<IAudioEndpointVolume> {
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator.GetDefaultAudioEndpoint(flow, eConsole)?;
            let vol: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            Ok(vol)
        }
    }

    pub fn get_mic_peak() -> u8 {
        let _com = ComGuard::init();
        unsafe {
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return 0;
            };
            let Ok(device) = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) else {
                return 0;
            };
            let Ok(meter): Result<IAudioMeterInformation, _> = device.Activate(CLSCTX_ALL, None)
            else {
                return 0;
            };
            let peak = meter.GetPeakValue().unwrap_or(0.0);
            (peak.clamp(0.0, 1.0) * 100.0).round() as u8
        }
    }

    fn enumerate_output_devices(enumerator: &IMMDeviceEnumerator) -> (Vec<AudioOutputDevice>, String) {
        let mut out = Vec::new();
        let mut active_name = String::new();
        unsafe {
            let default_id = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()
                .and_then(|d| d.GetId().ok())
                .map(|pw| {
                    let s = pw.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(pw.0 as *const _));
                    s
                })
                .unwrap_or_default();

            let Ok(col) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
                return (out, active_name);
            };
            let count = col.GetCount().unwrap_or(0);
            for i in 0..count {
                let Ok(dev) = col.Item(i) else { continue };
                let id = match dev.GetId() {
                    Ok(pw) => {
                        let s = pw.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(pw.0 as *const _));
                        s
                    }
                    Err(_) => continue,
                };
                let mut name = format!("Устройство {}", i + 1);
                if let Ok(store) = dev.OpenPropertyStore(STGM_READ) {
                    if let Ok(mut pv) = store.GetValue(&PKEY_Device_FriendlyName) {
                        let s = pv.to_string();
                        if !s.is_empty() {
                            name = s;
                        }
                        let _ = PropVariantClear(&mut pv);
                    }
                }
                let is_default = id == default_id;
                if is_default {
                    active_name = name.clone();
                }
                out.push(AudioOutputDevice {
                    id,
                    name,
                    is_default,
                });
            }
        }
        (out, active_name)
    }

    pub fn snapshot_mixer() -> MixerSnapshot {
        let _com = ComGuard::init();
        let mut snap = MixerSnapshot::default();

        unsafe {
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return snap;
            };

            // Master render volume
            if let Ok(render_dev) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
                if let Ok(vol) = render_dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    snap.master_muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    snap.master_volume = vol
                        .GetMasterVolumeLevelScalar()
                        .map(|s| (s.clamp(0.0, 1.0) * 100.0).round() as u8)
                        .unwrap_or(50);
                }

                // Active sessions
                if let Ok(mgr) = render_dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
                    if let Ok(session_enum) = mgr.GetSessionEnumerator() {
                        let count = session_enum.GetCount().unwrap_or(0);
                        let mut grouped: HashMap<String, AudioSessionInfo> = HashMap::new();
                        for i in 0..count {
                            let Ok(ctrl) = session_enum.GetSession(i) else {
                                continue;
                            };
                            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                                continue;
                            };
                            if ctrl2.IsSystemSoundsSession().is_ok() {
                                continue;
                            }
                            let pid = ctrl2.GetProcessId().unwrap_or(0);
                            if pid == 0 {
                                continue;
                            }
                            let Some(exe) = process_name_for_pid(pid) else {
                                continue;
                            };
                            let Ok(simple) = ctrl.cast::<ISimpleAudioVolume>() else {
                                continue;
                            };
                            let vol = simple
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

                            let key = clean_stem(&exe).to_ascii_lowercase();
                            grouped
                                .entry(key)
                                .and_modify(|e| {
                                    e.peak = e.peak.max(peak);
                                    e.volume = vol;
                                    e.muted = e.muted && muted;
                                })
                                .or_insert_with(|| AudioSessionInfo {
                                    process_name: exe.clone(),
                                    display_name: friendly_app_label(&exe),
                                    pid,
                                    volume: vol,
                                    muted,
                                    peak,
                                });
                        }
                        let mut list: Vec<AudioSessionInfo> = grouped.into_values().collect();
                        list.sort_by(|a, b| {
                            a.display_name
                                .to_ascii_lowercase()
                                .cmp(&b.display_name.to_ascii_lowercase())
                        });
                        snap.sessions = list;
                    }
                }
            }

            // Capture microphone volume + VU peak
            if let Ok(cap_dev) = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) {
                if let Ok(vol) = cap_dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    snap.mic_muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    snap.mic_volume = vol
                        .GetMasterVolumeLevelScalar()
                        .map(|s| (s.clamp(0.0, 1.0) * 100.0).round() as u8)
                        .unwrap_or(100);
                }
                if let Ok(meter) = cap_dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None) {
                    snap.mic_peak = meter
                        .GetPeakValue()
                        .map(|p| (p.clamp(0.0, 1.0) * 100.0).round() as u8)
                        .unwrap_or(0);
                }
            }

            let (devices, active_name) = enumerate_output_devices(&enumerator);
            snap.output_devices = devices;
            snap.active_output_name = active_name;
        }

        snap
    }

    pub fn apply_volume_op(target: &AudioTarget, op: VolumeOp) -> Result<String> {
        let _com = ComGuard::init();
        match target {
            AudioTarget::Master => apply_endpoint_op(eRender, "Звук ПК", op),
            AudioTarget::Mic => apply_endpoint_op(eCapture, "Микрофон", op),
            AudioTarget::ActiveWindow => {
                let proc = foreground_process_name()
                    .ok_or_else(|| anyhow!("не удалось определить активное окно"))?;
                apply_process_op(&proc, op)
            }
            AudioTarget::Process { name } => apply_process_op(name, op),
        }
    }

    fn apply_endpoint_op(flow: EDataFlow, label: &str, op: VolumeOp) -> Result<String> {
        let vol = default_endpoint_volume(flow)?;
        unsafe {
            match op {
                VolumeOp::Delta { delta } => {
                    let cur = vol.GetMasterVolumeLevelScalar().unwrap_or(0.5);
                    let next = (cur + delta as f32 / 100.0).clamp(0.0, 1.0);
                    vol.SetMasterVolumeLevelScalar(next, &GUID::zeroed())?;
                    Ok(format!("{label}: {}%", (next * 100.0).round() as u8))
                }
                VolumeOp::Set { level } => {
                    let next = (level.min(100) as f32) / 100.0;
                    vol.SetMasterVolumeLevelScalar(next, &GUID::zeroed())?;
                    Ok(format!("{label}: {}%", level.min(100)))
                }
                VolumeOp::ToggleMute => {
                    let cur = vol.GetMute()?.as_bool();
                    vol.SetMute(!cur, &GUID::zeroed())?;
                    Ok(if !cur {
                        format!("{label}: выкл")
                    } else {
                        format!("{label}: вкл")
                    })
                }
            }
        }
    }

    fn apply_process_op(process_query: &str, op: VolumeOp) -> Result<String> {
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let render_dev = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let mgr: IAudioSessionManager2 = render_dev.Activate(CLSCTX_ALL, None)?;
            let session_enum = mgr.GetSessionEnumerator()?;
            let count = session_enum.GetCount()?;

            let mut matched = 0usize;
            let mut last_label = friendly_app_label(process_query);
            let mut last_val = String::new();

            for i in 0..count {
                let Ok(ctrl) = session_enum.GetSession(i) else {
                    continue;
                };
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let pid = ctrl2.GetProcessId().unwrap_or(0);
                let Some(exe) = process_name_for_pid(pid) else {
                    continue;
                };
                if !matches_process(&exe, process_query) {
                    continue;
                }
                let Ok(simple) = ctrl.cast::<ISimpleAudioVolume>() else {
                    continue;
                };
                last_label = friendly_app_label(&exe);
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
                        let next = (level.min(100) as f32) / 100.0;
                        let _ = simple.SetMasterVolume(next, &GUID::zeroed());
                        last_val = format!("{}%", level.min(100));
                    }
                    VolumeOp::ToggleMute => {
                        let cur = simple.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                        let _ = simple.SetMute(!cur, &GUID::zeroed());
                        last_val = if !cur { "Mute".into() } else { "Unmute".into() };
                    }
                }
                matched += 1;
            }

            if matched == 0 {
                return Err(anyhow!(
                    "аудио-сессия '{}' не активна (запустите звук в приложении)",
                    process_query
                ));
            }
            Ok(format!("{last_label}: {last_val}"))
        }
    }

    pub fn set_process_muted(process_query: &str, muted: bool) -> Result<String> {
        let _com = ComGuard::init();
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let render_dev = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let mgr: IAudioSessionManager2 = render_dev.Activate(CLSCTX_ALL, None)?;
            let session_enum = mgr.GetSessionEnumerator()?;
            let count = session_enum.GetCount()?;
            let mut matched = 0usize;
            for i in 0..count {
                let Ok(ctrl) = session_enum.GetSession(i) else {
                    continue;
                };
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let pid = ctrl2.GetProcessId().unwrap_or(0);
                let Some(exe) = process_name_for_pid(pid) else {
                    continue;
                };
                if !matches_process(&exe, process_query) {
                    continue;
                }
                if let Ok(simple) = ctrl.cast::<ISimpleAudioVolume>() {
                    let _ = simple.SetMute(muted, &GUID::zeroed());
                    matched += 1;
                }
            }
            if matched == 0 {
                return Err(anyhow!("процесс '{}' не найден в микшере", process_query));
            }
            Ok(format!(
                "{}: {}",
                friendly_app_label(process_query),
                if muted { "Mute" } else { "Вкл" }
            ))
        }
    }

    pub fn apply_levels(levels: &[AppAudioLevel]) -> Result<usize> {
        let _com = ComGuard::init();
        let mut applied = 0usize;
        for item in levels {
            if apply_process_op(
                &item.process,
                VolumeOp::Set {
                    level: item.level.min(100),
                },
            )
            .is_ok()
            {
                applied += 1;
            }
            if let Some(m) = item.muted {
                let _ = set_process_muted(&item.process, m);
            }
        }
        Ok(applied)
    }

    pub fn apply_chatmix(chat_process: &str, balance: i8) -> Result<String> {
        let _com = ComGuard::init();
        let (chat_scale, other_scale) = compute_chatmix_scales(balance);
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let render_dev = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let mgr: IAudioSessionManager2 = render_dev.Activate(CLSCTX_ALL, None)?;
            let session_enum = mgr.GetSessionEnumerator()?;
            let count = session_enum.GetCount()?;
            let mut chat_hits = 0usize;
            let mut other_hits = 0usize;

            for i in 0..count {
                let Ok(ctrl) = session_enum.GetSession(i) else {
                    continue;
                };
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                if ctrl2.IsSystemSoundsSession().is_ok() {
                    continue;
                }
                let pid = ctrl2.GetProcessId().unwrap_or(0);
                let Some(exe) = process_name_for_pid(pid) else {
                    continue;
                };
                let Ok(simple) = ctrl.cast::<ISimpleAudioVolume>() else {
                    continue;
                };
                let is_chat = matches_process(&exe, chat_process)
                    || matches_process(&exe, "gravecord")
                    || matches_process(&exe, "discord")
                    || matches_process(&exe, "vesktop");
                if is_chat {
                    let _ = simple.SetMasterVolume(chat_scale, &GUID::zeroed());
                    chat_hits += 1;
                } else {
                    let _ = simple.SetMasterVolume(other_scale, &GUID::zeroed());
                    other_hits += 1;
                }
            }
            Ok(format!(
                "ChatMix {}: Чат {}% ({chat_hits}) · Игра {}% ({other_hits})",
                balance,
                (chat_scale * 100.0).round() as u8,
                (other_scale * 100.0).round() as u8
            ))
        }
    }

    // Undocumented but standard Windows COM IPolicyConfig for 1-tap default output switching.
    // CLSID_CPolicyConfigClient: {870af99c-171d-4f9e-af0d-e63df40c2bc9}
    // IID_IPolicyConfig:         {f8679f50-850a-41cf-9c72-430f290290c8}
    // SetDefaultEndpoint is vtable index 13 (after IUnknown[0..3] + 10 methods).
    const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

    #[repr(C)]
    struct PolicyConfigVtbl {
        query_interface: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32,
        _methods: [usize; 10],
        set_default_endpoint:
            unsafe extern "system" fn(*mut core::ffi::c_void, PCWSTR, ERole) -> HRESULT,
    }

    #[repr(C)]
    struct RawPolicyConfig {
        vtbl: *const PolicyConfigVtbl,
    }

    fn set_default_endpoint_by_id(device_id: &str) -> Result<()> {
        let wide: Vec<u16> = device_id.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
            let hr = windows::Win32::System::Com::CoCreateInstance::<_, windows::core::IUnknown>(
                &CLSID_POLICY_CONFIG,
                None,
                CLSCTX_ALL,
            );
            let unk = hr.map_err(|e| anyhow!("IPolicyConfig недоступен: {e}"))?;
            let qhr = unk.query(&IID_POLICY_CONFIG, &mut ptr);
            if qhr.is_err() || ptr.is_null() {
                return Err(anyhow!("интерфейс IPolicyConfig не поддерживается"));
            }
            let raw = ptr as *mut RawPolicyConfig;
            let vtbl = &*(*raw).vtbl;
            let r1 = (vtbl.set_default_endpoint)(ptr, PCWSTR(wide.as_ptr()), eConsole);
            let _ = (vtbl.set_default_endpoint)(ptr, PCWSTR(wide.as_ptr()), eMultimedia);
            let _ = (vtbl.set_default_endpoint)(ptr, PCWSTR(wide.as_ptr()), eCommunications);
            (vtbl.release)(ptr);
            if r1.is_err() {
                return Err(anyhow!("не удалось переключить устройство вывода: {r1:?}"));
            }
            Ok(())
        }
    }

    pub fn switch_output_device(target_name_or_id: Option<&str>) -> Result<String> {
        let _com = ComGuard::init();
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let (devices, _) = enumerate_output_devices(&enumerator);
        if devices.is_empty() {
            return Err(anyhow!("активные устройства вывода не найдены"));
        }

        let next = if let Some(q) = target_name_or_id.map(str::trim).filter(|s| !s.is_empty()) {
            let ql = q.to_ascii_lowercase();
            devices
                .iter()
                .find(|d| d.id == q || d.name.to_ascii_lowercase().contains(&ql))
                .ok_or_else(|| anyhow!("устройство вывода '{q}' не найдено"))?
        } else {
            let cur_idx = devices.iter().position(|d| d.is_default).unwrap_or(0);
            let next_idx = (cur_idx + 1) % devices.len();
            &devices[next_idx]
        };

        set_default_endpoint_by_id(&next.id)?;
        Ok(format!("Вывод звука → {}", next.name))
    }
}

pub fn snapshot_mixer() -> MixerSnapshot {
    #[cfg(windows)]
    {
        win_mixer::snapshot_mixer()
    }
    #[cfg(not(windows))]
    {
        MixerSnapshot::default()
    }
}

pub fn get_mic_peak() -> u8 {
    #[cfg(windows)]
    {
        win_mixer::get_mic_peak()
    }
    #[cfg(not(windows))]
    {
        0
    }
}

pub fn apply_volume_op(target: &AudioTarget, op: VolumeOp) -> Result<String> {
    #[cfg(windows)]
    {
        win_mixer::apply_volume_op(target, op)
    }
    #[cfg(not(windows))]
    {
        let _ = (target, op);
        Err(anyhow!("доступно только на Windows"))
    }
}

pub fn set_process_muted(process_query: &str, muted: bool) -> Result<String> {
    #[cfg(windows)]
    {
        win_mixer::set_process_muted(process_query, muted)
    }
    #[cfg(not(windows))]
    {
        let _ = (process_query, muted);
        Err(anyhow!("доступно только на Windows"))
    }
}

pub fn apply_audio_scene(scene: &AudioScene) -> Result<String> {
    #[cfg(windows)]
    {
        let applied = win_mixer::apply_levels(&scene.levels)?;
        Ok(format!(
            "Аудио-сцена «{}» применена ({applied} активн.)",
            scene.name
        ))
    }
    #[cfg(not(windows))]
    {
        let _ = scene;
        Err(anyhow!("доступно только на Windows"))
    }
}

pub fn apply_chatmix(chat_process: &str, balance: i8) -> Result<String> {
    #[cfg(windows)]
    {
        win_mixer::apply_chatmix(chat_process, balance)
    }
    #[cfg(not(windows))]
    {
        let _ = (chat_process, balance);
        Err(anyhow!("доступно только на Windows"))
    }
}

pub fn switch_output_device(target_name_or_id: Option<&str>) -> Result<String> {
    #[cfg(windows)]
    {
        win_mixer::switch_output_device(target_name_or_id)
    }
    #[cfg(not(windows))]
    {
        let _ = target_name_or_id;
        Err(anyhow::anyhow!("доступно только на Windows"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chatmix_balance_math_is_monotonic() {
        let (c0, g0) = compute_chatmix_scales(0);
        assert!((c0 - 1.0).abs() < 0.001 && (g0 - 1.0).abs() < 0.001);

        let (c_neg, g_neg) = compute_chatmix_scales(-60);
        assert!((c_neg - 1.0).abs() < 0.001);
        assert!((g_neg - 0.4).abs() < 0.01);

        let (c_pos, g_pos) = compute_chatmix_scales(50);
        assert!((c_pos - 0.5).abs() < 0.01);
        assert!((g_pos - 1.0).abs() < 0.001);
    }
}
