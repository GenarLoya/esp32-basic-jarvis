# Proposal

## Why

The project's goal is a "Jarvis" companion: an ESP32 that shows a hologram-style animation, reacts to sound, and is later driven by a Rust agent on the PC over Bluetooth. Everything else depends on getting pixels on the screen. This first change delivers Rust firmware that drives the kit's 128x32 LCD and renders the hologram animation on its own, so that later changes (microphone reactivity, BLE link) have a working display and render loop to build on.

## What Changes

- New Rust firmware project for the ESP32-WROOM-32E (Keyestudio KS5010 board), built with `esp-hal` (no_std) and the Embassy async runtime, flashed with `espflash` over the board's CP2102 USB serial port.
- On startup, the firmware scans the I2C bus (SDA GPIO21, SCL GPIO22), logs every device address it finds, and selects the LCD's address (expected `0x3F`).
- A small in-project driver for the LCD_128X32_DOT module (ST7567A controller over I2C). It keeps a 512-byte, 1-bit framebuffer that the `embedded-graphics` library can draw into, and sends the whole frame to the panel.
- A procedural "hologram" scene drawn every frame: a rotating 3D wireframe sphere, orbit rings around it, and twinkling particles, at a target of about 30 frames per second.
- An animation-intensity input inside the scene, for now a fixed internal value. A later change will drive it from the sound sensor without changing how the scene is drawn.
- Out of scope: Bluetooth, reading the microphone (sound sensor on GPIO36), the PC agent, text or status overlays from a host, and power management.

## Capabilities

### New Capabilities
- `lcd-display`: Bringing up the 128x32 ST7567A LCD over I2C: finding the device on the bus, initializing the panel, and presenting a full 1-bit frame from a framebuffer that can be drawn on.
- `hologram-animation`: The animated Jarvis hologram scene (sphere, rings, particles), its frame rate, and its intensity input that will later be driven by audio.

### Modified Capabilities
<!-- None: this is the first change in the project. -->

## Impact

- **Code**: new firmware crate at the repository root (or a `firmware/` subdirectory, decided in the design), with modules for the board setup, the ST7567A driver, and the hologram renderer.
- **Dependencies**: `esp-hal`, `esp-hal-embassy` / `embassy-executor` / `embassy-time`, `embedded-graphics`, `esp-println` (or `defmt` + `esp-println` backend), a `libm`/`micromath` crate for floating-point math in `no_std`. The exact versions come from `esp-generate`.
- **Tooling**: uses the already-installed `esp` Xtensa toolchain (`~/export-esp.sh`) and `espflash` / `esp-generate` from `~/.cargo/bin`. `~/.cargo/bin` is not currently on the PATH. A root `flash.sh` (based on the existing `esp32-practices/flash.sh`) loads that environment and wraps build, flash and monitor in one command.
- **Hardware**: the LCD on GPIO21/22. GPIO36 stays reserved for the sound sensor and GPIO25/26 stay unused, for later changes.
