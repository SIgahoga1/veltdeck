use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct NowPlayingInfo {
    pub active: bool,
    pub title: String,
    pub artist: String,
    pub app_id: String,
    pub is_playing: bool,
    pub thumbnail_data_url: Option<String>,
    pub accent_hex: Option<String>,
}

#[cfg(windows)]
mod win_smtc {
    use super::NowPlayingInfo;
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    use windows::Storage::Streams::{Buffer, InputStreamOptions};

    pub fn poll_now_playing() -> NowPlayingInfo {
        let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() else {
            return NowPlayingInfo::default();
        };
        let Ok(mgr) = op.get() else {
            return NowPlayingInfo::default();
        };
        let Ok(session) = mgr.GetCurrentSession() else {
            return NowPlayingInfo::default();
        };

        let app_id = session
            .SourceAppUserModelId()
            .map(|h| h.to_string())
            .unwrap_or_default();

        let is_playing = session
            .GetPlaybackInfo()
            .ok()
            .and_then(|p| p.PlaybackStatus().ok())
            .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
            .unwrap_or(false);

        let Ok(props_op) = session.TryGetMediaPropertiesAsync() else {
            return NowPlayingInfo::default();
        };
        let Ok(props) = props_op.get() else {
            return NowPlayingInfo::default();
        };

        let title = props.Title().map(|h| h.to_string()).unwrap_or_default();
        let artist = props.Artist().map(|h| h.to_string()).unwrap_or_default();
        if title.trim().is_empty() && artist.trim().is_empty() {
            return NowPlayingInfo::default();
        }

        let mut thumbnail_data_url = None;
        let mut accent_hex = None;
        if let Ok(thumb_ref) = props.Thumbnail() {
            if let Ok(stream_op) = thumb_ref.OpenReadAsync() {
                if let Ok(stream) = stream_op.get() {
                    let size = stream.Size().unwrap_or(0).min(180 * 1024) as u32;
                    if size > 64 {
                        if let Ok(buf) = Buffer::Create(size) {
                            if let Ok(read_op) =
                                stream.ReadAsync(&buf, size, InputStreamOptions::ReadAhead)
                            {
                                if let Ok(filled) = read_op.get() {
                                    if let Ok(reader) =
                                        windows::Storage::Streams::DataReader::FromBuffer(&filled)
                                    {
                                        let len = filled.Length().unwrap_or(0) as usize;
                                        let mut bytes = vec![0u8; len];
                                        if reader.ReadBytes(&mut bytes).is_ok() && bytes.len() > 32
                                        {
                                            let mime = if bytes.starts_with(&[0x89, b'P', b'N', b'G'])
                                            {
                                                "image/png"
                                            } else {
                                                "image/jpeg"
                                            };
                                            accent_hex = Some(derive_soft_accent(&bytes, &title));
                                            thumbnail_data_url = Some(format!(
                                                "data:{mime};base64,{}",
                                                STANDARD.encode(&bytes)
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if accent_hex.is_none() {
            accent_hex = Some(derive_soft_accent(&[], &title));
        }

        NowPlayingInfo {
            active: true,
            title,
            artist,
            app_id,
            is_playing,
            thumbnail_data_url,
            accent_hex,
        }
    }

    fn derive_soft_accent(bytes: &[u8], seed: &str) -> String {
        // Calm curated album-tint palette (keeps UI tasteful, never garish neon)
        const PALETTE: &[&str] = &[
            "#6366F1", "#8B5CF6", "#0EA5E9", "#10B981", "#F59E0B", "#EC4899", "#F43F5E", "#14B8A6",
        ];
        let mut hash: u64 = 14695981039346656037;
        for &b in bytes.iter().step_by(31).take(64) {
            hash ^= b as u64;
            hash = hash.wrapping_mul(1099511628211);
        }
        for b in seed.bytes() {
            hash ^= b as u64;
            hash = hash.wrapping_mul(1099511628211);
        }
        PALETTE[(hash as usize) % PALETTE.len()].to_string()
    }
}

pub fn poll_now_playing() -> NowPlayingInfo {
    #[cfg(windows)]
    {
        win_smtc::poll_now_playing()
    }
    #[cfg(not(windows))]
    {
        NowPlayingInfo::default()
    }
}
