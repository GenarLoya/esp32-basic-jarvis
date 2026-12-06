# Tasks

## 1. Wiring and documentation

- [x] 1.1 Add the sound sensor back to the circuitwb whiteboard (U2: S → io36, V → 3V3, G → GND) and verify `check_circuit` reports no warnings and `get_wiring_guide` lists the three connections
- [x] 1.2 Update the wiring section of `firmware/README.md` (sound sensor on 3V3 / io36 / GND, and why 3V3) and verify it matches the whiteboard netlist

## 2. Bring-up: characterize the sensor (design D1)

- [x] 2.1 Add a temporary diagnostic task that reads io36 through ADC1 (11 dB) and logs raw min/max/mean per 100 ms window, and verify on the board that the log shows values changing between silence, talking at ~30 cm and clapping
- [x] 2.2 With the user, adjust the sensor's sensitivity knob and record in `design.md` (D1 result) the measured silence/talk/clap ranges and the chosen loudness metric (peak-to-peak or mean offset), and verify the chosen metric separates silence from talking by a clear margin in the log

## 3. Sound level processing

- [x] 3.1 Implement `src/sound.rs` `SoundProcessor` (burst statistics → activity metric, boot calibration over the first ~1 s, asymmetric floor tracking with gate, mapping with `FULL_SCALE`, fast attack / slower release envelope) and the `SOUND_LEVEL` / update-counter atomics, and verify it builds and the boot log prints the calibrated noise floor
- [x] 3.2 Implement `sound_task` (32-sample bursts every 10 ms, publish level, 5 s statistics log with floor, gate, average/peak level, updates per second), replacing the diagnostic from 2.1, and verify the log shows 50 or more level updates per second while the hologram renders (if not, apply the D2 fallback and re-verify)
- [x] 3.3 Tune `FULL_SCALE` and the gate margin on the board, and verify from the log: quiet room → level ≤ 0.05; normal speech at ~30 cm → peak ≥ 0.3; loud clap → 1.0 (never above)
- [x] 3.4 Verify the envelope timing from the log or a short timestamped trace: after a clap the level rises within 50 ms and stays above half its peak 0.5 s later and decays to ≤ 0.05 within 3 s without dropping to zero in one update
- [x] 3.5 Verify floor tracking: with a steady background sound (e.g. a fan or phone playing noise) the level returns to ≤ 0.1 within 30 s, and 5 s of continuous talking raises the logged floor by no more than 10%
- [x] 3.6 Implement stuck-sensor detection (top rail or flat non-zero range over 5 s → warning, level 0.0, floor frozen; recovers automatically; constant 0 = silence), and verify on the board by briefly holding S at 3V3 (warning within 5 s, level 0.0) and releasing it (warning stops, level reacts again)

## 4. Hologram driven by sound

- [x] 4.1 Make `render_loop` read `SOUND_LEVEL` each frame instead of `Breathing`, keep the `JARVIS_INTENSITY` build override, and remove `Breathing`, and verify: without the override the logged intensity average follows the sound statistics, and `JARVIS_INTENSITY=1.0 ./flash.sh` ignores the sensor
- [x] 4.2 Verify with the user on the panel: in silence the hologram stays calm and still rotates; a clap makes the sphere grow and particles appear without noticeable delay
- [x] 4.3 Update `firmware/README.md` (intensity section: sound level as the source, tuning constants `FULL_SCALE`/gate/knob, the override, the statistics log line), and verify the documented constants and log fields match the code

## 5. Integration checks

- [x] 5.1 Talk near the sensor for 30 seconds with the monitor attached, and verify every render log line in that period shows 30 fps or more and no I2C errors
- [x] 5.2 Run `openspec validate mic-reactive-hologram --strict` and verify it passes

## Workflow follow-up

- Archive the change (with spec sync) after the checks pass and the result is reviewed.
- When writing `ble-impulse-console`'s specs, base its intensity mixing on the sound level instead of the breathing baseline.
