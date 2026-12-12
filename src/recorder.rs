use crate::config::{RecorderQuality, RecorderSettings};
use anyhow::{Context, Result, anyhow};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecorderCapabilities {
    pub ffmpeg_available: bool,
    pub encoder_name: String,
    pub audio_devices: Vec<String>,
}

struct ActiveRecording {
    child: Child,
    started_at: Instant,
    output_path: PathBuf,
}

pub struct ScreenRecorder {
    active: Mutex<Option<ActiveRecording>>,
    caps: Mutex<RecorderCapabilities>,
}

impl ScreenRecorder {
    pub fn new() -> Self {
        let caps = detect_capabilities();
        Self {
            active: Mutex::new(None),
            caps: Mutex::new(caps),
        }
    }

    pub fn capabilities(&self) -> RecorderCapabilities {
        self.caps.lock().unwrap().clone()
    }

    pub fn status(&self) -> (bool, u64) {
        let mut guard = self.active.lock().unwrap();
        if let Some(rec) = guard.as_mut() {
            if let Ok(Some(_)) = rec.child.try_wait() {
                *guard = None;
                return (false, 0);
            }
            return (true, rec.started_at.elapsed().as_secs());
        }
        (false, 0)
    }

    pub fn toggle(&self, settings: &RecorderSettings) -> Result<(bool, String)> {
        if self.status().0 {
            let msg = self.stop()?;
            Ok((false, msg))
        } else {
            let msg = self.start(settings)?;
            Ok((true, msg))
        }
    }

    pub fn start(&self, settings: &RecorderSettings) -> Result<String> {
        let mut guard = self.active.lock().unwrap();
        if guard.is_some() {
            return Ok("Запись экрана уже идёт".into());
        }

        let caps = self.caps.lock().unwrap().clone();
        if !caps.ffmpeg_available {
            return Err(anyhow!(
                "ffmpeg не найден. Установите его командой: winget install Gyan.FFmpeg"
            ));
        }

        let out_dir = resolve_output_dir(&settings.output_dir);
        std::fs::create_dir_all(&out_dir)
            .with_context(|| format!("не удалось создать папку {}", out_dir.display()))?;

        let filename = format!("VeltDeck_{}.mp4", Local::now().format("%Y-%m-%d_%H-%M-%S"));
        let output_path = out_dir.join(&filename);
        let fps = settings.fps.clamp(15, 60);

        let mut cmd = ffmpeg_cmd();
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

        // Optional microphone audio capture via DirectShow
        if settings.record_mic {
            let mic_name = if !settings.mic_device.trim().is_empty() {
                Some(settings.mic_device.trim().to_string())
            } else {
                caps.audio_devices.first().cloned()
            };
            if let Some(mic) = mic_name {
                cmd.args(["-f", "dshow", "-i", &format!("audio={mic}")]);
            }
        }

        // Video encoder args (GPU accelerated when available, clean CPU fallback)
        match caps.encoder_name.as_str() {
            "h264_nvenc" => {
                let cq = match settings.quality {
                    RecorderQuality::High => "19",
                    RecorderQuality::Medium => "24",
                    RecorderQuality::Compact => "29",
                };
                cmd.args(["-c:v", "h264_nvenc", "-preset", "p4", "-cq", cq]);
            }
            "h264_amf" => {
                let qp = match settings.quality {
                    RecorderQuality::High => "19",
                    RecorderQuality::Medium => "24",
                    RecorderQuality::Compact => "29",
                };
                cmd.args(["-c:v", "h264_amf", "-quality", "balanced", "-qp_i", qp, "-qp_p", qp]);
            }
            "h264_qsv" => {
                let q = match settings.quality {
                    RecorderQuality::High => "20",
                    RecorderQuality::Medium => "25",
                    RecorderQuality::Compact => "30",
                };
                cmd.args(["-c:v", "h264_qsv", "-global_quality", q]);
            }
            _ => {
                let crf = match settings.quality {
                    RecorderQuality::High => "19",
                    RecorderQuality::Medium => "23",
                    RecorderQuality::Compact => "28",
                };
                cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", crf]);
            }
        }

        cmd.args(["-pix_fmt", "yuv420p"]);

        if settings.record_mic {
            cmd.args(["-c:a", "aac", "-b:a", "160k"]);
        }

        cmd.args(["-movflags", "+faststart"]);
        cmd.arg(&output_path);

        cmd.stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let child = cmd
            .spawn()
            .context("не удалось запустить процесс записи ffmpeg")?;

        *guard = Some(ActiveRecording {
            child,
            started_at: Instant::now(),
            output_path,
        });

        Ok(format!(
            "Запись экрана начата ({fps} FPS · {})",
            caps.encoder_name
        ))
    }

    pub fn stop(&self) -> Result<String> {
        let mut guard = self.active.lock().unwrap();
        let Some(mut rec) = guard.take() else {
            return Ok("Запись не активна".into());
        };

        // Send graceful 'q' to ffmpeg so MP4 moov atom finalizes cleanly
        if let Some(mut stdin) = rec.child.stdin.take() {
            let _ = stdin.write_all(b"q\n");
            let _ = stdin.flush();
        }

        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = rec.child.try_wait() {
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        let _ = rec.child.kill();
        let _ = rec.child.wait();

        let secs = rec.started_at.elapsed().as_secs();
        let name = rec
            .output_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("recording.mp4");
        Ok(format!("Запись сохранена ({}с): {name}", secs))
    }
}

pub fn resolve_output_dir(configured: &str) -> PathBuf {
    let trimmed = configured.trim();
    if !trimmed.is_empty() {
        return PathBuf::from(trimmed);
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        return PathBuf::from(profile).join("Videos").join("VeltDeck");
    }
    PathBuf::from("Recordings")
}

fn ffmpeg_cmd() -> Command {
    let mut cmd = Command::new("ffmpeg");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

fn detect_capabilities() -> RecorderCapabilities {
    let available = ffmpeg_cmd()
        .arg("-version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);

    if !available {
        return RecorderCapabilities {
            ffmpeg_available: false,
            encoder_name: "none".into(),
            audio_devices: vec![],
        };
    }

    let encoder_name = probe_best_encoder();
    let audio_devices = list_dshow_audio_devices();

    RecorderCapabilities {
        ffmpeg_available: true,
        encoder_name,
        audio_devices,
    }
}

fn probe_best_encoder() -> String {
    // Quick 1-frame hardware probe to ensure the GPU actually supports the encoder
    for enc in ["h264_nvenc", "h264_amf", "h264_qsv"] {
        let ok = ffmpeg_cmd()
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=256x256:d=0.1",
                "-frames:v",
                "1",
                "-c:v",
                enc,
                "-f",
                "null",
                "-",
            ])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if ok {
            return enc.to_string();
        }
    }
    "libx264".to_string()
}

fn list_dshow_audio_devices() -> Vec<String> {
    let Ok(out) = ffmpeg_cmd()
        .args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"])
        .output()
    else {
        return vec![];
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    let mut devices = Vec::new();
    for line in stderr.lines() {
        if line.contains("(audio)") {
            if let Some(start) = line.find('"') {
                if let Some(end) = line[start + 1..].find('"') {
                    let name = &line[start + 1..start + 1 + end];
                    if !name.is_empty() && !devices.iter().any(|d| d == name) {
                        devices.push(name.to_string());
                    }
                }
            }
        }
    }
    devices
}
