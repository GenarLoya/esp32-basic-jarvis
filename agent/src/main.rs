//! Jarvis agent: web console on the PC, linked to the ESP32 over Wi-Fi.
//!
//!   browser  <== WebSocket ==>  this agent  == TCP over Wi-Fi ==>  ESP32 (firmware/)
//!
//! - Serves `web/index.html` (read from disk on every request: edit it and reload).
//! - Keeps the control state (Auto/Manual, manual level) shared by every tab.
//! - Forwards telemetry (`@T` lines) to the browser for the live graph.
//! - Finds the board by its UDP beacon (or `--board`, or the address set from the console) and
//!   sends mode/level/heartbeat/impulses (`link.rs`, wire format in `protocol/`).
//! - Reads the board's status JSON (`http://<board>/info`) every 2 s for the Board panel.
//!
//! Usage:
//!     cargo run --release                                    # beacon discovery, http://localhost:8080
//!     cargo run --release -- --board 192.168.0.205 --listen 127.0.0.1:9000

mod link;

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse};
use axum::routing::get;
use clap::Parser;
use protocol::{Mode, Telemetry};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::{broadcast, watch};

#[derive(Parser)]
#[command(about = "Jarvis web console: http://localhost:8080 <-> ESP32 over Wi-Fi")]
struct Args {
    /// Starting board address (IP or host, optional :port); it can be changed from the console.
    /// Default: discover it by its UDP beacon.
    #[arg(long)]
    board: Option<String>,

    /// Address to serve the console on (localhost only by default).
    #[arg(long, default_value = "127.0.0.1:8080")]
    listen: SocketAddr,

    /// The console page (read from disk on every request).
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/web/index.html"))]
    web: PathBuf,
}

/// What the user controls; one value shared by every tab and the serial thread.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Control {
    pub mode: Mode,
    /// Manual "breath level", 0.0..=1.0 (only used in Manual mode).
    pub level: f32,
    /// Animation style on the LED matrix (re-sent on every reconnect).
    pub style: anim::Style,
}

/// Burst = this many impulses, this far apart (design D6).
const BURST_COUNT: u32 = 5;
const BURST_GAP: Duration = Duration::from_millis(250);
/// The board counts as alive while telemetry arrived within this window.
const ALIVE_WINDOW: Duration = Duration::from_secs(1);
/// How often the board's status JSON is fetched for the Board panel (spec: at least every 5 s).
const INFO_PERIOD: Duration = Duration::from_secs(2);

/// State shared with the link thread.
pub struct Shared {
    start: Instant,
    /// TCP connection to the board is open.
    pub link_open: AtomicBool,
    /// Milliseconds since `start` of the last telemetry line (0 = never).
    last_tel_ms: AtomicU64,
    /// JSON messages for every connected tab.
    events: broadcast::Sender<String>,
    /// Number of the current board connection (an old reader can't close a newer link).
    pub conn_id: AtomicU64,
    /// Address of the current board connection, if any.
    board_addr: Mutex<Option<SocketAddr>>,
    /// Last `{"t":"board",...}` message, sent to new tabs.
    board_info: Mutex<String>,
}

impl Shared {
    fn board_alive(&self) -> bool {
        let last = self.last_tel_ms.load(Ordering::Relaxed);
        last != 0 && self.start.elapsed().as_millis() as u64 - last <= ALIVE_WINDOW.as_millis() as u64
    }

    fn status_json(&self) -> String {
        json!({"t": "status", "link": self.link_open.load(Ordering::Relaxed), "board": self.board_alive()})
            .to_string()
    }

    pub fn set_board_addr(&self, addr: Option<SocketAddr>) {
        *self.board_addr.lock().unwrap() = addr;
    }

    fn board_ip(&self) -> Option<IpAddr> {
        self.board_addr.lock().unwrap().map(|a| a.ip())
    }

    fn set_board_info(&self, info: Option<serde_json::Value>) {
        let msg = json!({"t": "board", "info": info}).to_string();
        *self.board_info.lock().unwrap() = msg.clone();
        let _ = self.events.send(msg);
    }

    pub fn notify_status(&self) {
        let _ = self.events.send(self.status_json());
    }

    pub fn telemetry(&self, t: Telemetry) {
        let was_alive = self.board_alive();
        self.last_tel_ms.store((self.start.elapsed().as_millis() as u64).max(1), Ordering::Relaxed);
        if !was_alive {
            self.notify_status();
        }
        let m = if t.mode == Mode::Manual { "M" } else { "A" };
        let _ = self.events.send(json!({"t": "tel", "s": t.sound, "i": t.intensity, "m": m}).to_string());
    }
}

#[derive(Clone)]
struct App {
    web: Arc<PathBuf>,
    shared: Arc<Shared>,
    control: Arc<watch::Sender<Control>>,
    /// Board address (None = discovery by beacon), changed from the console (design D10).
    target: Arc<watch::Sender<Option<String>>>,
    impulses: mpsc::Sender<f32>,
}

#[tokio::main]
async fn main() {
    let args = Args::parse();

    let shared = Arc::new(Shared {
        start: Instant::now(),
        link_open: AtomicBool::new(false),
        last_tel_ms: AtomicU64::new(0),
        events: broadcast::channel(256).0,
        conn_id: AtomicU64::new(0),
        board_addr: Mutex::new(None),
        board_info: Mutex::new(json!({"t": "board", "info": null}).to_string()),
    });
    let (control_tx, control_rx) = watch::channel(Control { mode: Mode::Auto, level: 0.3, style: anim::Style::Waves });
    let (impulse_tx, impulse_rx) = mpsc::channel();

    let (target_tx, target_rx) = watch::channel(args.board.clone());
    link::spawn(target_rx, control_rx, impulse_rx, shared.clone());

    // Board panel: fetch the board's status JSON while connected (spec: board info panel).
    {
        let shared = shared.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(INFO_PERIOD);
            loop {
                tick.tick().await;
                let info = match shared.board_ip() {
                    Some(ip) => tokio::task::spawn_blocking(move || link::fetch_info(ip)).await.ok().flatten(),
                    None => None,
                };
                shared.set_board_info(info);
            }
        });
    }

    // Status heartbeat for the page (spec: status updates within 2 s).
    {
        let shared = shared.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(500));
            loop {
                tick.tick().await;
                shared.notify_status();
            }
        });
    }

    let app = App {
        web: Arc::new(args.web.clone()),
        shared,
        control: Arc::new(control_tx),
        target: Arc::new(target_tx),
        impulses: impulse_tx,
    };
    let router = Router::new().route("/", get(page)).route("/ws", get(ws)).with_state(app);

    let listener = tokio::net::TcpListener::bind(args.listen)
        .await
        .unwrap_or_else(|e| panic!("can't listen on {}: {e}", args.listen));
    println!();
    println!("  Jarvis console:  http://{}/", args.listen);
    match &args.board {
        Some(b) => println!("  Board:           {b}"),
        None => println!("  Board:           discovered by beacon on UDP {}", protocol::BEACON_PORT),
    }
    println!("  Page:            {}", args.web.display());
    println!();
    axum::serve(listener, router).await.unwrap();
}

async fn page(State(app): State<App>) -> impl IntoResponse {
    match tokio::fs::read_to_string(app.web.as_path()).await {
        Ok(html) => Html(html).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("can't read {}: {e}", app.web.display()))
            .into_response(),
    }
}

async fn ws(upgrade: WebSocketUpgrade, State(app): State<App>) -> impl IntoResponse {
    upgrade.on_upgrade(move |socket| client(socket, app))
}

/// Browser -> agent messages (JSON, field `t`).
#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum In {
    Mode { mode: String },
    Level { v: f32 },
    Impulse { s: f32 },
    Burst { s: f32 },
    Target { addr: String },
    Style { style: String },
}

fn target_json(t: &Option<String>) -> String {
    json!({"t": "target", "addr": t.as_deref().unwrap_or(""), "auto": t.is_none()}).to_string()
}

/// A board address typed in the console: an IP or `ip:port`.
fn valid_board_addr(a: &str) -> bool {
    a.parse::<IpAddr>().is_ok() || a.parse::<SocketAddr>().is_ok()
}

fn state_json(c: Control) -> String {
    let mode = if c.mode == Mode::Manual { "manual" } else { "auto" };
    json!({"t": "state", "mode": mode, "level": c.level, "style": c.style.name()}).to_string()
}

async fn client(mut socket: WebSocket, app: App) {
    let mut events = app.shared.events.subscribe();
    let mut control = app.control.subscribe();
    let mut target = app.target.subscribe();

    let hello = [
        state_json(*control.borrow_and_update()),
        app.shared.status_json(),
        target_json(&target.borrow_and_update()),
        app.shared.board_info.lock().unwrap().clone(),
    ];
    for msg in hello {
        if socket.send(Message::Text(msg.into())).await.is_err() {
            return;
        }
    }

    loop {
        tokio::select! {
            incoming = socket.recv() => {
                let Some(Ok(msg)) = incoming else { return };
                let Message::Text(text) = msg else { continue };
                match serde_json::from_str::<In>(&text) {
                    Ok(cmd) => {
                        if let Some(reply) = handle(cmd, &app)
                            && socket.send(Message::Text(reply.into())).await.is_err()
                        {
                            return;
                        }
                    }
                    Err(e) => eprintln!("[ws] ignoring message {text:?}: {e}"),
                }
            }
            changed = control.changed() => {
                if changed.is_err() { return; }
                let c = *control.borrow_and_update();
                if socket.send(Message::Text(state_json(c).into())).await.is_err() { return; }
            }
            changed = target.changed() => {
                if changed.is_err() { return; }
                let t = target.borrow_and_update().clone();
                if socket.send(Message::Text(target_json(&t).into())).await.is_err() { return; }
            }
            event = events.recv() => {
                match event {
                    Ok(text) => {
                        if socket.send(Message::Text(text.into())).await.is_err() { return; }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => return,
                }
            }
        }
    }
}

/// Applies a browser command; returns a reply for that tab only (errors).
fn handle(cmd: In, app: &App) -> Option<String> {
    match cmd {
        In::Mode { mode } => {
            let mode = if mode.eq_ignore_ascii_case("manual") { Mode::Manual } else { Mode::Auto };
            app.control.send_if_modified(|c| std::mem::replace(&mut c.mode, mode) != mode);
        }
        In::Level { v } => {
            let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
            app.control.send_if_modified(|c| std::mem::replace(&mut c.level, v) != v);
        }
        In::Impulse { s } => {
            let _ = app.impulses.send(s.clamp(0.0, 1.0));
        }
        In::Burst { s } => {
            let tx = app.impulses.clone();
            let s = s.clamp(0.0, 1.0);
            tokio::spawn(async move {
                for i in 0..BURST_COUNT {
                    if i > 0 {
                        tokio::time::sleep(BURST_GAP).await;
                    }
                    if tx.send(s).is_err() {
                        return;
                    }
                }
            });
        }
        In::Style { style } => match anim::Style::from_name(&style) {
            Some(s) => {
                app.control.send_if_modified(|c| std::mem::replace(&mut c.style, s) != s);
            }
            None => {
                return Some(json!({"t": "error", "msg": format!("estilo desconocido: {style:?}")}).to_string());
            }
        },
        In::Target { addr } => {
            let addr = addr.trim();
            let new = if addr.is_empty() || addr.eq_ignore_ascii_case("auto") {
                None
            } else if valid_board_addr(addr) {
                Some(addr.to_string())
            } else {
                return Some(
                    json!({"t": "error", "msg": format!("dirección inválida: {addr:?} (usa una IP o ip:puerto)")})
                        .to_string(),
                );
            };
            println!("[link] board target set from the console: {}", new.as_deref().unwrap_or("auto (beacon)"));
            app.target.send_if_modified(|t| std::mem::replace(t, new.clone()) != new);
        }
    }
    None
}
