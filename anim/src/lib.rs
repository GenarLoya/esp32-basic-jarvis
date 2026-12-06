//! Jarvis animation for the 8x8 LED matrix (design D1/D3 of `led-matrix-display`).
//!
//! `no_std` and hardware-free, so every style can be tested on the PC (`cargo test`, and
//! `cargo test -- --nocapture` prints ASCII frames). The firmware draws one [`Frame`] per tick
//! with [`Scene::draw`] and sends it with [`brightness`] to the matrix.
//!
//! Coordinates: (0,0) is the top-left LED, x grows to the right, y grows downward. Pixel
//! centres are at integer coordinates, so the matrix centre is (3.5, 3.5).

#![no_std]

use libm::{cosf, roundf, sinf, sqrtf};

/// Matrix size.
pub const SIZE: i32 = 8;
/// Centre of the matrix in pixel coordinates.
const CENTRE: f32 = 3.5;

/// One 8x8 on/off frame: byte `y` is row `y`, bit `x` is column `x` (bit 0 = left column).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Frame(pub [u8; 8]);

impl Frame {
    pub fn clear(&mut self) {
        self.0 = [0; 8];
    }

    /// Lights (x, y); points outside the matrix are ignored.
    pub fn set(&mut self, x: i32, y: i32) {
        if (0..SIZE).contains(&x) && (0..SIZE).contains(&y) {
            self.0[y as usize] |= 1 << x;
        }
    }

    pub fn get(&self, x: i32, y: i32) -> bool {
        (0..SIZE).contains(&x) && (0..SIZE).contains(&y) && self.0[y as usize] & (1 << x) != 0
    }

    /// Number of lit LEDs.
    pub fn count(&self) -> u32 {
        self.0.iter().map(|r| r.count_ones()).sum()
    }

    pub fn rows(&self) -> &[u8; 8] {
        &self.0
    }
}

/// Animation style (spec: selectable animation styles). Wire codes are shared with `protocol`.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Style {
    /// Centre core + orbiting dot + sparks.
    Core,
    /// Reactor rings expanding from the centre (default).
    #[default]
    Waves,
    /// Scrolling bars with the recent intensity history.
    Equalizer,
}

impl Style {
    pub const ALL: [Style; 3] = [Style::Core, Style::Waves, Style::Equalizer];

    /// Wire code: 0 core, 1 waves, 2 equalizer.
    pub fn code(self) -> u8 {
        match self {
            Style::Core => 0,
            Style::Waves => 1,
            Style::Equalizer => 2,
        }
    }

    pub fn from_code(code: u8) -> Option<Style> {
        Style::ALL.into_iter().find(|s| s.code() == code)
    }

    pub fn name(self) -> &'static str {
        match self {
            Style::Core => "core",
            Style::Waves => "waves",
            Style::Equalizer => "equalizer",
        }
    }

    pub fn from_name(name: &str) -> Option<Style> {
        Style::ALL.into_iter().find(|s| s.name().eq_ignore_ascii_case(name))
    }
}

/// Matrix brightness (0..15) for an intensity: 1 when calm (dim but visible), 15 at 1.0.
pub fn brightness(intensity: f32) -> u8 {
    roundf(1.0 + 14.0 * clamp01(intensity)) as u8
}

fn clamp01(v: f32) -> f32 {
    if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn dist_from_centre(x: i32, y: i32) -> f32 {
    let (dx, dy) = (x as f32 - CENTRE, y as f32 - CENTRE);
    sqrtf(dx * dx + dy * dy)
}

// ---- Tuning (design D3) ----------------------------------------------------------------------

/// Core disc radius: 2x2 at intensity 0, 6x6 at 1.
const CORE_R_MIN: f32 = 0.9;
const CORE_R_GAIN: f32 = 2.2;
/// Orbiting dot: radius and angular speed (rad/s) at intensity 0 and its gain.
const ORBIT_R: f32 = 3.6;
const ORBIT_SPEED: f32 = 1.5;
const ORBIT_SPEED_GAIN: f32 = 5.0;
/// Sparks per second at intensity 1 (none at or below `SPARK_MIN_INTENSITY`).
const SPARK_RATE: f32 = 12.0;
const SPARK_MIN_INTENSITY: f32 = 0.05;
const MAX_SPARKS: usize = 6;

/// Waves: seconds between rings and expansion speed (px/s), at intensity 0 and 1.
const WAVE_INTERVAL: (f32, f32) = (1.6, 0.25);
const WAVE_SPEED: (f32, f32) = (2.5, 9.0);
/// A ring is dropped once its radius passes the corners.
const WAVE_MAX_R: f32 = 5.2;
const MAX_WAVES: usize = 4;
/// At or below this intensity the waves style is idle: no new rings, it breathes in the
/// centre 4x4 instead (a disc that grows and shrinks, with the brightness).
const WAVE_IDLE_MAX: f32 = 0.06;
/// One breath (in + out), seconds.
const BREATH_PERIOD_S: f32 = 3.2;
/// Breathing disc radius: centre 2x2 when exhaling, the whole centre 4x4 when inhaling.
const BREATH_R: (f32, f32) = (0.75, 2.15);
/// Extra brightness steps at the top of a breath (on top of the calm brightness).
const BREATH_BRIGHTNESS: f32 = 3.0;

/// Equalizer scroll rate (columns per second).
const EQ_SCROLL_HZ: f32 = 12.0;
/// Equalizer curve: bars stay short for medium values and only fill the column on strong
/// peaks, so the matrix doesn't turn into a solid block.
const EQ_GAMMA: f32 = 1.8;

#[derive(Clone, Copy, Default)]
struct Spark {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    life: f32,
}

/// Animation state for all three styles.
pub struct Scene {
    rng: u32,
    // core
    orbit: f32,
    spark_acc: f32,
    sparks: [Spark; MAX_SPARKS],
    // waves
    waves: [Option<f32>; MAX_WAVES],
    wave_timer: f32,
    /// Breathing phase 0..1 (idle waves).
    breath: f32,
    // equalizer: eq[7] is the slot being filled now (right edge)
    eq: [f32; 8],
    eq_timer: f32,
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

impl Scene {
    pub fn new() -> Self {
        Self {
            rng: 0x2545_F491,
            orbit: 0.0,
            spark_acc: 0.0,
            sparks: [Spark::default(); MAX_SPARKS],
            waves: [None; MAX_WAVES],
            wave_timer: f32::INFINITY, // first ring right away
            eq: [0.0; 8],
            eq_timer: 0.0,
            breath: 0.0,
        }
    }

    /// Advances every style by `dt` seconds at `intensity` and draws `style` into `frame`
    /// (cleared first). All styles keep running in the background, so switching is seamless.
    pub fn draw(&mut self, frame: &mut Frame, dt: f32, intensity: f32, style: Style) {
        let i = clamp01(intensity);
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.25) } else { 0.0 };
        self.update_core(dt, i);
        self.update_waves(dt, i);
        self.update_eq(dt, i);
        frame.clear();
        match style {
            Style::Core => self.draw_core(frame, i),
            Style::Waves => self.draw_waves(frame, i),
            Style::Equalizer => self.draw_eq(frame),
        }
    }

    fn random(&mut self) -> f32 {
        // xorshift32: deterministic, good enough for sparks.
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    // ---- core -------------------------------------------------------------------------------

    fn core_radius(i: f32) -> f32 {
        CORE_R_MIN + CORE_R_GAIN * i
    }

    fn update_core(&mut self, dt: f32, i: f32) {
        self.orbit = (self.orbit + (ORBIT_SPEED + ORBIT_SPEED_GAIN * i) * dt) % core::f32::consts::TAU;
        for s in self.sparks.iter_mut().filter(|s| s.life > 0.0) {
            s.x += s.vx * dt;
            s.y += s.vy * dt;
            s.life -= dt;
        }
        if i <= SPARK_MIN_INTENSITY {
            self.spark_acc = 0.0;
            return;
        }
        self.spark_acc += SPARK_RATE * i * dt;
        while self.spark_acc >= 1.0 {
            self.spark_acc -= 1.0;
            let a = self.random() * core::f32::consts::TAU;
            let speed = lerp(8.0, 14.0, self.random());
            let life = lerp(0.15, 0.3, self.random());
            let r = Self::core_radius(i);
            if let Some(slot) = self.sparks.iter_mut().find(|s| s.life <= 0.0) {
                *slot = Spark {
                    x: CENTRE + r * cosf(a),
                    y: CENTRE + r * sinf(a),
                    vx: speed * cosf(a),
                    vy: speed * sinf(a),
                    life,
                };
            }
        }
    }

    fn draw_core(&self, frame: &mut Frame, i: f32) {
        let r = Self::core_radius(i);
        for y in 0..SIZE {
            for x in 0..SIZE {
                if dist_from_centre(x, y) <= r {
                    frame.set(x, y);
                }
            }
        }
        let ox = roundf(CENTRE + ORBIT_R * cosf(self.orbit)) as i32;
        let oy = roundf(CENTRE + ORBIT_R * sinf(self.orbit)) as i32;
        frame.set(ox, oy);
        for s in self.sparks.iter().filter(|s| s.life > 0.0) {
            frame.set(roundf(s.x) as i32, roundf(s.y) as i32);
        }
    }

    // ---- waves ------------------------------------------------------------------------------

    fn update_waves(&mut self, dt: f32, i: f32) {
        let speed = lerp(WAVE_SPEED.0, WAVE_SPEED.1, i);
        for w in self.waves.iter_mut() {
            if let Some(r) = w {
                *r += speed * dt;
                if *r > WAVE_MAX_R {
                    *w = None;
                }
            }
        }
        self.breath = (self.breath + dt / BREATH_PERIOD_S) % 1.0;
        self.wave_timer += dt;
        if i > WAVE_IDLE_MAX && self.wave_timer >= lerp(WAVE_INTERVAL.0, WAVE_INTERVAL.1, i) {
            if let Some(slot) = self.waves.iter_mut().find(|w| w.is_none()) {
                *slot = Some(0.0);
                self.wave_timer = 0.0;
            }
        }
    }

    /// 0 = fully out, 1 = fully in.
    fn breath_level(&self) -> f32 {
        0.5 - 0.5 * cosf(self.breath * core::f32::consts::TAU)
    }

    fn draw_waves(&self, frame: &mut Frame, i: f32) {
        if i <= WAVE_IDLE_MAX {
            let r = lerp(BREATH_R.0, BREATH_R.1, self.breath_level());
            for y in 0..SIZE {
                for x in 0..SIZE {
                    if dist_from_centre(x, y) <= r {
                        frame.set(x, y);
                    }
                }
            }
        }
        for r in self.waves.iter().flatten() {
            for y in 0..SIZE {
                for x in 0..SIZE {
                    if (dist_from_centre(x, y) - r).abs() <= 0.5 {
                        frame.set(x, y);
                    }
                }
            }
        }
    }

    /// Brightness (0..15) for this frame: [`brightness`] of the intensity, plus the breath
    /// when the waves style is idle.
    pub fn brightness(&self, intensity: f32, style: Style) -> u8 {
        let base = brightness(intensity);
        if style == Style::Waves && clamp01(intensity) <= WAVE_IDLE_MAX {
            base + roundf(BREATH_BRIGHTNESS * self.breath_level()) as u8
        } else {
            base
        }
    }

    /// Radii of the rings alive now (for tests and logs).
    pub fn wave_radii(&self) -> impl Iterator<Item = f32> + '_ {
        self.waves.iter().flatten().copied()
    }

    // ---- equalizer --------------------------------------------------------------------------

    fn update_eq(&mut self, dt: f32, i: f32) {
        self.eq_timer += dt;
        let period = 1.0 / EQ_SCROLL_HZ;
        while self.eq_timer >= period {
            self.eq_timer -= period;
            self.eq.rotate_left(1);
            self.eq[7] = 0.0;
        }
        // The right-most column holds the peak of its time slot, so short sounds show.
        self.eq[7] = self.eq[7].max(i);
    }

    /// Bar height in LEDs for a value: `value^EQ_GAMMA` scaled to the 8 rows in steps of 2
    /// (bars are symmetric around the middle), and 1 (the centre line) in silence.
    pub fn bar_height(v: f32) -> i32 {
        let half = roundf(libm::powf(clamp01(v), EQ_GAMMA) * (SIZE / 2) as f32) as i32;
        if half == 0 { 1 } else { 2 * half }
    }

    /// Bars grow up and down from the middle rows; silence leaves a thin centre line (row 4).
    fn draw_eq(&self, frame: &mut Frame) {
        for (x, &v) in self.eq.iter().enumerate() {
            let h = Self::bar_height(v);
            let top = if h == 1 { SIZE / 2 } else { SIZE / 2 - h / 2 };
            for y in top..top + h {
                frame.set(x as i32, y);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::println;
    use std::string::String;

    const DT: f32 = 0.031;

    fn ascii(f: &Frame) -> String {
        let mut s = String::new();
        for y in 0..SIZE {
            for x in 0..SIZE {
                s.push(if f.get(x, y) { '#' } else { '.' });
            }
            s.push('\n');
        }
        s
    }

    /// Bounding box (width, height) of the lit LEDs.
    fn bbox(f: &Frame) -> (i32, i32) {
        let (mut x0, mut y0, mut x1, mut y1) = (SIZE, SIZE, -1, -1);
        for y in 0..SIZE {
            for x in 0..SIZE {
                if f.get(x, y) {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                }
            }
        }
        if x1 < 0 { (0, 0) } else { (x1 - x0 + 1, y1 - y0 + 1) }
    }

    fn run(scene: &mut Scene, frame: &mut Frame, secs: f32, i: f32, style: Style) {
        let mut t = 0.0;
        while t < secs {
            scene.draw(frame, DT, i, style);
            t += DT;
        }
    }

    // ---- 2.1 frame, style, brightness ----

    #[test]
    fn set_ignores_out_of_range() {
        let mut f = Frame::default();
        for (x, y) in [(-1, 0), (0, -1), (8, 0), (0, 8), (100, -100)] {
            f.set(x, y);
        }
        assert_eq!(f.count(), 0);
    }

    #[test]
    fn row_bit_layout() {
        let mut f = Frame::default();
        f.set(0, 0);
        f.set(7, 7);
        f.set(3, 2);
        assert_eq!(f.rows(), &[0x01, 0, 0x08, 0, 0, 0, 0, 0x80]);
    }

    #[test]
    fn brightness_range() {
        assert_eq!(brightness(0.0), 1);
        assert_eq!(brightness(1.0), 15);
        assert_eq!(brightness(-3.0), 1);
        assert_eq!(brightness(9.0), 15);
        assert_eq!(brightness(f32::NAN), 1);
        assert!(brightness(0.5) > brightness(0.1));
    }

    #[test]
    fn style_codes_and_names() {
        assert_eq!(Style::default(), Style::Waves);
        for s in Style::ALL {
            assert_eq!(Style::from_code(s.code()), Some(s));
            assert_eq!(Style::from_name(s.name()), Some(s));
        }
        assert_eq!(Style::from_code(3), None);
        assert_eq!(Style::from_name("nope"), None);
    }

    // ---- 2.2 core ----

    /// Core pixels only: everything within the core radius of the centre.
    fn core_box(f: &Frame) -> (i32, i32) {
        let mut only = Frame::default();
        for y in 0..SIZE {
            for x in 0..SIZE {
                if f.get(x, y) && dist_from_centre(x, y) < 3.2 {
                    only.set(x, y);
                }
            }
        }
        bbox(&only)
    }

    #[test]
    fn core_size_follows_intensity() {
        let (mut s, mut f) = (Scene::new(), Frame::default());
        s.draw(&mut f, DT, 0.0, Style::Core);
        assert_eq!(core_box(&f), (2, 2), "calm core\n{}", ascii(&f));
        s.draw(&mut f, DT, 1.0, Style::Core);
        let (w, h) = core_box(&f);
        assert!(w >= 6 && h >= 6, "energetic core {w}x{h}\n{}", ascii(&f));
    }

    #[test]
    fn orbit_dot_moves_when_calm() {
        let (mut s, mut a, mut b) = (Scene::new(), Frame::default(), Frame::default());
        s.draw(&mut a, DT, 0.0, Style::Core);
        run(&mut s, &mut b, 1.0, 0.0, Style::Core);
        assert_ne!(a, b, "orbit dot should have moved");
        assert!(b.count() >= 5, "core 2x2 + orbit dot");
    }

    #[test]
    fn sparks_only_with_intensity() {
        let (mut s, mut f) = (Scene::new(), Frame::default());
        run(&mut s, &mut f, 2.0, 0.0, Style::Core);
        assert!(s.sparks.iter().all(|p| p.life <= 0.0), "no sparks when calm");
        let mut seen = 0;
        for _ in 0..60 {
            s.draw(&mut f, DT, 1.0, Style::Core);
            seen += s.sparks.iter().filter(|p| p.life > 0.0).count();
        }
        assert!(seen > 0, "sparks at 1.0");
    }

    // ---- 2.3 waves ----

    /// Seconds until a newly born ring passes the edge LEDs (radius ~4.95).
    fn time_to_edge(i: f32) -> f32 {
        let (mut s, mut f) = (Scene::new(), Frame::default());
        let mut t = 0.0;
        while t < 10.0 {
            s.draw(&mut f, DT, i, Style::Waves);
            t += DT;
            if s.wave_radii().any(|r| r >= 4.95) {
                return t;
            }
        }
        f32::INFINITY
    }

    #[test]
    fn low_ring_reaches_edge_within_5s() {
        assert!(time_to_edge(0.1) <= 5.0);
    }

    #[test]
    fn idle_waves_breathe_in_centre_4x4() {
        let (mut s, mut f) = (Scene::new(), Frame::default());
        run(&mut s, &mut f, 3.0, 0.0, Style::Waves); // let the first ring leave
        let (mut min_lit, mut max_lit) = (64, 0);
        let (mut min_b, mut max_b) = (15, 0);
        for _ in 0..(BREATH_PERIOD_S / DT) as usize + 2 {
            s.draw(&mut f, DT, 0.0, Style::Waves);
            for y in 0..SIZE {
                for x in 0..SIZE {
                    if f.get(x, y) {
                        assert!((2..=5).contains(&x) && (2..=5).contains(&y), "outside the centre 4x4\n{}", ascii(&f));
                    }
                }
            }
            min_lit = min_lit.min(f.count());
            max_lit = max_lit.max(f.count());
            let b = s.brightness(0.0, Style::Waves);
            min_b = min_b.min(b);
            max_b = max_b.max(b);
        }
        assert_eq!((min_lit, max_lit), (4, 16), "breath goes 2x2 -> 4x4");
        assert!(max_b > min_b, "brightness breathes too");
        assert!(s.wave_radii().next().is_none(), "no rings while idle");
        assert_eq!(s.brightness(0.0, Style::Core), 1, "breathing only in waves");
    }

    #[test]
    fn energetic_rings_are_more_and_faster() {
        assert!(time_to_edge(1.0) < time_to_edge(0.1));
        let (mut s, mut f) = (Scene::new(), Frame::default());
        let mut max_visible = 0;
        for _ in 0..100 {
            s.draw(&mut f, DT, 1.0, Style::Waves);
            let visible = s.wave_radii().filter(|r| *r > 0.6 && *r < 4.95).count();
            max_visible = max_visible.max(visible);
        }
        assert!(max_visible >= 2, "two rings at once at 1.0");
    }

    #[test]
    fn calm_waves_never_static() {
        let (mut s, mut f) = (Scene::new(), Frame::default());
        let mut frames = std::collections::HashSet::new();
        for _ in 0..(3.0 / DT) as usize {
            s.draw(&mut f, DT, 0.0, Style::Waves);
            assert!(f.count() > 0);
            frames.insert(f.0);
        }
        assert!(frames.len() > 1);
    }

    // ---- 2.4 equalizer ----

    #[test]
    fn bar_heights() {
        assert_eq!(Scene::bar_height(0.0), 1);
        assert_eq!(Scene::bar_height(0.2), 1);
        assert_eq!(Scene::bar_height(0.5), 2);
        assert_eq!(Scene::bar_height(0.8), 6);
        assert_eq!(Scene::bar_height(1.0), 8);
    }

    fn column_height(f: &Frame, x: i32) -> i32 {
        (0..SIZE).filter(|&y| f.get(x, y)).count() as i32
    }

    #[test]
    fn pulse_scrolls_left() {
        let (mut s, mut f) = (Scene::new(), Frame::default());
        run(&mut s, &mut f, 1.0, 0.0, Style::Equalizer);
        s.draw(&mut f, DT, 1.0, Style::Equalizer); // one-frame pulse
        assert_eq!(column_height(&f, 7), 8, "full bar at the right edge\n{}", ascii(&f));
        // Over the next second it moves left and eventually leaves the matrix.
        let mut leftmost_full = 7;
        for _ in 0..(1.0 / DT) as usize {
            s.draw(&mut f, DT, 0.0, Style::Equalizer);
            if let Some(x) = (0..SIZE).find(|&x| column_height(&f, x) == 8) {
                leftmost_full = leftmost_full.min(x);
            }
        }
        assert!(leftmost_full <= 1, "bar should travel to the left edge, got to column {leftmost_full}");
    }

    #[test]
    fn silence_has_no_tall_bars() {
        let (mut s, mut f) = (Scene::new(), Frame::default());
        run(&mut s, &mut f, 2.0, 0.03, Style::Equalizer);
        assert!((0..SIZE).all(|x| column_height(&f, x) <= 1), "{}", ascii(&f));
    }

    // ---- 2.5 ASCII preview (cargo test -- --nocapture) ----

    #[test]
    fn print_frames() {
        for style in Style::ALL {
            for i in [0.0, 1.0] {
                let (mut s, mut f) = (Scene::new(), Frame::default());
                println!("== {} @ {i} (brightness {})", style.name(), brightness(i));
                let mut out = [String::new(), String::new(), String::new(), String::new()];
                for (k, o) in out.iter_mut().enumerate() {
                    run(&mut s, &mut f, if k == 0 { 0.6 } else { 0.15 }, i, style);
                    if style == Style::Equalizer {
                        // vary the input a bit so the history is visible
                        s.draw(&mut f, DT, i * (0.4 + 0.2 * k as f32), style);
                    }
                    *o = ascii(&f);
                }
                let lines: std::vec::Vec<std::vec::Vec<&str>> = out.iter().map(|o| o.lines().collect()).collect();
                for row in 0..SIZE as usize {
                    let parts: std::vec::Vec<&str> = lines.iter().map(|l| l[row]).collect();
                    println!("  {}", parts.join("   "));
                }
            }
        }
    }
}
