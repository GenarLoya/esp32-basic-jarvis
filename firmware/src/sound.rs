//! Sound level from the Keyestudio sound sensor (analog S on io36).
//!
//! Pure processing, no hardware: `sound_task` (in `main.rs`) reads bursts from the ADC and
//! feeds their statistics to [`SoundProcessor::update`], which returns the level 0.0..=1.0
//! and publishes it in [`SOUND_LEVEL`] for the render loop (design D2-D7).
//!
//! Measured on this board (design D1): silence reads exactly 0, sound produces positive
//! spikes (half-wave), sustained audio peaks around 400-480 and the strongest moments
//! reach 600-800 of 4095. Hence peak-to-peak per burst as the loudness metric and a
//! `FULL_SCALE` far below the ADC range.

use core::sync::atomic::{AtomicU32, Ordering};

use libm::{expf, sqrtf};

/// Reads per burst, and time between bursts.
pub const BURST_SAMPLES: usize = 32;
pub const BURST_PERIOD_MS: u64 = 10;

/// Boot calibration length, in bursts (~1 s).
const CALIBRATION_BURSTS: u32 = 100;

/// Activity (ADC counts above the gate) that maps to level 1.0. Tuned on the board.
pub const FULL_SCALE: f32 = 400.0;
/// Gate = floor * GATE_FACTOR + GATE_MARGIN. Activity below it counts as background.
pub const GATE_FACTOR: f32 = 1.5;
/// Small on purpose: this sensor reads exactly 0 in silence, so even light sounds can count.
pub const GATE_MARGIN: f32 = 6.0;

/// Floor tracking time constants (s): fast down, slow up inside the gate, frozen above it.
const FLOOR_TAU_DOWN_S: f32 = 2.0;
const FLOOR_TAU_UP_S: f32 = 8.0;

/// Envelope: fraction of the gap closed per update on attack; how long the level holds
/// after the last rise; release time constant (s). 1.0 -> 0.05 takes
/// HOLD + RELEASE_TAU * ln(20) = 0.25 + 0.8 * 3.0 = ~2.65 s, a long, visible reaction.
const ATTACK: f32 = 0.7;
const HOLD_S: f32 = 0.25;
const RELEASE_TAU_S: f32 = 0.8;

/// Stuck detection window and thresholds (design D7, adapted to this sensor: a constant 0
/// is normal silence, so only "pinned high" or "flat at a non-zero value" count as stuck).
const STUCK_WINDOW_S: f32 = 5.0;
const RAIL_HIGH: u16 = 4090;
const FLAT_RANGE: u16 = 3;
const SILENCE_MAX: u16 = 5;

/// Latest level (f32 bits), written by the sound task, read by the render loop.
pub static SOUND_LEVEL: AtomicU32 = AtomicU32::new(0);
/// Total level updates since boot (for the statistics log).
pub static SOUND_UPDATES: AtomicU32 = AtomicU32::new(0);

pub fn publish(level: f32) {
    SOUND_LEVEL.store(level.to_bits(), Ordering::Relaxed);
    SOUND_UPDATES.fetch_add(1, Ordering::Relaxed);
}

pub fn current_level() -> f32 {
    f32::from_bits(SOUND_LEVEL.load(Ordering::Relaxed))
}

/// Highest raw (unsmoothed) level, thousandths, since the last `take_raw_peak` (design D1 of
/// `sound-patterns`): lets the agent see short hits that the envelope merges.
static RAW_PEAK: AtomicU32 = AtomicU32::new(0);

pub fn publish_raw(raw: f32) {
    RAW_PEAK.fetch_max((raw.clamp(0.0, 1.0) * 1000.0 + 0.5) as u32, Ordering::Relaxed);
}

/// Takes (and clears) the raw peak since the previous call, thousandths.
pub fn take_raw_peak() -> u16 {
    RAW_PEAK.swap(0, Ordering::Relaxed).min(1000) as u16
}

/// Statistics of one burst of raw ADC reads.
#[derive(Clone, Copy)]
pub struct Burst {
    pub min: u16,
    pub max: u16,
    /// How many reads were at or above [`RAIL_HIGH`].
    pub high_count: u16,
    pub samples: u16,
}

impl Burst {
    pub fn from_samples(samples: &[u16]) -> Self {
        let mut b = Burst { min: u16::MAX, max: 0, high_count: 0, samples: samples.len() as u16 };
        for &v in samples {
            b.min = b.min.min(v);
            b.max = b.max.max(v);
            if v >= RAIL_HIGH {
                b.high_count += 1;
            }
        }
        b
    }

    /// Loudness metric (design D3): peak-to-peak.
    pub fn activity(&self) -> f32 {
        f32::from(self.max.saturating_sub(self.min))
    }
}

/// What happened in the last update, for logging.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Event {
    None,
    CalibrationDone,
    StuckStarted,
    StuckCleared,
}

pub struct SoundProcessor {
    floor: f32,
    level: f32,
    /// Last per-burst level before the envelope (0 while calibrating or stuck).
    raw: f32,
    hold_left: f32,
    calibrating: bool,
    cal_sum: f32,
    cal_n: u32,
    // stuck detection window
    win_elapsed: f32,
    win_min: u16,
    win_max: u16,
    win_high: u32,
    win_samples: u32,
    stuck: bool,
}

impl Default for SoundProcessor {
    fn default() -> Self {
        Self::new()
    }
}

impl SoundProcessor {
    pub const fn new() -> Self {
        Self {
            floor: 0.0,
            level: 0.0,
            raw: 0.0,
            hold_left: 0.0,
            calibrating: true,
            cal_sum: 0.0,
            cal_n: 0,
            win_elapsed: 0.0,
            win_min: u16::MAX,
            win_max: 0,
            win_high: 0,
            win_samples: 0,
            stuck: false,
        }
    }

    pub fn floor(&self) -> f32 {
        self.floor
    }

    pub fn gate(&self) -> f32 {
        self.floor * GATE_FACTOR + GATE_MARGIN
    }

    pub fn is_stuck(&self) -> bool {
        self.stuck
    }

    pub fn is_calibrating(&self) -> bool {
        self.calibrating
    }

    /// Last per-burst level before the envelope (hold/release), 0..1.
    pub fn raw(&self) -> f32 {
        self.raw
    }

    /// Feeds one burst taken `dt` seconds after the previous one; returns the new level.
    pub fn update(&mut self, burst: Burst, dt: f32) -> (f32, Event) {
        let mut event = self.update_stuck(burst, dt);
        let activity = burst.activity();

        if self.calibrating {
            self.cal_sum += activity;
            self.cal_n += 1;
            if self.cal_n >= CALIBRATION_BURSTS {
                self.floor = self.cal_sum / self.cal_n as f32;
                self.calibrating = false;
                if event == Event::None {
                    event = Event::CalibrationDone;
                }
            }
            self.level = 0.0;
            self.raw = 0.0;
            return (0.0, event);
        }

        if self.stuck {
            self.level = 0.0;
            self.raw = 0.0;
            return (0.0, event);
        }

        // Floor tracking (D4).
        let gate = self.gate();
        if activity < self.floor {
            self.floor += (activity - self.floor) * (1.0 - expf(-dt / FLOOR_TAU_DOWN_S));
        } else if activity < gate {
            self.floor += (activity - self.floor) * (1.0 - expf(-dt / FLOOR_TAU_UP_S));
        }

        // Mapping and envelope (D5).
        // Square-root curve: boosts light sounds (e.g. 10% of full scale -> 0.32) while loud
        // ones still reach 1.0.
        let target = sqrtf(((activity - self.gate()) / FULL_SCALE).clamp(0.0, 1.0));
        self.raw = target;
        if target > self.level {
            self.level += (target - self.level) * ATTACK;
            self.hold_left = HOLD_S;
        } else if self.hold_left > 0.0 {
            self.hold_left -= dt;
        } else {
            self.level *= expf(-dt / RELEASE_TAU_S);
            if self.level < target {
                self.level = target;
            }
        }
        self.level = self.level.clamp(0.0, 1.0);
        (self.level, event)
    }

    fn update_stuck(&mut self, burst: Burst, dt: f32) -> Event {
        self.win_elapsed += dt;
        self.win_min = self.win_min.min(burst.min);
        self.win_max = self.win_max.max(burst.max);
        self.win_high += u32::from(burst.high_count);
        self.win_samples += u32::from(burst.samples);
        if self.win_elapsed < STUCK_WINDOW_S {
            return Event::None;
        }
        let pinned_high = self.win_high * 10 >= self.win_samples * 9;
        let flat_nonzero = self.win_max - self.win_min < FLAT_RANGE && self.win_min > SILENCE_MAX;
        let stuck_now = pinned_high || flat_nonzero;
        let was = self.stuck;
        self.stuck = stuck_now;
        self.win_elapsed = 0.0;
        self.win_min = u16::MAX;
        self.win_max = 0;
        self.win_high = 0;
        self.win_samples = 0;
        match (was, stuck_now) {
            (false, true) => Event::StuckStarted,
            (true, false) => Event::StuckCleared,
            _ => Event::None,
        }
    }
}

/// Measures each reaction (calm -> sound -> calm) so the envelope timing can be checked
/// from the log (spec: fast attack, slower release).
#[derive(Default)]
pub struct ReactionTracker {
    active: bool,
    t: f32,
    peak: f32,
    rise_s: Option<f32>,
    at_half_s: Option<f32>,
}

/// One finished reaction, ready to log.
pub struct Reaction {
    pub peak: f32,
    /// Time from the first update above calm until the level reached 90% of the peak.
    pub rise_s: f32,
    /// Level 0.5 s after the start, relative to the peak.
    pub ratio_at_half_s: f32,
    /// Time from the start until the level was back at 0.05 or below.
    pub calm_after_s: f32,
}

const CALM: f32 = 0.05;

impl ReactionTracker {
    pub fn update(&mut self, level: f32, dt: f32) -> Option<Reaction> {
        if !self.active {
            if level > CALM {
                *self = Self { active: true, t: 0.0, peak: level, rise_s: None, at_half_s: None };
            }
            return None;
        }
        self.t += dt;
        if level > self.peak {
            self.peak = level;
            self.rise_s = None; // still rising
        }
        if self.rise_s.is_none() && level >= 0.9 * self.peak {
            self.rise_s = Some(self.t);
        }
        if self.at_half_s.is_none() && self.t >= 0.5 {
            self.at_half_s = Some(level / self.peak.max(1e-6));
        }
        if level <= CALM {
            self.active = false;
            return Some(Reaction {
                peak: self.peak,
                rise_s: self.rise_s.unwrap_or(0.0),
                ratio_at_half_s: self.at_half_s.unwrap_or(0.0),
                calm_after_s: self.t,
            });
        }
        None
    }
}
