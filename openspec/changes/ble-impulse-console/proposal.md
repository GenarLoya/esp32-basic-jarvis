# Proposal

## Why

The hologram from `lcd-hologram-firmware` only follows a built-in "breathing" intensity. Before wiring up the microphone, we need a quick way to drive the hologram by hand from the PC and see how it reacts. Doing this over Bluetooth Low Energy also builds the first part of the PC-to-board link that the future Jarvis agent will use.

## What Changes

- **Firmware (BLE peripheral)**: the board advertises as "JARVIS" and exposes a custom GATT service with three characteristics:
  - **impulse**: a one-shot boost of a given strength. The intensity jumps, then decays back to the baseline within about 1 second.
  - **hold / release**: pins the intensity at a chosen level until it is released.
  - **state**: readable and with notifications. It reports the current intensity and frame rate.
- **Intensity mixing**: the hologram's intensity becomes the combination of the breathing baseline, an optional held level and decaying impulses. The renderer keeps taking one intensity value per frame, as before.
- **Disconnection**: if the PC disconnects, the board releases any held level and advertises again. Malformed writes are ignored without crashing.
- **New `agent/` crate (Rust, PC side)**: the start of the Jarvis agent. It scans for the board, connects and reconnects automatically. It runs a local web server on `127.0.0.1:8080` with:
  - a page with an **Impulse** button with a strength setting, a level **slider with Hold and Release**, a **Burst** button (several impulses in a row) and a connection status display;
  - a small HTTP API behind the page, so impulses can also be sent with `curl`.
- **New shared `protocol/` crate (no standard library)**: the service and characteristic identifiers, byte formats and value limits, used by both the firmware and the agent so they can't drift apart.
- **Out of scope**: the microphone or sound sensor, speech, BLE pairing or encryption (anyone nearby can send impulses; this is accepted for a test tool), remote or non-local access to the web page, and text or status shown on the LCD.

## Capabilities

### New Capabilities
- `ble-control`: The board's BLE interface: advertising, connection handling, and the impulse, hold/release and state characteristics with their value formats and limits.
- `agent-web-console`: The PC agent's connection to the board and its local web console and HTTP API for sending impulses and hold levels and showing connection state.

### Modified Capabilities
- `hologram-animation`: Intensity is no longer only the built-in breathing. It mixes breathing, an optional held level and decaying impulses, with a visible response within a set latency, and the frame rate must hold while BLE is active. This capability is introduced by `lcd-hologram-firmware`, so that change must be archived (or its spec available in `openspec/specs/`) before this change's delta is written.

## Impact

- **Depends on**: `lcd-hologram-firmware` being implemented. It provides the display, the render loop, the intensity input and `flash.sh`.
- **Firmware code**: a new BLE task and intensity mixing in `firmware/`. The renderer and display driver stay the same.
- **Firmware dependencies**: `esp-radio` (BLE controller), `trouble-host` (BLE host / GATT), `esp-alloc` (heap needed by the radio), and the `bt-hci` glue. Versions are to be checked against `esp-hal` at implementation time.
- **New crates**: `agent/` (host target, stable toolchain: `tokio`, `axum`, `btleplug`, `serde`/`serde_json`) and `protocol/` (no standard library, shared).
- **PC system**: requires BlueZ running with a powered adapter (present on this machine). No pairing is needed.
- **Resources**: the radio and heap take a significant part of the ESP32's 520 KB SRAM. Rendering at 30 fps or more must be checked again with BLE active.
