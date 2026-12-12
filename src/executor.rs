use crate::audio;
use crate::config::{
    ButtonAction, DeckButton, MediaCommand, ObsAction, ObsSettings, RecorderSettings, SimpleAction,
};
use crate::recorder::ScreenRecorder;
use anyhow::{Context, Result, anyhow};
use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use rodio::{Decoder, OutputStream, Sink};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Default)]
pub struct ExecutionOutcome {
    pub message: String,
    pub obs_recording: Option<bool>,
    pub toggle_new_state: Option<bool>,
}

pub async fn execute_button(
    button: &DeckButton,
    obs_settings: &ObsSettings,
    recorder_settings: &RecorderSettings,
    recorder: &ScreenRecorder,
    current_toggle_state: bool,
) -> Result<ExecutionOutcome> {
    match &button.action {
        ButtonAction::LaunchApp { path, args } => {
            let path = path.clone();
            let args = args.clone();
            tokio::task::spawn_blocking(move || launch_app(&path, &args)).await??;
            Ok(ExecutionOutcome {
                message: format!("Запущено: {}", button.label),
                ..Default::default()
            })
        }
        ButtonAction::OpenUrl { url } => {
            let url = url.clone();
            tokio::task::spawn_blocking(move || {
                open::that_detached(&url).with_context(|| format!("не удалось открыть URL: {url}"))
            })
            .await??;
            Ok(ExecutionOutcome {
                message: format!("Открыто: {}", button.label),
                ..Default::default()
            })
        }
        ButtonAction::Hotkey { keys } => {
            let keys = keys.clone();
            tokio::task::spawn_blocking(move || trigger_hotkey(&keys)).await??;
            Ok(ExecutionOutcome {
                message: format!("Хоткей {} выполнен", button.label),
                ..Default::default()
            })
        }
        ButtonAction::Media { command } => {
            let cmd = *command;
            tokio::task::spawn_blocking(move || trigger_media(cmd)).await??;
            Ok(ExecutionOutcome {
                message: format!("Медиа: {}", button.label),
                ..Default::default()
            })
        }
        ButtonAction::Command { command } => {
            let cmd = command.clone();
            tokio::task::spawn_blocking(move || run_shell_command(&cmd)).await??;
            Ok(ExecutionOutcome {
                message: format!("Команда: {}", button.label),
                ..Default::default()
            })
        }
        ButtonAction::Obs { action } => execute_obs(action, obs_settings).await,
        ButtonAction::PlaySound { path } => {
            play_sound_nonblocking(path)?;
            Ok(ExecutionOutcome {
                message: format!("Звук: {}", button.label),
                ..Default::default()
            })
        }
        ButtonAction::ScreenRecord => {
            let (_active, msg) = recorder.toggle(recorder_settings)?;
            Ok(ExecutionOutcome {
                message: msg,
                ..Default::default()
            })
        }
        ButtonAction::SystemMicMute => {
            let muted = tokio::task::spawn_blocking(audio::toggle_mic_mute).await??;
            Ok(ExecutionOutcome {
                message: if muted {
                    "Микрофон выключен (OS Mute)".into()
                } else {
                    "Микрофон включён".into()
                },
                ..Default::default()
            })
        }
        ButtonAction::SystemSpeakerMute => {
            let muted = tokio::task::spawn_blocking(audio::toggle_speaker_mute).await??;
            Ok(ExecutionOutcome {
                message: if muted {
                    "Звук ПК выключен (Mute)".into()
                } else {
                    "Звук ПК включён".into()
                },
                ..Default::default()
            })
        }
        ButtonAction::Toggle {
            on_label,
            on_action,
            off_label,
            off_action,
            ..
        } => {
            let next_state = !current_toggle_state;
            let (chosen_action, chosen_label) = if next_state {
                (on_action.clone(), on_label.clone())
            } else {
                (off_action.clone(), off_label.clone())
            };
            execute_simple_action(chosen_action).await?;
            Ok(ExecutionOutcome {
                message: format!("Переключено: {chosen_label}"),
                toggle_new_state: Some(next_state),
                ..Default::default()
            })
        }
    }
}

async fn execute_simple_action(action: SimpleAction) -> Result<()> {
    match action {
        SimpleAction::LaunchApp { path, args } => {
            tokio::task::spawn_blocking(move || launch_app(&path, &args)).await??;
        }
        SimpleAction::OpenUrl { url } => {
            tokio::task::spawn_blocking(move || open::that_detached(&url)).await??;
        }
        SimpleAction::Hotkey { keys } => {
            tokio::task::spawn_blocking(move || trigger_hotkey(&keys)).await??;
        }
        SimpleAction::Media { command } => {
            tokio::task::spawn_blocking(move || trigger_media(command)).await??;
        }
        SimpleAction::Command { command } => {
            tokio::task::spawn_blocking(move || run_shell_command(&command)).await??;
        }
        SimpleAction::PlaySound { path } => {
            play_sound_nonblocking(&path)?;
        }
        SimpleAction::None => {}
    }
    Ok(())
}

fn play_sound_nonblocking(path_str: &str) -> Result<()> {
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("укажите путь к аудиофайлу (.wav / .mp3 / .ogg / .flac)"));
    }
    if !Path::new(trimmed).exists() {
        return Err(anyhow!("аудиофайл не найден: {trimmed}"));
    }

    let owned_path = trimmed.to_string();
    std::thread::spawn(move || {
        let Ok((_stream, handle)) = OutputStream::try_default() else { return };
        let Ok(file) = File::open(&owned_path) else { return };
        let Ok(source) = Decoder::new(BufReader::new(file)) else { return };
        let Ok(sink) = Sink::try_new(&handle) else { return };
        sink.append(source);
        sink.sleep_until_end();
    });

    Ok(())
}

fn launch_app(path: &str, args: &[String]) -> Result<()> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("путь к приложению не задан"));
    }

    if trimmed.eq_ignore_ascii_case("discord") {
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let updater = std::path::PathBuf::from(local_app_data)
                .join("Discord")
                .join("Update.exe");
            if updater.exists() {
                let mut cmd = Command::new(updater);
                cmd.args(["--processStart", "Discord.exe"]);
                #[cfg(windows)]
                cmd.creation_flags(CREATE_NO_WINDOW);
                cmd.spawn().context("не удалось запустить Discord")?;
                return Ok(());
            }
        }
        if open::that_detached("discord://").is_ok() {
            return Ok(());
        }
    }

    if trimmed.contains("://") && args.is_empty() {
        open::that_detached(trimmed).with_context(|| format!("не удалось открыть {trimmed}"))?;
        return Ok(());
    }

    let mut cmd = Command::new(trimmed);
    if !args.is_empty() {
        cmd.args(args);
    }
    match cmd.spawn() {
        Ok(_) => Ok(()),
        Err(_) => open::that_detached(trimmed)
            .with_context(|| format!("не удалось запустить приложение '{trimmed}'")),
    }
}

fn run_shell_command(command: &str) -> Result<()> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("пустая команда"));
    }
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", trimmed]).creation_flags(CREATE_NO_WINDOW);
        cmd.spawn()
            .with_context(|| format!("ошибка запуска команды '{trimmed}'"))?;
    }
    #[cfg(not(windows))]
    {
        Command::new("sh")
            .args(["-c", trimmed])
            .spawn()
            .with_context(|| format!("ошибка запуска команды '{trimmed}'"))?;
    }
    Ok(())
}

pub fn parse_hotkey(spec: &str) -> Result<Vec<Key>> {
    let mut keys = Vec::new();
    for raw in spec.split('+') {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        keys.push(parse_single_key(token)?);
    }
    if keys.is_empty() {
        return Err(anyhow!("пустая комбинация клавиш"));
    }
    Ok(keys)
}

fn parse_single_key(token: &str) -> Result<Key> {
    let lower = token.to_ascii_lowercase();
    let key = match lower.as_str() {
        "ctrl" | "control" => Key::Control,
        "alt" => Key::Alt,
        "shift" => Key::Shift,
        "win" | "meta" | "super" | "cmd" => Key::Meta,
        "enter" | "return" => Key::Return,
        "esc" | "escape" => Key::Escape,
        "space" => Key::Space,
        "tab" => Key::Tab,
        "backspace" | "bksp" => Key::Backspace,
        "del" | "delete" => Key::Delete,
        "home" => Key::Home,
        "end" => Key::End,
        "pgup" | "pageup" => Key::PageUp,
        "pgdn" | "pagedown" => Key::PageDown,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        "f13" => Key::F13,
        "f14" => Key::F14,
        "f15" => Key::F15,
        "f16" => Key::F16,
        "f17" => Key::F17,
        "f18" => Key::F18,
        "f19" => Key::F19,
        "f20" => Key::F20,
        "f21" => Key::F21,
        "f22" => Key::F22,
        "f23" => Key::F23,
        "f24" => Key::F24,
        _ => {
            let mut chars = lower.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Key::Unicode(c),
                _ => return Err(anyhow!("неизвестная клавиша: '{token}'")),
            }
        }
    };
    Ok(key)
}

fn trigger_hotkey(spec: &str) -> Result<()> {
    let keys = parse_hotkey(spec)?;
    let mut enigo = Enigo::new(&Settings::default())
        .map_err(|e| anyhow!("не удалось инициализировать Enigo: {e}"))?;

    if keys.len() == 1 {
        enigo
            .key(keys[0], Direction::Click)
            .map_err(|e| anyhow!("ошибка нажатия клавиши: {e}"))?;
        return Ok(());
    }

    let (modifiers, last) = keys.split_at(keys.len() - 1);
    for &m in modifiers {
        enigo
            .key(m, Direction::Press)
            .map_err(|e| anyhow!("ошибка удержания модификатора: {e}"))?;
    }
    std::thread::sleep(std::time::Duration::from_millis(12));
    let click_res = enigo.key(last[0], Direction::Click);
    std::thread::sleep(std::time::Duration::from_millis(12));
    for &m in modifiers.iter().rev() {
        let _ = enigo.key(m, Direction::Release);
    }
    click_res.map_err(|e| anyhow!("ошибка нажатия клавиши: {e}"))?;
    Ok(())
}

fn trigger_media(command: MediaCommand) -> Result<()> {
    let mut enigo = Enigo::new(&Settings::default())
        .map_err(|e| anyhow!("не удалось инициализировать Enigo: {e}"))?;
    let key = match command {
        MediaCommand::PlayPause => Key::MediaPlayPause,
        MediaCommand::NextTrack => Key::MediaNextTrack,
        MediaCommand::PrevTrack => Key::MediaPrevTrack,
        MediaCommand::VolumeUp => Key::VolumeUp,
        MediaCommand::VolumeDown => Key::VolumeDown,
        MediaCommand::VolumeMute => Key::VolumeMute,
    };
    enigo
        .key(key, Direction::Click)
        .map_err(|e| anyhow!("ошибка медиа-клавиши: {e}"))?;
    Ok(())
}

async fn execute_obs(action: &ObsAction, settings: &ObsSettings) -> Result<ExecutionOutcome> {
    let password = if settings.password.is_empty() {
        None
    } else {
        Some(settings.password.as_str())
    };
    let client = obws::Client::connect(&settings.host, settings.port, password)
        .await
        .with_context(|| {
            format!(
                "не удалось подключиться к OBS WebSocket ({}:{}). Включите Сервис → Настройки сервера WebSocket в OBS",
                settings.host, settings.port
            )
        })?;

    match action {
        ObsAction::ToggleRecord => {
            let active = client.recording().toggle().await?;
            Ok(ExecutionOutcome {
                message: if active {
                    "OBS: Запись запущена".into()
                } else {
                    "OBS: Запись остановлена".into()
                },
                obs_recording: Some(active),
                ..Default::default()
            })
        }
        ObsAction::SaveReplay => {
            client.replay_buffer().save().await?;
            Ok(ExecutionOutcome {
                message: "OBS: Клип (Replay Buffer) сохранён".into(),
                ..Default::default()
            })
        }
        ObsAction::ToggleStream => {
            let active = client.streaming().toggle().await?;
            Ok(ExecutionOutcome {
                message: if active {
                    "OBS: Стрим запущен".into()
                } else {
                    "OBS: Стрим остановлен".into()
                },
                ..Default::default()
            })
        }
        ObsAction::SwitchScene { scene } => {
            client
                .scenes()
                .set_current_program_scene(scene.as_str())
                .await?;
            Ok(ExecutionOutcome {
                message: format!("OBS: Сцена → {scene}"),
                ..Default::default()
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_parser_handles_common_combos() {
        assert_eq!(parse_hotkey("Alt+F10").unwrap(), vec![Key::Alt, Key::F10]);
        assert_eq!(
            parse_hotkey("Ctrl + Shift + M").unwrap(),
            vec![Key::Control, Key::Shift, Key::Unicode('m')]
        );
        assert!(parse_hotkey("").is_err());
    }
}
