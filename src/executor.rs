use crate::audio;
use crate::capture::{CaptureEngine, SavedClipInfo};
use crate::config::{
    AudioScene, AudioTarget, ButtonAction, DeckButton, ObsAction, ObsSettings, RecorderSettings,
    ReplaySettings, SimpleAction, VolumeOp,
};
use crate::input;
use crate::system;
use crate::util::hidden_cmd;
use anyhow::{Context, Result, anyhow};
use rodio::{Decoder, OutputStream, Sink};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default)]
pub struct ExecutionOutcome {
    pub message: String,
    pub obs_recording: Option<bool>,
    pub toggle_new_state: Option<bool>,
    pub saved_clip: Option<SavedClipInfo>,
    pub open_drawer: Option<String>,
    pub shutdown_deadline: Option<Option<Instant>>,
    pub refresh_mixer: bool,
}

pub struct ExecContext<'a> {
    pub obs_settings: &'a ObsSettings,
    pub recorder_settings: &'a RecorderSettings,
    pub replay_settings: &'a ReplaySettings,
    pub audio_scenes: &'a [AudioScene],
    pub capture: &'a CaptureEngine,
    pub current_toggle_state: bool,
    pub active_shutdown_timer: bool,
}

pub async fn execute_button(
    button: &DeckButton,
    long_press: bool,
    ctx: ExecContext<'_>,
) -> Result<ExecutionOutcome> {
    if long_press
        && let Some(lp) = &button.long_press
    {
        return execute_simple(lp.clone(), &ctx).await;
    }

    match &button.action {
        ButtonAction::LaunchApp { path, args, focus_if_running } => {
            let (p, a, focus) = (path.clone(), args.clone(), *focus_if_running);
            let focused = tokio::task::spawn_blocking(move || -> Result<bool> {
                if focus && system::focus_existing_window(&p) {
                    return Ok(true);
                }
                launch_app(&p, &a)?;
                Ok(false)
            })
            .await??;
            Ok(msg_out(if focused { format!("Открыто окно: {}", button.label) } else { format!("Запущено: {}", button.label) }))
        }
        ButtonAction::OpenUrl { url } => {
            let u = url.clone();
            tokio::task::spawn_blocking(move || open::that_detached(&u).with_context(|| format!("не удалось открыть URL: {u}"))).await??;
            Ok(msg_out(format!("Открыто: {}", button.label)))
        }
        ButtonAction::Hotkey { keys } => {
            input::trigger_hotkey(keys)?;
            Ok(msg_out(format!("Хоткей {} выполнен", button.label)))
        }
        ButtonAction::Media { command } => {
            input::trigger_media(*command)?;
            Ok(msg_out(format!("Медиа: {}", button.label)))
        }
        ButtonAction::Command { command } => {
            let c = command.clone();
            tokio::task::spawn_blocking(move || run_shell_command(&c)).await??;
            Ok(msg_out(format!("Команда: {}", button.label)))
        }
        ButtonAction::Obs { action } => execute_obs(action, ctx.obs_settings).await,
        ButtonAction::PlaySound { path } => {
            play_sound_nonblocking(path)?;
            Ok(msg_out(format!("Звук: {}", button.label)))
        }
        ButtonAction::ScreenRecord => {
            let (_, msg) = ctx.capture.toggle_recording(ctx.recorder_settings)?;
            Ok(msg_out(msg))
        }
        ButtonAction::SystemMicMute => {
            let muted = tokio::task::spawn_blocking(audio::toggle_mic_mute).await??;
            Ok(ExecutionOutcome {
                message: if muted { "Микрофон выключен (OS Mute)".into() } else { "Микрофон включён".into() },
                refresh_mixer: true,
                ..Default::default()
            })
        }
        ButtonAction::SystemSpeakerMute => {
            let muted = tokio::task::spawn_blocking(audio::toggle_speaker_mute).await??;
            Ok(ExecutionOutcome {
                message: if muted { "Звук ПК выключен (Mute)".into() } else { "Звук ПК включён".into() },
                refresh_mixer: true,
                ..Default::default()
            })
        }
        ButtonAction::Toggle(t) => {
            let next = !ctx.current_toggle_state;
            let (act, lbl) = if next { (t.on_action.clone(), &t.on_label) } else { (t.off_action.clone(), &t.off_label) };
            let mut out = execute_simple(act, &ctx).await?;
            out.message = format!("Переключено: {lbl}");
            out.toggle_new_state = Some(next);
            Ok(out)
        }
        ButtonAction::Folder(_) => Ok(msg_out(format!("Папка: {}", button.label))),
        ButtonAction::MultiAction { steps } => {
            for step in steps {
                let _ = execute_simple(step.action.clone(), &ctx).await;
                if step.delay_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(step.delay_ms.min(10_000))).await;
                }
            }
            Ok(ExecutionOutcome {
                message: format!("Пак «{}» выполнен ({} действ.)", button.label, steps.len()),
                refresh_mixer: true,
                ..Default::default()
            })
        }
        ButtonAction::ReplaySave { duration_sec } => save_replay_clip(&ctx, *duration_sec).await,
        ButtonAction::ReplayToggle => {
            let (_, msg) = ctx.capture.toggle_replay(ctx.replay_settings)?;
            Ok(msg_out(msg))
        }
        ButtonAction::AppVolume { target, op } => {
            let (t, o) = (target.clone(), *op);
            let msg = tokio::task::spawn_blocking(move || audio::apply_volume_op(&t, o)).await??;
            Ok(ExecutionOutcome { message: msg, refresh_mixer: true, ..Default::default() })
        }
        ButtonAction::AudioScene { scene_id } => {
            let sc = ctx.audio_scenes.iter().find(|s| s.id == *scene_id).cloned()
                .ok_or_else(|| anyhow!("аудио-сцена '{scene_id}' не найдена"))?;
            let msg = tokio::task::spawn_blocking(move || audio::apply_audio_scene(&sc)).await??;
            Ok(ExecutionOutcome { message: msg, refresh_mixer: true, ..Default::default() })
        }
        ButtonAction::SwitchAudioDevice { device_name } => {
            let target = device_name.clone();
            let msg = tokio::task::spawn_blocking(move || audio::switch_output_device(target.as_deref())).await??;
            Ok(ExecutionOutcome { message: msg, refresh_mixer: true, ..Default::default() })
        }
        ButtonAction::GameMode { music_process, music_level, enable_replay, high_perf_power } => {
            let (proc_c, lvl) = (music_process.clone(), *music_level);
            let _ = tokio::task::spawn_blocking(move || {
                audio::apply_volume_op(&AudioTarget::Process { name: proc_c }, VolumeOp::Set { level: lvl })
            }).await;
            let mut notes = vec![format!("музыка {lvl}%")];
            if *enable_replay && !ctx.capture.is_replay_active()
                && ctx.capture.start_replay(ctx.replay_settings, false).is_ok()
            {
                notes.push("Replay ВКЛ".into());
            }
            if *high_perf_power {
                let _ = tokio::task::spawn_blocking(|| {
                    let _ = hidden_cmd("powercfg").args(["/setactive", "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"]).spawn();
                }).await;
                notes.push("Макс. мощность".into());
            }
            Ok(ExecutionOutcome { message: format!("Игровой режим: {}", notes.join(" · ")), refresh_mixer: true, ..Default::default() })
        }
        ButtonAction::ShutdownTimer { minutes } => {
            if ctx.active_shutdown_timer {
                let _ = hidden_cmd("shutdown").arg("/a").spawn();
                Ok(ExecutionOutcome { message: "Таймер выключения ПК отменён".into(), shutdown_deadline: Some(None), ..Default::default() })
            } else {
                let secs = ((*minutes).max(1) as u64) * 60;
                hidden_cmd("shutdown").args(["/s", "/t", &secs.to_string()]).spawn().context("ошибка запуска shutdown")?;
                Ok(ExecutionOutcome {
                    message: format!("Выключение ПК через {minutes} мин (повторный тап — отмена)"),
                    shutdown_deadline: Some(Some(Instant::now() + Duration::from_secs(secs))),
                    ..Default::default()
                })
            }
        }
        ButtonAction::OpenTouchpad => Ok(ExecutionOutcome {
            message: "Открыт Тачпад и Клавиатура".into(),
            open_drawer: Some("touchpad".into()),
            ..Default::default()
        }),
    }
}

async fn execute_simple(action: SimpleAction, ctx: &ExecContext<'_>) -> Result<ExecutionOutcome> {
    match action {
        SimpleAction::LaunchApp { path, args, focus_if_running } => {
            tokio::task::spawn_blocking(move || {
                if focus_if_running && system::focus_existing_window(&path) { return Ok(()); }
                launch_app(&path, &args)
            }).await??;
            Ok(msg_out("Приложение запущено".into()))
        }
        SimpleAction::OpenUrl { url } => {
            tokio::task::spawn_blocking(move || open::that_detached(&url)).await??;
            Ok(msg_out("Ссылка открыта".into()))
        }
        SimpleAction::Hotkey { keys } => { input::trigger_hotkey(&keys)?; Ok(msg_out("Хоткей выполнен".into())) }
        SimpleAction::Media { command } => { input::trigger_media(command)?; Ok(msg_out("Медиа выполнено".into())) }
        SimpleAction::Command { command } => {
            tokio::task::spawn_blocking(move || run_shell_command(&command)).await??;
            Ok(msg_out("Команда выполнена".into()))
        }
        SimpleAction::PlaySound { path } => { play_sound_nonblocking(&path)?; Ok(msg_out("Звук воспроизведён".into())) }
        SimpleAction::AppVolume { target, op } => {
            let msg = tokio::task::spawn_blocking(move || audio::apply_volume_op(&target, op)).await??;
            Ok(ExecutionOutcome { message: msg, refresh_mixer: true, ..Default::default() })
        }
        SimpleAction::ReplaySave { duration_sec } => save_replay_clip(ctx, duration_sec).await,
        SimpleAction::ReplayToggle => { let (_, m) = ctx.capture.toggle_replay(ctx.replay_settings)?; Ok(msg_out(m)) }
        SimpleAction::SwitchAudioDevice { device_name } => {
            let msg = tokio::task::spawn_blocking(move || audio::switch_output_device(device_name.as_deref())).await??;
            Ok(ExecutionOutcome { message: msg, refresh_mixer: true, ..Default::default() })
        }
        SimpleAction::None => Ok(ExecutionOutcome::default()),
    }
}

async fn save_replay_clip(ctx: &ExecContext<'_>, sec: Option<u32>) -> Result<ExecutionOutcome> {
    let fg = tokio::task::spawn_blocking(|| system::active_foreground_info().map(|f| f.exe_stem)).await.ok().flatten();
    let info = ctx.capture.save_clip(ctx.replay_settings, sec, fg.as_deref())?;
    let note = if info.copied_to_clipboard {
        format!("Клип сохранён ({:.1} МБ) и в буфере: {}", info.size_mb, info.filename)
    } else {
        format!("Клип сохранён ({:.1} МБ): {}", info.size_mb, info.filename)
    };
    Ok(ExecutionOutcome { message: note, saved_clip: Some(info), ..Default::default() })
}

fn msg_out(message: String) -> ExecutionOutcome {
    ExecutionOutcome { message, ..Default::default() }
}

pub fn reveal_file_in_explorer(path: &str) {
    // Safe direct invocation without cmd /C shell injection!
    #[cfg(windows)]
    let _ = Command::new("explorer.exe").arg(format!("/select,{path}")).spawn();
    #[cfg(not(windows))]
    let _ = open::that_detached(path);
}

fn play_sound_nonblocking(path_str: &str) -> Result<()> {
    let trimmed = path_str.trim();
    if trimmed.is_empty() || !Path::new(trimmed).exists() {
        return Err(anyhow!("аудиофайл не найден: {trimmed}"));
    }
    let owned = trimmed.to_string();
    std::thread::spawn(move || {
        if let Ok((_s, h)) = OutputStream::try_default()
            && let Ok(f) = File::open(&owned)
            && let Ok(src) = Decoder::new(BufReader::new(f))
            && let Ok(sink) = Sink::try_new(&h)
        {
            sink.append(src);
            sink.sleep_until_end();
        }
    });
    Ok(())
}

fn launch_app(path: &str, args: &[String]) -> Result<()> {
    let trimmed = path.trim();
    if trimmed.is_empty() { return Err(anyhow!("путь к приложению не задан")); }
    if trimmed.eq_ignore_ascii_case("discord") {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let upd = Path::new(&local).join("Discord\\Update.exe");
            if upd.exists() {
                let _ = hidden_cmd(&upd.to_string_lossy()).args(["--processStart", "Discord.exe"]).spawn()?;
                return Ok(());
            }
        }
        if open::that_detached("discord://").is_ok() { return Ok(()); }
    }
    if trimmed.contains("://") && args.is_empty() {
        open::that_detached(trimmed).with_context(|| format!("не удалось открыть {trimmed}"))?;
        return Ok(());
    }
    let mut cmd = Command::new(trimmed);
    if !args.is_empty() { cmd.args(args); }
    match cmd.spawn() {
        Ok(_) => Ok(()),
        Err(_) => open::that_detached(trimmed).with_context(|| format!("не удалось запустить '{trimmed}'")),
    }
}

pub fn run_shell_command(command: &str) -> Result<()> {
    let t = command.trim();
    if t.is_empty() { return Err(anyhow!("пустая команда")); }
    #[cfg(windows)]
    hidden_cmd("cmd").args(["/C", t]).spawn().with_context(|| format!("ошибка команды '{t}'"))?;
    #[cfg(not(windows))]
    Command::new("sh").args(["-c", t]).spawn().with_context(|| format!("ошибка команды '{t}'"))?;
    Ok(())
}

async fn execute_obs(action: &ObsAction, s: &ObsSettings) -> Result<ExecutionOutcome> {
    let pw = (!s.password.is_empty()).then_some(s.password.as_str());
    let client = obws::Client::connect(&s.host, s.port, pw).await
        .with_context(|| format!("OBS WebSocket ({}:{}) недоступен", s.host, s.port))?;
    match action {
        ObsAction::ToggleRecord => {
            let active = client.recording().toggle().await?;
            Ok(ExecutionOutcome {
                message: if active { "OBS: Запись запущена".into() } else { "OBS: Запись остановлена".into() },
                obs_recording: Some(active),
                ..Default::default()
            })
        }
        ObsAction::SaveReplay => { client.replay_buffer().save().await?; Ok(msg_out("OBS: Клип сохранён".into())) }
        ObsAction::ToggleStream => {
            let active = client.streaming().toggle().await?;
            Ok(msg_out(if active { "OBS: Стрим запущен".into() } else { "OBS: Стрим остановлен".into() }))
        }
        ObsAction::SwitchScene { scene } => {
            client.scenes().set_current_program_scene(scene.as_str()).await?;
            Ok(msg_out(format!("OBS: Сцена → {scene}")))
        }
    }
}
