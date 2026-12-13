use crate::audio::MixerSnapshot;
use crate::util::{clean_exe_stem, read_or_recover, write_or_recover};
use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SystemTelemetry {
    pub cpu_percent: u8, pub ram_percent: u8, pub ram_used_gb: f32, pub ram_total_gb: f32,
    pub gpu_util: u8, pub gpu_temp_c: u8, pub mic_muted: bool, pub mic_peak: u8,
    pub speaker_muted: bool, pub speaker_volume: u8, pub recording_active: bool,
    pub recording_seconds: u64, pub replay_active: bool, pub replay_buffered_sec: u32,
    pub replay_max_sec: u32, pub replay_ram_mb: u32, pub obs_recording: bool,
    pub shutdown_remaining_sec: Option<u64>, pub active_window_process: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct GpuTelemetry { pub available: bool, pub name: String, pub util_percent: u8, pub temp_c: u8, pub vram_used_mb: u32, pub vram_total_mb: u32 }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProcessEntry { pub pid: u32, pub name: String, pub cpu_percent: f32, pub ram_mb: u32, pub killable: bool }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct VpnStatus { pub radmin_active: bool, pub zapret_active: bool, pub lan_ip: String, pub lan_iface: String, pub mac_address: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MonitorSnapshot {
    pub cpu_percent: u8, pub ram_percent: u8, pub ram_used_gb: f32, pub ram_total_gb: f32,
    pub gpu: GpuTelemetry, pub net_down_mbps: f32, pub net_up_mbps: f32,
    pub disk_used_gb: f32, pub disk_total_gb: f32, pub disk_free_gb: f32,
    pub ping_ms: Option<u32>, pub ping_host: String, pub vpn: VpnStatus,
    pub monitor_brightness: Option<u8>, pub cpu_history: Vec<u8>, pub ram_history: Vec<u8>,
    pub gpu_history: Vec<u8>, pub net_down_history: Vec<f32>, pub net_up_history: Vec<f32>,
    pub top_processes: Vec<ProcessEntry>,
}

/// Lightweight Now-Playing payload — album art is cached & served via `/api/now-playing-art?v=<art_rev>`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct NowPlayingInfo { pub active: bool, pub title: String, pub artist: String, pub app_id: String, pub is_playing: bool, pub art_rev: u64, pub accent_hex: Option<String> }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ForegroundInfo { pub pid: u32, pub process_name: String, pub exe_stem: String, pub is_fullscreen: bool, pub is_likely_game: bool }

// === Album art HTTP byte cache (served at /api/now-playing-art) ===

struct CachedArt {
    rev: u64,
    mime: &'static str,
    bytes: Vec<u8>,
}

static ART_CACHE: OnceLock<RwLock<CachedArt>> = OnceLock::new();
fn art_cache() -> &'static RwLock<CachedArt> {
    ART_CACHE.get_or_init(|| RwLock::new(CachedArt { rev: 0, mime: "image/jpeg", bytes: vec![] }))
}

pub fn get_cached_album_art() -> Option<(&'static str, Vec<u8>)> {
    let g = read_or_recover(art_cache());
    if g.bytes.is_empty() { None } else { Some((g.mime, g.bytes.clone())) }
}

const PROTECTED_PROCS: &[&str] = &[
    "system", "registry", "smss", "csrss", "wininit", "winlogon",
    "services", "lsass", "svchost", "dwm", "fontdrvhost", "memory compression", "veltdeck",
];

pub fn is_protected_process(name: &str) -> bool {
    let stem = clean_exe_stem(name).to_ascii_lowercase();
    PROTECTED_PROCS.contains(&stem.as_str())
}

const KNOWN_GAMES: &[&str] = &[
    "cs2", "dota2", "valorant", "fortnite", "gta5", "gtav", "cyberpunk2077", "eldenring",
    "witcher3", "minecraft", "javaw", "r5apex", "tslgame", "overwatch", "bg3", "helldivers2",
    "rustclient", "escapefromtarkov", "aces", "worldoftanks", "genshin", "starrail", "roblox",
    "deadlock", "stalker2", "rdr2", "pathofexile",
];

const NON_GAME_FS: &[&str] = &[
    "explorer", "chrome", "msedge", "firefox", "opera", "brave", "zen", "yandex", "vlc", "mpv",
    "veltdeck", "code", "cursor", "obsidian", "wt", "windowsterminal", "discord", "gravecord",
    "telegram", "ayugram", "yamusic-rs", "obs64",
];

pub fn classify_is_game(exe_stem: &str, is_fullscreen: bool) -> bool {
    let l = exe_stem.to_ascii_lowercase();
    if l.is_empty() || NON_GAME_FS.contains(&l.as_str()) {
        return false;
    }
    KNOWN_GAMES.iter().any(|g| l.contains(g))
        || (is_fullscreen && !l.contains("host") && !l.contains("shell"))
}

/// Unified OS Telemetry + Task Manager + NVML GPU + Net/Disk sampler (caches static hardware info).
pub struct SystemSampler {
    last_idle: u64,
    last_kernel: u64,
    last_user: u64,
    cpu_inited: bool,
    cpu_cores: f64,
    cached_mac: String,
    cpu_hist: VecDeque<u8>,
    ram_hist: VecDeque<u8>,
    gpu_hist: VecDeque<u8>,
    net_down_hist: VecDeque<f32>,
    net_up_hist: VecDeque<f32>,
    last_rx: u64,
    last_tx: u64,
    last_net_at: Option<Instant>,
    last_proc_times: HashMap<u32, (u64, Instant)>,
    #[cfg(windows)]
    nvml: win_sys::NvmlReader,
}

impl SystemSampler {
    pub fn new(mac_address: String) -> Self {
        Self {
            last_idle: 0,
            last_kernel: 0,
            last_user: 0,
            cpu_inited: false,
            cpu_cores: std::thread::available_parallelism().map(|n| n.get() as f64).unwrap_or(8.0),
            cached_mac: mac_address,
            cpu_hist: VecDeque::with_capacity(64),
            ram_hist: VecDeque::with_capacity(64),
            gpu_hist: VecDeque::with_capacity(64),
            net_down_hist: VecDeque::with_capacity(64),
            net_up_hist: VecDeque::with_capacity(64),
            last_rx: 0,
            last_tx: 0,
            last_net_at: None,
            last_proc_times: HashMap::with_capacity(128),
            #[cfg(windows)]
            nvml: win_sys::NvmlReader::try_load(),
        }
    }

    pub fn sample_cpu_ram(&mut self) -> (u8, u8, f32, f32) {
        #[cfg(windows)]
        let cpu = win_sys::sample_cpu(&mut self.last_idle, &mut self.last_kernel, &mut self.last_user, &mut self.cpu_inited);
        #[cfg(not(windows))]
        let cpu = 0u8;
        #[cfg(windows)]
        let (ram_pct, used, total) = win_sys::sample_memory();
        #[cfg(not(windows))]
        let (ram_pct, used, total) = (0u8, 0.0, 0.0);
        (cpu, ram_pct, used, total)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sample_full(
        &mut self,
        audio: &MixerSnapshot,
        rec: (bool, u64),
        replay: (bool, u32, u32, u32),
        obs_recording: bool,
        shutdown_rem: Option<u64>,
        active_proc: String,
        include_monitor: bool,
        ping_host: &str,
        ping_ms: Option<u32>,
        lan_ip: &str,
        lan_iface: &str,
        vpn_flags: (bool, bool),
        brightness: Option<u8>,
    ) -> (SystemTelemetry, Option<MonitorSnapshot>) {
        let (cpu, ram_pct, ram_used, ram_total) = self.sample_cpu_ram();
        #[cfg(windows)]
        let gpu = self.nvml.sample();
        #[cfg(not(windows))]
        let gpu = GpuTelemetry::default();

        let tel = SystemTelemetry {
            cpu_percent: cpu,
            ram_percent: ram_pct,
            ram_used_gb: ram_used,
            ram_total_gb: ram_total,
            gpu_util: gpu.util_percent,
            gpu_temp_c: gpu.temp_c,
            mic_muted: audio.mic_muted,
            mic_peak: audio.mic_peak,
            speaker_muted: audio.master_muted,
            speaker_volume: audio.master_volume,
            recording_active: rec.0,
            recording_seconds: rec.1,
            replay_active: replay.0,
            replay_buffered_sec: replay.1,
            replay_max_sec: replay.2,
            replay_ram_mb: replay.3,
            obs_recording,
            shutdown_remaining_sec: shutdown_rem,
            active_window_process: active_proc,
        };

        if !include_monitor {
            return (tel, None);
        }

        #[cfg(windows)]
        let (down, up) = win_sys::sample_network(&mut self.last_rx, &mut self.last_tx, &mut self.last_net_at);
        #[cfg(not(windows))]
        let (down, up) = (0.0, 0.0);

        #[cfg(windows)]
        let (disk_used, disk_total, disk_free) = win_sys::sample_disk();
        #[cfg(not(windows))]
        let (disk_used, disk_total, disk_free) = (0.0, 0.0, 0.0);

        #[cfg(windows)]
        let top_processes = win_sys::sample_top_processes(&mut self.last_proc_times, self.cpu_cores);
        #[cfg(not(windows))]
        let top_processes = vec![];

        push_ring(&mut self.cpu_hist, cpu, 60);
        push_ring(&mut self.ram_hist, ram_pct, 60);
        push_ring(&mut self.gpu_hist, gpu.util_percent, 60);
        push_ring(&mut self.net_down_hist, down, 60);
        push_ring(&mut self.net_up_hist, up, 60);

        let zapret = vpn_flags.1
            || top_processes.iter().any(|p| {
                let l = p.name.to_ascii_lowercase();
                l.contains("winws") || l.contains("zapret")
            });

        let mon = MonitorSnapshot {
            cpu_percent: cpu,
            ram_percent: ram_pct,
            ram_used_gb: ram_used,
            ram_total_gb: ram_total,
            gpu,
            net_down_mbps: down,
            net_up_mbps: up,
            disk_used_gb: disk_used,
            disk_total_gb: disk_total,
            disk_free_gb: disk_free,
            ping_ms,
            ping_host: ping_host.into(),
            vpn: VpnStatus {
                radmin_active: vpn_flags.0,
                zapret_active: zapret,
                lan_ip: lan_ip.into(),
                lan_iface: lan_iface.into(),
                mac_address: self.cached_mac.clone(),
            },
            monitor_brightness: brightness,
            cpu_history: self.cpu_hist.iter().copied().collect(),
            ram_history: self.ram_hist.iter().copied().collect(),
            gpu_history: self.gpu_hist.iter().copied().collect(),
            net_down_history: self.net_down_hist.iter().copied().collect(),
            net_up_history: self.net_up_hist.iter().copied().collect(),
            top_processes,
        };
        (tel, Some(mon))
    }
}

fn push_ring<T>(q: &mut VecDeque<T>, val: T, max_len: usize) {
    if q.len() >= max_len {
        q.pop_front();
    }
    q.push_back(val);
}

pub fn measure_ping_ms(host: &str) -> Option<u32> {
    use std::net::{TcpStream, ToSocketAddrs};
    let clean = host.trim();
    if clean.is_empty() {
        return None;
    }
    let addr_str = if clean.contains(':') { clean.into() } else { format!("{clean}:443") };
    let addr = addr_str.to_socket_addrs().ok()?.next()?;
    let t0 = Instant::now();
    TcpStream::connect_timeout(&addr, Duration::from_millis(800)).ok()?;
    Some(t0.elapsed().as_millis().max(1) as u32)
}

pub fn kill_process_safe(pid: u32, name: Option<&str>) -> Result<String> {
    if pid <= 4 || pid == std::process::id() {
        return Err(anyhow!("нельзя завершить критический системный процесс"));
    }
    if let Some(n) = name
        && is_protected_process(n)
    {
        return Err(anyhow!("процесс '{n}' защищён от завершения"));
    }
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, false, pid).map_err(|e| anyhow!("нет прав завершить PID {pid}: {e}"))?;
            let res = TerminateProcess(h, 1);
            let _ = CloseHandle(h);
            res.map_err(|e| anyhow!("TerminateProcess({pid}): {e}"))?;
        }
        Ok(format!("Процесс {} (PID {pid}) завершён", name.unwrap_or("app")))
    }
    #[cfg(not(windows))]
    {
        Err(anyhow!("доступно только на Windows"))
    }
}

pub fn get_primary_mac_address() -> Option<String> {
    #[cfg(windows)] { win_sys::get_primary_mac() }
    #[cfg(not(windows))] { None }
}
pub fn get_brightness() -> Option<u8> {
    #[cfg(windows)] { win_sys::get_brightness() }
    #[cfg(not(windows))] { None }
}
pub fn set_brightness(pct: u8) -> Result<u8> {
    #[cfg(windows)] { win_sys::set_brightness(pct) }
    #[cfg(not(windows))] { Ok(pct) }
}
pub fn poll_now_playing() -> NowPlayingInfo {
    #[cfg(windows)] { win_sys::poll_now_playing() }
    #[cfg(not(windows))] { NowPlayingInfo::default() }
}
pub fn active_foreground_info() -> Option<ForegroundInfo> {
    #[cfg(windows)] { win_sys::active_foreground_info() }
    #[cfg(not(windows))] { None }
}
pub fn focus_existing_window(path_or_stem: &str) -> bool {
    #[cfg(windows)] { win_sys::focus_existing_window(path_or_stem) }
    #[cfg(not(windows))] { let _ = path_or_stem; false }
}

#[cfg(windows)]
mod win_sys {
    use super::*;
    use crate::util::{process_name_for_pid, wide_null};
    use std::ffi::CStr;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    use windows::Storage::Streams::{Buffer, DataReader, InputStreamOptions};
    use windows::Win32::Devices::Display::{
        DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
        GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
    };
    use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND, LPARAM, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
        MonitorFromPoint, MonitorFromWindow,
    };
    use windows::Win32::NetworkManagement::IpHelper::{
        FreeMibTable, GAA_FLAG_INCLUDE_PREFIX, GetAdaptersAddresses, GetIfTable2,
        IP_ADAPTER_ADDRESSES_LH, MIB_IF_TABLE2,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::AF_INET;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows::Win32::System::Threading::{
        GetProcessTimes, GetSystemTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindowRect, GetWindowTextLengthW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SW_SHOW,
        SetForegroundWindow, ShowWindow,
    };
    use windows::core::{BOOL, PCSTR, PCWSTR};

    #[inline]
    fn ft_u64(ft: FILETIME) -> u64 {
        ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
    }

    pub fn sample_cpu(li: &mut u64, lk: &mut u64, lu: &mut u64, init: &mut bool) -> u8 {
        let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        if unsafe { GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)) }.is_err() {
            return 0;
        }
        let (ci, ck, cu) = (ft_u64(i), ft_u64(k), ft_u64(u));
        if !*init {
            *li = ci; *lk = ck; *lu = cu; *init = true;
            return 0;
        }
        let total = ck.saturating_sub(*lk).saturating_add(cu.saturating_sub(*lu));
        let busy = total.saturating_sub(ci.saturating_sub(*li));
        *li = ci; *lk = ck; *lu = cu;
        if total == 0 { 0 } else { ((busy as f64 / total as f64) * 100.0).round().clamp(0.0, 100.0) as u8 }
    }

    pub fn sample_memory() -> (u8, f32, f32) {
        let mut st = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if unsafe { GlobalMemoryStatusEx(&mut st) }.is_err() {
            return (0, 0.0, 0.0);
        }
        let gb = 1024.0 * 1024.0 * 1024.0;
        let tot = st.ullTotalPhys as f64 / gb;
        let used = (tot - st.ullAvailPhys as f64 / gb).max(0.0);
        (st.dwMemoryLoad.min(100) as u8, (used * 10.0).round() as f32 / 10.0, (tot * 10.0).round() as f32 / 10.0)
    }

    pub fn sample_disk() -> (f32, f32, f32) {
        let root = wide_null("C:\\");
        let (mut fa, mut tot, mut tf) = (0u64, 0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), Some(&mut fa), Some(&mut tot), Some(&mut tf)) }.is_ok() {
            let gb = 1024.0 * 1024.0 * 1024.0;
            let t = (tot as f64 / gb) as f32;
            let f = (tf as f64 / gb) as f32;
            return (((t - f).max(0.0) * 10.0).round() / 10.0, (t * 10.0).round() / 10.0, (f * 10.0).round() / 10.0);
        }
        (0.0, 0.0, 0.0)
    }

    pub fn sample_network(lrx: &mut u64, ltx: &mut u64, last: &mut Option<Instant>) -> (f32, f32) {
        let (mut rx, mut tx) = (0u64, 0u64);
        unsafe {
            let mut tbl: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
            if GetIfTable2(&mut tbl).is_ok() && !tbl.is_null() {
                for row in std::slice::from_raw_parts((*tbl).Table.as_ptr(), (*tbl).NumEntries as usize) {
                    if row.OperStatus == IfOperStatusUp && row.Type != 24 {
                        rx = rx.saturating_add(row.InOctets);
                        tx = tx.saturating_add(row.OutOctets);
                    }
                }
                FreeMibTable(tbl as *const _);
            }
        }
        let now = Instant::now();
        let out = if let Some(prev) = *last {
            let dt = now.duration_since(prev).as_secs_f64().max(0.2);
            let d = (rx.saturating_sub(*lrx) as f64 * 8.0) / (dt * 1_000_000.0);
            let u = (tx.saturating_sub(*ltx) as f64 * 8.0) / (dt * 1_000_000.0);
            (((d * 10.0).round() / 10.0) as f32, ((u * 10.0).round() / 10.0) as f32)
        } else {
            (0.0, 0.0)
        };
        *lrx = rx; *ltx = tx; *last = Some(now);
        out
    }

    pub fn sample_top_processes(prev_map: &mut HashMap<u32, (u64, Instant)>, cores: f64) -> Vec<ProcessEntry> {
        let now = Instant::now();
        let mut entries = Vec::with_capacity(64);
        let mut next_map = HashMap::with_capacity(prev_map.len().max(64));
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return entries };
            let mut pe = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            if Process32FirstW(snap, &mut pe).is_ok() {
                loop {
                    let pid = pe.th32ProcessID;
                    if pid > 4
                        && let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
                    {
                        let len = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
                        let name = String::from_utf16_lossy(&pe.szExeFile[..len]);
                        let mut mem = PROCESS_MEMORY_COUNTERS::default();
                        let ram_mb = if GetProcessMemoryInfo(h, &mut mem, std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32).is_ok() {
                            (mem.WorkingSetSize / (1024 * 1024)) as u32
                        } else {
                            0
                        };
                        let (mut c, mut e, mut k, mut u) = Default::default();
                        let mut cpu_pct = 0.0f32;
                        if GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u).is_ok() {
                            let tot = ft_u64(k).saturating_add(ft_u64(u));
                            if let Some(&(p_tot, p_at)) = prev_map.get(&pid) {
                                let dt = now.duration_since(p_at).as_secs_f64() * 10_000_000.0;
                                if dt > 1.0 {
                                    cpu_pct = (((tot.saturating_sub(p_tot) as f64 / (dt * cores)) * 100.0).clamp(0.0, 100.0) * 10.0).round() as f32 / 10.0;
                                }
                            }
                            next_map.insert(pid, (tot, now));
                        }
                        let _ = CloseHandle(h);
                        if ram_mb >= 10 || cpu_pct >= 0.5 {
                            entries.push(ProcessEntry { pid, killable: !is_protected_process(&name), name, cpu_percent: cpu_pct, ram_mb });
                        }
                    }
                    if Process32NextW(snap, &mut pe).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
        *prev_map = next_map;
        entries.sort_by(|a, b| b.cpu_percent.total_cmp(&a.cpu_percent).then_with(|| b.ram_mb.cmp(&a.ram_mb)));
        entries.truncate(16);
        entries
    }

    pub fn get_primary_mac() -> Option<String> {
        unsafe {
            let mut sz = 16 * 1024u32;
            let mut buf = vec![0u8; sz as usize];
            if GetAdaptersAddresses(AF_INET.0 as u32, GAA_FLAG_INCLUDE_PREFIX, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut sz) != 0 {
                return None;
            }
            let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
            while !cur.is_null() {
                let a = &*cur;
                if a.OperStatus == IfOperStatusUp && a.PhysicalAddressLength == 6 {
                    let n = a.FriendlyName.to_string().unwrap_or_default().to_ascii_lowercase();
                    if !["radmin", "zapret", "virtual", "wsl", "vpn", "loopback"].iter().any(|k| n.contains(k)) {
                        let m = &a.PhysicalAddress[..6];
                        if m.iter().any(|&b| b != 0) {
                            return Some(format!("{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}", m[0], m[1], m[2], m[3], m[4], m[5]));
                        }
                    }
                }
                cur = a.Next;
            }
        }
        None
    }

    // === DDC/CI Monitor Brightness ===
    fn with_primary_mon<T>(f: impl FnOnce(&PHYSICAL_MONITOR) -> Result<T>) -> Result<T> {
        unsafe {
            let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut count = 0u32;
            GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count)?;
            if count == 0 { return Err(anyhow!("нет физических мониторов")); }
            let mut mons = vec![PHYSICAL_MONITOR::default(); count as usize];
            GetPhysicalMonitorsFromHMONITOR(hmon, &mut mons)?;
            let res = f(&mons[0]);
            let _ = DestroyPhysicalMonitors(&mons);
            res
        }
    }

    pub fn get_brightness() -> Option<u8> {
        with_primary_mon(|m| unsafe {
            let (mut lo, mut cur, mut hi) = (0, 0, 0);
            if GetMonitorBrightness(m.hPhysicalMonitor, &mut lo, &mut cur, &mut hi) == 0 {
                return Err(anyhow!("no ddc"));
            }
            let span = hi.saturating_sub(lo).max(1);
            Ok((((cur.saturating_sub(lo)) as f32 / span as f32) * 100.0).round().clamp(0.0, 100.0) as u8)
        }).ok()
    }

    pub fn set_brightness(pct: u8) -> Result<u8> {
        let clamped = pct.min(100);
        with_primary_mon(|m| unsafe {
            let (mut lo, mut cur, mut hi) = (0, 0, 100);
            if GetMonitorBrightness(m.hPhysicalMonitor, &mut lo, &mut cur, &mut hi) == 0 {
                return Err(anyhow!("DDC/CI не поддерживается"));
            }
            let raw = lo + ((hi.saturating_sub(lo) as f32 * (clamped as f32 / 100.0)).round() as u32);
            if SetMonitorBrightness(m.hPhysicalMonitor, raw) == 0 {
                return Err(anyhow!("ошибка установки яркости"));
            }
            Ok(clamped)
        })
    }

    // === SMTC Now Playing (updates HTTP art cache ONLY when track changes!) ===
    static LAST_TRACK_KEY: OnceLock<RwLock<String>> = OnceLock::new();

    pub fn poll_now_playing() -> NowPlayingInfo {
        let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() else { return Default::default() };
        let Ok(mgr) = op.get() else { return Default::default() };
        let Ok(sess) = mgr.GetCurrentSession() else { return Default::default() };
        let app_id = sess.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
        let is_playing = sess.GetPlaybackInfo().ok().and_then(|p| p.PlaybackStatus().ok())
            == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
        let Ok(props) = sess.TryGetMediaPropertiesAsync().and_then(|o| o.get()) else { return Default::default() };
        let title = props.Title().map(|h| h.to_string()).unwrap_or_default();
        let artist = props.Artist().map(|h| h.to_string()).unwrap_or_default();
        if title.trim().is_empty() && artist.trim().is_empty() {
            return Default::default();
        }

        let track_key = format!("{title}|{artist}");
        let key_lock = LAST_TRACK_KEY.get_or_init(|| RwLock::new(String::new()));
        let track_changed = *read_or_recover(key_lock) != track_key;

        let art_rev = if track_changed {
            *write_or_recover(key_lock) = track_key;
            let mut new_bytes = Vec::new();
            let mut mime = "image/jpeg";
            if let Ok(tref) = props.Thumbnail()
                && let Ok(stream) = tref.OpenReadAsync().and_then(|o| o.get())
            {
                let sz = stream.Size().unwrap_or(0).min(180 * 1024) as u32;
                if sz > 64
                    && let Ok(buf) = Buffer::Create(sz)
                    && let Ok(filled) = stream.ReadAsync(&buf, sz, InputStreamOptions::ReadAhead).and_then(|o| o.get())
                    && let Ok(reader) = DataReader::FromBuffer(&filled)
                {
                    let mut tmp = vec![0u8; filled.Length().unwrap_or(0) as usize];
                    if reader.ReadBytes(&mut tmp).is_ok() && tmp.len() > 32 {
                        if tmp.starts_with(&[0x89, b'P', b'N', b'G']) { mime = "image/png"; }
                        new_bytes = tmp;
                    }
                }
            }
            let mut ac = write_or_recover(art_cache());
            ac.rev = ac.rev.wrapping_add(1).max(1);
            ac.mime = mime;
            ac.bytes = new_bytes;
            if ac.bytes.is_empty() { 0 } else { ac.rev }
        } else {
            let ac = read_or_recover(art_cache());
            if ac.bytes.is_empty() { 0 } else { ac.rev }
        };

        const TINTS: &[&str] = &["#6366F1", "#8B5CF6", "#0EA5E9", "#10B981", "#F59E0B", "#EC4899", "#F43F5E", "#14B8A6"];
        let h = title.bytes().fold(14695981039346656037u64, |acc, b| (acc ^ b as u64).wrapping_mul(1099511628211));
        NowPlayingInfo {
            active: true,
            title,
            artist,
            app_id,
            is_playing,
            art_rev,
            accent_hex: Some(TINTS[(h as usize) % TINTS.len()].into()),
        }
    }

    // === Foreground Window & Focus-or-Launch ===
    pub fn active_foreground_info() -> Option<ForegroundInfo> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.0.is_null() { return None; }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let process_name = process_name_for_pid(pid)?;
            let exe_stem = clean_exe_stem(&process_name).to_string();
            let mut wr = RECT::default();
            let is_fullscreen = if GetWindowRect(hwnd, &mut wr).is_ok() {
                let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool()
                    && (wr.right - wr.left) >= (mi.rcMonitor.right - mi.rcMonitor.left - 4)
                    && (wr.bottom - wr.top) >= (mi.rcMonitor.bottom - mi.rcMonitor.top - 4)
            } else {
                false
            };
            Some(ForegroundInfo { pid, process_name, is_likely_game: classify_is_game(&exe_stem, is_fullscreen), exe_stem, is_fullscreen })
        }
    }

    pub fn focus_existing_window(path_or_stem: &str) -> bool {
        let needle = clean_exe_stem(path_or_stem).to_ascii_lowercase();
        if needle.is_empty() || needle == "update" { return false; }
        struct St { needle: String, found: isize }
        unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
            let st = unsafe { &mut *(lp.0 as *mut St) };
            if !unsafe { IsWindowVisible(hwnd).as_bool() } || unsafe { GetWindowTextLengthW(hwnd) } == 0 {
                return BOOL(1);
            }
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            if let Some(exe) = process_name_for_pid(pid) {
                let stem = clean_exe_stem(&exe).to_ascii_lowercase();
                if stem == st.needle || (st.needle.len() >= 3 && stem.contains(&st.needle)) {
                    st.found = hwnd.0 as isize;
                    return BOOL(0);
                }
            }
            BOOL(1)
        }
        let mut st = St { needle, found: 0 };
        let _ = unsafe { EnumWindows(Some(cb), LPARAM(&mut st as *mut _ as isize)) };
        if st.found != 0 {
            let hwnd = HWND(st.found as *mut _);
            unsafe {
                let _ = ShowWindow(hwnd, if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
                let _ = SetForegroundWindow(hwnd);
            }
            true
        } else {
            false
        }
    }

    // === Dynamic NVML GPU Reader ===
    #[repr(C)] struct NvmlUtil { gpu: u32, _mem: u32 }
    #[repr(C)] struct NvmlMem { total: u64, _free: u64, used: u64 }
    type FnInit = unsafe extern "C" fn() -> i32;
    type FnHandle = unsafe extern "C" fn(u32, *mut *mut core::ffi::c_void) -> i32;
    type FnName = unsafe extern "C" fn(*mut core::ffi::c_void, *mut i8, u32) -> i32;
    type FnUtil = unsafe extern "C" fn(*mut core::ffi::c_void, *mut NvmlUtil) -> i32;
    type FnTemp = unsafe extern "C" fn(*mut core::ffi::c_void, u32, *mut u32) -> i32;
    type FnMem = unsafe extern "C" fn(*mut core::ffi::c_void, *mut NvmlMem) -> i32;

    pub struct NvmlReader {
        dev: *mut core::ffi::c_void,
        name: String,
        f_util: Option<FnUtil>,
        f_temp: Option<FnTemp>,
        f_mem: Option<FnMem>,
    }
    unsafe impl Send for NvmlReader {}
    unsafe impl Sync for NvmlReader {}

    impl NvmlReader {
        pub fn try_load() -> Self {
            let empty = Self { dev: std::ptr::null_mut(), name: String::new(), f_util: None, f_temp: None, f_mem: None };
            unsafe {
                let hmod = ["nvml.dll", "C:\\Windows\\System32\\nvml.dll", "C:\\Program Files\\NVIDIA Corporation\\NVSMI\\nvml.dll"]
                    .into_iter()
                    .find_map(|p| LoadLibraryW(PCWSTR(wide_null(p).as_ptr())).ok());
                let Some(m) = hmod else { return empty };
                let sym = |name: &core::ffi::CStr| GetProcAddress(m, PCSTR(name.as_ptr().cast()));
                let init: Option<FnInit> = sym(c"nvmlInit_v2").or_else(|| sym(c"nvmlInit")).map(|f| std::mem::transmute(f));
                let geth: Option<FnHandle> = sym(c"nvmlDeviceGetHandleByIndex_v2").or_else(|| sym(c"nvmlDeviceGetHandleByIndex")).map(|f| std::mem::transmute(f));
                let (Some(init), Some(geth)) = (init, geth) else { return empty };
                let mut dev = std::ptr::null_mut();
                if init() != 0 || geth(0, &mut dev) != 0 || dev.is_null() { return empty; }
                let mut name = "NVIDIA GPU".to_string();
                if let Some(f) = sym(c"nvmlDeviceGetName").map(|f| std::mem::transmute::<_, FnName>(f)) {
                    let mut buf = [0i8; 96];
                    if f(dev, buf.as_mut_ptr(), 96) == 0
                        && let Ok(s) = CStr::from_ptr(buf.as_ptr()).to_str()
                        && !s.trim().is_empty()
                    {
                        name = s.trim().into();
                    }
                }
                Self {
                    dev,
                    name,
                    f_util: sym(c"nvmlDeviceGetUtilizationRates").map(|f| std::mem::transmute(f)),
                    f_temp: sym(c"nvmlDeviceGetTemperature").map(|f| std::mem::transmute(f)),
                    f_mem: sym(c"nvmlDeviceGetMemoryInfo").map(|f| std::mem::transmute(f)),
                }
            }
        }

        pub fn sample(&self) -> GpuTelemetry {
            if self.dev.is_null() { return GpuTelemetry::default(); }
            let (mut util, mut temp, mut used, mut total) = (0u8, 0u8, 0u32, 0u32);
            unsafe {
                if let Some(f) = self.f_util {
                    let mut u = NvmlUtil { gpu: 0, _mem: 0 };
                    if f(self.dev, &mut u) == 0 { util = u.gpu.min(100) as u8; }
                }
                if let Some(f) = self.f_temp {
                    let mut t = 0u32;
                    if f(self.dev, 0, &mut t) == 0 { temp = t.min(130) as u8; }
                }
                if let Some(f) = self.f_mem {
                    let mut m = NvmlMem { total: 0, _free: 0, used: 0 };
                    if f(self.dev, &mut m) == 0 {
                        used = (m.used / (1024 * 1024)) as u32;
                        total = (m.total / (1024 * 1024)) as u32;
                    }
                }
            }
            GpuTelemetry { available: true, name: self.name.clone(), util_percent: util, temp_c: temp, vram_used_mb: used, vram_total_mb: total }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_process_guard_blocks_critical_os_processes() {
        assert!(is_protected_process("csrss.exe"));
        assert!(is_protected_process("LSASS.EXE"));
        assert!(is_protected_process("veltdeck.exe"));
        assert!(!is_protected_process("notepad.exe"));
    }

    #[test]
    fn game_classifier_distinguishes_games_from_browsers() {
        assert!(classify_is_game("cs2", true));
        assert!(!classify_is_game("chrome", true));
        assert!(!classify_is_game("gravecord", true));
        assert!(classify_is_game("SomeNewGame", true));
        assert!(!classify_is_game("SomeNewGame", false));
    }
}
