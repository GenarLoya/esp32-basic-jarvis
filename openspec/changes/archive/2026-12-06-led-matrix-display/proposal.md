# Proposal

## Why

The user is swapping the 128x32 LCD for the kit's 8x8 LED matrix (VK16K33, as in `esp32-practices/0010-dot-display` and `0011`). The wireframe-sphere hologram can't be drawn on 64 LEDs, so Jarvis needs animations designed for 8x8. The user also wants to choose between several of them from the web console.

## What Changes

- **BREAKING — display replaced:**
  - the firmware drives the 8x8 LED matrix at I2C `0x70`, on the same pins (SDA io21, SCL io22, VCC 5V, GND);
  - the ST7567A LCD driver, its 128x32 framebuffer and the sphere/rings/particles scene are removed;
  - the `lcd-display` capability is retired.
- **New matrix driver:**
  - starts the oscillator and turns the display on;
  - presents 8x8 on/off frames, using the RAM map from 0010: even byte = row, bit 0 = left column;
  - sets the global brightness 0–15.
- **Three animation styles for 8x8**, all driven by the same intensity (mode + impulses, unchanged):
  - **core** — a centre core that grows with intensity, a dot orbiting around it, and sparks with sound;
  - **waves** (default) — reactor rings born in the centre that expand to the edges; more intensity gives more and faster rings;
  - **equalizer** — vertical bars that scroll the recent sound history;
  - in every style, the **global brightness follows the intensity** (dim when calm, brightest when energetic).
- **Style selection:**
  - a new style command in the host protocol;
  - a style selector in the console;
  - the current style is reported in the board's `/info` JSON;
  - the agent re-sends it with mode and level, so it survives board resets while the agent runs;
  - without a host, the board uses **waves**.
- **Unchanged:** Wi-Fi link, discovery beacon, telemetry, Auto/Manual, impulses, `/info`, sound processing, ≥ 30 fps and ≥ 50 sound updates/s.
- **Out of scope:**
  - keeping LCD support (the user chose to replace it);
  - per-pixel grey levels;
  - text or scrolling messages on the matrix;
  - saving the style across board power cycles without the agent.

## Capabilities

### New Capabilities
- `led-matrix`: Driving the 8x8 LED matrix: finding it on the I2C bus, clear failure when it's missing, initialization, orientation, full-frame on/off presentation, global brightness, and transfer time.

### Modified Capabilities
- `lcd-display`: Retired. All its requirements are removed because the LCD is no longer used.
- `hologram-animation`:
  - the sphere, ring and particle requirements are replaced by three selectable 8x8 styles and brightness that follows intensity;
  - startup, intensity and sound-reaction wording is updated for the matrix.
- `host-link`: Adds the animation style command, and the style field in the board's status JSON.
- `web-console`: Adds the animation style selector, shared across tabs and re-sent to the board after reconnects.

## Impact

- **Firmware:**
  - `display.rs` (ST7567) and `scene.rs` are replaced by a matrix driver and an 8x8 scene with three styles;
  - `bus.rs` expects `0x70`;
  - `render_loop` sets the brightness each frame, and the I2C clock may change;
  - `host.rs` gains the style;
  - `embedded-graphics` is no longer needed.
- **Protocol:** a new frame type `STYLE` with one byte (0 core, 1 waves, 2 equalizer), plus tests.
- **Agent:** the control state gains `style`, there is a new WebSocket message, and the page gets a style selector.
- **Hardware:** unplug the LCD and plug the matrix into the same I2C pins. The circuitwb whiteboard is updated first, before any test.
- **Docs:** `firmware/README.md` (wiring, styles) and `agent/README.md` (selector).
