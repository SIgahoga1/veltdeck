use crate::config::{RecorderQuality, ReplayBufferMode, ReplaySettings};
use crate::recorder::{RecorderCapabilities, resolve_output_dir};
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

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ReplayStatus {
    pub active: bool,
    pub mode: String,
    pub buffered_seconds: u32,
    pub max_seconds: u32,
    pub ram_mb: u32,
    pub encoder: String,
    pub last_clip_path: Option<String>,
    pub last_clip_name: Option<String>,
    pub last_clip_game: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedClipInfo {
    pub path: String,
    pub filename: String,
    pub game_folder: String,
    pub duration_sec: u32,
    pub size_mb: f32,
    pub copied_to_clipboard: bool,
}

struct RamChunk {
    bytes: Vec<u8>,
    created_at: Instant,
    duration_ms: u32,
}

struct DiskSegment {
    path: PathBuf,
    duration_sec: u32,
}

struct ReplayShared {
    ram_chunks: VecDeque<RamChunk>,
    disk_segments: VecDeque<DiskSegment>,
    disk_dir: Option<PathBuf>,
    max_seconds: u32,
    mode: ReplayBufferMode,
    encoder: String,
    last_clip_path: Option<String>,
    last_clip_name: Option<String>,
    last_clip_game: Option<String>,
}

struct ActiveReplay {
    child: Child,
    stop_flag: Arc<AtomicBool>,
    reader_handle: Option<std::thread::JoinHandle<()>>,
}

pub struct InstantReplayEngine {
    shared: Arc<Mutex<ReplayShared>>,
    active: Mutex<Option<ActiveReplay>>,
    auto_started: AtomicBool,
}

impl InstantReplayEngine {
    pub fn new(encoder: String) -> Self {
        Self {
            shared: Arc::new(Mutex::new(ReplayShared {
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
            active: Mutex::new(None),
            auto_started: AtomicBool::new(false),
        }
    }

    pub fn is_active(&self) -> bool {
        let mut guard = self.active.lock().unwrap();
        if let Some(a) = guard.as_mut() {
            if let Ok(Some(_)) = a.child.try_wait() {
                *guard = None;
                return false;
            }
            return true;
        }
        false
    }

    pub fn was_auto_started(&self) -> bool {
        self.auto_started.load(Ordering::Relaxed)
    }

    pub fn status(&self) -> ReplayStatus {
        let active = self.is_active();
        let sh = self.shared.lock().unwrap();
        let (buffered_seconds, ram_mb) = match sh.mode {
            ReplayBufferMode::Ram => {
                let total_ms: u64 = sh.ram_chunks.iter().map(|c| c.duration_ms as u64).sum();
                let total_bytes: usize = sh.ram_chunks.iter().map(|c| c.bytes.len()).sum();
                (
                    (total_ms / 1000).min(sh.max_seconds as u64) as u32,
                    (total_bytes / (1024 * 1024)) as u32,
                )
            }
            ReplayBufferMode::Disk => {
                let total_sec: u32 = sh.disk_segments.iter().map(|s| s.duration_sec).sum();
                (total_sec.min(sh.max_seconds), 0)
            }
        };
        ReplayStatus {
            active,
            mode: match sh.mode {
                ReplayBufferMode::Ram => "RAM".into(),
                ReplayBufferMode::Disk => "DISK".into(),
            },
            buffered_seconds,
            max_seconds: sh.max_seconds,
            ram_mb,
            encoder: sh.encoder.clone(),
            last_clip_path: sh.last_clip_path.clone(),
            last_clip_name: sh.last_clip_name.clone(),
            last_clip_game: sh.last_clip_game.clone(),
        }
    }

    pub fn toggle(
        &self,
        settings: &ReplaySettings,
        caps: &RecorderCapabilities,
    ) -> Result<(bool, String)> {
        if self.is_active() {
            let msg = self.stop()?;
            Ok((false, msg))
        } else {
            let msg = self.start(settings, caps, false)?;
            Ok((true, msg))
        }
    }

    pub fn start(
        &self,
        settings: &ReplaySettings,
        caps: &RecorderCapabilities,
        is_auto: bool,
    ) -> Result<String> {
        let mut active_guard = self.active.lock().unwrap();
        if let Some(a) = active_guard.as_mut() {
            if a.child.try_wait().ok().flatten().is_none() {
                return Ok("Буфер Instant Replay уже работает".into());
            }
            *active_guard = None;
        }

        if !caps.ffmpeg_available {
            return Err(anyhow!(
                "ffmpeg не найден. Установите его для встроенного Instant Replay"
            ));
        }

        let max_seconds = settings.duration_sec.clamp(30, 600);
        let fps = settings.fps.clamp(24, 60);
        let mode = settings.buffer_mode;

        {
            let mut sh = self.shared.lock().unwrap();
            sh.ram_chunks.clear();
            sh.disk_segments.clear();
            sh.max_seconds = max_seconds;
            sh.mode = mode;
            sh.encoder = caps.encoder_name.clone();
        }

        let stop_flag = Arc::new(AtomicBool::new(false));
        let mut cmd = ffmpeg_cmd();

        // Video capture: gdigrab desktop
        cmd.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "gdigrab",
            "-framerate",
            &fps.to_string(),
            "-draw_mouse",
            "1",
            "-i",
            "desktop",
        ]);

        // Optional audio: system loopback / mic via dshow if available
        let mut audio_inputs = 0usize;
        if settings.record_mic {
            let mic_name = if !settings.mic_device.trim().is_empty() {
                Some(settings.mic_device.trim().to_string())
            } else {
                caps.audio_devices
                    .iter()
                    .find(|d| {
                        let l = d.to_ascii_lowercase();
                        l.contains("mic") || l.contains("микроф") || l.contains("headset")
                    })
                    .or_else(|| caps.audio_devices.first())
                    .cloned()
            };
            if let Some(mic) = mic_name {
                cmd.args(["-f", "dshow", "-i", &format!("audio={mic}")]);
                audio_inputs += 1;
            }
        }
        if settings.record_system_audio {
            // Stereo Mix / Virtual Audio Cable loopback if exposed via DirectShow
            if let Some(loopback) = caps.audio_devices.iter().find(|d| {
                let l = d.to_ascii_lowercase();
                l.contains("stereo mix")
                    || l.contains("стерео микшер")
                    || l.contains("virtual-audio-capturer")
                    || l.contains("cable output")
                    || l.contains("what u hear")
            }) {
                cmd.args(["-f", "dshow", "-i", &format!("audio={loopback}")]);
                audio_inputs += 1;
            }
        }

        if audio_inputs == 2 {
            cmd.args([
                "-filter_complex",
                "[1:a][2:a]amix=inputs=2:duration=longest:dropout_transition=2[aout]",
                "-map",
                "0:v",
                "-map",
                "[aout]",
            ]);
        }

        // Hardware GPU encoder with crisp 2s GOP for clean cutting without re-encoding
        let gop = (fps * 2).to_string();
        match caps.encoder_name.as_str() {
            "h264_nvenc" => {
                let cq = match settings.quality {
                    RecorderQuality::High => "21",
                    RecorderQuality::Medium => "26",
                    RecorderQuality::Compact => "30",
                };
                cmd.args([
                    "-c:v", "h264_nvenc", "-preset", "p3", "-rc", "vbr", "-cq", cq, "-maxrate",
                    "8M", "-bufsize", "16M", "-g", &gop,
                ]);
            }
            "h264_amf" => {
                let qp = match settings.quality {
                    RecorderQuality::High => "21",
                    RecorderQuality::Medium => "26",
                    RecorderQuality::Compact => "30",
                };
                cmd.args([
                    "-c:v", "h264_amf", "-quality", "speed", "-qp_i", qp, "-qp_p", qp, "-g", &gop,
                ]);
            }
            "h264_qsv" => {
                let q = match settings.quality {
                    RecorderQuality::High => "22",
                    RecorderQuality::Medium => "27",
                    RecorderQuality::Compact => "31",
                };
                cmd.args(["-c:v", "h264_qsv", "-global_quality", q, "-g", &gop]);
            }
            _ => {
                let crf = match settings.quality {
                    RecorderQuality::High => "21",
                    RecorderQuality::Medium => "25",
                    RecorderQuality::Compact => "29",
                };
                cmd.args([
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                    "-tune",
                    "zerolatency",
                    "-crf",
                    crf,
                    "-g",
                    &gop,
                ]);
            }
        }

        cmd.args(["-pix_fmt", "yuv420p"]);
        if audio_inputs > 0 {
            cmd.args(["-c:a", "aac", "-b:a", "128k"]);
        }

        let reader_handle = match mode {
            ReplayBufferMode::Ram => {
                // Stream MPEG-TS directly into stdout -> in-memory ring buffer (0 SSD wear!)
                cmd.args(["-f", "mpegts", "pipe:1"]);
                cmd.stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null());

                let mut child = cmd
                    .spawn()
                    .context("не удалось запустить Instant Replay (RAM)")?;
                let mut stdout = child
                    .stdout
                    .take()
                    .ok_or_else(|| anyhow!("stdout pipe недоступен"))?;
                let shared_c = self.shared.clone();
                let stop_c = stop_flag.clone();
                let handle = std::thread::Builder::new()
                    .name("veltdeck-replay-ram".into())
                    .spawn(move || {
                        let mut buf = vec![0u8; 64 * 1024];
                        let mut current_chunk = Vec::with_capacity(512 * 1024);
                        let mut chunk_started = Instant::now();
                        while !stop_c.load(Ordering::Relaxed) {
                            match stdout.read(&mut buf) {
                                Ok(0) => break,
                                Ok(n) => {
                                    current_chunk.extend_from_slice(&buf[..n]);
                                    let elapsed_ms = chunk_started.elapsed().as_millis() as u32;
                                    if elapsed_ms >= 2000 || current_chunk.len() >= 2 * 1024 * 1024
                                    {
                                        let finished = std::mem::replace(
                                            &mut current_chunk,
                                            Vec::with_capacity(512 * 1024),
                                        );
                                        let dur_ms = elapsed_ms.max(500);
                                        chunk_started = Instant::now();
                                        let mut sh = shared_c.lock().unwrap();
                                        sh.ram_chunks.push_back(RamChunk {
                                            bytes: finished,
                                            created_at: Instant::now(),
                                            duration_ms: dur_ms,
                                        });
                                        prune_ram_ring(&mut sh);
                                    }
                                }
                                Err(_) => break,
                            }
                        }
                    })
                    .ok();

                *active_guard = Some(ActiveReplay {
                    child,
                    stop_flag,
                    reader_handle: handle,
                });
                None::<()>
            }
            ReplayBufferMode::Disk => {
                let seg_dir = std::env::temp_dir().join("veltdeck_replay_ring");
                let _ = std::fs::remove_dir_all(&seg_dir);
                std::fs::create_dir_all(&seg_dir)
                    .context("не удалось создать временную папку Replay")?;
                {
                    let mut sh = self.shared.lock().unwrap();
                    sh.disk_dir = Some(seg_dir.clone());
                }
                let pattern = seg_dir.join("seg_%05d.ts");
                cmd.args([
                    "-f",
                    "segment",
                    "-segment_time",
                    "10",
                    "-segment_format",
                    "mpegts",
                    "-reset_timestamps",
                    "1",
                ]);
                cmd.arg(&pattern);
                cmd.stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());

                let child = cmd
                    .spawn()
                    .context("не удалось запустить Instant Replay (Disk)")?;

                let shared_c = self.shared.clone();
                let stop_c = stop_flag.clone();
                let seg_dir_c = seg_dir.clone();
                let handle = std::thread::Builder::new()
                    .name("veltdeck-replay-disk".into())
                    .spawn(move || {
                        while !stop_c.load(Ordering::Relaxed) {
                            std::thread::sleep(Duration::from_secs(3));
                            refresh_and_prune_disk_ring(&shared_c, &seg_dir_c);
                        }
                    })
                    .ok();

                *active_guard = Some(ActiveReplay {
                    child,
                    stop_flag,
                    reader_handle: handle,
                });
                None::<()>
            }
        };
        let _ = reader_handle;

        self.auto_started.store(is_auto, Ordering::Relaxed);
        Ok(format!(
            "Instant Replay запущен ({} · {}с · {})",
            match mode {
                ReplayBufferMode::Ram => "RAM",
                ReplayBufferMode::Disk => "Диск",
            },
            max_seconds,
            caps.encoder_name
        ))
    }

    pub fn stop(&self) -> Result<String> {
        self.auto_started.store(false, Ordering::Relaxed);
        let mut active_guard = self.active.lock().unwrap();
        let Some(mut act) = active_guard.take() else {
            return Ok("Instant Replay уже остановлен".into());
        };
        act.stop_flag.store(true, Ordering::SeqCst);
        if let Some(mut stdin) = act.child.stdin.take() {
            let _ = stdin.write_all(b"q\n");
            let _ = stdin.flush();
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = act.child.try_wait() {
                break;
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        let _ = act.child.kill();
        let _ = act.child.wait();
        if let Some(h) = act.reader_handle.take() {
            let _ = h.join();
        }

        let mut sh = self.shared.lock().unwrap();
        sh.ram_chunks.clear();
        if let Some(dir) = sh.disk_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
        sh.disk_segments.clear();
        Ok("Instant Replay остановлен, буфер очищен".into())
    }

    /// Save the last `requested_sec` (or full buffer if None) to `Videos\VeltDeck\<Game>\`
    /// without re-encoding (`ffmpeg -c copy`), and optionally copy file to Windows clipboard.
    pub fn save_clip(
        &self,
        settings: &ReplaySettings,
        requested_sec: Option<u32>,
        game_folder: Option<&str>,
    ) -> Result<SavedClipInfo> {
        if !self.is_active() {
            return Err(anyhow!(
                "Буфер Instant Replay выключен. Включите буфер (или автозапуск в играх)"
            ));
        }

        let folder_name = sanitize_folder_name(game_folder.unwrap_or("Desktop"));
        let base_dir = resolve_output_dir(&settings.output_dir);
        let out_dir = base_dir.join(&folder_name);
        std::fs::create_dir_all(&out_dir)
            .with_context(|| format!("не удалось создать папку {}", out_dir.display()))?;

        let filename = format!(
            "Clip_{}_{}.mp4",
            folder_name,
            Local::now().format("%Y-%m-%d_%H-%M-%S")
        );
        let output_path = out_dir.join(&filename);
        let target_sec = requested_sec
            .unwrap_or(settings.duration_sec)
            .clamp(5, settings.duration_sec.max(30));

        // Snapshot buffer bytes cleanly (fast copy under short lock so recording never stalls)
        let (mode, snapshot_chunks, snapshot_files, actual_sec) = {
            let sh = self.shared.lock().unwrap();
            match sh.mode {
                ReplayBufferMode::Ram => {
                    let target_ms = (target_sec as u64) * 1000;
                    let mut picked: Vec<Vec<u8>> = Vec::new();
                    let mut acc_ms = 0u64;
                    for chunk in sh.ram_chunks.iter().rev() {
                        picked.push(chunk.bytes.clone());
                        acc_ms += chunk.duration_ms as u64;
                        if acc_ms >= target_ms {
                            break;
                        }
                    }
                    picked.reverse();
                    (
                        ReplayBufferMode::Ram,
                        picked,
                        Vec::new(),
                        ((acc_ms / 1000).max(1)) as u32,
                    )
                }
                ReplayBufferMode::Disk => {
                    let mut files = Vec::new();
                    let mut acc = 0u32;
                    for seg in sh.disk_segments.iter().rev() {
                        if seg.path.exists() {
                            files.push(seg.path.clone());
                            acc += seg.duration_sec;
                            if acc >= target_sec {
                                break;
                            }
                        }
                    }
                    files.reverse();
                    (ReplayBufferMode::Disk, Vec::new(), files, acc.max(1))
                }
            }
        };

        let tmp_ts = std::env::temp_dir().join(format!(
            "veltdeck_clip_tmp_{}.ts",
            Local::now().timestamp_millis()
        ));

        match mode {
            ReplayBufferMode::Ram => {
                if snapshot_chunks.is_empty() {
                    return Err(anyhow!(
                        "Буфер ещё наполняется (подождите 2–3 секунды после старта)"
                    ));
                }
                let mut f = std::fs::File::create(&tmp_ts)?;
                for chunk in &snapshot_chunks {
                    f.write_all(chunk)?;
                }
                f.flush()?;
            }
            ReplayBufferMode::Disk => {
                if snapshot_files.is_empty() {
                    return Err(anyhow!("Временные сегменты ещё не готовы (подождите 10 сек)"));
                }
                let mut f = std::fs::File::create(&tmp_ts)?;
                for seg in &snapshot_files {
                    if let Ok(bytes) = std::fs::read(seg) {
                        f.write_all(&bytes)?;
                    }
                }
                f.flush()?;
            }
        }

        // Instant zero-reencode remux MPEG-TS -> MP4 (-c copy)
        let remux = ffmpeg_cmd()
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-i",
            ])
            .arg(&tmp_ts)
            .args([
                "-c",
                "copy",
                "-bsf:a",
                "aac_adtstoasc",
                "-movflags",
                "+faststart",
            ])
            .arg(&output_path)
            .output();

        let remux_ok = remux.as_ref().map(|o| o.status.success()).unwrap_or(false);
        if !remux_ok {
            // Retry without aac_adtstoasc (when video-only without audio track)
            let retry = ffmpeg_cmd()
                .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
                .arg(&tmp_ts)
                .args(["-c", "copy", "-movflags", "+faststart"])
                .arg(&output_path)
                .output()
                .context("ошибка перепаковки клипа ffmpeg")?;
            if !retry.status.success() {
                let _ = std::fs::remove_file(&tmp_ts);
                let err = String::from_utf8_lossy(&retry.stderr);
                return Err(anyhow!("не удалось сохранить клип: {}", err.trim()));
            }
        }
        let _ = std::fs::remove_file(&tmp_ts);

        let size_mb = std::fs::metadata(&output_path)
            .map(|m| m.len() as f32 / (1024.0 * 1024.0))
            .unwrap_or(0.0);

        let copied = if settings.copy_to_clipboard {
            copy_file_to_clipboard(&output_path).is_ok()
        } else {
            false
        };

        let path_str = output_path.to_string_lossy().to_string();
        {
            let mut sh = self.shared.lock().unwrap();
            sh.last_clip_path = Some(path_str.clone());
            sh.last_clip_name = Some(filename.clone());
            sh.last_clip_game = Some(folder_name.clone());
        }

        Ok(SavedClipInfo {
            path: path_str,
            filename,
            game_folder: folder_name,
            duration_sec: actual_sec,
            size_mb: (size_mb * 10.0).round() / 10.0,
            copied_to_clipboard: copied,
        })
    }

    /// Quickly trim the last `last_seconds` from the most recent clip without re-encoding.
    pub fn trim_last_clip(&self, last_seconds: u32, copy_clipboard: bool) -> Result<SavedClipInfo> {
        let (src_path, game_folder) = {
            let sh = self.shared.lock().unwrap();
            (
                sh.last_clip_path.clone(),
                sh.last_clip_game.clone().unwrap_or_else(|| "Desktop".into()),
            )
        };
        let src = PathBuf::from(src_path.ok_or_else(|| anyhow!("нет сохранённого клипа"))?);
        if !src.exists() {
            return Err(anyhow!("последний клип не найден на диске"));
        }

        let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("Clip");
        let trimmed_name = format!("{stem}_{last_seconds}s.mp4");
        let dst = src.with_file_name(&trimmed_name);

        let out = ffmpeg_cmd()
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-sseof",
                &format!("-{last_seconds}"),
                "-i",
            ])
            .arg(&src)
            .args(["-c", "copy", "-movflags", "+faststart"])
            .arg(&dst)
            .output()
            .context("ошибка быстрой обрезки ffmpeg")?;

        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(anyhow!("обрезка не удалась: {}", err.trim()));
        }

        let size_mb = std::fs::metadata(&dst)
            .map(|m| m.len() as f32 / (1024.0 * 1024.0))
            .unwrap_or(0.0);
        let copied = if copy_clipboard {
            copy_file_to_clipboard(&dst).is_ok()
        } else {
            false
        };

        let path_str = dst.to_string_lossy().to_string();
        {
            let mut sh = self.shared.lock().unwrap();
            sh.last_clip_path = Some(path_str.clone());
            sh.last_clip_name = Some(trimmed_name.clone());
        }

        Ok(SavedClipInfo {
            path: path_str,
            filename: trimmed_name,
            game_folder,
            duration_sec: last_seconds,
            size_mb: (size_mb * 10.0).round() / 10.0,
            copied_to_clipboard: copied,
        })
    }

    /// Compress the most recent clip to fit under `target_mb` (e.g. 9.5 MB for Discord/Gravecord 10 MB limit).
    pub fn compress_last_clip_under_mb(
        &self,
        target_mb: f32,
        copy_clipboard: bool,
    ) -> Result<SavedClipInfo> {
        let (src_path, game_folder) = {
            let sh = self.shared.lock().unwrap();
            (
                sh.last_clip_path.clone(),
                sh.last_clip_game.clone().unwrap_or_else(|| "Desktop".into()),
            )
        };
        let src = PathBuf::from(src_path.ok_or_else(|| anyhow!("нет сохранённого клипа"))?);
        if !src.exists() {
            return Err(anyhow!("последний клип не найден на диске"));
        }

        let duration_sec = probe_duration_seconds(&src).unwrap_or(30.0).max(1.0);
        // Compute target video bitrate in kbps leaving 96 kbps for audio + container overhead
        let total_kbits = (target_mb.max(2.0) * 0.92) * 8192.0;
        let video_kbps = ((total_kbits / duration_sec) - 96.0).clamp(250.0, 6000.0) as u32;

        let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("Clip");
        let out_name = format!("{stem}_10MB.mp4");
        let dst = src.with_file_name(&out_name);

        let out = ffmpeg_cmd()
            .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
            .arg(&src)
            .args([
                "-vf",
                "scale='min(1280,iw)':-2",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-b:v",
                &format!("{video_kbps}k"),
                "-maxrate",
                &format!("{}k", (video_kbps as f32 * 1.15) as u32),
                "-bufsize",
                &format!("{}k", video_kbps * 2),
                "-c:a",
                "aac",
                "-b:a",
                "96k",
                "-movflags",
                "+faststart",
            ])
            .arg(&dst)
            .output()
            .context("ошибка сжатия клипа ffmpeg")?;

        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(anyhow!("сжатие не удалось: {}", err.trim()));
        }

        let size_mb = std::fs::metadata(&dst)
            .map(|m| m.len() as f32 / (1024.0 * 1024.0))
            .unwrap_or(0.0);
        let copied = if copy_clipboard {
            copy_file_to_clipboard(&dst).is_ok()
        } else {
            false
        };

        let path_str = dst.to_string_lossy().to_string();
        {
            let mut sh = self.shared.lock().unwrap();
            sh.last_clip_path = Some(path_str.clone());
            sh.last_clip_name = Some(out_name.clone());
        }

        Ok(SavedClipInfo {
            path: path_str,
            filename: out_name,
            game_folder,
            duration_sec: duration_sec.round() as u32,
            size_mb: (size_mb * 10.0).round() / 10.0,
            copied_to_clipboard: copied,
        })
    }
}

impl Drop for InstantReplayEngine {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn prune_ram_ring(sh: &mut ReplayShared) {
    let max_ms = (sh.max_seconds as u64) * 1000;
    let max_bytes: usize = 650 * 1024 * 1024; // Hard safety cap ~650 MB RAM
    let mut total_ms: u64 = sh.ram_chunks.iter().map(|c| c.duration_ms as u64).sum();
    let mut total_bytes: usize = sh.ram_chunks.iter().map(|c| c.bytes.len()).sum();

    while sh.ram_chunks.len() > 2 && (total_ms > max_ms + 3000 || total_bytes > max_bytes) {
        if let Some(old) = sh.ram_chunks.pop_front() {
            let _ = old.created_at;
            total_ms = total_ms.saturating_sub(old.duration_ms as u64);
            total_bytes = total_bytes.saturating_sub(old.bytes.len());
        }
    }
}

fn refresh_and_prune_disk_ring(shared: &Arc<Mutex<ReplayShared>>, seg_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(seg_dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("ts"))
        .collect();
    files.sort();

    let mut sh = shared.lock().unwrap();
    let max_segments = ((sh.max_seconds / 10) + 2) as usize;
    while files.len() > max_segments {
        let old = files.remove(0);
        let _ = std::fs::remove_file(old);
    }
    sh.disk_segments = files
        .into_iter()
        .map(|path| DiskSegment {
            path,
            duration_sec: 10,
        })
        .collect();
}

pub fn sanitize_folder_name(raw: &str) -> String {
    let stem = raw
        .trim()
        .strip_suffix(".exe")
        .or_else(|| raw.trim().strip_suffix(".EXE"))
        .unwrap_or(raw.trim());
    let cleaned: String = stem
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().to_string();
    if trimmed.is_empty() {
        "Desktop".into()
    } else {
        trimmed
    }
}

fn probe_duration_seconds(path: &Path) -> Option<f32> {
    let mut cmd = Command::new("ffprobe");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout).trim().parse::<f32>().ok()
}

fn ffmpeg_cmd() -> Command {
    let mut cmd = Command::new("ffmpeg");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// Put a file path into Windows clipboard as CF_HDROP so user can immediately Ctrl+V in Gravecord/Telegram!
#[cfg(windows)]
pub fn copy_file_to_clipboard(path: &Path) -> Result<()> {
    use windows::Win32::Foundation::{HANDLE, POINT};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GHND, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows::Win32::UI::Shell::DROPFILES;

    const CF_HDROP: u32 = 15;
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = abs.to_string_lossy();
    let clean = s.strip_prefix(r"\\?\").unwrap_or(&s);
    // Double null-terminated UTF-16
    let mut wide: Vec<u16> = clean.encode_utf16().collect();
    wide.push(0);
    wide.push(0);

    let header_size = std::mem::size_of::<DROPFILES>();
    let total_bytes = header_size + wide.len() * 2;

    unsafe {
        let hmem = GlobalAlloc(GHND, total_bytes)?;
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            return Err(anyhow!("GlobalLock failed"));
        }
        let drop_files = DROPFILES {
            pFiles: header_size as u32,
            pt: POINT { x: 0, y: 0 },
            fNC: false.into(),
            fWide: true.into(),
        };
        std::ptr::write(ptr as *mut DROPFILES, drop_files);
        let dst_wide = (ptr as *mut u8).add(header_size) as *mut u16;
        std::ptr::copy_nonoverlapping(wide.as_ptr(), dst_wide, wide.len());
        let _ = GlobalUnlock(hmem);

        OpenClipboard(None)?;
        let _ = EmptyClipboard();
        let res = SetClipboardData(CF_HDROP, Some(HANDLE(hmem.0)));
        let _ = CloseClipboard();
        res.map_err(|e| anyhow!("SetClipboardData(CF_HDROP) failed: {e}"))?;
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn copy_file_to_clipboard(_path: &Path) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_game_folder_names() {
        assert_eq!(sanitize_folder_name("cs2.exe"), "cs2");
        assert_eq!(sanitize_folder_name("  Cyberpunk: 2077  "), "Cyberpunk_ 2077");
        assert_eq!(sanitize_folder_name(""), "Desktop");
    }

    #[test]
    fn ram_ring_prunes_beyond_duration_limit() {
        let mut sh = ReplayShared {
            ram_chunks: VecDeque::new(),
            disk_segments: VecDeque::new(),
            disk_dir: None,
            max_seconds: 10,
            mode: ReplayBufferMode::Ram,
            encoder: "libx264".into(),
            last_clip_path: None,
            last_clip_name: None,
            last_clip_game: None,
        };
        for _ in 0..10 {
            sh.ram_chunks.push_back(RamChunk {
                bytes: vec![1u8; 1024],
                created_at: Instant::now(),
                duration_ms: 2000,
            });
            prune_ram_ring(&mut sh);
        }
        let total_ms: u64 = sh.ram_chunks.iter().map(|c| c.duration_ms as u64).sum();
        assert!(total_ms <= 14_000);
    }
}
