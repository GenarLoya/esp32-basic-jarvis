//! The Jarvis "hologram": rotating wireframe sphere, orbit rings and particles.
//!
//! The scene does not know where its intensity comes from: the caller passes a value in
//! `0.0..=1.0` every frame (design D7). Today that is [`Breathing`]; later an audio task.

use core::f32::consts::{PI, TAU};

use libm::{cosf, sinf};

use crate::display::Framebuffer;

// --- Layout: centred, using the whole 128x32 screen ----------------------------------

/// Sphere centre on screen.
pub const CENTER_X: f32 = 64.0;
pub const CENTER_Y: f32 = 16.0;
/// Sphere radius in pixels at intensity 0.0 and 1.0. With the perspective boost below,
/// the front of the sphere at 1.0 reaches 14 * 1.1 = 15.4 px, inside the 16 px half-height.
pub const RADIUS_MIN: f32 = 10.0;
pub const RADIUS_MAX: f32 = 14.0;
/// Weak perspective: points facing the viewer are drawn up to this much larger.
const PERSPECTIVE: f32 = 0.1;
/// Orbit ring radius (horizontal half-width, px) at intensity 0.0 and 1.0. The rings are
/// wide, flat ellipses that cross almost the whole screen width (54 * 1.1 = 59 < 64).
const RING_RADIUS_MIN: f32 = 44.0;
const RING_RADIUS_MAX: f32 = 54.0;
/// Particles move faster sideways than vertically so they spread over the wide screen.
const PARTICLE_STRETCH_X: f32 = 2.5;

// --- Motion ------------------------------------------------------------------------

/// Sphere spin around its vertical axis (rad/s): one turn every ~5 s (slow for the STN panel).
const SPIN_SPEED: f32 = TAU / 5.0;
/// Small nod around the horizontal axis so the poles come and go.
const WOBBLE_AMPLITUDE: f32 = 0.35;
const WOBBLE_SPEED: f32 = 0.6;

// --- Geometry resolution -------------------------------------------------------------

const SEGMENTS: usize = 16; // points per circle
const LATITUDES: [f32; 3] = [-0.75, 0.0, 0.75]; // ring heights (radians of latitude)
const MERIDIANS: usize = 3; // great circles through the poles (= 6 meridian lines)

// --- Particles -----------------------------------------------------------------------

const MAX_PARTICLES: usize = 48;
const PARTICLES_MIN: usize = 10; // active cap at intensity 0.0
const SPAWN_PER_FRAME_MIN: f32 = 0.25;
const SPAWN_PER_FRAME_MAX: f32 = 2.5;
const PARTICLE_LIFE_MIN: u8 = 12;
const PARTICLE_LIFE_MAX: u8 = 45;
/// Frames before death during which a particle blinks (1-bit "fade out").
const PARTICLE_FADE: u8 = 8;

#[derive(Clone, Copy, Default)]
struct V3 {
    x: f32,
    y: f32,
    z: f32,
}

impl V3 {
    const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    /// Rotate around Y (vertical) then X (horizontal).
    fn rotate(self, (sy, cy): (f32, f32), (sx, cx): (f32, f32)) -> Self {
        let x = self.x * cy + self.z * sy;
        let z = -self.x * sy + self.z * cy;
        let y = self.y * cx - z * sx;
        let z = self.y * sx + z * cx;
        Self::new(x, y, z)
    }
}

#[derive(Clone, Copy, Default)]
struct Particle {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    life: u8,
}

/// Orbit ring: a circle tilted slightly out of the horizontal plane (so it reads as an
/// ellipse a few pixels tall) whose tilted plane precesses around the vertical axis at its
/// own speed, independent of the sphere's spin.
struct Ring {
    tilt_x: f32,
    tilt_z: f32,
    speed: f32,
    /// Radius relative to the outer ring radius.
    scale: f32,
}

const RINGS: [Ring; 2] = [
    // Shallow tilts: vertical extent ~ R*sin(tilt_x) + R*sin(tilt_z) stays around 14 px.
    Ring { tilt_x: 0.20, tilt_z: 0.07, speed: -0.9, scale: 1.0 },
    Ring { tilt_x: 0.16, tilt_z: -0.09, speed: 1.6, scale: 0.72 },
];

pub struct Scene {
    latitudes: [[V3; SEGMENTS]; LATITUDES.len()],
    meridians: [[V3; SEGMENTS]; MERIDIANS],
    circle: [V3; SEGMENTS],
    particles: [Particle; MAX_PARTICLES],
    spawn_credit: f32,
    rng: u32,
    frame: u32,
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

impl Scene {
    /// Precomputes the sphere geometry (unit vectors).
    pub fn new() -> Self {
        let mut latitudes = [[V3::default(); SEGMENTS]; LATITUDES.len()];
        for (ring, &lat) in latitudes.iter_mut().zip(LATITUDES.iter()) {
            let (r, y) = (cosf(lat), sinf(lat));
            for (i, p) in ring.iter_mut().enumerate() {
                let a = TAU * i as f32 / SEGMENTS as f32;
                *p = V3::new(r * cosf(a), y, r * sinf(a));
            }
        }
        let mut meridians = [[V3::default(); SEGMENTS]; MERIDIANS];
        for (m, ring) in meridians.iter_mut().enumerate() {
            let lon = PI * m as f32 / MERIDIANS as f32;
            for (i, p) in ring.iter_mut().enumerate() {
                let a = TAU * i as f32 / SEGMENTS as f32;
                let (r, y) = (cosf(a), sinf(a));
                *p = V3::new(r * cosf(lon), y, r * sinf(lon));
            }
        }
        let mut circle = [V3::default(); SEGMENTS];
        for (i, p) in circle.iter_mut().enumerate() {
            let a = TAU * i as f32 / SEGMENTS as f32;
            *p = V3::new(cosf(a), 0.0, sinf(a));
        }
        Self {
            latitudes,
            meridians,
            circle,
            particles: [Particle::default(); MAX_PARTICLES],
            spawn_credit: 0.0,
            rng: 0x1234_5678,
            frame: 0,
        }
    }

    /// Sphere radius in pixels for an intensity (exposed for checks/logging).
    pub fn radius(intensity: f32) -> f32 {
        RADIUS_MIN + (RADIUS_MAX - RADIUS_MIN) * intensity.clamp(0.0, 1.0)
    }

    /// Active particle cap for an intensity.
    pub fn particle_cap(intensity: f32) -> usize {
        let i = intensity.clamp(0.0, 1.0);
        PARTICLES_MIN + ((MAX_PARTICLES - PARTICLES_MIN) as f32 * i) as usize
    }

    pub fn live_particles(&self) -> usize {
        self.particles.iter().filter(|p| p.life > 0).count()
    }

    /// Draws one frame at time `t` (seconds since start). The framebuffer is not cleared here.
    pub fn draw(&mut self, fb: &mut Framebuffer, t: f32, intensity: f32) {
        let intensity = intensity.clamp(0.0, 1.0);
        let r = Self::radius(intensity);
        let ring_r = RING_RADIUS_MIN + (RING_RADIUS_MAX - RING_RADIUS_MIN) * intensity;
        let spin = SPIN_SPEED * t;
        let wobble = WOBBLE_AMPLITUDE * sinf(WOBBLE_SPEED * t);
        let rot_y = (sinf(spin), cosf(spin));
        let rot_x = (sinf(wobble), cosf(wobble));

        // Sphere wireframe.
        for ring in &self.latitudes {
            draw_loop(fb, ring, r, |p| p.rotate(rot_y, rot_x));
        }
        for ring in &self.meridians {
            draw_loop(fb, ring, r, |p| p.rotate(rot_y, rot_x));
        }

        // Orbit rings: tilt (X then Z roll), then precess around the vertical axis.
        for ring in &RINGS {
            let phase = ring.speed * t;
            let precess = (sinf(phase), cosf(phase));
            let tilt = (sinf(ring.tilt_x), cosf(ring.tilt_x));
            let (sz, cz) = (sinf(ring.tilt_z), cosf(ring.tilt_z));
            draw_loop(fb, &self.circle, ring_r * ring.scale, |p| {
                let p = p.rotate((0.0, 1.0), tilt);
                let p = V3::new(p.x * cz - p.y * sz, p.x * sz + p.y * cz, p.z);
                p.rotate(precess, (0.0, 1.0))
            });
        }

        // Core: a small dot that grows with intensity.
        let core = if intensity > 0.6 { 1 } else { 0 };
        for dx in -core..=core {
            for dy in -core..=core {
                fb.set(CENTER_X as i32 + dx, CENTER_Y as i32 + dy, true);
            }
        }

        self.update_particles(fb, r, intensity);
        self.frame = self.frame.wrapping_add(1);
    }

    fn update_particles(&mut self, fb: &mut Framebuffer, r: f32, intensity: f32) {
        let cap = Self::particle_cap(intensity);
        self.spawn_credit += SPAWN_PER_FRAME_MIN + (SPAWN_PER_FRAME_MAX - SPAWN_PER_FRAME_MIN) * intensity;
        while self.spawn_credit >= 1.0 {
            self.spawn_credit -= 1.0;
            if self.live_particles() >= cap {
                self.spawn_credit = 0.0;
                break;
            }
            let a = self.rand() * TAU;
            let speed = 0.25 + self.rand() * (0.4 + 0.9 * intensity);
            let life = PARTICLE_LIFE_MIN + (self.rand() * f32::from(PARTICLE_LIFE_MAX - PARTICLE_LIFE_MIN)) as u8;
            let (s, c) = (sinf(a), cosf(a));
            let start = r + 1.0 + self.rand() * 2.0;
            if let Some(p) = self.particles.iter_mut().find(|p| p.life == 0) {
                *p = Particle {
                    x: CENTER_X + c * start,
                    y: CENTER_Y + s * start,
                    // Slight tangential drift so particles swirl instead of flying straight out.
                    vx: (c * speed - s * 0.15) * PARTICLE_STRETCH_X,
                    vy: s * speed + c * 0.15,
                    life,
                };
            }
        }
        let blink_off = self.frame % 2 == 1;
        for p in self.particles.iter_mut().filter(|p| p.life > 0) {
            p.x += p.vx;
            p.y += p.vy;
            p.life -= 1;
            if p.life < PARTICLE_FADE && blink_off {
                continue;
            }
            fb.set(p.x as i32, p.y as i32, true);
        }
    }

    /// xorshift32 -> [0, 1).
    fn rand(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// Projects a closed loop of unit points and draws it: solid on the front (z >= 0),
/// dotted on the back.
fn draw_loop(fb: &mut Framebuffer, pts: &[V3; SEGMENTS], radius: f32, xf: impl Fn(V3) -> V3) {
    let project = |p: V3| {
        let f = radius * (1.0 + PERSPECTIVE * p.z);
        ((CENTER_X + p.x * f) as i32, (CENTER_Y - p.y * f) as i32, p.z)
    };
    let mut prev = project(xf(pts[SEGMENTS - 1]));
    for &p in pts {
        let cur = project(xf(p));
        let back = prev.2 + cur.2 < 0.0;
        fb.line(prev.0, prev.1, cur.0, cur.1, back);
        prev = cur;
    }
}

/// Built-in intensity source until audio exists: slow sine between LOW and HIGH (spec:
/// default intensity without audio).
pub struct Breathing;

impl Breathing {
    pub const LOW: f32 = 0.2;
    pub const HIGH: f32 = 0.5;
    pub const PERIOD_S: f32 = 4.0;

    pub fn at(t: f32) -> f32 {
        let mid = (Self::LOW + Self::HIGH) / 2.0;
        let amp = (Self::HIGH - Self::LOW) / 2.0;
        mid + amp * sinf(TAU * t / Self::PERIOD_S)
    }
}
