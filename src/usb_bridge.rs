use anyhow::{Context, Result, anyhow};
use qrcode::{Color, QrCode};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr};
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LanCandidate {
    pub iface: String,
    pub ip: String,
    pub is_vpn_or_virtual: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ConnectionSnapshot {
    pub port: u16,
    pub wifi_ip: Option<String>,
    pub wifi_iface: Option<String>,
    pub lan_candidates: Vec<LanCandidate>,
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

fn is_virtual_or_vpn_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    const BLOCKLIST: &[&str] = &[
        "radmin",
        "zapret",
        "netzapret",
        "wintun",
        "wireguard",
        "zerotier",
        "tailscale",
        "hamachi",
        "vethernet",
        "wsl",
        "docker",
        "virtualbox",
        "vmware",
        "hyper-v",
        "teredo",
        "isatap",
        "openvpn",
        "nord",
        "proton",
        "clash",
        "sing-box",
        "outline",
        "tun",
        "tap",
        "vpn",
        "loopback",
        "bluetooth",
    ];
    BLOCKLIST.iter().any(|kw| lower.contains(kw))
}

fn score_ipv4_interface(name: &str, ip: Ipv4Addr) -> i32 {
    if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() {
        return -10_000;
    }
    let octets = ip.octets();
    let mut score = 0;

    // Strongly prefer real private LAN subnets (RFC1918)
    if octets[0] == 192 && octets[1] == 168 {
        score += 400;
    } else if octets[0] == 10 {
        score += 250;
    } else if octets[0] == 172 && (16..=31).contains(&octets[1]) {
        score += 120;
    } else {
        // Non-RFC1918 (e.g., Radmin VPN 26.x.x.x or CGNAT 100.64.x.x)
        score -= 600;
    }

    let lower = name.to_ascii_lowercase();
    if is_virtual_or_vpn_name(&lower) {
        score -= 1000;
    }
    if lower.contains("wi-fi")
        || lower.contains("wifi")
        || lower.contains("wlan")
        || lower.contains("беспровод")
    {
        score += 220;
    } else if lower.contains("ethernet") || lower.contains("локальн") {
        score += 180;
    }

    score
}

pub fn rank_lan_candidates(raw: Vec<(String, IpAddr)>) -> Vec<LanCandidate> {
    let mut scored: Vec<(i32, LanCandidate)> = raw
        .into_iter()
        .filter_map(|(iface, ip)| {
            let IpAddr::V4(v4) = ip else {
                return None;
            };
            if v4.is_loopback() || v4.is_link_local() || v4.is_unspecified() {
                return None;
            }
            let score = score_ipv4_interface(&iface, v4);
            let is_vpn_or_virtual = is_virtual_or_vpn_name(&iface) || score < 0;
            Some((
                score,
                LanCandidate {
                    iface,
                    ip: v4.to_string(),
                    is_vpn_or_virtual,
                },
            ))
        })
        .collect();

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.ip.cmp(&b.1.ip)));
    scored.into_iter().map(|(_, c)| c).collect()
}

pub fn discover_lan_candidates() -> Vec<LanCandidate> {
    let raw = local_ip_address::list_afinet_netifas().unwrap_or_default();
    let mut ranked = rank_lan_candidates(raw);
    if ranked.is_empty() {
        if let Ok(IpAddr::V4(v4)) = local_ip_address::local_ip() {
            if !v4.is_loopback() && !v4.is_link_local() {
                ranked.push(LanCandidate {
                    iface: "LAN".into(),
                    ip: v4.to_string(),
                    is_vpn_or_virtual: false,
                });
            }
        }
    }
    ranked
}

fn adb_cmd() -> Command {
    let mut cmd = Command::new("adb");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

pub fn check_adb_available() -> bool {
    adb_cmd()
        .arg("version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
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
            "Android по USB не найден. Подключите кабель и включите «Отладка по USB» (или используйте Wi-Fi)"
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

pub fn scan_connection_snapshot(
    port: u16,
    preferred_ip: Option<&str>,
    auto_bridge_usb: bool,
) -> ConnectionSnapshot {
    let lan_candidates = discover_lan_candidates();
    let chosen = preferred_ip
        .and_then(|ip| lan_candidates.iter().find(|c| c.ip == ip))
        .or_else(|| lan_candidates.first())
        .cloned();

    let wifi_ip = chosen.as_ref().map(|c| c.ip.clone());
    let wifi_iface = chosen.as_ref().map(|c| c.iface.clone());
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
        "ADB не найден — доступен Wi-Fi".into()
    } else if usb_devices.is_empty() {
        "Подключите Android кабелем или сканируйте QR".into()
    } else if usb_devices.iter().any(|d| d.state == "unauthorized") {
        "Подтвердите запрос «Отладка по USB» на телефоне".into()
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
        wifi_iface,
        lan_candidates,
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
        let qr = QrMatrix::generate("http://192.168.0.155:8787/?mode=wifi").unwrap();
        assert!(qr.size >= 21);
        assert_eq!(qr.modules.len(), qr.size * qr.size);
    }

    #[test]
    fn lan_ranker_ignores_radmin_vpn_and_zapret() {
        let raw = vec![
            (
                "netzapret0".to_string(),
                IpAddr::V4(Ipv4Addr::new(172, 19, 0, 1)),
            ),
            (
                "Radmin VPN".to_string(),
                IpAddr::V4(Ipv4Addr::new(26, 217, 244, 132)),
            ),
            (
                "Ethernet".to_string(),
                IpAddr::V4(Ipv4Addr::new(192, 168, 0, 155)),
            ),
        ];
        let ranked = rank_lan_candidates(raw);
        assert_eq!(ranked[0].ip, "192.168.0.155");
        assert!(!ranked[0].is_vpn_or_virtual);
        assert!(ranked.iter().find(|c| c.ip == "26.217.244.132").unwrap().is_vpn_or_virtual);
    }
}
