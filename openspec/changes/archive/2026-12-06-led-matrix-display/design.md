# Design

## Context

The firmware today has these display parts:
- `bus.rs` scans the I2C bus and prefers `0x3F`;
- `display.rs` drives the ST7567A LCD from a 512-byte framebuffer through `embedded-graphics`;
- `scene.rs` draws the sphere, rings and particles;
- `render_loop` (31 ms ticker, ~32 fps) mixes the intensity (mode + impulses), draws, flushes and logs fps and flush time every 5 s.

Wi-Fi, the TCP link, the beacon, `/info`, sound processing and the agent all stay as they are.

The new display is the 8x8 matrix used in `esp32-practices/0010` and `0011`. It is a VK16K33 (HT16K33-compatible) at `0x70`, wired to SDA io21, SCL io22 and VCC 5V. Those projects established how to drive it:
- **Init:** `0x21` turns the oscillator on, `0x81` turns the display on with no blink, and `0xE0 | b` sets the brightness (0–15).
- **RAM write:** register `0x00` followed by 16 bytes. Byte `2*row` is the row, bit 0 is the left column, and the odd bytes stay 0.

A full frame is 17 bytes, under 0.5 ms at 400 kHz.

## Goals / Non-Goals

**Goals:**
- Keep `render_loop` and the intensity mixing unchanged, and swap only the driver and the scene.
- Keep the scene logic testable on the PC (ASCII frames), since there is no screen to inspect while developing.

**Non-Goals:**
- Grey levels by fast multiplexing. The brightness is global, and per-pixel PWM over I2C would flicker.
- A generic display abstraction for both panels.

## Decisions

### D1. Scene in a host-testable crate `anim/`
- **What it is:** a new `no_std` crate with `libm` as its only dependency. It holds:
  - `Frame` (`[u8; 8]`, row bits, with `set(x, y)` that ignores out-of-range points);
  - `Style` (`Core`, `Waves`, `Equalizer`);
  - `Scene::draw(&mut Frame, t, dt, intensity, style)`;
  - `brightness(intensity) -> u8`.
- **Randomness:** sparks need it, so a small xorshift is seeded from a constant to keep tests deterministic.
- **Tests:** `cargo test` in `anim/` checks each style's rules from the spec at intensity 0 and 1 (sizes, ring count and speed, bar heights, scrolling). A `--nocapture` test prints a few frames as `#`/`.` art.
- **Alternative rejected:** keeping the scene inside `firmware/src`. It can only be built for Xtensa, so the styles could only be checked on the hardware.

### D2. Matrix driver `firmware/src/matrix.rs`
- `Matrix<I2C>` with:
  - `init()`: `0x21`, `0x81`, blank RAM, brightness 0;
  - `present(&Frame, brightness)`: writes the brightness only when it changes, then the 17-byte RAM write.
- **Orientation:** `FLIP_X` / `FLIP_Y` constants, defaulting to no flip as in 0010, are fixed in the orientation test task if the module is mounted differently.
- **Removed:** `display.rs`, the old `scene.rs`, the `embedded-graphics` dependency and the LCD contrast and init code.
- **`bus.rs`:** `EXPECTED_DISPLAY_ADDR = 0x70`. The selection logic is the same (expected address, else the only device).
- **I2C speed:** stays at 400 kHz, which 0010 and 0011 ran at 100 kHz without trouble. If the matrix NAKs at 400 kHz, drop to 100 kHz (17 bytes ≈ 1.7 ms, still within the 5 ms limit).
- The log line keeps the same shape, with `flush` now the matrix transfer time.

### D3. Styles (all in `anim/`, centre at (3.5, 3.5))
- **Core:**
  - **Core:** a disc of radius `0.9 + 2.2*i`, lighting every LED whose centre is within the radius. That gives 2x2 at 0 and 6x6 at 1.
  - **Orbit dot:** on radius 3.6, with angular speed `1.5 + 5*i` rad/s, drawn only where it isn't covered by the core.
  - **Sparks:** up to 6 at once, each living 150–300 ms. They spawn at `12*i` per second (none below 0.05), start at the core edge and fly outward at 8–14 px/s.
- **Waves:**
  - **Active** (intensity above 0.06): up to 4 rings, a new one every `lerp(1.6 s, 0.25 s, i)`, growing at `lerp(2.5, 9) px/s`; lit LEDs are those within ±0.5 of a ring's radius; a ring is dropped past radius 5.2.
  - **Idle** (0.06 or less, the user's request): no new rings; a filled disc breathes in the centre 4x4, radius `0.75 → 2.15 → 0.75` every 3.2 s (2x2 to full 4x4), and the brightness adds up to 3 steps at the top of the breath (`Scene::brightness`).
- **Equalizer:**
  - **History:** 8 columns that scroll left 12 times per second; the right column holds the peak intensity of its slot, so short sounds aren't missed.
  - **Bars:** symmetric around the middle rows, height `2*round(v^1.8 * 4)`, and a 1-LED centre line (row 4) in silence. The curve keeps medium values short, so the matrix isn't a solid block (user feedback: the bottom-up bars filled the whole matrix).
- **Brightness:** `round(1 + 14*i)`, which gives 1 when calm (dim but visible) up to 15. Level 0 is avoided, since it is too dim in a lit room.
- **Alternatives rejected:**
  - square (Chebyshev) rings: they look boxy;
  - equalizer columns from real frequency bands: the sensor gives an amplitude, not a spectrum.

### D4. Style in the protocol and on the board
- **Protocol:** `protocol/` gets `TYPE_STYLE = 0x14` with one payload byte (0 core, 1 waves, 2 equalizer). The decoder rejects other values as a malformed frame, which reuses the existing warning that fires at most once per second.
- **Shared code:** `Style` lives in `anim/`. `protocol` stays dependency-free and uses `u8` codes, and the firmware converts between them.
- **Board state:** `host.rs` gets an atomic `STYLE`, default waves. It is set by `Command::Style` and not touched by `link_closed` (the style survives the host leaving, while the mode still falls back to Auto).
- **`/info`:** gains `"style":"core|waves|equalizer"`.

### D5. Agent and console
- **Agent state:**
  - `Control` gains `style`, defaulting to `Waves`;
  - the writer sends `STYLE` together with mode, level and heartbeat, every 500 ms and on every change;
  - because of that, a reset board gets its style back within 0.5 s of reconnecting.
- **WebSocket:**
  - in: `{"t":"style","style":"core|waves|equalizer"}`;
  - out: the existing `state` message gains `"style"`.
- **Page:** a segmented "Estilo" selector with Núcleo, Ondas and Ecualizador in the Breath level row. Keys `1` / `2` / `3` select a style, and they are ignored inside text fields.

### D6. Wiring first
- The first apply task updates the circuitwb whiteboard:
  - remove the LCD (DS1);
  - add the 8x8 matrix with VCC → 5V, GND → GND, SDA → io21 and SCL → io22.
- Only then is the user asked to rewire the board.

## Risks / Trade-offs

- [The module's I2C pull-ups go to its 5V VCC, while the ESP32 pins are 3.3 V] → Same as the LCD and as 0010/0011, which ran this way. The ESP32 clamps it in practice. It is noted in the README; a level shifter is out of scope.
- [The matrix is mounted rotated or mirrored] → `FLIP_X` / `FLIP_Y` constants, checked with the (0,0) / (7,7) orientation test.
- [8x8 is coarse, and the styles may look worse than planned] → The constants live in `anim/`, the ASCII test shows frames on the PC, and they are tuned with the user on the hardware.
- [Retiring `lcd-display` loses that spec] → It stays in the archive and in git. Going back means reverting this change.

## Migration Plan

- Flash the new firmware and swap the LCD for the matrix on the same pins.
- Rolling back means reflashing commit `a7d177f` and reconnecting the LCD.
