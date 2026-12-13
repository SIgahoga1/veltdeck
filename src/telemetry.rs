use crate::audio;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SystemTelemetry {
    pub cpu_percent: u8,
    pub ram_percent: u8,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub gpu_util: u8,
    pub gpu_temp_c: u8,
    pub mic_muted: bool,
    pub mic_peak: u8,
    pub speaker_muted: bool,
    pub speaker_volume: u8,
    pub recording_active: bool,
    pub recording_seconds: u64,
    pub replay_active: bool,
    pub replay_buffered_sec: u32,
    pub replay_max_sec: u32,
    pub replay_ram_mb: u32,
    pub obs_recording: bool,
    pub shutdown_remaining_sec: Option<u64>,
    pub active_window_process: String,
}

#[derive(Default)]
pub struct TelemetrySampler {
    last_idle: u64,
    last_kernel: u64,
    last_user: u64,
    initialized: bool,
}

impl TelemetrySampler {
    pub fn sample(
        &mut self,
        recording_active: bool,
        recording_seconds: u64,
        obs_recording: bool,
        replay_active: bool,
        replay_buffered_sec: u32,
        replay_max_sec: u32,
        replay_ram_mb: u32,
        mic_peak: u8,
        gpu_util: u8,
        gpu_temp_c: u8,
        shutdown_remaining_sec: Option<u64>,
        active_window_process: String,
    ) -> SystemTelemetry {
        let cpu_percent = self.sample_cpu();
        let (ram_percent, ram_used_gb, ram_total_gb) = sample_memory();
        let audio = audio::get_audio_state();

        SystemTelemetry {
            cpu_percent,
            ram_percent,
            ram_used_gb,
            ram_total_gb,
            gpu_util,
            gpu_temp_c,
            mic_muted: audio.mic_muted,
            mic_peak,
            speaker_muted: audio.speaker_muted,
            speaker_volume: audio.speaker_volume,
            recording_active,
            recording_seconds,
            replay_active,
            replay_buffered_sec,
            replay_max_sec,
            replay_ram_mb,
            obs_recording,
            shutdown_remaining_sec,
            active_window_process,
        }
    }

    #[cfg(windows)]
    fn sample_cpu(&mut self) -> u8 {
        use windows::Win32::Foundation::FILETIME;
        use windows::Win32::System::Threading::GetSystemTimes;

        fn ft_to_u64(ft: FILETIME) -> u64 {
            ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
        }

        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_err() {
            return 0;
        }

        let cur_idle = ft_to_u64(idle);
        let cur_kernel = ft_to_u64(kernel);
        let cur_user = ft_to_u64(user);

        if !self.initialized {
            self.last_idle = cur_idle;
            self.last_kernel = cur_kernel;
            self.last_user = cur_user;
            self.initialized = true;
            return 0;
        }

        let d_idle = cur_idle.saturating_sub(self.last_idle);
        let d_kernel = cur_kernel.saturating_sub(self.last_kernel);
        let d_user = cur_user.saturating_sub(self.last_user);

        self.last_idle = cur_idle;
        self.last_kernel = cur_kernel;
        self.last_user = cur_user;

        let total = d_kernel.saturating_add(d_user);
        if total == 0 {
            return 0;
        }
        let busy = total.saturating_sub(d_idle);
        ((busy as f64 / total as f64) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8
    }

    #[cfg(not(windows))]
    fn sample_cpu(&mut self) -> u8 {
        0
    }
}

#[cfg(windows)]
fn sample_memory() -> (u8, f32, f32) {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut status) }.is_err() {
        return (0, 0.0, 0.0);
    }
    let total_gb = status.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0);
    let avail_gb = status.ullAvailPhys as f64 / (1024.0 * 1024.0 * 1024.0);
    let used_gb = (total_gb - avail_gb).max(0.0);
    (
        status.dwMemoryLoad.min(100) as u8,
        (used_gb * 10.0).round() as f32 / 10.0,
        (total_gb * 10.0).round() as f32 / 10.0,
    )
}

#[cfg(not(windows))]
fn sample_memory() -> (u8, f32, f32) {
    (0, 0.0, 0.0)
}
