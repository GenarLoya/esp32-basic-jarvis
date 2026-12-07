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
//! - Detects rhythm patterns (`patterns.rs`) and runs the tool action connected to each one
//!   (`tools/`, e.g. turning a Roku TV on or off).
//!
//! Usage:
//!     cargo run --release                                    # beacon discovery, http://localhost:8080
//!     cargo run --release -- --board 192.168.0.205 --listen 127.0.0.1:9000

mod link;
mod patterns;
mod tools;

use std::collections::HashMap;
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
    #[arg(long, env = "JARVIS_BOARD")]
    board: Option<String>,

    /// Address to serve the console on (localhost only by default).
    #[arg(long, env = "JARVIS_LISTEN", default_value = "127.0.0.1:8080")]
    listen: SocketAddr,

    /// The console page (read from disk on every request).
    #[arg(long, env = "JARVIS_WEB", default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/web/index.html"))]
    web: PathBuf,

    /// Where the rhythm patterns are saved (JSON).
    #[arg(long, env = "JARVIS_PATTERNS", default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/patterns.json"))]
    patterns: PathBuf,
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
/// A tool action gives up after this (spec agent-tools: running actions).
const ACTION_TIMEOUT: Duration = Duration::from_secs(3);
/// Device status of every connection is checked this often (spec roku-tv: status).
const TOOL_STATUS_PERIOD: Duration = Duration::from_secs(10);

/// What started an action run: a pattern firing or the Test button.
#[derive(Clone, Copy, Debug)]
pub enum Trigger {
    Fire,
    Test,
}

impl Trigger {
    fn name(self) -> &'static str {
        match self {
            Trigger::Fire => "fire",
            Trigger::Test => "test",
        }
    }
}

/// A device whose status is tracked: tool id + parameter values.
type DeviceKey = (String, tools::Params);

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
    /// Rhythm patterns engine (change `sound-patterns`), fed with every telemetry sample.
    patterns: Mutex<patterns::Engine>,
    /// Wall-clock time of `start`, ms since the Unix epoch (for "last fired" in the page).
    start_epoch_ms: u64,
    /// Tools built into the agent (change `agent-tools-roku`).
    tools: tools::Registry,
    /// Action runs requested by fires (from the link thread) and tests; run by a tokio task.
    actions: tokio::sync::mpsc::UnboundedSender<(u32, Trigger)>,
    /// Last known status of every connected device.
    tool_status: Mutex<HashMap<DeviceKey, serde_json::Value>>,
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
        let _ = self.events.send(json!({"t": "tel", "s": t.sound, "i": t.intensity, "m": m, "r": t.raw}).to_string());
        let now = self.now_ms();
        let events = self.patterns.lock().unwrap().feed(now, f32::from(t.raw) / 1000.0);
        self.publish_pattern_events(events);
    }

    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    fn epoch_ms(&self, since_start_ms: u64) -> u64 {
        self.start_epoch_ms + since_start_ms
    }

    /// `{"t":"patterns","list":[...]}` with counters and last-fired times.
    fn patterns_json(&self) -> String {
        let engine = self.patterns.lock().unwrap();
        let list: Vec<_> = engine
            .store
            .patterns
            .iter()
            .map(|p| {
                let (count, last) = engine.stats.get(&p.id).copied().unwrap_or((0, 0));
                json!({
                    "id": p.id, "name": p.name, "enabled": p.enabled, "gaps_ms": p.gaps_ms,
                    "tolerance": p.tolerance, "count": count,
                    "last": (count > 0).then(|| self.epoch_ms(last)),
                    "connection": p.connection, "label": p.connection.as_ref().map(|c| self.tools.label(c)),
                })
            })
            .collect();
        json!({"t": "patterns", "list": list, "recording": engine.is_recording()}).to_string()
    }

    fn publish_pattern_events(&self, events: Vec<patterns::Event>) {
        use patterns::{Event, RecState};
        for e in events {
            let msg = match e {
                Event::Hit(h) => json!({"t": "hit", "s": h.strength}).to_string(),
                Event::Phrase(gaps) => json!({"t": "phrase", "gaps": gaps}).to_string(),
                Event::Fire { id, count } => {
                    let (name, connected) = {
                        let engine = self.patterns.lock().unwrap();
                        let p = engine.store.patterns.iter().find(|p| p.id == id);
                        (p.map(|p| p.name.clone()), p.is_some_and(|p| p.connection.is_some()))
                    };
                    println!("[patterns] fired {} (#{count})", name.as_deref().unwrap_or("?"));
                    if connected {
                        let _ = self.actions.send((id, Trigger::Fire));
                    }
                    json!({"t": "fire", "id": id, "count": count, "at": self.epoch_ms(self.now_ms())}).to_string()
                }
                Event::Rec(r) => match r {
                    RecState::Listening { id } => json!({"t": "rec", "state": "listening", "id": id}).to_string(),
                    RecState::Saved { id, gaps } => json!({"t": "rec", "state": "saved", "id": id, "gaps": gaps}).to_string(),
                    RecState::Cancelled => json!({"t": "rec", "state": "cancelled"}).to_string(),
                    RecState::Rejected { msg } => json!({"t": "rec", "state": "rejected", "msg": msg}).to_string(),
                },
                Event::Patterns => self.patterns_json(),
            };
            let _ = self.events.send(msg);
        }
    }

    fn status_msg(key: &DeviceKey, status: &serde_json::Value) -> String {
        json!({"t": "tool_status", "tool": key.0, "params": key.1, "status": status}).to_string()
    }

    /// Distinct devices used by the stored connections.
    fn connected_devices(&self) -> Vec<DeviceKey> {
        let engine = self.patterns.lock().unwrap();
        let mut keys: Vec<DeviceKey> = engine
            .store
            .patterns
            .iter()
            .filter_map(|p| p.connection.as_ref())
            .filter_map(|c| self.tools.validate(c).ok())
            .map(|c| (c.tool, c.params))
            .collect();
        keys.sort();
        keys.dedup();
        keys
    }
}

/// Checks one device's status and broadcasts it if it changed.
async fn refresh_status(shared: Arc<Shared>, key: DeviceKey) {
    if shared.tools.get(&key.0).is_none() {
        return;
    }
    let (s, k) = (shared.clone(), key.clone());
    let status = match tokio::time::timeout(
        ACTION_TIMEOUT,
        tokio::task::spawn_blocking(move || s.tools.get(&k.0).and_then(|t| t.status(&k.1))),
    )
    .await
    {
        Ok(Ok(Some(status))) => status,
        Ok(Ok(None)) => return,
        _ => json!({"reachable": false, "msg": "sin respuesta"}),
    };
    let changed = shared.tool_status.lock().unwrap().insert(key.clone(), status.clone()).as_ref() != Some(&status);
    if changed {
        let _ = shared.events.send(Shared::status_msg(&key, &status));
    }
}

/// Runs a pattern's connection (fire or test) and reports the result to every tab.
async fn run_connection(shared: Arc<Shared>, id: u32, trigger: Trigger) {
    let connection = shared.patterns.lock().unwrap().connection(id);
    let Some(conn) = connection else {
        let msg = json!({"t": "action", "id": id, "trigger": trigger.name(), "ok": false,
            "msg": "el patrón no tiene conexión", "at": shared.epoch_ms(shared.now_ms())});
        let _ = shared.events.send(msg.to_string());
        return;
    };
    let (s, c) = (shared.clone(), conn.clone());
    let result = match tokio::time::timeout(ACTION_TIMEOUT, tokio::task::spawn_blocking(move || s.tools.run(&c))).await {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => Err(format!("error interno: {e}")),
        Err(_) => Err(format!("sin respuesta en {} s", ACTION_TIMEOUT.as_secs())),
    };
    let label = shared.tools.label(&conn);
    match &result {
        Ok(note) => println!("[tools] {label} ({}, pattern {id}): ok {note}", trigger.name()),
        Err(e) => eprintln!("[tools] {label} ({}, pattern {id}): {e}", trigger.name()),
    }
    let msg = json!({
        "t": "action", "id": id, "tool": conn.tool, "action": conn.action, "label": label,
        "trigger": trigger.name(), "ok": result.is_ok(),
        "msg": match &result { Ok(n) => n.clone(), Err(e) => e.clone() },
        "at": shared.epoch_ms(shared.now_ms()),
    });
    let _ = shared.events.send(msg.to_string());
    if let Ok(c) = shared.tools.validate(&conn) {
        refresh_status(shared, (c.tool, c.params)).await;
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
    let mut args = Args::parse();
    // An empty JARVIS_BOARD (e.g. from a compose file) or "auto" means: discover by beacon.
    args.board = args.board.filter(|b| !b.trim().is_empty() && !b.trim().eq_ignore_ascii_case("auto"));

    let (actions_tx, mut actions_rx) = tokio::sync::mpsc::unbounded_channel();
    let shared = Arc::new(Shared {
        start: Instant::now(),
        link_open: AtomicBool::new(false),
        last_tel_ms: AtomicU64::new(0),
        events: broadcast::channel(256).0,
        conn_id: AtomicU64::new(0),
        board_addr: Mutex::new(None),
        board_info: Mutex::new(json!({"t": "board", "info": null}).to_string()),
        patterns: Mutex::new({
            let (store, warning) = patterns::load(&args.patterns);
            if let Some(w) = warning {
                eprintln!("[patterns] {w}; starting with an empty list");
            }
            patterns::Engine::new(store, Some(args.patterns.clone()))
        }),
        start_epoch_ms: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64),
        tools: tools::Registry::builtin(),
        actions: actions_tx,
        tool_status: Mutex::new(HashMap::new()),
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

    // Patterns: close quiet phrases and expire recordings even when no telemetry arrives.
    {
        let shared = shared.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(100));
            loop {
                tick.tick().await;
                let now = shared.now_ms();
                let events = shared.patterns.lock().unwrap().tick(now);
                shared.publish_pattern_events(events);
            }
        });
    }

    // Tools: run actions (each in its own task, never blocking telemetry or the console)...
    {
        let shared = shared.clone();
        tokio::spawn(async move {
            while let Some((id, trigger)) = actions_rx.recv().await {
                tokio::spawn(run_connection(shared.clone(), id, trigger));
            }
        });
    }
    // ...and check the status of every connected device every 10 s.
    {
        let shared = shared.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(TOOL_STATUS_PERIOD);
            loop {
                tick.tick().await;
                for key in shared.connected_devices() {
                    tokio::spawn(refresh_status(shared.clone(), key));
                }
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
    println!("  Patterns:        {}", args.patterns.display());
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
    /// Record a new pattern (no id) or re-record one.
    #[serde(rename = "rec_start")]
    RecStart { id: Option<u32> },
    #[serde(rename = "rec_cancel")]
    RecCancel,
    #[serde(rename = "pat_rename")]
    PatRename { id: u32, name: String },
    #[serde(rename = "pat_enable")]
    PatEnable { id: u32, enabled: bool },
    #[serde(rename = "pat_delete")]
    PatDelete { id: u32 },
    /// Connect a pattern to a tool action (`null` disconnects).
    #[serde(rename = "pat_connect")]
    PatConnect { id: u32, connection: Option<tools::Connection> },
    /// Run a pattern's connection now.
    #[serde(rename = "pat_test")]
    PatTest { id: u32 },
    /// Search the network for a tool's devices.
    #[serde(rename = "tool_discover")]
    ToolDiscover { tool: String },
    /// List the values a parameter can take, read from the device (e.g. the TV's apps).
    #[serde(rename = "tool_choices")]
    ToolChoices { tool: String, param: String, #[serde(default)] params: tools::Params },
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

    let mut hello = vec![
        state_json(*control.borrow_and_update()),
        app.shared.status_json(),
        target_json(&target.borrow_and_update()),
        app.shared.board_info.lock().unwrap().clone(),
        app.shared.tools.catalog_json(),
        app.shared.patterns_json(),
    ];
    hello.extend(app.shared.tool_status.lock().unwrap().iter().map(|(k, s)| Shared::status_msg(k, s)));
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
        In::RecStart { id } => {
            let now = app.shared.now_ms();
            let result = app.shared.patterns.lock().unwrap().start_recording(id, now);
            match result {
                Ok(ev) => {
                    app.shared.publish_pattern_events(vec![ev, patterns::Event::Patterns]);
                }
                Err(msg) => return Some(json!({"t": "error", "msg": msg}).to_string()),
            }
        }
        In::RecCancel => {
            let ev = app.shared.patterns.lock().unwrap().cancel_recording();
            app.shared.publish_pattern_events(ev.into_iter().chain([patterns::Event::Patterns]).collect());
        }
        In::PatRename { id, name } => return pattern_edit(app, |e| e.rename(id, &name)),
        In::PatEnable { id, enabled } => return pattern_edit(app, |e| e.set_enabled(id, enabled)),
        In::PatDelete { id } => return pattern_edit(app, |e| e.delete(id)),
        In::PatConnect { id, connection } => {
            let connection = match connection.map(|c| app.shared.tools.validate(&c)).transpose() {
                Ok(c) => c,
                Err(msg) => return Some(json!({"t": "error", "msg": msg}).to_string()),
            };
            let key = connection.as_ref().map(|c| (c.tool.clone(), c.params.clone()));
            let reply = pattern_edit(app, |e| e.set_connection(id, connection));
            if reply.is_none()
                && let Some(key) = key
            {
                tokio::spawn(refresh_status(app.shared.clone(), key));
            }
            return reply;
        }
        In::PatTest { id } => {
            let _ = app.shared.actions.send((id, Trigger::Test));
        }
        In::ToolDiscover { tool } => {
            if app.shared.tools.get(&tool).is_none_or(|t| !t.can_discover()) {
                return Some(json!({"t": "error", "msg": format!("{tool:?} no permite buscar dispositivos")}).to_string());
            }
            let shared = app.shared.clone();
            tokio::spawn(async move {
                let s = shared.clone();
                let t = tool.clone();
                let items = tokio::task::spawn_blocking(move || s.tools.get(&t).map(|t| t.discover()).unwrap_or_default())
                    .await
                    .unwrap_or_default();
                println!("[tools] search {tool}: {} found", items.len());
                let _ = shared.events.send(json!({"t": "discovered", "tool": tool, "items": items}).to_string());
            });
        }
        In::ToolChoices { tool, param, params } => {
            if app.shared.tools.get(&tool).is_none() {
                return Some(json!({"t": "error", "msg": format!("herramienta desconocida: {tool:?}")}).to_string());
            }
            let shared = app.shared.clone();
            tokio::spawn(async move {
                let (s, t, p, prm) = (shared.clone(), tool.clone(), param.clone(), params);
                let result = match tokio::time::timeout(
                    ACTION_TIMEOUT,
                    tokio::task::spawn_blocking(move || s.tools.get(&t).map_or(Err("herramienta desconocida".into()), |t| t.choices(&p, &prm))),
                )
                .await
                {
                    Ok(Ok(r)) => r,
                    Ok(Err(e)) => Err(format!("error interno: {e}")),
                    Err(_) => Err(format!("sin respuesta en {} s", ACTION_TIMEOUT.as_secs())),
                };
                let msg = match result {
                    Ok(items) => json!({"t": "choices", "tool": tool, "param": param, "items": items}),
                    Err(e) => json!({"t": "choices", "tool": tool, "param": param, "error": e}),
                };
                let _ = shared.events.send(msg.to_string());
            });
        }
    }
    None
}

/// Runs a pattern edit; on success every tab gets the new list, on error only this tab.
fn pattern_edit(app: &App, f: impl FnOnce(&mut patterns::Engine) -> Result<(), String>) -> Option<String> {
    let result = f(&mut app.shared.patterns.lock().unwrap());
    match result {
        Ok(()) => {
            app.shared.publish_pattern_events(vec![patterns::Event::Patterns]);
            None
        }
        Err(msg) => Some(json!({"t": "error", "msg": msg}).to_string()),
    }
}
