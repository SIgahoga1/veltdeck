use crate::util::{hidden_cmd, lock_or_recover};
use anyhow::{Context, Result, anyhow};
use qrcode::{Color, QrCode};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AdbDevice { pub serial: String, pub state: String, pub model: String }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LanCandidate { pub iface: String, pub ip: String, pub is_vpn_or_virtual: bool }

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ConnectionSnapshot {
    pub port: u16, pub wifi_ip: Option<String>, pub wifi_iface: Option<String>,
    pub lan_candidates: Vec<LanCandidate>, pub wifi_url: String, pub usb_url: String,
    pub adb_available: bool, pub usb_devices: Vec<AdbDevice>, pub usb_bridge_active: bool,
    pub usb_status_note: String, pub radmin_detected: bool, pub zapret_detected: bool,
}

#[derive(Debug, Clone)]
pub struct QrMatrix { pub size: usize, pub modules: Vec<bool> }

impl QrMatrix {
    pub fn generate(text: &str) -> Result<Self> {
        let code = QrCode::new(text.as_bytes()).map_err(|e| anyhow!("QR error: {e}"))?;
        Ok(Self {
            size: code.width(),
            modules: code.to_colors().into_iter().map(|c| c == Color::Dark).collect(),
        })
    }
    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        self.modules.get(y * self.size + x).copied().unwrap_or(false)
    }
}

const VIRTUAL_KEYWORDS: &[&str] = &[
    "radmin", "zapret", "netzapret", "wintun", "wireguard", "zerotier", "tailscale", "hamachi",
    "vethernet", "wsl", "docker", "virtualbox", "vmware", "hyper-v", "teredo", "isatap",
    "openvpn", "nord", "proton", "clash", "sing-box", "outline", "tun", "tap", "vpn", "loopback",
    "bluetooth",
];

fn is_virtual_name(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    VIRTUAL_KEYWORDS.iter().any(|k| l.contains(k))
}

fn score_iface(name: &str, ip: Ipv4Addr) -> i32 {
    if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() {
        return -10_000;
    }
    let o = ip.octets();
    let mut score = if o[0] == 192 && o[1] == 168 { 400 }
        else if o[0] == 10 { 250 }
        else if o[0] == 172 && (16..=31).contains(&o[1]) { 120 }
        else { -600 };
    let l = name.to_ascii_lowercase();
    if is_virtual_name(&l) { score -= 1000; }
    if ["wi-fi", "wifi", "wlan", "беспровод"].iter().any(|k| l.contains(k)) { score += 220; }
    else if l.contains("ethernet") || l.contains("локальн") { score += 180; }
    score
}

pub fn rank_lan_candidates(raw: Vec<(String, IpAddr)>) -> Vec<LanCandidate> {
    let mut scored: Vec<(i32, LanCandidate)> = raw
        .into_iter()
        .filter_map(|(iface, ip)| {
            let IpAddr::V4(v4) = ip else { return None };
            if v4.is_loopback() || v4.is_link_local() || v4.is_unspecified() { return None; }
            let sc = score_iface(&iface, v4);
            Some((sc, LanCandidate {
                is_vpn_or_virtual: is_virtual_name(&iface) || sc < 0,
                iface,
                ip: v4.to_string(),
            }))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.ip.cmp(&b.1.ip)));
    scored.into_iter().map(|(_, c)| c).collect()
}

/// Single-process ADB probe (eliminates redundant `adb version` spawn).
fn probe_adb_devices() -> (bool, Vec<AdbDevice>) {
    let Ok(out) = hidden_cmd("adb").args(["devices", "-l"]).output() else {
        return (false, vec![]);
    };
    if !out.status.success() {
        return (true, vec![]);
    }
    let devices = String::from_utf8_lossy(&out.stdout)
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let serial = parts.next()?.to_string();
            let state = parts.next()?.to_string();
            let model = parts
                .find_map(|p| p.strip_prefix("model:"))
                .unwrap_or("Android")
                .replace('_', " ");
            Some(AdbDevice { serial, state, model })
        })
        .collect();
    (true, devices)
}

static BRIDGED_SERIALS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

pub fn setup_adb_reverse(port: u16, devices: &[AdbDevice], force: bool) -> Result<String> {
    let ready: Vec<&AdbDevice> = devices.iter().filter(|d| d.state == "device").collect();
    if ready.is_empty() {
        if let Some(u) = devices.iter().find(|d| d.state == "unauthorized") {
            return Err(anyhow!("Подтвердите отладку по USB на телефоне {}", u.serial));
        }
        return Err(anyhow!("Android по USB не найден. Подключите кабель или используйте Wi-Fi"));
    }
    let serials: Vec<String> = ready.iter().map(|d| d.serial.clone()).collect();
    let cache = BRIDGED_SERIALS.get_or_init(|| Mutex::new(Vec::new()));
    if !force && *lock_or_recover(cache) == serials {
        return Ok(format!("USB-мост активен ({} устр.)", ready.len()));
    }

    let spec = format!("tcp:{port}");
    let mut bridged = Vec::new();
    for dev in ready {
        if hidden_cmd("adb").args(["-s", &dev.serial, "reverse", &spec, &spec]).output().map(|o| o.status.success()).unwrap_or(false) {
            bridged.push(format!("{} ({})", dev.model, dev.serial));
        }
    }
    if bridged.is_empty() {
        return Err(anyhow!("не удалось пробросить порт через adb reverse"));
    }
    *lock_or_recover(cache) = serials;
    Ok(format!("USB-мост активен: {}", bridged.join(", ")))
}

pub fn open_deck_on_android_usb(port: u16) -> Result<String> {
    let (_, devices) = probe_adb_devices();
    let status = setup_adb_reverse(port, &devices, true)?;
    let target = devices.iter().find(|d| d.state == "device").ok_or_else(|| anyhow!("нет готового USB-устройства"))?;
    let url = format!("http://localhost:{port}/?mode=usb");
    let out = hidden_cmd("adb")
        .args(["-s", &target.serial, "shell", "am", "start", "-a", "android.intent.action.VIEW", "-d", &url])
        .output()
        .context("ошибка запуска браузера на Android")?;
    if !out.status.success() {
        return Err(anyhow!("ADB open error: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(format!("{status} · Открыто на Android"))
}

pub fn scan_connection_snapshot(port: u16, preferred_ip: Option<&str>, auto_bridge_usb: bool) -> ConnectionSnapshot {
    let raw = local_ip_address::list_afinet_netifas().unwrap_or_default();
    let radmin_detected = raw.iter().any(|(n, ip)| n.to_ascii_lowercase().contains("radmin") || ip.to_string().starts_with("26."));
    let zapret_detected = raw.iter().any(|(n, _)| n.to_ascii_lowercase().contains("zapret"));
    let lan_candidates = rank_lan_candidates(raw);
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
    let (adb_available, usb_devices) = probe_adb_devices();
    if usb_devices.is_empty()
        && let Some(c) = BRIDGED_SERIALS.get()
    {
        lock_or_recover(c).clear();
    }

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
        match setup_adb_reverse(port, &usb_devices, false) {
            Ok(msg) => { usb_bridge_active = true; usb_status_note = msg; }
            Err(e) => { usb_status_note = e.to_string(); }
        }
    }

    ConnectionSnapshot {
        port, wifi_ip, wifi_iface, lan_candidates, wifi_url,
        usb_url: format!("http://localhost:{port}/?mode=usb"),
        adb_available, usb_devices, usb_bridge_active, usb_status_note,
        radmin_detected, zapret_detected,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_and_lan_ranker_work_accurately() {
        let qr = QrMatrix::generate("http://192.168.0.155:8787/?mode=wifi").unwrap();
        assert!(qr.size >= 21 && qr.modules.len() == qr.size * qr.size);
        let ranked = rank_lan_candidates(vec![
            ("netzapret0".into(), IpAddr::V4(Ipv4Addr::new(172, 19, 0, 1))),
            ("Radmin VPN".into(), IpAddr::V4(Ipv4Addr::new(26, 217, 244, 132))),
            ("Ethernet".into(), IpAddr::V4(Ipv4Addr::new(192, 168, 0, 155))),
        ]);
        assert_eq!(ranked[0].ip, "192.168.0.155");
        assert!(ranked.iter().find(|c| c.ip == "26.217.244.132").unwrap().is_vpn_or_virtual);
    }
}
