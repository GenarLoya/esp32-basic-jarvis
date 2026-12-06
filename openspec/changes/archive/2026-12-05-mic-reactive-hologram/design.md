# Design

## Context

See proposal.md for motivation and specs/ for the required behavior.

- The firmware from `lcd-hologram-firmware` runs one async render loop in `main.rs`. Every 31 ms it clears the framebuffer, draws `Scene`, and flushes over **blocking** I2C, which takes about 12.9 ms. The intensity comes from `Breathing::at(t)` unless `JARVIS_INTENSITY` is set at build time. This is the seam that design D7 left open for audio.
- The executor is `esp-rtos`'s Embassy integration. There's one executor on one core, so any other task only runs while the render loop is awaiting: about 18 of every 31 ms.
- Sensor: Keyestudio sound sensor, an electret mic with an on-board amplifier and a sensitivity knob, analog output on S. The kit's example reads it with a plain 12-bit ADC read and treats values above about 600 as "loud", which suggests a low reading in silence with peaks during sound. That hasn't been measured on this board, and the exact waveform (AC around a bias point, or a rectified envelope) is unknown.
- Pins: io36 is ADC1 channel 0 and input-only. ADC1 stays usable when the radio is on, which matters for the later BLE change. The sensor is powered from 3V3, so S can't exceed the ADC's input range.

## Goals / Non-Goals

**Goals:**
- A sound level from 0.0 to 1.0 that reacts within about 50 ms, settles within about 3 s, and ignores steady background noise.
- No change to the renderer (`scene.rs`) or the display driver.
- Constants for every tuning knob, set from measurements on the real board.

**Non-Goals:**
- Audio quality, frequency analysis, voice activity detection or speech recognition.
- Sampling at audio rates (8 kHz or more) with DMA. A loudness envelope doesn't need it.
- Combining with BLE impulses (that's `ble-impulse-console`).

## Decisions

### D1. Bring-up first: characterize the raw signal before choosing the loudness metric
- **Choice:** the first implementation step is a temporary diagnostic. It logs the raw ADC min, max and mean per 100 ms window, once in silence, once while talking at about 30 cm, and once while clapping. It also checks where the sensitivity knob should sit. The result decides D3's metric and the D5 constants.
- **Why:** the module's output shape isn't documented, and choosing the wrong metric (peak-to-peak or offset from the mean) would give a level that doesn't react.
- **Result (measured on the board, sensor at 3V3, knob adjusted with a screwdriver, audio played from a speaker):**
  - Silence reads **exactly 0** in every sample: no noise floor at all.
  - With sound the output is **positive spikes from 0** (half-wave), so a burst's min stays 0 and its peak-to-peak equals its max.
  - Sustained audio peaks rise to ~400–480. The strongest moments reach ~600–800. The highest reading seen was 802 of 4095 (~20% of the ADC range).
  - **Chosen metric: peak-to-peak (D3 default).** It separates silence (0) from sound (50 to 800) by a wide margin.
  - **Consequence for D5:** `FULL_SCALE` starts around 600 counts, not the ADC's full range, and is tuned in task 3.3. Powering the sensor at 5V with a divider is not needed for now. It stays the fallback if speech at 30 cm can't reach a level of 0.3.

### D2. Burst sampling in a separate Embassy task
- **Choice:** a `sound_task` owns the `Adc` (ADC1, attenuation 11 dB for the widest input range) and the io36 pin. Every 10 ms it takes a **burst of 32 one-shot reads** back to back (about 1–2 ms) and reduces them to `min`, `max` and `mean`. Then it updates the level and sleeps with `Timer::after`.
- **Update rate:** the target is 100 bursts per second. While the render loop does its blocking flush, the task can't run, so the real rate is lower. Roughly two bursts fit between frames, which gives 60 or more per second, above the spec's 50.
- **Fallback if the measured rate is below 50/s or reaction is late:** move `sound_task` to a higher-priority interrupt executor from `esp-rtos`, so it preempts the blocking flush. The second option is an async I2C flush so the render loop yields during the transfer. Both are contained in `main.rs` and the driver's I2C type, and neither changes the specs.
- **Alternatives:**
  - Continuous ADC with DMA: overkill for an envelope, and adds complexity on the ESP32.
  - Sampling inside the render loop: ties the update rate to the frame rate (32/s, below the spec).

### D3. Loudness metric per burst
- **Default:** `activity = max - min` of the burst (peak-to-peak). This works whether the output swings around a bias point or spikes up from near zero, because both widen the range during sound.
- **Alternative, if bring-up (D1) shows the output is a slowly varying envelope:** `activity = mean - floor_mean`. The processing code takes the metric as a small enum or function, so switching doesn't touch the rest.

### D4. Noise floor: calibrate at boot, then track asymmetrically
- **Boot calibration:** the floor is the average `activity` over the first 100 bursts (about 1 s). The firmware logs it. The level stays at 0.0 until calibration is done.
- **Tracking** (an exponential moving average whose rate depends on where `activity` falls):
  - below the floor: follow down fast (time constant about 2 s), so the floor never stays stuck high;
  - above the floor, but within a "gate" (floor × 1.5 + a small fixed margin): follow up slowly (about 8 s), so a fan is absorbed within 30 s;
  - above the gate, which is treated as real sound: don't adapt. Speech won't raise the floor (spec: talking does not raise the floor).

### D5. Level mapping and envelope
- **Mapping:** `target = sqrt(clamp((activity - gate) / FULL_SCALE, 0, 1))`. Tuned on the board at the user's request so light sounds react: `FULL_SCALE` = 400 counts, gate margin = 6 (safe because silence on this sensor reads exactly 0), and the square-root curve boosts weak sounds (10% of full scale → 0.32) while loud ones still reach 1.0.
- **Envelope**, computed for each burst:
  - **attack:** if `target > level`, then `level += (target - level) * 0.7`. That gives 90% within 2 bursts (about 20 ms, under the 50 ms in the spec).
  - **hold:** after any rise the level holds for 0.25 s.
  - **release:** after the hold, `level *= exp(-dt / 0.8 s)`. From 1.0 to 0.05 takes 0.25 + 0.8 × ln 20 ≈ 2.65 s (spec ≤ 3 s), and 0.5 s after a peak the level is still ~0.73 of it, decaying smoothly rather than dropping to zero. (Lengthened during implementation at the user's request: the first version used a 0.35 s release, ~1 s to calm, and the reaction felt too short.)
  - The level is forced to 0.0 while calibrating and while the sensor is reported as stuck.

### D6. Handing the level to the render loop
- **Choice:** a `static SOUND_LEVEL: AtomicU32` holding the bits of an `f32`, written by `sound_task` and read once per frame by `render_loop`. A second `AtomicU32` counts updates for the statistics.
- **Why:** a single 32-bit value with natural tearing-free atomics on Xtensa. There's no need for a queue: the renderer only wants the latest value.
- **Later:** `ble-impulse-console` will combine this value with impulses at the same point in `render_loop`.

### D7. Stuck-sensor detection
- **Choice:** across each 5 s window, track the raw global min and max and how many samples sit at the top rail (≥ 4090).
- **Stuck condition:** 90% or more of the samples at the top rail, or a range under 3 counts at a value above 5. When that holds, warn once per window, publish 0.0, and freeze floor tracking.
- **Not stuck:** a constant 0. The D1 measurement showed this sensor reads exactly 0 in silence, so "pinned at the bottom" can't be told apart from a quiet room. (Changed during implementation; the first draft also flagged the bottom rail.)
- **Recovery:** as soon as a window is no longer stuck, normal operation resumes.
- **Limitation:** an S wire shorted to GND, or a floating unplugged input that settles at 0, reads as silence.

### D8. Statistics log
`sound_task` logs one line every 5 s: the floor, the gate, the average and peak level, the update count (per second), and how many seconds were stuck. The render loop's existing line already shows the average intensity, so the two can be compared.

### D9. `Breathing` is removed
- **Choice:** with silence now meaning calm, nothing uses `Breathing`. The struct and its README section are deleted.
- **Kept:** the `JARVIS_INTENSITY` build override, now documented as "ignores the sensor".

### D10. Code layout
- `src/sound.rs`: a `SoundProcessor`, which is pure computation: it takes burst statistics and a time step and returns the level, and holds the floor, envelope and stuck-detection state. It also contains the shared atomics.
- `src/bin/main.rs`: ADC setup, spawning `sound_task`, and reading `SOUND_LEVEL` in `render_loop`.
- `sound_task` uses the existing `Timer`, so no new dependencies.

## Risks / Trade-offs

- [The sensor's output barely moves at 3V3 or with the knob in its current position] → D1 measures it first. Turn the knob until speech gives a clear range. If 3V3 is too weak even at maximum sensitivity, document it and revisit the supply as a separate decision (5V would need a divider to protect io36).
- [The blocking I2C flush starves the sampler] → The update rate is logged (spec requirement). Fallbacks are in D2.
- [ESP32 ADC noise and non-linearity] → Only relative changes above an adaptive floor are used. Absolute accuracy doesn't matter.
- [Self-noise: the LCD flush or CPU activity couples into the analog line] → It shows up in the D1 silence measurement as a raised floor, and the floor absorbs it. If it causes periodic false triggers, sample only between flushes or add a small RC filter on S.
- [Constants tuned in one room don't work in another] → The adaptive floor covers background changes. `FULL_SCALE` and the knob cover sensitivity, and both are documented in the README.

## Migration Plan

This is firmware only. Reflashing the previous build (`lcd-hologram-firmware`, git `579e688`) restores the breathing behavior.

## Open Questions

- Exact values for `FULL_SCALE`, the gate margin and the knob position: set during bring-up. They don't change the structure.
