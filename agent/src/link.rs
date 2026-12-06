//! Link to the board over Wi-Fi (design D6). Same shape as `esp32-practices/0012`'s serial
//! thread, with TCP instead of a serial port:
//!
//! 1. find the board: the target set by `--board <ip[:port]>` or from the console, or the UDP
//!    discovery beacon `JARVIS <port>` when the target is automatic (design D10);
//! 2. connect over TCP (2 s timeout, retry every 2 s);
//! 3. a reader thread turns `@T` lines into telemetry events;
//! 4. the writer sends mode + manual level + style + heartbeat every 500 ms and on every change, and
//!    each impulse as soon as it arrives; on any error it reconnects (re-discovering the board,
//!    whose IP may have changed), and also when the console changes the target.

use std::io::{BufRead, BufReader, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::Ordering;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use protocol::{Command, encode, level_to_byte, parse_beacon, parse_telemetry};
use tokio::sync::watch;

use crate::{Control, Shared};

const RETRY: Duration = Duration::from_secs(2);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// The board's read-only status endpoint (firmware `http_task`).
const BOARD_HTTP_PORT: u16 = 80;

pub fn spawn(
    target: watch::Receiver<Option<String>>,
    control: watch::Receiver<Control>,
    impulses: mpsc::Receiver<f32>,
    shared: Arc<Shared>,
) {
    std::thread::spawn(move || run(target, control, impulses, &shared));
}

/// Resolves a board target ("192.168.0.205", "jarvis.lan:7777", ...), adding the default port.
pub fn resolve(board: &str) -> Option<SocketAddr> {
    let with_port =
        if board.parse::<IpAddr>().is_ok() || !board.contains(':') { format!("{board}:{}", protocol::LINK_PORT) } else { board.to_string() };
    with_port.to_socket_addrs().ok()?.next()
}

/// Waits up to `timeout` for a discovery beacon; returns the board's link address.
fn discover(sock: &UdpSocket, timeout: Duration) -> Option<SocketAddr> {
    let deadline = Instant::now() + timeout;
    let mut buf = [0u8; 64];
    while Instant::now() < deadline {
        let _ = sock.set_read_timeout(Some(deadline.saturating_duration_since(Instant::now()).max(Duration::from_millis(10))));
        match sock.recv_from(&mut buf) {
            Ok((n, from)) => {
                if let Some(port) = parse_beacon(&buf[..n]) {
                    return Some(SocketAddr::new(from.ip(), port));
                }
            }
            Err(_) => return None,
        }
    }
    None
}

fn beacon_socket() -> Option<UdpSocket> {
    // If the port is busy (e.g. a second agent is running), discovery is off: use --board.
    match UdpSocket::bind(("0.0.0.0", protocol::BEACON_PORT)) {
        Ok(s) => Some(s),
        Err(e) => {
            eprintln!("[link] can't listen for beacons on UDP {}: {e} (use --board <ip>)", protocol::BEACON_PORT);
            None
        }
    }
}

fn run(
    mut target: watch::Receiver<Option<String>>,
    mut control: watch::Receiver<Control>,
    impulses: mpsc::Receiver<f32>,
    shared: &Arc<Shared>,
) {
    let mut beacons: Option<UdpSocket> = None;
    let mut beacon_tried = false;
    let mut warned = false;
    loop {
        // 1. Where is the board? (the target can change from the console at any time)
        if target.has_changed().unwrap_or(false) {
            warned = false;
        }
        let board = target.borrow_and_update().clone();
        let addr = match board.as_deref() {
            Some(b) => match resolve(b) {
                Some(a) => a,
                None => {
                    if !warned {
                        eprintln!("[link] can't resolve board address {b} (retrying every 2 s...)");
                        warned = true;
                    }
                    std::thread::sleep(RETRY);
                    continue;
                }
            },
            None => {
                if beacons.is_none() && !beacon_tried {
                    beacons = beacon_socket();
                    beacon_tried = true;
                }
                let Some(sock) = &beacons else {
                    std::thread::sleep(RETRY);
                    continue;
                };
                match discover(sock, RETRY) {
                    Some(a) => a,
                    None => {
                        if !warned {
                            eprintln!("[link] waiting for the board's beacon on UDP {}...", protocol::BEACON_PORT);
                            warned = true;
                        }
                        continue;
                    }
                }
            }
        };
        if target.has_changed().unwrap_or(false) {
            continue; // changed while we were looking: start over with the new target
        }

        // 2. Connect.
        let stream = match TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT) {
            Ok(s) => s,
            Err(e) => {
                if !warned {
                    eprintln!("[link] can't connect to {addr}: {e} (retrying every 2 s...)");
                    warned = true;
                }
                std::thread::sleep(RETRY);
                continue;
            }
        };
        warned = false;
        let conn = shared.conn_id.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = stream.set_nodelay(true);
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        println!("[link] connected to the board at {addr}");
        shared.link_open.store(true, Ordering::Relaxed);
        shared.set_board_addr(Some(addr));
        shared.notify_status();

        // 3. Reader.
        if let Ok(reader) = stream.try_clone() {
            let shared = shared.clone();
            std::thread::spawn(move || read_lines(reader, conn, &shared));
        }

        // 4. Writer.
        let mut stream = stream;
        while impulses.try_recv().is_ok() {} // drop impulses queued while disconnected
        let period = Duration::from_millis(u64::from(protocol::HEARTBEAT_PERIOD_MS));
        let mut last_full = Instant::now() - period;
        loop {
            let mut out = Vec::new();
            match impulses.recv_timeout(Duration::from_millis(20)) {
                Ok(s) => {
                    out.extend_from_slice(encode(Command::Impulse(level_to_byte(s))).as_bytes());
                    while let Ok(s) = impulses.try_recv() {
                        out.extend_from_slice(encode(Command::Impulse(level_to_byte(s))).as_bytes());
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            let changed = control.has_changed().unwrap_or(false);
            if changed || last_full.elapsed() >= period {
                let c = *control.borrow_and_update();
                out.extend_from_slice(encode(Command::Mode(c.mode)).as_bytes());
                out.extend_from_slice(encode(Command::ManualLevel(level_to_byte(c.level))).as_bytes());
                out.extend_from_slice(encode(Command::Style(c.style.code())).as_bytes());
                out.extend_from_slice(encode(Command::Heartbeat).as_bytes());
                last_full = Instant::now();
            }
            if target.has_changed().unwrap_or(false) {
                println!("[link] board target changed; reconnecting...");
                break;
            }
            if !shared.link_open.load(Ordering::Relaxed) {
                eprintln!("[link] connection closed by the board; reconnecting...");
                break;
            }
            if out.is_empty() {
                continue;
            }
            if let Err(e) = stream.write_all(&out) {
                eprintln!("[link] write error: {e}; reconnecting...");
                break;
            }
        }
        let _ = stream.shutdown(std::net::Shutdown::Both);
        shared.link_open.store(false, Ordering::Relaxed);
        shared.set_board_addr(None);
        shared.notify_status();
        if !target.has_changed().unwrap_or(false) {
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

/// Reads telemetry lines of connection number `conn`. When it ends, it marks the link closed
/// only if that connection is still the current one (an old reader can't close a new link).
fn read_lines(reader: TcpStream, conn: u64, shared: &Shared) {
    let mut lines = BufReader::new(reader);
    let mut line = Vec::new();
    loop {
        line.clear();
        match lines.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => {
                if shared.conn_id.load(Ordering::Relaxed) == conn {
                    shared.link_open.store(false, Ordering::Relaxed);
                }
                return;
            }
            Ok(_) => {
                if let Some(t) = parse_telemetry(&String::from_utf8_lossy(&line)) {
                    shared.telemetry(t);
                }
            }
        }
    }
}

/// Fetches the board's status JSON (`GET http://<ip>/info`, design D9/D10) with plain std
/// networking. Blocking: call it from `spawn_blocking`.
pub fn fetch_info(ip: IpAddr) -> Option<serde_json::Value> {
    let timeout = Duration::from_millis(1500);
    let mut stream = TcpStream::connect_timeout(&SocketAddr::new(ip, BOARD_HTTP_PORT), timeout).ok()?;
    stream.set_read_timeout(Some(timeout)).ok()?;
    stream.set_write_timeout(Some(timeout)).ok()?;
    write!(stream, "GET /info HTTP/1.1\r\nHost: {ip}\r\nConnection: close\r\n\r\n").ok()?;
    let mut response = Vec::new();
    std::io::Read::read_to_end(&mut stream, &mut response).ok()?;
    let text = String::from_utf8_lossy(&response);
    let (head, body) = text.split_once("\r\n\r\n")?;
    if !head.starts_with("HTTP/1.1 200") {
        return None;
    }
    serde_json::from_str(body).ok()
}
