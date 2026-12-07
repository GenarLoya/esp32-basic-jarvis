//! Wire format between the Jarvis PC agent (`agent/`) and the ESP32 firmware (`firmware/`).
//!
//! **PC -> board**: binary frames `0xAA, type, payload..., checksum`, where the checksum is
//! the XOR of the type and the payload bytes (same layout as `esp32-practices/0012`).
//!
//! | type | command        | payload                              |
//! |------|----------------|--------------------------------------|
//! | 0x10 | `Heartbeat`    | none                                 |
//! | 0x11 | `Mode`         | 1 byte: 0 = Auto, 1 = Manual         |
//! | 0x12 | `ManualLevel`  | 1 byte: level = value / 255          |
//! | 0x13 | `Impulse`      | 1 byte: strength = value / 255       |
//! | 0x14 | `Style`        | 1 byte: 0 core, 1 waves, 2 equalizer |
//!
//! **Board -> PC**: text telemetry lines `@T <sound> <intensity> <A|M> <raw>`, values in
//! thousandths (0..=1000), e.g. `@T 423 512 A 780`, over the TCP host link. `raw` is the
//! highest unsmoothed sound level since the previous line (for hit detection); the parser
//! also accepts the older 3-field line, with raw = sound.
//!
//! **Discovery**: the board broadcasts `JARVIS <tcp-port>` over UDP to [`BEACON_PORT`]
//! about once per second; the agent connects to that port at the beacon's source IP.

#![no_std]

pub const SYNC: u8 = 0xAA;

pub const TYPE_HEARTBEAT: u8 = 0x10;
pub const TYPE_MODE: u8 = 0x11;
pub const TYPE_MANUAL_LEVEL: u8 = 0x12;
pub const TYPE_IMPULSE: u8 = 0x13;
pub const TYPE_STYLE: u8 = 0x14;
/// Number of animation styles; valid `Style` codes are `0..STYLE_COUNT`.
pub const STYLE_COUNT: u8 = 3;

/// Longest frame: sync + type + 1 payload byte + checksum.
pub const MAX_FRAME: usize = 4;

/// TCP port of the host link on the board.
pub const LINK_PORT: u16 = 7777;

/// UDP port the board broadcasts its discovery beacon to.
pub const BEACON_PORT: u16 = 7778;

/// Longest beacon: "JARVIS 65535\n".
pub const BEACON_MAX: usize = 13;

/// The board falls back to Auto after this long without a valid frame.
pub const HOST_TIMEOUT_MS: u32 = 3_000;

/// The agent re-sends mode, level and a heartbeat this often.
pub const HEARTBEAT_PERIOD_MS: u32 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Auto,
    Manual,
}

impl Mode {
    pub fn as_char(self) -> char {
        match self {
            Mode::Auto => 'A',
            Mode::Manual => 'M',
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Heartbeat,
    Mode(Mode),
    /// Raw 0..=255; use [`byte_to_level`].
    ManualLevel(u8),
    /// Raw 0..=255; use [`byte_to_level`].
    Impulse(u8),
    /// Animation style code: 0 core, 1 waves, 2 equalizer (always `< STYLE_COUNT`).
    Style(u8),
}

/// Level 0.0..=1.0 to a payload byte (clamped, rounded).
pub fn level_to_byte(level: f32) -> u8 {
    let l = if level.is_nan() { 0.0 } else { level.clamp(0.0, 1.0) };
    (l * 255.0 + 0.5) as u8
}

pub fn byte_to_level(b: u8) -> f32 {
    f32::from(b) / 255.0
}

/// An encoded frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    buf: [u8; MAX_FRAME],
    len: usize,
}

impl Frame {
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

pub fn encode(cmd: Command) -> Frame {
    let (ty, payload): (u8, Option<u8>) = match cmd {
        Command::Heartbeat => (TYPE_HEARTBEAT, None),
        Command::Mode(Mode::Auto) => (TYPE_MODE, Some(0)),
        Command::Mode(Mode::Manual) => (TYPE_MODE, Some(1)),
        Command::ManualLevel(v) => (TYPE_MANUAL_LEVEL, Some(v)),
        Command::Impulse(v) => (TYPE_IMPULSE, Some(v)),
        Command::Style(v) => (TYPE_STYLE, Some(v)),
    };
    let mut buf = [0u8; MAX_FRAME];
    buf[0] = SYNC;
    buf[1] = ty;
    match payload {
        Some(p) => {
            buf[2] = p;
            buf[3] = ty ^ p;
            Frame { buf, len: 4 }
        }
        None => {
            buf[2] = ty;
            Frame { buf, len: 3 }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    BadChecksum,
    UnknownType(u8),
    /// Payload outside the values its type allows (e.g. mode 7).
    BadValue,
}

fn payload_len(ty: u8) -> Option<usize> {
    match ty {
        TYPE_HEARTBEAT => Some(0),
        TYPE_MODE | TYPE_MANUAL_LEVEL | TYPE_IMPULSE | TYPE_STYLE => Some(1),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Waiting for SYNC.
    Idle,
    /// Got SYNC, waiting for the type byte.
    Type,
    /// Collecting payload bytes, then the checksum.
    Body { need: usize },
}

/// Byte-at-a-time frame decoder. Garbage between frames is skipped; after a bad frame it
/// re-scans the bytes it already consumed for another SYNC so a following frame is not lost.
pub struct Decoder {
    state: State,
    buf: [u8; MAX_FRAME],
    len: usize,
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Decoder {
    pub const fn new() -> Self {
        Self { state: State::Idle, buf: [0; MAX_FRAME], len: 0 }
    }

    /// Feeds one byte. Returns `Some` when a frame finished (valid or not).
    pub fn push(&mut self, b: u8) -> Option<Result<Command, FrameError>> {
        match self.state {
            State::Idle => {
                if b == SYNC {
                    self.start();
                }
                None
            }
            State::Type => {
                if b == SYNC {
                    return None; // repeated SYNC: still waiting for the type
                }
                match payload_len(b) {
                    Some(n) => {
                        self.buf[1] = b;
                        self.len = 2;
                        self.state = State::Body { need: n + 1 };
                        None
                    }
                    None => {
                        self.state = State::Idle;
                        Some(Err(FrameError::UnknownType(b)))
                    }
                }
            }
            State::Body { need } => {
                self.buf[self.len] = b;
                self.len += 1;
                if need > 1 {
                    self.state = State::Body { need: need - 1 };
                    return None;
                }
                let result = self.finish();
                if result.is_err() {
                    self.resync();
                } else {
                    self.state = State::Idle;
                }
                Some(result)
            }
        }
    }

    fn start(&mut self) {
        self.buf[0] = SYNC;
        self.len = 1;
        self.state = State::Type;
    }

    fn finish(&self) -> Result<Command, FrameError> {
        let ty = self.buf[1];
        let body = &self.buf[2..self.len - 1];
        let checksum = self.buf[self.len - 1];
        if body.iter().fold(ty, |a, &x| a ^ x) != checksum {
            return Err(FrameError::BadChecksum);
        }
        match (ty, body) {
            (TYPE_HEARTBEAT, []) => Ok(Command::Heartbeat),
            (TYPE_MODE, [0]) => Ok(Command::Mode(Mode::Auto)),
            (TYPE_MODE, [1]) => Ok(Command::Mode(Mode::Manual)),
            (TYPE_MODE, [_]) => Err(FrameError::BadValue),
            (TYPE_MANUAL_LEVEL, [v]) => Ok(Command::ManualLevel(*v)),
            (TYPE_IMPULSE, [v]) => Ok(Command::Impulse(*v)),
            (TYPE_STYLE, [v]) if *v < STYLE_COUNT => Ok(Command::Style(*v)),
            (TYPE_STYLE, [_]) => Err(FrameError::BadValue),
            _ => Err(FrameError::UnknownType(ty)),
        }
    }

    /// After a bad frame, restart from the first SYNC found after the frame's own SYNC.
    /// (A replay can never complete a frame by itself, so its results can be dropped.)
    fn resync(&mut self) {
        let (bytes, len) = (self.buf, self.len);
        self.state = State::Idle;
        self.len = 0;
        if let Some(p) = bytes[1..len].iter().position(|&x| x == SYNC) {
            for &x in &bytes[1 + p..len] {
                let _ = self.push(x);
            }
        }
    }
}

/// One telemetry sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Telemetry {
    /// Sound level, thousandths (0..=1000).
    pub sound: u16,
    /// Hologram intensity actually drawn, thousandths (0..=1000).
    pub intensity: u16,
    pub mode: Mode,
    /// Highest unsmoothed sound level since the previous line, thousandths (0..=1000).
    pub raw: u16,
}

/// Longest telemetry line: "@T 1000 1000 M 1000\n".
pub const TELEMETRY_MAX: usize = 20;

pub fn level_to_milli(level: f32) -> u16 {
    let l = if level.is_nan() { 0.0 } else { level.clamp(0.0, 1.0) };
    (l * 1000.0 + 0.5) as u16
}

/// Writes `@T <sound> <intensity> <A|M> <raw>\n` into `out`; returns the line length.
pub fn format_telemetry(t: Telemetry, out: &mut [u8; TELEMETRY_MAX]) -> usize {
    fn put(out: &mut [u8; TELEMETRY_MAX], n: &mut usize, b: u8) {
        out[*n] = b;
        *n += 1;
    }
    fn put_num(out: &mut [u8; TELEMETRY_MAX], n: &mut usize, v: u16) {
        put(out, n, b' ');
        let mut digits = [0u8; 4];
        let mut d = 0;
        let mut x = v.min(1000);
        loop {
            digits[d] = b'0' + (x % 10) as u8;
            d += 1;
            x /= 10;
            if x == 0 {
                break;
            }
        }
        while d > 0 {
            d -= 1;
            put(out, n, digits[d]);
        }
    }
    let mut n = 0;
    put(out, &mut n, b'@');
    put(out, &mut n, b'T');
    put_num(out, &mut n, t.sound);
    put_num(out, &mut n, t.intensity);
    put(out, &mut n, b' ');
    put(out, &mut n, t.mode.as_char() as u8);
    put_num(out, &mut n, t.raw);
    put(out, &mut n, b'\n');
    n
}

/// Parses a telemetry line (with or without the trailing newline / surrounding spaces).
/// Returns `None` for anything else, including log lines and out-of-range values.
pub fn parse_telemetry(line: &str) -> Option<Telemetry> {
    let mut it = line.trim().split_ascii_whitespace();
    if it.next()? != "@T" {
        return None;
    }
    let sound: u16 = it.next()?.parse().ok()?;
    let intensity: u16 = it.next()?.parse().ok()?;
    let mode = match it.next()? {
        "A" => Mode::Auto,
        "M" => Mode::Manual,
        _ => return None,
    };
    let raw: u16 = match it.next() {
        Some(r) => r.parse().ok()?,
        None => sound, // older 3-field line
    };
    if it.next().is_some() || sound > 1000 || intensity > 1000 || raw > 1000 {
        return None;
    }
    Some(Telemetry { sound, intensity, mode, raw })
}

/// Writes the discovery beacon `JARVIS <port>\n` into `out`; returns its length.
pub fn format_beacon(port: u16, out: &mut [u8; BEACON_MAX]) -> usize {
    let prefix = b"JARVIS ";
    out[..prefix.len()].copy_from_slice(prefix);
    let mut n = prefix.len();
    let mut digits = [0u8; 5];
    let (mut d, mut x) = (0, port);
    loop {
        digits[d] = b'0' + (x % 10) as u8;
        d += 1;
        x /= 10;
        if x == 0 {
            break;
        }
    }
    while d > 0 {
        d -= 1;
        out[n] = digits[d];
        n += 1;
    }
    out[n] = b'\n';
    n + 1
}

/// Parses a discovery beacon; returns the board's TCP link port.
pub fn parse_beacon(data: &[u8]) -> Option<u16> {
    let text = core::str::from_utf8(data).ok()?;
    let mut it = text.trim().split_ascii_whitespace();
    if it.next()? != "JARVIS" {
        return None;
    }
    let port: u16 = it.next()?.parse().ok()?;
    if it.next().is_some() || port == 0 {
        return None;
    }
    Some(port)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn decode_all(bytes: &[u8]) -> Vec<Result<Command, FrameError>> {
        let mut d = Decoder::new();
        bytes.iter().filter_map(|&b| d.push(b)).collect()
    }

    const ALL: [Command; 9] = [
        Command::Style(0),
        Command::Style(1),
        Command::Style(2),
        Command::Heartbeat,
        Command::Mode(Mode::Auto),
        Command::Mode(Mode::Manual),
        Command::ManualLevel(0),
        Command::ManualLevel(200),
        Command::Impulse(255),
    ];

    #[test]
    fn unknown_style_is_rejected() {
        let mut bytes = std::vec![SYNC, TYPE_STYLE, 3, TYPE_STYLE ^ 3];
        bytes.extend_from_slice(encode(Command::Style(2)).as_bytes());
        assert_eq!(decode_all(&bytes), [Err(FrameError::BadValue), Ok(Command::Style(2))]);
    }

    #[test]
    fn round_trip_every_command() {
        for cmd in ALL {
            assert_eq!(decode_all(encode(cmd).as_bytes()), [Ok(cmd)], "{cmd:?}");
        }
    }

    #[test]
    fn back_to_back_frames() {
        let mut bytes = Vec::new();
        for cmd in ALL {
            bytes.extend_from_slice(encode(cmd).as_bytes());
        }
        let got: Vec<_> = decode_all(&bytes).into_iter().map(Result::unwrap).collect();
        assert_eq!(got, ALL);
    }

    #[test]
    fn wrong_checksum_is_rejected_and_next_frame_works() {
        let mut bad = encode(Command::Impulse(10)).as_bytes().to_vec();
        *bad.last_mut().unwrap() ^= 0xFF;
        bad.extend_from_slice(encode(Command::Heartbeat).as_bytes());
        assert_eq!(decode_all(&bad), [Err(FrameError::BadChecksum), Ok(Command::Heartbeat)]);
    }

    #[test]
    fn unknown_type() {
        let mut bytes = std::vec![SYNC, 0x7F, 0x00];
        bytes.extend_from_slice(encode(Command::Heartbeat).as_bytes());
        assert_eq!(decode_all(&bytes), [Err(FrameError::UnknownType(0x7F)), Ok(Command::Heartbeat)]);
    }

    #[test]
    fn bad_mode_value() {
        assert_eq!(decode_all(&[SYNC, TYPE_MODE, 7, TYPE_MODE ^ 7]), [Err(FrameError::BadValue)]);
    }

    #[test]
    fn truncated_frame_followed_by_valid_one() {
        // MODE frame cut after its type byte, then a full heartbeat.
        let mut bytes = std::vec![SYNC, TYPE_MODE];
        bytes.extend_from_slice(encode(Command::Heartbeat).as_bytes());
        let got = decode_all(&bytes);
        assert_eq!(got.last(), Some(&Ok(Command::Heartbeat)), "{got:?}");
    }

    #[test]
    fn truncated_frame_followed_by_payload_frame() {
        let mut bytes = std::vec![SYNC, TYPE_IMPULSE];
        bytes.extend_from_slice(encode(Command::ManualLevel(42)).as_bytes());
        let got = decode_all(&bytes);
        assert_eq!(got.last(), Some(&Ok(Command::ManualLevel(42))), "{got:?}");
    }

    #[test]
    fn garbage_before_frame() {
        let mut bytes = std::vec![0x00, 0x13, 0xFF, b'h', b'i', b'\n'];
        bytes.extend_from_slice(encode(Command::Impulse(128)).as_bytes());
        assert_eq!(decode_all(&bytes), [Ok(Command::Impulse(128))]);
    }

    #[test]
    fn repeated_sync_before_type() {
        let mut bytes = std::vec![SYNC, SYNC, SYNC];
        bytes.extend_from_slice(&encode(Command::Mode(Mode::Manual)).as_bytes()[1..]);
        assert_eq!(decode_all(&bytes), [Ok(Command::Mode(Mode::Manual))]);
    }

    #[test]
    fn level_byte_conversions() {
        assert_eq!(level_to_byte(0.0), 0);
        assert_eq!(level_to_byte(1.0), 255);
        assert_eq!(level_to_byte(2.0), 255);
        assert_eq!(level_to_byte(-1.0), 0);
        assert_eq!(level_to_byte(f32::NAN), 0);
        assert_eq!(level_to_byte(0.5), 128);
        assert!((byte_to_level(255) - 1.0).abs() < 1e-6);
    }

    fn fmt(t: Telemetry) -> std::string::String {
        let mut buf = [0u8; TELEMETRY_MAX];
        let n = format_telemetry(t, &mut buf);
        std::string::String::from_utf8(buf[..n].to_vec()).unwrap()
    }

    #[test]
    fn telemetry_format_and_parse() {
        let t = Telemetry { sound: 423, intensity: 512, mode: Mode::Auto, raw: 780 };
        assert_eq!(fmt(t), "@T 423 512 A 780\n");
        assert_eq!(parse_telemetry(&fmt(t)), Some(t));
        let t = Telemetry { sound: 0, intensity: 1000, mode: Mode::Manual, raw: 0 };
        assert_eq!(fmt(t), "@T 0 1000 M 0\n");
        assert_eq!(parse_telemetry("  @T 0 1000 M 0  "), Some(t));
    }

    #[test]
    fn telemetry_max_length() {
        let t = Telemetry { sound: 1000, intensity: 1000, mode: Mode::Manual, raw: 1000 };
        assert_eq!(fmt(t).len(), TELEMETRY_MAX);
    }

    #[test]
    fn telemetry_old_format_uses_sound_as_raw() {
        let t = parse_telemetry("@T 300 400 A").unwrap();
        assert_eq!((t.sound, t.intensity, t.mode, t.raw), (300, 400, Mode::Auto, 300));
    }

    #[test]
    fn telemetry_clamps_on_format() {
        let t = Telemetry { sound: 5000, intensity: 1001, mode: Mode::Auto, raw: 9999 };
        assert_eq!(fmt(t), "@T 1000 1000 A 1000\n");
    }

    #[test]
    fn telemetry_rejects_other_lines() {
        for line in [
            "INFO - scene: 32.3 fps",
            "@T 1001 0 A",
            "@T 10 20",
            "@T 10 20 X",
            "@T 10 20 A extra",
            "@T 10 20 A 5 6",
            "@T 10 20 A 1001",
            "@T -1 20 A",
            "@X 1 2 A",
            "",
        ] {
            assert_eq!(parse_telemetry(line), None, "{line}");
        }
    }

    #[test]
    fn beacon_round_trip() {
        let mut buf = [0u8; BEACON_MAX];
        for port in [LINK_PORT, 1, 65535] {
            let n = format_beacon(port, &mut buf);
            assert_eq!(parse_beacon(&buf[..n]), Some(port));
        }
        let n = format_beacon(LINK_PORT, &mut buf);
        assert_eq!(&buf[..n], b"JARVIS 7777\n");
    }

    #[test]
    fn beacon_rejects_other_data() {
        for data in [&b"JARVIS"[..], b"JARVIS 0", b"JARVIS 70000", b"JARVIS 7777 x", b"HELLO 7777", b"", &[0xFF, 0xFE]] {
            assert_eq!(parse_beacon(data), None, "{data:?}");
        }
    }

    #[test]
    fn level_to_milli_conversion() {
        assert_eq!(level_to_milli(0.4234), 423);
        assert_eq!(level_to_milli(1.5), 1000);
        assert_eq!(level_to_milli(f32::NAN), 0);
    }
}
