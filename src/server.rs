use crate::config::DeckConfig;
use crate::executor;
use crate::icons;
use crate::usb_bridge::{ConnectionSnapshot, scan_connection_snapshot};
use axum::{
    Json, Router,
    extract::{
        Path as AxumPath, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use chrono::Local;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{
    Arc, RwLock,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use tokio::sync::broadcast;

const ANDROID_HTML: &str = include_str!("../assets/android_pwa/index.html");
const ANDROID_MANIFEST: &str = include_str!("../assets/android_pwa/manifest.webmanifest");
const ANDROID_ICON_SVG: &str = include_str!("../assets/android_pwa/icon.svg");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityEntry {
    pub time: String,
    pub source: String,
    pub label: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Sync {
        config: DeckConfig,
        obs_recording: bool,
        connected_clients: usize,
    },
    Ack {
        button_id: String,
        ok: bool,
        message: String,
        obs_recording: bool,
    },
    Pong {
        ts: u64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    Trigger { button_id: String },
    Ping { ts: u64 },
}

#[derive(Debug, Serialize)]
struct HealthResponse {
    app: String,
    version: &'static str,
    port: u16,
    connected_clients: usize,
    obs_recording: bool,
}

pub struct AppHub {
    pub config_path: PathBuf,
    pub config: RwLock<DeckConfig>,
    pub connection: RwLock<ConnectionSnapshot>,
    pub activity: RwLock<VecDeque<ActivityEntry>>,
    pub connected_clients: AtomicUsize,
    pub obs_recording: AtomicBool,
    pub last_triggered_id: RwLock<Option<String>>,
    pub tx: broadcast::Sender<ServerMessage>,
    pub ui_revision: AtomicUsize,
}

impl AppHub {
    pub fn new(config_path: PathBuf, config: DeckConfig) -> Arc<Self> {
        let port = config.port;
        let conn = scan_connection_snapshot(port, config.preferred_ip.as_deref(), true);
        let (tx, _) = broadcast::channel(64);
        let mut activity = VecDeque::with_capacity(40);
        activity.push_front(ActivityEntry {
            time: Local::now().format("%H:%M:%S").to_string(),
            source: "SYS".into(),
            label: "VeltDeck запущен".into(),
            ok: true,
            detail: format!("Порт {} · {}", port, conn.wifi_url),
        });
        Arc::new(Self {
            config_path,
            config: RwLock::new(config),
            connection: RwLock::new(conn),
            activity: RwLock::new(activity),
            connected_clients: AtomicUsize::new(0),
            obs_recording: AtomicBool::new(false),
            last_triggered_id: RwLock::new(None),
            tx,
            ui_revision: AtomicUsize::new(1),
        })
    }

    pub fn snapshot_config(&self) -> DeckConfig {
        self.config.read().unwrap().clone()
    }

    pub fn snapshot_connection(&self) -> ConnectionSnapshot {
        self.connection.read().unwrap().clone()
    }

    pub fn snapshot_activity(&self) -> Vec<ActivityEntry> {
        self.activity.read().unwrap().iter().cloned().collect()
    }

    pub fn update_config(&self, new_cfg: DeckConfig) {
        let _ = new_cfg.save(&self.config_path);
        *self.config.write().unwrap() = new_cfg.clone();
        self.bump_ui();
        let _ = self.tx.send(ServerMessage::Sync {
            config: new_cfg,
            obs_recording: self.obs_recording.load(Ordering::Relaxed),
            connected_clients: self.connected_clients.load(Ordering::Relaxed),
        });
    }

    pub fn push_log(&self, source: &str, label: &str, ok: bool, detail: String) {
        let mut log = self.activity.write().unwrap();
        log.push_front(ActivityEntry {
            time: Local::now().format("%H:%M:%S").to_string(),
            source: source.into(),
            label: label.into(),
            ok,
            detail,
        });
        while log.len() > 30 {
            log.pop_back();
        }
        self.bump_ui();
    }

    pub fn refresh_connection(&self, auto_bridge_usb: bool) -> ConnectionSnapshot {
        let (port, preferred_ip) = {
            let cfg = self.config.read().unwrap();
            (cfg.port, cfg.preferred_ip.clone())
        };
        let snap = scan_connection_snapshot(port, preferred_ip.as_deref(), auto_bridge_usb);
        *self.connection.write().unwrap() = snap.clone();
        self.bump_ui();
        snap
    }

    pub fn bump_ui(&self) {
        self.ui_revision.fetch_add(1, Ordering::Relaxed);
    }

    pub fn revision(&self) -> usize {
        self.ui_revision.load(Ordering::Relaxed)
    }

    pub async fn trigger_button(self: &Arc<Self>, button_id: &str, source: &str) -> ServerMessage {
        let (button_opt, obs_settings) = {
            let cfg = self.config.read().unwrap();
            (cfg.find_button(button_id).cloned(), cfg.obs.clone())
        };

        let Some(button) = button_opt else {
            let msg = format!("Кнопка '{button_id}' не найдена");
            self.push_log(source, button_id, false, msg.clone());
            return ServerMessage::Ack {
                button_id: button_id.to_string(),
                ok: false,
                message: msg,
                obs_recording: self.obs_recording.load(Ordering::Relaxed),
            };
        };

        *self.last_triggered_id.write().unwrap() = Some(button.id.clone());
        self.bump_ui();

        match executor::execute_button(&button, &obs_settings).await {
            Ok(outcome) => {
                if let Some(rec) = outcome.obs_recording {
                    self.obs_recording.store(rec, Ordering::Relaxed);
                }
                let obs_rec = self.obs_recording.load(Ordering::Relaxed);
                self.push_log(source, &button.label, true, outcome.message.clone());
                let ack = ServerMessage::Ack {
                    button_id: button.id.clone(),
                    ok: true,
                    message: outcome.message,
                    obs_recording: obs_rec,
                };
                let _ = self.tx.send(ack.clone());
                ack
            }
            Err(err) => {
                let detail = err.to_string();
                self.push_log(source, &button.label, false, detail.clone());
                let ack = ServerMessage::Ack {
                    button_id: button.id.clone(),
                    ok: false,
                    message: detail,
                    obs_recording: self.obs_recording.load(Ordering::Relaxed),
                };
                let _ = self.tx.send(ack.clone());
                ack
            }
        }
    }
}

pub fn spawn_background_services(hub: Arc<AppHub>) -> tokio::runtime::Runtime {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("veltdeck-net")
        .build()
        .expect("failed to build Tokio runtime");

    let server_hub = hub.clone();
    rt.spawn(async move {
        let port = server_hub.snapshot_config().port;
        let app = Router::new()
            .route("/", get(serve_index))
            .route("/manifest.webmanifest", get(serve_manifest))
            .route("/icon.svg", get(serve_icon))
            .route("/icons/{name}", get(serve_icon_png))
            .route("/api/health", get(serve_health))
            .route("/ws", get(ws_handler))
            .with_state(server_hub.clone());

        let addr = format!("0.0.0.0:{port}");
        match tokio::net::TcpListener::bind(&addr).await {
            Ok(listener) => {
                server_hub.push_log("NET", "Сервер активен", true, format!("Слушает {addr}"));
                if let Err(e) = axum::serve(listener, app).await {
                    server_hub.push_log("NET", "Ошибка сервера", false, e.to_string());
                }
            }
            Err(e) => {
                server_hub.push_log(
                    "NET",
                    "Порт занят",
                    false,
                    format!("Не удалось открыть {addr}: {e}"),
                );
            }
        }
    });

    let poll_hub = hub.clone();
    rt.spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(5));
        interval.tick().await;
        loop {
            interval.tick().await;
            let hub_clone = poll_hub.clone();
            let _ = tokio::task::spawn_blocking(move || {
                hub_clone.refresh_connection(true);
            })
            .await;
        }
    });

    rt
}

async fn serve_index() -> Html<&'static str> {
    Html(ANDROID_HTML)
}

async fn serve_manifest() -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/manifest+json; charset=utf-8")],
        ANDROID_MANIFEST,
    )
        .into_response()
}

async fn serve_icon() -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")],
        ANDROID_ICON_SVG,
    )
        .into_response()
}

async fn serve_icon_png(AxumPath(name): AxumPath<String>) -> Response {
    match icons::png_bytes(&name) {
        Some(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "image/png"),
                (header::CACHE_CONTROL, "public, max-age=86400"),
            ],
            bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn serve_health(State(hub): State<Arc<AppHub>>) -> Json<HealthResponse> {
    let cfg = hub.snapshot_config();
    Json(HealthResponse {
        app: cfg.app_name,
        version: env!("CARGO_PKG_VERSION"),
        port: cfg.port,
        connected_clients: hub.connected_clients.load(Ordering::Relaxed),
        obs_recording: hub.obs_recording.load(Ordering::Relaxed),
    })
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(hub): State<Arc<AppHub>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, hub))
}

async fn handle_socket(socket: WebSocket, hub: Arc<AppHub>) {
    let count = hub.connected_clients.fetch_add(1, Ordering::Relaxed) + 1;
    hub.push_log(
        "PHONE",
        "Android подключён",
        true,
        format!("Активных пультов: {count}"),
    );

    let (mut sender, mut receiver) = socket.split();
    let mut rx = hub.tx.subscribe();

    let init_msg = ServerMessage::Sync {
        config: hub.snapshot_config(),
        obs_recording: hub.obs_recording.load(Ordering::Relaxed),
        connected_clients: count,
    };
    if let Ok(json) = serde_json::to_string(&init_msg) {
        let _ = sender.send(Message::Text(json.into())).await;
    }

    let (direct_tx, mut direct_rx) = tokio::sync::mpsc::channel::<ServerMessage>(32);

    let send_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                Ok(broadcast_msg) = rx.recv() => {
                    if let Ok(json) = serde_json::to_string(&broadcast_msg) {
                        if sender.send(Message::Text(json.into())).await.is_err() {
                            break;
                        }
                    }
                }
                Some(direct_msg) = direct_rx.recv() => {
                    if let Ok(json) = serde_json::to_string(&direct_msg) {
                        if sender.send(Message::Text(json.into())).await.is_err() {
                            break;
                        }
                    }
                }
                else => break,
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        if let Message::Text(text) = msg {
            if let Ok(client_msg) = serde_json::from_str::<ClientMessage>(&text) {
                match client_msg {
                    ClientMessage::Trigger { button_id } => {
                        let hub_c = hub.clone();
                        let dtx = direct_tx.clone();
                        tokio::spawn(async move {
                            let ack = hub_c.trigger_button(&button_id, "ANDROID").await;
                            let _ = dtx.send(ack).await;
                        });
                    }
                    ClientMessage::Ping { ts } => {
                        let _ = direct_tx.send(ServerMessage::Pong { ts }).await;
                    }
                }
            }
        }
    }

    send_task.abort();
    let remaining = hub.connected_clients.fetch_sub(1, Ordering::Relaxed).saturating_sub(1);
    hub.push_log(
        "PHONE",
        "Android отключён",
        true,
        format!("Активных пультов: {remaining}"),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_messages_roundtrip_json() {
        let client_trigger: ClientMessage =
            serde_json::from_str(r#"{"type":"trigger","button_id":"discord"}"#).unwrap();
        assert!(matches!(
            client_trigger,
            ClientMessage::Trigger { button_id } if button_id == "discord"
        ));

        let sync = ServerMessage::Sync {
            config: DeckConfig::default(),
            obs_recording: false,
            connected_clients: 1,
        };
        let encoded = serde_json::to_string(&sync).unwrap();
        assert!(encoded.contains("\"type\":\"sync\""));
        assert!(encoded.contains("\"theme\":\"obsidian\""));
        assert!(encoded.contains("\"default_keep_screen_on\":true"));
    }
}
