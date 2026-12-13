use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct GpuTelemetry {
    pub available: bool,
    pub name: String,
    pub util_percent: u8,
    pub temp_c: u8,
    pub vram_used_mb: u32,
    pub vram_total_mb: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProcessEntry {
    pub pid: u32,
    pub name: String,
    pub cpu_percent: f32,
    pub ram_mb: u32,
    pub killable: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct VpnStatus {
    pub radmin_active: bool,
    pub zapret_active: bool,
    pub lan_ip: String,
    pub lan_iface: String,
    pub mac_address: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MonitorSnapshot {
    pub cpu_percent: u8,
    pub ram_percent: u8,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub gpu: GpuTelemetry,
    pub net_down_mbps: f32,
    pub net_up_mbps: f32,
    pub disk_used_gb: f32,
    pub disk_total_gb: f32,
    pub disk_free_gb: f32,
    pub ping_ms: Option<u32>,
    pub ping_host: String,
    pub vpn: VpnStatus,
    pub monitor_brightness: Option<u8>,
    pub cpu_history: Vec<u8>,
    pub ram_history: Vec<u8>,
    pub gpu_history: Vec<u8>,
    pub net_down_history: Vec<f32>,
    pub net_up_history: Vec<f32>,
    pub top_processes: Vec<ProcessEntry>,
}

const PROTECTED_PROCESSES: &[&str] = &[
    "system",
    "registry",
    "smss",
    "csrss",
    "wininit",
    "winlogon",
    "services",
    "lsass",
    "svchost",
    "dwm",
    "fontdrvhost",
    "memory compression",
    "veltdeck",
];

pub fn is_protected_process(name: &str) -> bool {
    let stem = name
        .trim()
        .strip_suffix(".exe")
        .or_else(|| name.trim().strip_suffix(".EXE"))
        .unwrap_or(name.trim())
        .to_ascii_lowercase();
    PROTECTED_PROCESSES.iter().any(|p| *p == stem)
}

pub struct SystemMonitor {
    cpu_hist: VecDeque<u8>,
    ram_hist: VecDeque<u8>,
    gpu_hist: VecDeque<u8>,
    net_down_hist: VecDeque<f32>,
    net_up_hist: VecDeque<f32>,
    last_rx_bytes: u64,
    last_tx_bytes: u64,
    last_net_at: Option<Instant>,
    last_proc_times: HashMap<u32, (u64, Instant)>,
    cpu_cores: f64,
    #[cfg(windows)]
    nvml: win_nvml::NvmlReader,
}

impl Default for SystemMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemMonitor {
    pub fn new() -> Self {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get() as f64)
            .unwrap_or(8.0);
        Self {
            cpu_hist: VecDeque::with_capacity(64),
            ram_hist: VecDeque::with_capacity(64),
            gpu_hist: VecDeque::with_capacity(64),
            net_down_hist: VecDeque::with_capacity(64),
            net_up_hist: VecDeque::with_capacity(64),
            last_rx_bytes: 0,
            last_tx_bytes: 0,
            last_net_at: None,
            last_proc_times: HashMap::new(),
            cpu_cores: cores,
            #[cfg(windows)]
            nvml: win_nvml::NvmlReader::try_load(),
        }
    }

    pub fn sample(
        &mut self,
        cpu_percent: u8,
        ram_percent: u8,
        ram_used_gb: f32,
        ram_total_gb: f32,
        ping_host: &str,
        ping_ms: Option<u32>,
        lan_ip: &str,
        lan_iface: &str,
        brightness: Option<u8>,
    ) -> MonitorSnapshot {
        #[cfg(windows)]
        let gpu = self.nvml.sample();
        #[cfg(not(windows))]
        let gpu = GpuTelemetry::default();

        let (net_down_mbps, net_up_mbps) = self.sample_network_mbps();
        let (disk_used_gb, disk_total_gb, disk_free_gb) = sample_system_disk();
        let top_processes = self.sample_top_processes();
        let vpn = sample_vpn_and_mac(lan_ip, lan_iface, &top_processes);

        push_ring(&mut self.cpu_hist, cpu_percent, 60);
        push_ring(&mut self.ram_hist, ram_percent, 60);
        push_ring(&mut self.gpu_hist, gpu.util_percent, 60);
        push_ring(&mut self.net_down_hist, net_down_mbps, 60);
        push_ring(&mut self.net_up_hist, net_up_mbps, 60);

        MonitorSnapshot {
            cpu_percent,
            ram_percent,
            ram_used_gb,
            ram_total_gb,
            gpu,
            net_down_mbps,
            net_up_mbps,
            disk_used_gb,
            disk_total_gb,
            disk_free_gb,
            ping_ms,
            ping_host: ping_host.to_string(),
            vpn,
            monitor_brightness: brightness,
            cpu_history: self.cpu_hist.iter().copied().collect(),
            ram_history: self.ram_hist.iter().copied().collect(),
            gpu_history: self.gpu_hist.iter().copied().collect(),
            net_down_history: self.net_down_hist.iter().copied().collect(),
            net_up_history: self.net_up_hist.iter().copied().collect(),
            top_processes,
        }
    }

    #[cfg(windows)]
    fn sample_network_mbps(&mut self) -> (f32, f32) {
        use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
        use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;

        let mut rx_total = 0u64;
        let mut tx_total = 0u64;
        unsafe {
            let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
            if GetIfTable2(&mut table).is_ok() && !table.is_null() {
                let count = (*table).NumEntries as usize;
                let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), count);
                for row in rows {
                    if row.OperStatus == IfOperStatusUp && row.Type != 24 {
                        // Exclude software loopback (type 24)
                        rx_total = rx_total.saturating_add(row.InOctets);
                        tx_total = tx_total.saturating_add(row.OutOctets);
                    }
                }
                FreeMibTable(table as *const core::ffi::c_void);
            }
        }

        let now = Instant::now();
        let res = if let Some(prev) = self.last_net_at {
            let dt = now.duration_since(prev).as_secs_f64().max(0.2);
            let drx = rx_total.saturating_sub(self.last_rx_bytes) as f64;
            let dtx = tx_total.saturating_sub(self.last_tx_bytes) as f64;
            let down = ((drx * 8.0) / (dt * 1_000_000.0)) as f32;
            let up = ((dtx * 8.0) / (dt * 1_000_000.0)) as f32;
            ((down * 10.0).round() / 10.0, (up * 10.0).round() / 10.0)
        } else {
            (0.0, 0.0)
        };
        self.last_rx_bytes = rx_total;
        self.last_tx_bytes = tx_total;
        self.last_net_at = Some(now);
        res
    }

    #[cfg(not(windows))]
    fn sample_network_mbps(&mut self) -> (f32, f32) {
        (0.0, 0.0)
    }

    #[cfg(windows)]
    fn sample_top_processes(&mut self) -> Vec<ProcessEntry> {
        use windows::Win32::Foundation::{CloseHandle, FILETIME};
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        };
        use windows::Win32::System::ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        use windows::Win32::System::Threading::{
            GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };

        fn ft_u64(ft: FILETIME) -> u64 {
            ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
        }

        let now = Instant::now();
        let mut entries = Vec::new();
        let mut alive_pids = HashMap::new();

        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return entries;
            };
            let mut pe = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut pe).is_ok() {
                loop {
                    let pid = pe.th32ProcessID;
                    let len = pe
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(pe.szExeFile.len());
                    let name = String::from_utf16_lossy(&pe.szExeFile[..len]);

                    if pid > 4 {
                        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                            let mut mem = PROCESS_MEMORY_COUNTERS::default();
                            let ram_mb = if GetProcessMemoryInfo(
                                h,
                                &mut mem,
                                std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                            )
                            .is_ok()
                            {
                                (mem.WorkingSetSize / (1024 * 1024)) as u32
                            } else {
                                0
                            };

                            let mut c = FILETIME::default();
                            let mut e = FILETIME::default();
                            let mut k = FILETIME::default();
                            let mut u = FILETIME::default();
                            let mut cpu_pct = 0.0f32;
                            if GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u).is_ok() {
                                let total_100ns = ft_u64(k).saturating_add(ft_u64(u));
                                if let Some(&(prev_100ns, prev_t)) = self.last_proc_times.get(&pid)
                                {
                                    let dt_100ns =
                                        now.duration_since(prev_t).as_secs_f64() * 10_000_000.0;
                                    if dt_100ns > 1.0 {
                                        let delta = total_100ns.saturating_sub(prev_100ns) as f64;
                                        let pct = (delta / (dt_100ns * self.cpu_cores)) * 100.0;
                                        cpu_pct = ((pct.clamp(0.0, 100.0) * 10.0).round() / 10.0)
                                            as f32;
                                    }
                                }
                                alive_pids.insert(pid, (total_100ns, now));
                            }
                            let _ = CloseHandle(h);

                            if ram_mb >= 10 || cpu_pct >= 0.5 {
                                entries.push(ProcessEntry {
                                    pid,
                                    killable: !is_protected_process(&name),
                                    name,
                                    cpu_percent: cpu_pct,
                                    ram_mb,
                                });
                            }
                        }
                    }

                    if Process32NextW(snap, &mut pe).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }

        self.last_proc_times = alive_pids;
        entries.sort_by(|a, b| {
            b.cpu_percent
                .partial_cmp(&a.cpu_percent)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.ram_mb.cmp(&a.ram_mb))
        });
        entries.truncate(18);
        entries
    }

    #[cfg(not(windows))]
    fn sample_top_processes(&mut self) -> Vec<ProcessEntry> {
        vec![]
    }
}

fn push_ring<T>(q: &mut VecDeque<T>, val: T, max_len: usize) {
    if q.len() >= max_len {
        q.pop_front();
    }
    q.push_back(val);
}

#[cfg(windows)]
fn sample_system_disk() -> (f32, f32, f32) {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::core::PCWSTR;
    let root: Vec<u16> = "C:\\\0".encode_utf16().collect();
    let mut free_avail = 0u64;
    let mut total = 0u64;
    let mut total_free = 0u64;
    unsafe {
        if GetDiskFreeSpaceExW(
            PCWSTR(root.as_ptr()),
            Some(&mut free_avail),
            Some(&mut total),
            Some(&mut total_free),
        )
        .is_ok()
        {
            let gb = 1024.0 * 1024.0 * 1024.0;
            let tot_gb = (total as f64 / gb) as f32;
            let free_gb = (total_free as f64 / gb) as f32;
            let used_gb = (tot_gb - free_gb).max(0.0);
            return (
                (used_gb * 10.0).round() / 10.0,
                (tot_gb * 10.0).round() / 10.0,
                (free_gb * 10.0).round() / 10.0,
            );
        }
    }
    (0.0, 0.0, 0.0)
}

#[cfg(not(windows))]
fn sample_system_disk() -> (f32, f32, f32) {
    (0.0, 0.0, 0.0)
}

fn sample_vpn_and_mac(lan_ip: &str, lan_iface: &str, procs: &[ProcessEntry]) -> VpnStatus {
    let netifas = local_ip_address::list_afinet_netifas().unwrap_or_default();
    let radmin_active = netifas.iter().any(|(n, ip)| {
        let l = n.to_ascii_lowercase();
        l.contains("radmin") || ip.to_string().starts_with("26.")
    });
    let zapret_active = netifas
        .iter()
        .any(|(n, _)| n.to_ascii_lowercase().contains("zapret"))
        || procs
            .iter()
            .any(|p| {
                let l = p.name.to_ascii_lowercase();
                l.contains("winws") || l.contains("zapret")
            });

    let mac_address = get_primary_mac_address().unwrap_or_default();
    VpnStatus {
        radmin_active,
        zapret_active,
        lan_ip: lan_ip.to_string(),
        lan_iface: lan_iface.to_string(),
        mac_address,
    }
}

/// Read the real hardware MAC address of the active Ethernet/Wi-Fi adapter for Wake-on-LAN.
#[cfg(windows)]
pub fn get_primary_mac_address() -> Option<String> {
    use windows::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_INCLUDE_PREFIX, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::AF_INET;

    unsafe {
        let mut size = 16 * 1024u32;
        let mut buf = vec![0u8; size as usize];
        let ret = GetAdaptersAddresses(
            AF_INET.0 as u32,
            GAA_FLAG_INCLUDE_PREFIX,
            None,
            Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
            &mut size,
        );
        if ret != 0 {
            return None;
        }
        let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !cur.is_null() {
            let adapter = &*cur;
            if adapter.OperStatus == IfOperStatusUp && adapter.PhysicalAddressLength == 6 {
                let name = adapter.FriendlyName.to_string().unwrap_or_default();
                let lower = name.to_ascii_lowercase();
                let is_virtual = lower.contains("radmin")
                    || lower.contains("zapret")
                    || lower.contains("virtual")
                    || lower.contains("wsl")
                    || lower.contains("vpn")
                    || lower.contains("loopback");
                if !is_virtual {
                    let mac = &adapter.PhysicalAddress[..6];
                    if mac.iter().any(|&b| b != 0) {
                        return Some(format!(
                            "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                            mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
                        ));
                    }
                }
            }
            cur = adapter.Next;
        }
    }
    None
}

#[cfg(not(windows))]
pub fn get_primary_mac_address() -> Option<String> {
    None
}

/// Measure live TCP latency in ms to `host` (e.g. `1.1.1.1` on port 443).
pub fn measure_ping_ms(host: &str) -> Option<u32> {
    use std::net::{TcpStream, ToSocketAddrs};
    let clean = host.trim();
    if clean.is_empty() {
        return None;
    }
    let addr_str = if clean.contains(':') {
        clean.to_string()
    } else {
        format!("{clean}:443")
    };
    let addr = addr_str.to_socket_addrs().ok()?.next()?;
    let start = Instant::now();
    TcpStream::connect_timeout(&addr, Duration::from_millis(900)).ok()?;
    Some(start.elapsed().as_millis().max(1) as u32)
}

/// Safely terminate a user process by PID (blocks critical Windows system processes).
pub fn kill_process_safe(pid: u32, expected_name: Option<&str>) -> Result<String> {
    if pid <= 4 || pid == std::process::id() {
        return Err(anyhow!("нельзя завершить критический системный процесс"));
    }
    if let Some(name) = expected_name {
        if is_protected_process(name) {
            return Err(anyhow!("процесс '{name}' защищён от завершения"));
        }
    }

    #[cfg(windows)]
    {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{
            OpenProcess, PROCESS_TERMINATE, TerminateProcess,
        };
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, false, pid)
                .map_err(|e| anyhow!("нет прав завершить PID {pid}: {e}"))?;
            let res = TerminateProcess(h, 1);
            let _ = CloseHandle(h);
            res.map_err(|e| anyhow!("ошибка TerminateProcess({pid}): {e}"))?;
        }
        Ok(format!(
            "Процесс {} (PID {pid}) завершён",
            expected_name.unwrap_or("app")
        ))
    }
    #[cfg(not(windows))]
    {
        Err(anyhow!("доступно только на Windows"))
    }
}

/// Dynamic NVML loader (`nvml.dll`) for zero-dependency NVIDIA GPU % / °C / VRAM telemetry.
#[cfg(windows)]
mod win_nvml {
    use super::GpuTelemetry;
    use std::ffi::CStr;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::core::{PCSTR, PCWSTR};

    #[repr(C)]
    struct NvmlUtilization {
        gpu: u32,
        memory: u32,
    }

    #[repr(C)]
    struct NvmlMemory {
        total: u64,
        free: u64,
        used: u64,
    }

    type FnInit = unsafe extern "C" fn() -> i32;
    type FnGetHandle = unsafe extern "C" fn(u32, *mut *mut core::ffi::c_void) -> i32;
    type FnGetName = unsafe extern "C" fn(*mut core::ffi::c_void, *mut i8, u32) -> i32;
    type FnGetUtil = unsafe extern "C" fn(*mut core::ffi::c_void, *mut NvmlUtilization) -> i32;
    type FnGetTemp = unsafe extern "C" fn(*mut core::ffi::c_void, u32, *mut u32) -> i32;
    type FnGetMem = unsafe extern "C" fn(*mut core::ffi::c_void, *mut NvmlMemory) -> i32;

    pub struct NvmlReader {
        device: *mut core::ffi::c_void,
        name: String,
        get_util: Option<FnGetUtil>,
        get_temp: Option<FnGetTemp>,
        get_mem: Option<FnGetMem>,
    }

    unsafe impl Send for NvmlReader {}
    unsafe impl Sync for NvmlReader {}

    impl NvmlReader {
        pub fn try_load() -> Self {
            let empty = Self {
                device: std::ptr::null_mut(),
                name: String::new(),
                get_util: None,
                get_temp: None,
                get_mem: None,
            };

            let candidates = [
                "nvml.dll",
                "C:\\Windows\\System32\\nvml.dll",
                "C:\\Program Files\\NVIDIA Corporation\\NVSMI\\nvml.dll",
            ];

            unsafe {
                let mut hmod = None;
                for path in candidates {
                    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
                    if let Ok(m) = LoadLibraryW(PCWSTR(wide.as_ptr())) {
                        hmod = Some(m);
                        break;
                    }
                }
                let Some(m) = hmod else {
                    return empty;
                };

                let init: Option<FnInit> =
                    GetProcAddress(m, PCSTR(b"nvmlInit_v2\0".as_ptr()))
                        .or_else(|| GetProcAddress(m, PCSTR(b"nvmlInit\0".as_ptr())))
                        .map(|f| std::mem::transmute(f));
                let get_handle: Option<FnGetHandle> =
                    GetProcAddress(m, PCSTR(b"nvmlDeviceGetHandleByIndex_v2\0".as_ptr()))
                        .or_else(|| {
                            GetProcAddress(m, PCSTR(b"nvmlDeviceGetHandleByIndex\0".as_ptr()))
                        })
                        .map(|f| std::mem::transmute(f));
                let get_name: Option<FnGetName> =
                    GetProcAddress(m, PCSTR(b"nvmlDeviceGetName\0".as_ptr()))
                        .map(|f| std::mem::transmute(f));
                let get_util: Option<FnGetUtil> =
                    GetProcAddress(m, PCSTR(b"nvmlDeviceGetUtilizationRates\0".as_ptr()))
                        .map(|f| std::mem::transmute(f));
                let get_temp: Option<FnGetTemp> =
                    GetProcAddress(m, PCSTR(b"nvmlDeviceGetTemperature\0".as_ptr()))
                        .map(|f| std::mem::transmute(f));
                let get_mem: Option<FnGetMem> =
                    GetProcAddress(m, PCSTR(b"nvmlDeviceGetMemoryInfo\0".as_ptr()))
                        .map(|f| std::mem::transmute(f));

                let (Some(init), Some(get_handle)) = (init, get_handle) else {
                    return empty;
                };
                if init() != 0 {
                    return empty;
                }
                let mut dev = std::ptr::null_mut();
                if get_handle(0, &mut dev) != 0 || dev.is_null() {
                    return empty;
                }

                let mut name = "NVIDIA GPU".to_string();
                if let Some(f) = get_name {
                    let mut buf = [0i8; 96];
                    if f(dev, buf.as_mut_ptr(), 96) == 0 {
                        if let Ok(s) = CStr::from_ptr(buf.as_ptr()).to_str() {
                            if !s.trim().is_empty() {
                                name = s.trim().to_string();
                            }
                        }
                    }
                }

                Self {
                    device: dev,
                    name,
                    get_util,
                    get_temp,
                    get_mem,
                }
            }
        }

        pub fn sample(&self) -> GpuTelemetry {
            if self.device.is_null() {
                return GpuTelemetry::default();
            }
            let mut util_percent = 0u8;
            let mut temp_c = 0u8;
            let mut vram_used_mb = 0u32;
            let mut vram_total_mb = 0u32;

            unsafe {
                if let Some(f) = self.get_util {
                    let mut u = NvmlUtilization { gpu: 0, memory: 0 };
                    if f(self.device, &mut u) == 0 {
                        util_percent = u.gpu.min(100) as u8;
                    }
                }
                if let Some(f) = self.get_temp {
                    let mut t = 0u32;
                    // 0 = NVML_TEMPERATURE_GPU
                    if f(self.device, 0, &mut t) == 0 {
                        temp_c = t.min(130) as u8;
                    }
                }
                if let Some(f) = self.get_mem {
                    let mut m = NvmlMemory {
                        total: 0,
                        free: 0,
                        used: 0,
                    };
                    if f(self.device, &mut m) == 0 {
                        vram_used_mb = (m.used / (1024 * 1024)) as u32;
                        vram_total_mb = (m.total / (1024 * 1024)) as u32;
                    }
                }
            }

            GpuTelemetry {
                available: true,
                name: self.name.clone(),
                util_percent,
                temp_c,
                vram_used_mb,
                vram_total_mb,
            }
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
        assert!(!is_protected_process("chrome.exe"));
    }
}
