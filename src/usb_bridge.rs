use anyhow::{Context, Result, anyhow};
use qrcode::{Color, QrCode};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AdbDevice {
    pub serial: String,
    pub state: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ConnectionSnapshot {
    pub port: u16,
    pub wifi_ip: Option<String>,
    pub wifi_url: String,
    pub usb_url: String,
    pub adb_available: bool,
    pub usb_devices: Vec<AdbDevice>,
    pub usb_bridge_active: bool,
    pub usb_status_note: String,
}

#[derive(Debug, Clone)]
pub struct QrMatrix {
    pub size: usize,
    pub modules: Vec<bool>,
}

impl QrMatrix {
    pub fn generate(text: &str) -> Result<Self> {
        let code = QrCode::new(text.as_bytes())
            .map_err(|e| anyhow!("failed to build QR code: {e}"))?;
        let size = code.width();
        let modules = code
            .to_colors()
            .into_iter()
            .map(|c| c == Color::Dark)
            .collect();
        Ok(Self { size, modules })
    }

    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        self.modules.get(y * self.size + x).copied().unwrap_or(false)
    }
}

pub fn discover_wifi_ip() -> Option<String> {
    if let Ok(ip) = local_ip_address::local_ip() {
        if let IpAddr::V4(v4) = ip {
            if !v4.is_loopback() && !v4.is_link_local() {
                return Some(v4.to_string());
            }
        }
    }
    if let Ok(ifaces) = local_ip_address::list_afinet_netifas() {
        for (_name, ip) in ifaces {
            if let IpAddr::V4(v4) = ip {
                if !v4.is_loopback() && !v4.is_link_local() {
                    return Some(v4.to_string());
                }
            }
        }
    }
    None
}

fn adb_cmd() -> Command {
    let mut cmd = Command::new("adb");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

pub fn check_adb_available() -> bool {
    adb_cmd().arg("version").output().map(|o| o.status.success()).unwrap_or(false)
}

pub fn list_adb_devices() -> Vec<AdbDevice> {
    let Ok(out) = adb_cmd().args(["devices", "-l"]).output() else {
        return vec![];
    };
    if !out.status.success() {
        return vec![];
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut devices = Vec::new();
    for line in stdout.lines().skip(1) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(serial) = parts.next() else { continue };
        let Some(state) = parts.next() else { continue };
        let model = parts
            .find_map(|p| p.strip_prefix("model:"))
            .unwrap_or("Android")
            .replace('_', " ");
        devices.push(AdbDevice {
            serial: serial.to_string(),
            state: state.to_string(),
            model,
        });
    }
    devices
}

pub fn setup_adb_reverse(port: u16) -> Result<String> {
    let devices = list_adb_devices();
    let ready: Vec<&AdbDevice> = devices.iter().filter(|d| d.state == "device").collect();
    if ready.is_empty() {
        if let Some(unauth) = devices.iter().find(|d| d.state == "unauthorized") {
            return Err(anyhow!(
                "Телефон {} подключён, но нужно подтвердить отладку по USB на экране Android",
                unauth.serial
            ));
        }
        return Err(anyhow!(
            "Android по USB не найден. Подключите кабель и включите «Отладка по USB» (или используйте USB-модем / Wi-Fi)"
        ));
    }

    let spec = format!("tcp:{port}");
    let mut bridged = Vec::new();
    for dev in ready {
        let out = adb_cmd()
            .args(["-s", &dev.serial, "reverse", &spec, &spec])
            .output()
            .context("ошибка запуска adb reverse")?;
        if out.status.success() {
            bridged.push(format!("{} ({})", dev.model, dev.serial));
        }
    }

    if bridged.is_empty() {
        return Err(anyhow!("не удалось пробросить порт через adb reverse"));
    }

    Ok(format!("USB-мост активен: {}", bridged.join(", ")))
}

pub fn open_deck_on_android_usb(port: u16) -> Result<String> {
    let status = setup_adb_reverse(port)?;
    let url = format!("http://localhost:{port}/?mode=usb");
    let devices = list_adb_devices();
    let target = devices
        .iter()
        .find(|d| d.state == "device")
        .ok_or_else(|| anyhow!("нет готового USB-устройства"))?;

    let out = adb_cmd()
        .args([
            "-s",
            &target.serial,
            "shell",
            "am",
            "start",
            "-a",
            "android.intent.action.VIEW",
            "-d",
            &url,
        ])
        .output()
        .context("ошибка запуска браузера на Android")?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("ADB open error: {}", err.trim()));
    }

    Ok(format!("{status} · Открыто на Android"))
}

pub fn scan_connection_snapshot(port: u16, auto_bridge_usb: bool) -> ConnectionSnapshot {
    let wifi_ip = discover_wifi_ip();
    let wifi_url = match &wifi_ip {
        Some(ip) => format!("http://{ip}:{port}/?mode=wifi"),
        None => format!("http://127.0.0.1:{port}/?mode=wifi"),
    };
    let usb_url = format!("http://localhost:{port}/?mode=usb");
    let adb_available = check_adb_available();
    let usb_devices = if adb_available {
        list_adb_devices()
    } else {
        vec![]
    };

    let mut usb_bridge_active = false;
    let mut usb_status_note = if !adb_available {
        "ADB не найден — доступен Wi-Fi или USB-модем".into()
    } else if usb_devices.is_empty() {
        "Подключите Android по USB (или сканируйте QR по Wi-Fi)".into()
    } else if usb_devices.iter().any(|d| d.state == "unauthorized") {
        "Подтвердите запрос «Отладка по USB» на экране телефона".into()
    } else {
        "Android найден по USB".into()
    };

    if auto_bridge_usb && usb_devices.iter().any(|d| d.state == "device") {
        match setup_adb_reverse(port) {
            Ok(msg) => {
                usb_bridge_active = true;
                usb_status_note = msg;
            }
            Err(e) => {
                usb_status_note = e.to_string();
            }
        }
    }

    ConnectionSnapshot {
        port,
        wifi_ip,
        wifi_url,
        usb_url,
        adb_available,
        usb_devices,
        usb_bridge_active,
        usb_status_note,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_matrix_builds_for_local_url() {
        let qr = QrMatrix::generate("http://192.168.1.50:8787/?mode=wifi").unwrap();
        assert!(qr.size >= 21);
        assert_eq!(qr.modules.len(), qr.size * qr.size);
    }
}
