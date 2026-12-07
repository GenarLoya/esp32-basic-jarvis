//! Roku TV tool (design D4): Roku External Control Protocol over plain std networking.
//!
//! - Discovery: SSDP `M-SEARCH` with `ST: roku:ecp` to 239.255.255.250:1900; each Roku answers
//!   by unicast with `LOCATION: http://<ip>:8060/`.
//! - Status: `GET /query/device-info` (XML: friendly-device-name, model-name, power-mode).
//! - Actions: `POST /keypress/PowerOn|PowerOff|Power`, and `POST /launch/<app id>` to open an app.
//! - Apps installed on the TV: `GET /query/apps` (`<app id="837" ...>YouTube</app>`).
//!
//! The TV must allow network control (Settings → System → Advanced system settings →
//! Control by mobile apps → Network access), and "Fast TV start" for "on" from standby.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{ActionDef, ParamDef, ParamKind, Params, Tool};

pub const ECP_PORT: u16 = 8060;
const SSDP_ADDR: &str = "239.255.255.250:1900";
const HTTP_TIMEOUT: Duration = Duration::from_millis(1200);
const DISCOVER_WINDOW: Duration = Duration::from_millis(2500);
/// After PowerOn, before launching an app on a TV that was in standby.
const WAKE_DELAY: Duration = Duration::from_millis(800);

pub struct RokuTv {
    /// ECP port (8060; tests use a fake server on another port).
    pub port: u16,
}

impl Default for RokuTv {
    fn default() -> Self {
        Self { port: ECP_PORT }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceInfo {
    pub name: String,
    pub model: String,
    /// Raw `power-mode` (PowerOn, DisplayOff, Ready, Headless...).
    pub power_mode: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Power {
    On,
    Standby,
    Unknown,
}

impl Power {
    pub fn from_mode(mode: &str) -> Self {
        match mode {
            "PowerOn" => Power::On,
            "DisplayOff" | "Ready" | "Headless" | "Standby" => Power::Standby,
            _ => Power::Unknown,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Power::On => "on",
            Power::Standby => "standby",
            Power::Unknown => "unknown",
        }
    }
}

impl RokuTv {
    fn addr(&self, params: &Params) -> Result<SocketAddr, String> {
        let ip: Ipv4Addr = params
            .get("ip")
            .and_then(|s| s.parse().ok())
            .ok_or("la Roku TV no está configurada (falta la IP)")?;
        Ok(SocketAddr::new(IpAddr::V4(ip), self.port))
    }

    pub fn device_info(&self, addr: SocketAddr) -> Result<DeviceInfo, String> {
        let (status, body) = http(addr, "GET", "/query/device-info")?;
        if status != 200 {
            return Err(status_message(status));
        }
        parse_device_info(&body).ok_or_else(|| "respuesta de device-info no reconocida".into())
    }

    pub fn keypress(&self, addr: SocketAddr, key: &str) -> Result<(), String> {
        self.post(addr, &format!("/keypress/{key}"))
    }

    pub fn launch(&self, addr: SocketAddr, app: &str) -> Result<(), String> {
        self.post(addr, &format!("/launch/{app}"))
    }

    fn post(&self, addr: SocketAddr, path: &str) -> Result<(), String> {
        let (status, _) = http(addr, "POST", path)?;
        if (200..300).contains(&status) { Ok(()) } else { Err(status_message(status)) }
    }

    /// Apps installed on the TV: (id, name).
    pub fn apps(&self, addr: SocketAddr) -> Result<Vec<(String, String)>, String> {
        let (status, body) = http(addr, "GET", "/query/apps")?;
        if status != 200 {
            return Err(status_message(status));
        }
        Ok(parse_apps(&body))
    }
}

impl Tool for RokuTv {
    fn id(&self) -> &'static str {
        "roku-tv-connection"
    }

    fn name(&self) -> &'static str {
        "Roku TV"
    }

    fn actions(&self) -> &'static [ActionDef] {
        &[
            ActionDef { id: "on", name: "Encender", params: &[] },
            ActionDef { id: "off", name: "Apagar", params: &[] },
            ActionDef { id: "toggle", name: "Alternar", params: &[] },
            ActionDef {
                id: "launch",
                name: "Abrir app",
                params: &[
                    ParamDef { id: "app", label: "App", kind: ParamKind::AppId, choices: true, default: None },
                    ParamDef {
                        id: "when_off",
                        label: "Ejecutar si la TV está apagada",
                        kind: ParamKind::Bool,
                        choices: false,
                        default: Some("true"),
                    },
                ],
            },
        ]
    }

    fn params(&self) -> &'static [ParamDef] {
        &[ParamDef { id: "ip", label: "IP de la TV", kind: ParamKind::Ipv4, choices: false, default: None }]
    }

    fn run(&self, action: &str, params: &Params) -> Result<String, String> {
        let addr = self.addr(params)?;
        let key = match action {
            "on" => "PowerOn",
            "off" => "PowerOff",
            "toggle" => toggle_key(self.device_info(addr).ok().map(|i| Power::from_mode(&i.power_mode))),
            "launch" => {
                let app = params.get("app").ok_or("falta la app")?;
                let when_off = params.get("when_off").is_none_or(|v| v == "true");
                let power = self.device_info(addr).ok().map(|i| Power::from_mode(&i.power_mode));
                if power == Some(Power::Standby) {
                    if !when_off {
                        return Ok("omitido: la TV está apagada".into());
                    }
                    self.keypress(addr, "PowerOn")?;
                    std::thread::sleep(WAKE_DELAY);
                }
                self.launch(addr, app)?;
                return Ok(format!("launch {app}"));
            }
            other => return Err(format!("acción desconocida: {other:?}")),
        };
        self.keypress(addr, key)?;
        Ok(key.to_string())
    }

    fn status(&self, params: &Params) -> Option<Value> {
        let addr = self.addr(params).ok()?;
        Some(match self.device_info(addr) {
            Ok(i) => json!({
                "reachable": true, "name": i.name, "model": i.model,
                "power": Power::from_mode(&i.power_mode).name(),
            }),
            Err(msg) => json!({"reachable": false, "msg": msg}),
        })
    }

    fn can_discover(&self) -> bool {
        true
    }

    fn choices(&self, param: &str, params: &Params) -> Result<Vec<Value>, String> {
        if param != "app" {
            return Err(format!("la Roku TV no ofrece opciones para {param:?}"));
        }
        let mut apps = self.apps(self.addr(params)?)?;
        apps.sort_by_key(|(_, name)| name.to_lowercase());
        Ok(apps.into_iter().map(|(id, name)| json!({"value": id, "label": name})).collect())
    }

    fn discover(&self) -> Vec<Value> {
        let ips = ssdp_search(DISCOVER_WINDOW).unwrap_or_else(|e| {
            eprintln!("[roku] SSDP search failed: {e}");
            Vec::new()
        });
        std::thread::scope(|s| {
            let handles: Vec<_> = ips
                .iter()
                .map(|&ip| {
                    s.spawn(move || {
                        let info = self.device_info(SocketAddr::new(IpAddr::V4(ip), self.port)).ok();
                        json!({
                            "ip": ip.to_string(),
                            "name": info.as_ref().map_or("Roku", |i| i.name.as_str()),
                            "model": info.as_ref().map_or("", |i| i.model.as_str()),
                        })
                    })
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        })
    }
}

/// "toggle": the opposite of the current state, or the Power key if it couldn't be read.
pub fn toggle_key(power: Option<Power>) -> &'static str {
    match power {
        Some(Power::On) => "PowerOff",
        Some(Power::Standby) => "PowerOn",
        _ => "Power",
    }
}

fn status_message(status: u16) -> String {
    match status {
        403 => "la TV rechaza el control: en la TV activa Configuración → Sistema → Configuración avanzada del sistema → Control por aplicaciones móviles → Acceso a la red".into(),
        s => format!("la TV respondió HTTP {s}"),
    }
}

/// One HTTP/1.0 request (no chunked replies); returns the status code and body.
fn http(addr: SocketAddr, method: &str, path: &str) -> Result<(u16, String), String> {
    let no_answer = |e: std::io::Error| {
        let why = match e.kind() {
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => "tiempo agotado".to_string(),
            std::io::ErrorKind::ConnectionRefused => "conexión rechazada".to_string(),
            std::io::ErrorKind::HostUnreachable | std::io::ErrorKind::NetworkUnreachable => "no se llega a esa IP".to_string(),
            _ => e.to_string(),
        };
        format!("la TV no responde en {addr} ({why})")
    };
    let mut s = TcpStream::connect_timeout(&addr, HTTP_TIMEOUT).map_err(no_answer)?;
    s.set_read_timeout(Some(HTTP_TIMEOUT)).map_err(no_answer)?;
    s.set_write_timeout(Some(HTTP_TIMEOUT)).map_err(no_answer)?;
    let req = format!("{method} {path} HTTP/1.0\r\nHost: {addr}\r\nContent-Length: 0\r\n\r\n");
    s.write_all(req.as_bytes()).map_err(no_answer)?;
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).map_err(no_answer)?;
    let text = String::from_utf8_lossy(&buf);
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| format!("respuesta HTTP inválida de {addr}"))?;
    Ok((status, body.to_string()))
}

/// Text of the first `<tag>…</tag>` in `xml`.
fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&format!("</{name}>"))? + start;
    Some(xml[start..end].trim())
}

pub fn parse_device_info(xml: &str) -> Option<DeviceInfo> {
    let name = ["user-device-name", "friendly-device-name", "default-device-name"]
        .iter()
        .find_map(|t| tag(xml, t).filter(|s| !s.is_empty()))
        .unwrap_or("Roku");
    Some(DeviceInfo {
        name: name.to_string(),
        model: tag(xml, "model-name").unwrap_or("").to_string(),
        power_mode: tag(xml, "power-mode")?.to_string(),
    })
}

/// `<app id="837" type="appl" version="1.0">YouTube</app>` elements of `/query/apps`.
pub fn parse_apps(xml: &str) -> Vec<(String, String)> {
    let mut apps = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<app ") {
        rest = &rest[start + 5..];
        let Some(close) = rest.find('>') else { break };
        let attrs = &rest[..close];
        let Some(end) = rest.find("</app>") else { break };
        let name = rest[close + 1..end].trim();
        if let Some(id) = attrs.split("id=\"").nth(1).and_then(|s| s.split('"').next()) {
            apps.push((id.to_string(), unescape(name)));
        }
        rest = &rest[end..];
    }
    apps
}

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'")
}

/// The IP in an SSDP reply's `LOCATION: http://<ip>:8060/` header.
pub fn parse_ssdp_location(reply: &str) -> Option<Ipv4Addr> {
    let line = reply.lines().find(|l| l.len() > 9 && l[..9].eq_ignore_ascii_case("location:"))?;
    let url = line[9..].trim();
    let host = url.strip_prefix("http://")?.split(['/', ':']).next()?;
    host.parse().ok()
}

fn ssdp_search(window: Duration) -> std::io::Result<Vec<Ipv4Addr>> {
    let sock = UdpSocket::bind("0.0.0.0:0")?;
    sock.set_multicast_ttl_v4(2)?;
    let msg = "M-SEARCH * HTTP/1.1\r\nHost: 239.255.255.250:1900\r\nMan: \"ssdp:discover\"\r\nST: roku:ecp\r\nMX: 2\r\n\r\n";
    for _ in 0..2 {
        sock.send_to(msg.as_bytes(), SSDP_ADDR)?;
    }
    let deadline = Instant::now() + window;
    let mut found = Vec::new();
    let mut buf = [0u8; 1500];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        sock.set_read_timeout(Some(left))?;
        match sock.recv_from(&mut buf) {
            Ok((n, _)) => {
                if let Some(ip) = parse_ssdp_location(&String::from_utf8_lossy(&buf[..n]))
                    && !found.contains(&ip)
                {
                    found.push(ip);
                }
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => break,
            Err(e) => return Err(e),
        }
    }
    Ok(found)
}

#[cfg(test)]
pub mod fake {
    //! A fake Roku ECP server on 127.0.0.1 for tests: answers device-info with a power mode,
    //! records every request line, and can refuse with 403 or go silent.
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    pub struct State {
        pub power_mode: String,
        pub requests: Vec<String>,
        pub forbid: bool,
        /// Accept but never answer.
        pub silent: bool,
    }

    pub fn start(power_mode: &str) -> (u16, Arc<Mutex<State>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new(State { power_mode: power_mode.into(), ..Default::default() }));
        let st = state.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { continue };
                let mut req = Vec::new();
                let mut buf = [0u8; 256];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => req.extend_from_slice(&buf[..n]),
                    }
                }
                let req = String::from_utf8_lossy(&req);
                let line = req.lines().next().unwrap_or("").to_string();
                let mut g = st.lock().unwrap();
                if g.silent {
                    std::mem::forget(s); // keep it open, never answer
                    continue;
                }
                g.requests.push(line.clone());
                let reply = if g.forbid {
                    "HTTP/1.1 403 Forbidden\r\n\r\n".to_string()
                } else if line.starts_with("GET /query/apps") {
                    let body = "<apps>\n<app id=\"12\" type=\"appl\" version=\"5.0\">Netflix</app>\n<app id=\"837\" type=\"appl\" version=\"2.1\">YouTube</app>\n<app id=\"tvinput.hdmi1\" type=\"tvin\" version=\"1.0\">HDMI 1 &amp; Co</app>\n</apps>\n";
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len())
                } else if line.starts_with("GET /query/device-info") {
                    let body = format!(
                        "<?xml version=\"1.0\"?>\n<device-info>\n<friendly-device-name>Sala TV</friendly-device-name>\n<model-name>TCL 55S425</model-name>\n<power-mode>{}</power-mode>\n</device-info>\n",
                        g.power_mode
                    );
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len())
                } else {
                    if line.contains("PowerOn") {
                        g.power_mode = "PowerOn".into();
                    } else if line.contains("PowerOff") {
                        g.power_mode = "DisplayOff".into();
                    }
                    "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_string()
                };
                let _ = s.write_all(reply.as_bytes());
            }
        });
        (port, state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> Params {
        Params::from([("ip".to_string(), "127.0.0.1".to_string())])
    }

    fn keypresses(state: &std::sync::Mutex<fake::State>) -> Vec<String> {
        state.lock().unwrap().requests.iter().filter(|r| r.starts_with("POST")).cloned().collect()
    }

    #[test]
    fn ssdp_location() {
        let reply = "HTTP/1.1 200 OK\r\nCache-Control: max-age=3600\r\nST: roku:ecp\r\nLocation: http://192.168.0.50:8060/\r\nUSN: uuid:roku:ecp:X\r\n\r\n";
        assert_eq!(parse_ssdp_location(reply), Some(Ipv4Addr::new(192, 168, 0, 50)));
        assert_eq!(parse_ssdp_location("HTTP/1.1 200 OK\r\n\r\n"), None);
    }

    #[test]
    fn device_info_xml() {
        let xml = "<device-info><user-device-name></user-device-name><friendly-device-name>Sala</friendly-device-name><model-name>55R</model-name><power-mode>DisplayOff</power-mode></device-info>";
        let i = parse_device_info(xml).unwrap();
        assert_eq!((i.name.as_str(), i.model.as_str(), i.power_mode.as_str()), ("Sala", "55R", "DisplayOff"));
        assert!(parse_device_info("<device-info></device-info>").is_none());
    }

    #[test]
    fn power_mapping_and_toggle() {
        assert_eq!(Power::from_mode("PowerOn"), Power::On);
        for m in ["DisplayOff", "Ready", "Headless"] {
            assert_eq!(Power::from_mode(m), Power::Standby);
        }
        assert_eq!(Power::from_mode("Weird"), Power::Unknown);
        assert_eq!(toggle_key(Some(Power::On)), "PowerOff");
        assert_eq!(toggle_key(Some(Power::Standby)), "PowerOn");
        assert_eq!(toggle_key(Some(Power::Unknown)), "Power");
        assert_eq!(toggle_key(None), "Power");
    }

    #[test]
    fn actions_against_fake_tv() {
        let (port, state) = fake::start("DisplayOff");
        let tv = RokuTv { port };
        tv.run("on", &params()).unwrap();
        tv.run("off", &params()).unwrap();
        tv.run("toggle", &params()).unwrap(); // standby -> PowerOn
        tv.run("toggle", &params()).unwrap(); // on -> PowerOff
        assert_eq!(
            keypresses(&state),
            ["POST /keypress/PowerOn HTTP/1.0", "POST /keypress/PowerOff HTTP/1.0", "POST /keypress/PowerOn HTTP/1.0", "POST /keypress/PowerOff HTTP/1.0"]
        );
        let s = tv.status(&params()).unwrap();
        assert_eq!((s["reachable"].as_bool(), s["name"].as_str(), s["power"].as_str()), (Some(true), Some("Sala TV"), Some("standby")));
    }

    #[test]
    fn apps_and_launch() {
        let (port, state) = fake::start("PowerOn");
        let tv = RokuTv { port };
        let apps = tv.choices("app", &params()).unwrap();
        let labels: Vec<_> = apps.iter().map(|a| a["label"].as_str().unwrap()).collect();
        assert_eq!(labels, ["HDMI 1 & Co", "Netflix", "YouTube"]);
        assert_eq!(apps[2]["value"], "837");
        let mut p = params();
        p.insert("app".into(), "837".into());
        p.insert("when_off".into(), "false".into());
        assert_eq!(tv.run("launch", &p).unwrap(), "launch 837"); // TV on: option doesn't matter
        assert_eq!(keypresses(&state), ["POST /launch/837 HTTP/1.0"]);
        assert!(tv.choices("ip", &params()).is_err());
        assert!(RokuTv { port: 1 }.choices("app", &params()).unwrap_err().contains("no responde"));
    }

    #[test]
    fn launch_when_tv_off() {
        let (port, state) = fake::start("DisplayOff");
        let tv = RokuTv { port };
        let mut p = params();
        p.insert("app".into(), "837".into());
        p.insert("when_off".into(), "false".into());
        assert!(tv.run("launch", &p).unwrap().starts_with("omitido"));
        assert!(keypresses(&state).is_empty());
        p.insert("when_off".into(), "true".into());
        assert_eq!(tv.run("launch", &p).unwrap(), "launch 837");
        assert_eq!(keypresses(&state), ["POST /keypress/PowerOn HTTP/1.0", "POST /launch/837 HTTP/1.0"]);
    }

    #[test]
    fn forbidden_and_unconfigured() {
        let (port, state) = fake::start("PowerOn");
        state.lock().unwrap().forbid = true;
        let tv = RokuTv { port };
        let err = tv.run("on", &params()).unwrap_err();
        assert!(err.contains("Control por aplicaciones móviles"), "{err}");
        assert!(tv.run("on", &Params::new()).unwrap_err().contains("no está configurada"));
    }

    #[test]
    fn unreachable_tv() {
        // Port 1 on localhost: connection refused right away.
        let tv = RokuTv { port: 1 };
        assert!(tv.run("on", &params()).unwrap_err().contains("no responde"));
        assert_eq!(tv.status(&params()).unwrap()["reachable"], false);
    }
}
