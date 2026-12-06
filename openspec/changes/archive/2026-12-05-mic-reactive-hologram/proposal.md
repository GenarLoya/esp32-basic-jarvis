# Proposal

## Why

The hologram from `lcd-hologram-firmware` animates on its own with a built-in "breathing" intensity. It doesn't react to anything in the room. The project's goal is a Jarvis that "listens", so the first real input should be the kit's sound sensor: when you talk or clap near the board, the hologram grows and spins up particles, and in silence it settles down. This needs only the hardware already in the kit and no PC.

## What Changes

- **Sound sensor wiring**: the Keyestudio sound sensor goes back on the board (S → io36, V → 3V3, G → GND). The whiteboard and `firmware/README.md` are updated to match.
- **Continuous sound sampling**: the firmware reads the sensor's analog output (io36, ADC1) in its own task and turns it into a **sound level from 0.0 to 1.0**. It keeps the hologram at 30 fps or more.
- **Automatic noise floor**: at boot the firmware measures the room's background noise. It then follows slow changes in that background, so a constant hum doesn't keep the hologram excited, while speech and claps still count as sound.
- **Envelope**: the level rises fast when a sound starts and falls back more slowly when it stops, so the hologram reacts immediately and doesn't flicker between words.
- **The hologram's intensity comes from the sound level.** **BREAKING** for the current behavior: the built-in breathing is no longer the default. In silence the hologram stays calm (intensity near 0.0: smallest sphere, few particles, still rotating). The `JARVIS_INTENSITY` build variable stays as a test override.
- **Diagnostics**: every few seconds the serial log shows the noise floor, the average and peak sound level, and a warning if the sensor reading looks stuck (disconnected or saturated).
- **Out of scope**: speech recognition, the BLE link and impulses from the PC (`ble-impulse-console`), which will later need to combine its impulses with this sound level, and recording or streaming audio.

## Capabilities

### New Capabilities
- `sound-level`: Reading the analog sound sensor and producing a calibrated, smoothed sound level from 0.0 to 1.0: sampling, noise-floor calibration and tracking, attack/release behavior, and fault reporting.

### Modified Capabilities
- `hologram-animation`: The default intensity source changes from the built-in breathing to the sound level, and silence now means a calm hologram. Adds a requirement for how quickly the hologram visibly reacts to a sound.

## Impact

- **Code**: a new sound module and sampling task in `firmware/`. `main.rs` feeds the render loop from the sound level instead of `Breathing`. The renderer (`scene.rs`) and display driver don't change. `Breathing` is removed or kept only for tests (decided in the design).
- **Dependencies**: none new expected. The ADC is part of `esp-hal`. Cross-task data sharing uses `embassy-sync` or an atomic, which is already available.
- **Hardware**: the sound sensor on io36 (ADC1, input-only, works alongside the radio for the later BLE change), powered from 3V3 so its output never exceeds the ADC input range. Its sensitivity knob may need adjusting during bring-up.
- **Related change**: `ble-impulse-console` (proposal only) assumes the breathing baseline. When its specs are written, it must combine its impulses and held level with this sound level instead.
