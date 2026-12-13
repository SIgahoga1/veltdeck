use crate::config::{RecorderQuality, RecorderSettings, ReplayBufferMode, ReplaySettings};
use crate::input;
use crate::util::{hidden_cmd, lock_or_recover};
use anyhow::{Context, Result, anyhow};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureCapabilities { pub ffmpeg_available: bool, pub encoder_name: String, pub audio_devices: Vec<String> }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ReplayStatus {
    pub active: bool, pub mode: String, pub buffered_seconds: u32, pub max_seconds: u32,
    pub ram_mb: u32, pub encoder: String, pub last_clip_path: Option<String>,
    pub last_clip_name: Option<String>, pub last_clip_game: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedClipInfo { pub path: String, pub filename: String, pub game_folder: String, pub duration_sec: u32, pub size_mb: f32, pub copied_to_clipboard: bool }

struct ActiveRec { child: Child, started_at: Instant, output_path: PathBuf }
struct RamChunk { bytes: Vec<u8>, duration_ms: u32 }
struct ReplayShared {
    ram_chunks: VecDeque<RamChunk>, disk_segments: VecDeque<PathBuf>, disk_dir: Option<PathBuf>,
    max_seconds: u32, mode: ReplayBufferMode, encoder: String,
    last_clip_path: Option<String>, last_clip_name: Option<String>, last_clip_game: Option<String>,
}
struct ActiveReplay { child: Child, stop_flag: Arc<AtomicBool>, reader: Option<std::thread::JoinHandle<()>> }

/// Unified FFmpeg Capture Engine: shared GPU hardware probe + MP4 Screen Recorder + Hybrid RAM/Disk Instant Replay.
pub struct CaptureEngine {
    caps: CaptureCapabilities,
    active_rec: Mutex<Option<ActiveRec>>,
    replay_shared: Arc<Mutex<ReplayShared>>,
    active_replay: Mutex<Option<ActiveReplay>>,
    replay_auto_started: AtomicBool,
}

impl CaptureEngine {
    pub fn new() -> Self {
        let caps = detect_capabilities();
        let encoder = caps.encoder_name.clone();
        Self {
            caps,
            active_rec: Mutex::new(None),
            replay_shared: Arc::new(Mutex::new(ReplayShared {
                ram_chunks: VecDeque::new(),
                disk_segments: VecDeque::new(),
                disk_dir: None,
                max_seconds: 300,
                mode: ReplayBufferMode::Ram,
                encoder,
                last_clip_path: None,
                last_clip_name: None,
                last_clip_game: None,
            })),
            active_replay: Mutex::new(None),
            replay_auto_started: AtomicBool::new(false),
        }
    }

    pub fn capabilities(&self) -> &CaptureCapabilities {
        &self.caps
    }

    // === Screen Recorder ===

    pub fn recording_status(&self) -> (bool, u64) {
        let mut g = lock_or_recover(&self.active_rec);
        if let Some(rec) = g.as_mut() {
            if rec.child.try_wait().ok().flatten().is_some() {
                *g = None;
                return (false, 0);
            }
            return (true, rec.started_at.elapsed().as_secs());
        }
        (false, 0)
    }

    pub fn toggle_recording(&self, settings: &RecorderSettings) -> Result<(bool, String)> {
        if self.recording_status().0 {
            Ok((false, self.stop_recording()?))
        } else {
            Ok((true, self.start_recording(settings)?))
        }
    }

    pub fn start_recording(&self, settings: &RecorderSettings) -> Result<String> {
        let mut g = lock_or_recover(&self.active_rec);
        if g.is_some() {
            return Ok("Запись экрана уже идёт".into());
        }
        if !self.caps.ffmpeg_available {
            return Err(anyhow!("ffmpeg не найден (winget install Gyan.FFmpeg)"));
        }

        let out_dir = resolve_output_dir(&settings.output_dir);
        std::fs::create_dir_all(&out_dir)?;
        let output_path = out_dir.join(format!(
            "VeltDeck_{}.mp4",
            Local::now().format("%Y-%m-%d_%H-%M-%S")
        ));
        let fps = settings.fps.clamp(15, 60);

        let mut cmd = hidden_cmd("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "gdigrab", "-framerate", &fps.to_string(), "-draw_mouse", "1", "-i", "desktop"]);
        let has_mic = attach_audio_inputs(&mut cmd, &self.caps.audio_devices, settings.record_mic, &settings.mic_device, false) > 0;
        apply_encoder_args(&mut cmd, &self.caps.encoder_name, settings.quality, None);
        cmd.args(["-pix_fmt", "yuv420p"]);
        if has_mic { cmd.args(["-c:a", "aac", "-b:a", "160k"]); }
        cmd.args(["-movflags", "+faststart"]).arg(&output_path);
        cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        *g = Some(ActiveRec { child: cmd.spawn().context("не удалось запустить ffmpeg")?, started_at: Instant::now(), output_path });
        Ok(format!("Запись экрана начата ({fps} FPS · {})", self.caps.encoder_name))
    }

    pub fn stop_recording(&self) -> Result<String> {
        let Some(mut rec) = lock_or_recover(&self.active_rec).take() else {
            return Ok("Запись не активна".into());
        };
        stop_ffmpeg_gracefully(&mut rec.child, Duration::from_secs(4));
        let name = rec.output_path.file_name().and_then(|s| s.to_str()).unwrap_or("recording.mp4");
        Ok(format!("Запись сохранена ({}с): {name}", rec.started_at.elapsed().as_secs()))
    }

    // === Hybrid RAM/Disk Instant Replay ===

    pub fn is_replay_active(&self) -> bool {
        let mut g = lock_or_recover(&self.active_replay);
        if let Some(a) = g.as_mut() {
            if a.child.try_wait().ok().flatten().is_some() {
                *g = None;
                return false;
            }
            return true;
        }
        false
    }

    pub fn was_replay_auto_started(&self) -> bool {
        self.replay_auto_started.load(Ordering::Relaxed)
    }

    pub fn replay_status(&self) -> ReplayStatus {
        let active = self.is_replay_active();
        let sh = lock_or_recover(&self.replay_shared);
        let (buffered_seconds, ram_mb) = match sh.mode {
            ReplayBufferMode::Ram => {
                let ms: u64 = sh.ram_chunks.iter().map(|c| c.duration_ms as u64).sum();
                let bytes: usize = sh.ram_chunks.iter().map(|c| c.bytes.len()).sum();
                ((ms / 1000).min(sh.max_seconds as u64) as u32, (bytes / (1024 * 1024)) as u32)
            }
            ReplayBufferMode::Disk => (((sh.disk_segments.len() as u32) * 10).min(sh.max_seconds), 0),
        };
        ReplayStatus {
            active,
            mode: if sh.mode == ReplayBufferMode::Ram { "RAM".into() } else { "DISK".into() },
            buffered_seconds,
            max_seconds: sh.max_seconds,
            ram_mb,
            encoder: sh.encoder.clone(),
            last_clip_path: sh.last_clip_path.clone(),
            last_clip_name: sh.last_clip_name.clone(),
            last_clip_game: sh.last_clip_game.clone(),
        }
    }

    pub fn toggle_replay(&self, settings: &ReplaySettings) -> Result<(bool, String)> {
        if self.is_replay_active() {
            Ok((false, self.stop_replay()?))
        } else {
            Ok((true, self.start_replay(settings, false)?))
        }
    }

    pub fn start_replay(&self, settings: &ReplaySettings, is_auto: bool) -> Result<String> {
        let mut g = lock_or_recover(&self.active_replay);
        if let Some(a) = g.as_mut() {
            if a.child.try_wait().ok().flatten().is_none() {
                return Ok("Буфер Instant Replay уже работает".into());
            }
            *g = None;
        }
        if !self.caps.ffmpeg_available {
            return Err(anyhow!("ffmpeg не найден для Instant Replay"));
        }

        let max_seconds = settings.duration_sec.clamp(30, 600);
        let fps = settings.fps.clamp(24, 60);
        let mode = settings.buffer_mode;
        {
            let mut sh = lock_or_recover(&self.replay_shared);
            sh.ram_chunks.clear();
            sh.disk_segments.clear();
            sh.max_seconds = max_seconds;
            sh.mode = mode;
        }

        let stop_flag = Arc::new(AtomicBool::new(false));
        let mut cmd = base_desktop_cmd(fps);
        let audio_cnt = attach_audio_inputs(
            &mut cmd,
            &self.caps.audio_devices,
            settings.record_mic,
            &settings.mic_device,
            settings.record_system_audio,
        );
        apply_encoder_args(&mut cmd, &self.caps.encoder_name, settings.quality, Some(fps * 2));
        cmd.args(["-pix_fmt", "yuv420p"]);
        if audio_cnt > 0 {
            cmd.args(["-c:a", "aac", "-b:a", "128k"]);
        }

        let active = match mode {
            ReplayBufferMode::Ram => {
                cmd.args(["-f", "mpegts", "pipe:1"]);
                cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
                let mut child = cmd.spawn().context("не удалось запустить Instant Replay (RAM)")?;
                let mut stdout = child.stdout.take().ok_or_else(|| anyhow!("stdout pipe недоступен"))?;
                let shared_c = self.replay_shared.clone();
                let stop_c = stop_flag.clone();
                let reader = std::thread::Builder::new()
                    .name("veltdeck-replay-ram".into())
                    .spawn(move || {
                        let mut buf = vec![0u8; 64 * 1024];
                        let mut acc = Vec::with_capacity(512 * 1024);
                        let mut t0 = Instant::now();
                        while !stop_c.load(Ordering::Relaxed) {
                            match stdout.read(&mut buf) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => {
                                    acc.extend_from_slice(&buf[..n]);
                                    let ms = t0.elapsed().as_millis() as u32;
                                    if ms >= 2000 || acc.len() >= 2 * 1024 * 1024 {
                                        // Align strictly on 188-byte MPEG-TS packet boundary (0x47 sync)!
                                        let cut = aligned_mpegts_cut_len(&acc);
                                        if cut >= 188 {
                                            let tail = acc.split_off(cut);
                                            let finished = std::mem::replace(&mut acc, tail);
                                            t0 = Instant::now();
                                            let mut sh = lock_or_recover(&shared_c);
                                            sh.ram_chunks.push_back(RamChunk {
                                                bytes: finished,
                                                duration_ms: ms.max(500),
                                            });
                                            prune_ram_ring(&mut sh);
                                        }
                                    }
                                }
                            }
                        }
                    })
                    .ok();
                ActiveReplay { child, stop_flag, reader }
            }
            ReplayBufferMode::Disk => {
                let seg_dir = std::env::temp_dir().join("veltdeck_replay_ring");
                let _ = std::fs::remove_dir_all(&seg_dir);
                std::fs::create_dir_all(&seg_dir)?;
                lock_or_recover(&self.replay_shared).disk_dir = Some(seg_dir.clone());
                cmd.args(["-f", "segment", "-segment_time", "10", "-segment_format", "mpegts", "-reset_timestamps", "1"])
                    .arg(seg_dir.join("seg_%05d.ts"));
                cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
                let child = cmd.spawn().context("не удалось запустить Instant Replay (Disk)")?;
                let shared_c = self.replay_shared.clone();
                let stop_c = stop_flag.clone();
                let reader = std::thread::Builder::new()
                    .name("veltdeck-replay-disk".into())
                    .spawn(move || {
                        while !stop_c.load(Ordering::Relaxed) {
                            std::thread::sleep(Duration::from_secs(3));
                            refresh_disk_ring(&shared_c, &seg_dir);
                        }
                    })
                    .ok();
                ActiveReplay { child, stop_flag, reader }
            }
        };

        *g = Some(active);
        self.replay_auto_started.store(is_auto, Ordering::Relaxed);
        Ok(format!(
            "Instant Replay запущен ({} · {}с · {})",
            if mode == ReplayBufferMode::Ram { "RAM" } else { "Диск" },
            max_seconds,
            self.caps.encoder_name
        ))
    }

    pub fn stop_replay(&self) -> Result<String> {
        self.replay_auto_started.store(false, Ordering::Relaxed);
        let Some(mut act) = lock_or_recover(&self.active_replay).take() else {
            return Ok("Instant Replay уже остановлен".into());
        };
        act.stop_flag.store(true, Ordering::SeqCst);
        stop_ffmpeg_gracefully(&mut act.child, Duration::from_millis(900));
        if let Some(h) = act.reader.take() {
            let _ = h.join();
        }
        let mut sh = lock_or_recover(&self.replay_shared);
        sh.ram_chunks.clear();
        if let Some(dir) = sh.disk_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
        sh.disk_segments.clear();
        Ok("Instant Replay остановлен, буфер очищен".into())
    }

    pub fn save_clip(
        &self,
        settings: &ReplaySettings,
        requested_sec: Option<u32>,
        game_folder: Option<&str>,
    ) -> Result<SavedClipInfo> {
        if !self.is_replay_active() {
            return Err(anyhow!("Буфер Instant Replay выключен"));
        }
        let folder = sanitize_folder_name(game_folder.unwrap_or("Desktop"));
        let out_dir = resolve_output_dir(&settings.output_dir).join(&folder);
        std::fs::create_dir_all(&out_dir)?;
        let filename = format!("Clip_{}_{}.mp4", folder, Local::now().format("%Y-%m-%d_%H-%M-%S"));
        let output_path = out_dir.join(&filename);
        let target_sec = requested_sec.unwrap_or(settings.duration_sec).clamp(5, settings.duration_sec.max(30));

        // Snapshot buffer under minimal lock, then write temp file completely lock-free!
        let tmp_ts = std::env::temp_dir().join(format!("vd_clip_{}.ts", Local::now().timestamp_millis()));
        let (ram_picked, disk_picked, actual_sec) = {
            let sh = lock_or_recover(&self.replay_shared);
            match sh.mode {
                ReplayBufferMode::Ram => {
                    let mut picked = Vec::new();
                    let mut acc_ms = 0u64;
                    for c in sh.ram_chunks.iter().rev() {
                        picked.push(c.bytes.clone());
                        acc_ms += c.duration_ms as u64;
                        if acc_ms >= (target_sec as u64) * 1000 { break; }
                    }
                    if picked.is_empty() { return Err(anyhow!("Буфер ещё наполняется (подождите 2–3 сек)")); }
                    picked.reverse();
                    (picked, Vec::new(), ((acc_ms / 1000).max(1)) as u32)
                }
                ReplayBufferMode::Disk => {
                    let take_n = ((target_sec / 10) + 1) as usize;
                    let mut files: Vec<PathBuf> = sh.disk_segments.iter().rev().take(take_n).cloned().collect();
                    if files.is_empty() { return Err(anyhow!("Сегменты на диске ещё не готовы")); }
                    files.reverse();
                    let secs = ((files.len() as u32) * 10).max(1);
                    (Vec::new(), files, secs)
                }
            }
        };
        {
            let mut f = std::fs::File::create(&tmp_ts)?;
            for ch in &ram_picked { f.write_all(ch)?; }
            for p in &disk_picked { if let Ok(b) = std::fs::read(p) { f.write_all(&b)?; } }
        }

        // Zero-reencode remux MPEG-TS -> MP4 (-c copy)
        let ok = hidden_cmd("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
            .arg(&tmp_ts)
            .args(["-c", "copy", "-bsf:a", "aac_adtstoasc", "-movflags", "+faststart"])
            .arg(&output_path)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !ok {
            let retry = hidden_cmd("ffmpeg")
                .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
                .arg(&tmp_ts)
                .args(["-c", "copy", "-movflags", "+faststart"])
                .arg(&output_path)
                .output()
                .context("ошибка перепаковки клипа")?;
            if !retry.status.success() {
                let _ = std::fs::remove_file(&tmp_ts);
                return Err(anyhow!("не удалось сохранить клип: {}", String::from_utf8_lossy(&retry.stderr).trim()));
            }
        }
        let _ = std::fs::remove_file(&tmp_ts);
        self.finalize_clip(output_path, filename, folder, actual_sec, settings.copy_to_clipboard)
    }

    pub fn trim_last_clip(&self, last_seconds: u32, copy_cb: bool) -> Result<SavedClipInfo> {
        let (src, folder) = self.last_clip_src()?;
        let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("Clip");
        let name = format!("{stem}_{last_seconds}s.mp4");
        let dst = src.with_file_name(&name);
        let out = hidden_cmd("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-sseof", &format!("-{last_seconds}"), "-i"])
            .arg(&src)
            .args(["-c", "copy", "-movflags", "+faststart"])
            .arg(&dst)
            .output()?;
        if !out.status.success() {
            return Err(anyhow!("обрезка не удалась: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        self.finalize_clip(dst, name, folder, last_seconds, copy_cb)
    }

    pub fn compress_last_clip_under_mb(&self, target_mb: f32, copy_cb: bool) -> Result<SavedClipInfo> {
        let (src, folder) = self.last_clip_src()?;
        let dur = probe_duration(&src).unwrap_or(30.0).max(1.0);
        let kbps = (((target_mb.max(2.0) * 0.92 * 8192.0) / dur) - 96.0).clamp(250.0, 6000.0) as u32;
        let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("Clip");
        let name = format!("{stem}_10MB.mp4");
        let dst = src.with_file_name(&name);
        let out = hidden_cmd("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
            .arg(&src)
            .args([
                "-vf", "scale='min(1280,iw)':-2", "-c:v", "libx264", "-preset", "veryfast",
                "-b:v", &format!("{kbps}k"), "-maxrate", &format!("{}k", (kbps as f32 * 1.15) as u32),
                "-bufsize", &format!("{}k", kbps * 2), "-c:a", "aac", "-b:a", "96k", "-movflags", "+faststart",
            ])
            .arg(&dst)
            .output()?;
        if !out.status.success() {
            return Err(anyhow!("сжатие не удалось: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        self.finalize_clip(dst, name, folder, dur.round() as u32, copy_cb)
    }

    fn last_clip_src(&self) -> Result<(PathBuf, String)> {
        let sh = lock_or_recover(&self.replay_shared);
        let src = PathBuf::from(sh.last_clip_path.clone().ok_or_else(|| anyhow!("нет сохранённого клипа"))?);
        if !src.exists() {
            return Err(anyhow!("последний клип не найден на диске"));
        }
        Ok((src, sh.last_clip_game.clone().unwrap_or_else(|| "Desktop".into())))
    }

    fn finalize_clip(
        &self,
        path: PathBuf,
        filename: String,
        game_folder: String,
        duration_sec: u32,
        copy_cb: bool,
    ) -> Result<SavedClipInfo> {
        let size_mb = std::fs::metadata(&path).map(|m| m.len() as f32 / (1024.0 * 1024.0)).unwrap_or(0.0);
        let copied = copy_cb && input::copy_file_to_clipboard(&path).is_ok();
        let path_str = path.to_string_lossy().to_string();
        let mut sh = lock_or_recover(&self.replay_shared);
        sh.last_clip_path = Some(path_str.clone());
        sh.last_clip_name = Some(filename.clone());
        sh.last_clip_game = Some(game_folder.clone());
        Ok(SavedClipInfo {
            path: path_str,
            filename,
            game_folder,
            duration_sec,
            size_mb: (size_mb * 10.0).round() / 10.0,
            copied_to_clipboard: copied,
        })
    }

    pub fn stop_all(&self) {
        let _ = self.stop_recording();
        let _ = self.stop_replay();
    }
}

impl Drop for CaptureEngine {
    fn drop(&mut self) {
        self.stop_all();
    }
}

/// Align MPEG-TS byte slice strictly to 188-byte packet boundary starting with 0x47 sync byte.
pub fn aligned_mpegts_cut_len(buf: &[u8]) -> usize {
    if buf.len() < 188 {
        return 0;
    }
    // Find first 0x47 sync byte that aligns with another 0x47 188 bytes ahead
    let start = (0..buf.len().saturating_sub(188).min(376))
        .find(|&i| buf[i] == 0x47 && buf.get(i + 188) == Some(&0x47))
        .unwrap_or(0);
    let usable = buf.len().saturating_sub(start);
    let pkts = usable / 188;
    if pkts == 0 { 0 } else { start + pkts * 188 }
}

fn prune_ram_ring(sh: &mut ReplayShared) {
    let max_ms = (sh.max_seconds as u64) * 1000;
    let max_bytes: usize = 650 * 1024 * 1024;
    let mut ms: u64 = sh.ram_chunks.iter().map(|c| c.duration_ms as u64).sum();
    let mut bytes: usize = sh.ram_chunks.iter().map(|c| c.bytes.len()).sum();
    while sh.ram_chunks.len() > 2 && (ms > max_ms + 3000 || bytes > max_bytes) {
        if let Some(old) = sh.ram_chunks.pop_front() {
            ms = ms.saturating_sub(old.duration_ms as u64);
            bytes = bytes.saturating_sub(old.bytes.len());
        }
    }
}

fn refresh_disk_ring(shared: &Arc<Mutex<ReplayShared>>, dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("ts"))
        .collect();
    files.sort();
    let mut sh = lock_or_recover(shared);
    let keep = ((sh.max_seconds / 10) + 2) as usize;
    while files.len() > keep {
        let _ = std::fs::remove_file(files.remove(0));
    }
    sh.disk_segments = files.into_iter().collect();
}

fn stop_ffmpeg_gracefully(child: &mut Child, grace: Duration) {
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(b"q\n");
        let _ = stdin.flush();
    }
    let dl = Instant::now() + grace;
    while Instant::now() < dl {
        if child.try_wait().ok().flatten().is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn base_desktop_cmd(fps: u32) -> Command {
    let mut cmd = hidden_cmd("ffmpeg");
    cmd.args([
        "-hide_banner", "-loglevel", "error", "-y", "-f", "gdigrab",
        "-framerate", &fps.to_string(), "-draw_mouse", "1", "-i", "desktop",
    ]);
    cmd
}

fn attach_audio_inputs(
    cmd: &mut Command,
    devices: &[String],
    rec_mic: bool,
    mic_device: &str,
    rec_system: bool,
) -> usize {
    let mut count = 0usize;
    if rec_mic {
        let mic = if !mic_device.trim().is_empty() {
            Some(mic_device.trim().to_string())
        } else {
            devices
                .iter()
                .find(|d| {
                    let l = d.to_ascii_lowercase();
                    l.contains("mic") || l.contains("микроф") || l.contains("headset")
                })
                .or_else(|| devices.first())
                .cloned()
        };
        if let Some(m) = mic {
            cmd.args(["-f", "dshow", "-i", &format!("audio={m}")]);
            count += 1;
        }
    }
    if rec_system
        && let Some(lb) = devices.iter().find(|d| {
            let l = d.to_ascii_lowercase();
            l.contains("stereo mix")
                || l.contains("стерео микшер")
                || l.contains("cable output")
                || l.contains("virtual-audio-capturer")
        })
    {
        cmd.args(["-f", "dshow", "-i", &format!("audio={lb}")]);
        count += 1;
    }
    if count == 2 {
        cmd.args([
            "-filter_complex", "[1:a][2:a]amix=inputs=2:duration=longest:dropout_transition=2[aout]",
            "-map", "0:v", "-map", "[aout]",
        ]);
    }
    count
}

fn apply_encoder_args(cmd: &mut Command, encoder: &str, quality: RecorderQuality, gop: Option<u32>) {
    let q = match quality {
        RecorderQuality::High => ("19", "20", "19"),
        RecorderQuality::Medium => ("24", "25", "23"),
        RecorderQuality::Compact => ("29", "30", "28"),
    };
    match encoder {
        "h264_nvenc" => {
            cmd.args(["-c:v", "h264_nvenc", "-preset", "p3", "-rc", "vbr", "-cq", q.0, "-maxrate", "8M", "-bufsize", "16M"]);
        }
        "h264_amf" => {
            cmd.args(["-c:v", "h264_amf", "-quality", "balanced", "-qp_i", q.0, "-qp_p", q.0]);
        }
        "h264_qsv" => {
            cmd.args(["-c:v", "h264_qsv", "-global_quality", q.1]);
        }
        _ => {
            cmd.args(["-c:v", "libx264", "-preset", "ultrafast", "-crf", q.2]);
        }
    }
    if let Some(g) = gop {
        cmd.args(["-g", &g.to_string()]);
    }
}

pub fn resolve_output_dir(configured: &str) -> PathBuf {
    let trimmed = configured.trim();
    if !trimmed.is_empty() {
        return PathBuf::from(trimmed);
    }
    std::env::var("USERPROFILE")
        .map(|p| PathBuf::from(p).join("Videos").join("VeltDeck"))
        .unwrap_or_else(|_| PathBuf::from("Recordings"))
}

pub fn sanitize_folder_name(raw: &str) -> String {
    let cleaned: String = crate::util::clean_exe_stem(raw)
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ') { c } else { '_' })
        .collect();
    let t = cleaned.trim();
    if t.is_empty() { "Desktop".into() } else { t.into() }
}

fn probe_duration(path: &Path) -> Option<f32> {
    let out = hidden_cmd("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(path)
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().parse().ok()).flatten()
}

fn detect_capabilities() -> CaptureCapabilities {
    let available = hidden_cmd("ffmpeg").arg("-version").output().map(|o| o.status.success()).unwrap_or(false);
    if !available {
        return CaptureCapabilities { ffmpeg_available: false, encoder_name: "none".into(), audio_devices: vec![] };
    }
    let encoder_name = ["h264_nvenc", "h264_amf", "h264_qsv"]
        .into_iter()
        .find(|enc| {
            hidden_cmd("ffmpeg")
                .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=c=black:s=256x256:d=0.1", "-frames:v", "1", "-c:v", enc, "-f", "null", "-"])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        })
        .unwrap_or("libx264")
        .to_string();

    let mut devices = Vec::new();
    if let Ok(out) = hidden_cmd("ffmpeg").args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"]).output() {
        for line in String::from_utf8_lossy(&out.stderr).lines() {
            if line.contains("(audio)")
                && let Some(s) = line.find('"')
                && let Some(e) = line[s + 1..].find('"')
            {
                let name = &line[s + 1..s + 1 + e];
                if !name.is_empty() && !devices.iter().any(|d| d == name) {
                    devices.push(name.to_string());
                }
            }
        }
    }
    CaptureCapabilities { ffmpeg_available: true, encoder_name, audio_devices: devices }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mpegts_cut_aligns_strictly_to_188b_sync_packets() {
        let mut buf = vec![0u8; 400];
        buf[5] = 0x47;
        buf[5 + 188] = 0x47;
        assert_eq!(aligned_mpegts_cut_len(&buf), 5 + 376);
        assert_eq!(aligned_mpegts_cut_len(&[0u8; 100]), 0);
    }

    #[test]
    fn sanitize_game_names_cleanly() {
        assert_eq!(sanitize_folder_name("cs2.exe"), "cs2");
        assert_eq!(sanitize_folder_name("  Cyberpunk: 2077 "), "Cyberpunk_ 2077");
        assert_eq!(sanitize_folder_name(""), "Desktop");
    }
}
