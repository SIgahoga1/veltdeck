use anyhow::Result;

#[cfg(windows)]
mod win_ddc {
    use anyhow::{Result, anyhow};
    use windows::Win32::Devices::Display::{
        DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
        GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
    };
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};

    fn with_primary_monitor<T>(f: impl FnOnce(&PHYSICAL_MONITOR) -> Result<T>) -> Result<T> {
        unsafe {
            let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut count = 0u32;
            GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count)
                .map_err(|e| anyhow!("DDC/CI недоступен: {e}"))?;
            if count == 0 {
                return Err(anyhow!("физические мониторы не найдены"));
            }
            let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
            GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors)
                .map_err(|e| anyhow!("ошибка чтения монитора: {e}"))?;
            let res = f(&monitors[0]);
            let _ = DestroyPhysicalMonitors(&monitors);
            res
        }
    }

    pub fn get_brightness() -> Option<u8> {
        with_primary_monitor(|mon| unsafe {
            let mut min_b = 0u32;
            let mut cur_b = 0u32;
            let mut max_b = 0u32;
            if GetMonitorBrightness(mon.hPhysicalMonitor, &mut min_b, &mut cur_b, &mut max_b) == 0 {
                return Err(anyhow!("монитор не поддерживает DDC/CI"));
            }
            let span = max_b.saturating_sub(min_b).max(1);
            let pct = (((cur_b.saturating_sub(min_b)) as f32 / span as f32) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8;
            Ok(pct)
        })
        .ok()
    }

    pub fn set_brightness(percent: u8) -> Result<u8> {
        let clamped = percent.min(100);
        with_primary_monitor(|mon| unsafe {
            let mut min_b = 0u32;
            let mut cur_b = 0u32;
            let mut max_b = 100u32;
            if GetMonitorBrightness(mon.hPhysicalMonitor, &mut min_b, &mut cur_b, &mut max_b) == 0 {
                return Err(anyhow!("монитор не поддерживает управление яркостью DDC/CI"));
            }
            let span = max_b.saturating_sub(min_b);
            let raw = min_b + ((span as f32 * (clamped as f32 / 100.0)).round() as u32);
            if SetMonitorBrightness(mon.hPhysicalMonitor, raw) == 0 {
                return Err(anyhow!("не удалось изменить яркость монитора"));
            }
            Ok(clamped)
        })
    }
}

pub fn get_brightness() -> Option<u8> {
    #[cfg(windows)]
    {
        win_ddc::get_brightness()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn set_brightness(percent: u8) -> Result<u8> {
    #[cfg(windows)]
    {
        win_ddc::set_brightness(percent)
    }
    #[cfg(not(windows))]
    {
        let _ = percent;
        Err(anyhow!("DDC/CI доступен только на Windows"))
    }
}
