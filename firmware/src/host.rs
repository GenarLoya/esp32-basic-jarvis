//! Host-control state shared between `link_task` (commands from the PC over Wi-Fi)
//! and the render loop (design D4). Everything is a lock-free atomic: the link task only
//! writes, the render loop reads once per frame.

use core::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use protocol::{Command, Mode, byte_to_level};

static MODE: AtomicU8 = AtomicU8::new(0); // 0 = Auto, 1 = Manual
static MANUAL_LEVEL: AtomicU32 = AtomicU32::new(0); // f32 bits
static PENDING_IMPULSE: AtomicU32 = AtomicU32::new(0); // f32 bits, summed until taken
static LAST_RX_MS: AtomicU32 = AtomicU32::new(0); // uptime (ms) of the last valid frame
static EVER_RX: AtomicU8 = AtomicU8::new(0);
/// Animation style code (design D4); waves until a host picks another. Kept when the host leaves.
static STYLE: AtomicU8 = AtomicU8::new(1);

pub fn style() -> anim::Style {
    anim::Style::from_code(STYLE.load(Ordering::Relaxed)).unwrap_or_default()
}

pub fn set_style(s: anim::Style) {
    STYLE.store(s.code(), Ordering::Relaxed);
}

pub fn mode() -> Mode {
    if MODE.load(Ordering::Relaxed) == 1 { Mode::Manual } else { Mode::Auto }
}

pub fn set_mode(m: Mode) {
    MODE.store(if m == Mode::Manual { 1 } else { 0 }, Ordering::Relaxed);
}

pub fn manual_level() -> f32 {
    f32::from_bits(MANUAL_LEVEL.load(Ordering::Relaxed))
}

/// Adds an impulse strength to the pending sum (several may arrive between two frames).
pub fn add_impulse(strength: f32) {
    let _ = PENDING_IMPULSE.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |bits| {
        Some((f32::from_bits(bits) + strength).to_bits())
    });
}

/// Takes (and clears) the impulse strength received since the last call.
pub fn take_impulse() -> f32 {
    f32::from_bits(PENDING_IMPULSE.swap(0, Ordering::Relaxed))
}

/// Milliseconds since the last valid frame, or `None` if no host ever talked to us.
pub fn ms_since_last_rx(now_ms: u32) -> Option<u32> {
    (EVER_RX.load(Ordering::Relaxed) != 0)
        .then(|| now_ms.wrapping_sub(LAST_RX_MS.load(Ordering::Relaxed)))
}

/// The host connection closed: make the render loop's watchdog see the link as lost on its
/// next frame (it then switches to Auto and logs it).
pub fn link_closed(now_ms: u32) {
    if EVER_RX.load(Ordering::Relaxed) != 0 {
        LAST_RX_MS.store(now_ms.wrapping_sub(protocol::HOST_TIMEOUT_MS + 1), Ordering::Relaxed);
    }
}

/// Applies one valid command received at `now_ms`.
pub fn apply(cmd: Command, now_ms: u32) {
    LAST_RX_MS.store(now_ms, Ordering::Relaxed);
    EVER_RX.store(1, Ordering::Relaxed);
    match cmd {
        Command::Heartbeat => {}
        Command::Mode(m) => set_mode(m),
        Command::ManualLevel(v) => MANUAL_LEVEL.store(byte_to_level(v).to_bits(), Ordering::Relaxed),
        Command::Impulse(v) => add_impulse(byte_to_level(v)),
        // The decoder only accepts known codes; anything else is a malformed frame.
        Command::Style(code) => {
            if let Some(s) = anim::Style::from_code(code) {
                set_style(s);
            }
        }
    }
}
