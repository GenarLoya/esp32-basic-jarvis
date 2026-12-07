# Design

## Context

- **Board sound path:** the board reads the sensor in 32-sample bursts every 10 ms, about 90 bursts per second while the matrix is in use. `SoundProcessor::update` computes a per-burst target, `sqrt((activity - gate) / FULL_SCALE)`, then applies an envelope (attack 0.7, hold 0.25 s, release τ 0.8 s). Only the enveloped level is published.
- **Telemetry:** `render_loop` sends one telemetry sample per frame (~32/s), `@T <sound> <intensity> <A|M>`, to the agent over TCP.
- **Agent:** it parses the samples in a std thread (`link.rs`) and broadcasts them to the tabs as `{"t":"tel",...}`. State lives in `Shared` and in `watch` channels, and the page reads from the WebSocket.

## Goals / Non-Goals

**Goals:**
- Hits that are 150 ms or more apart are seen as separate hits.
- The pattern logic is pure, so it can be unit-tested with synthetic peak sequences.
- No change to the animation, the frame rate or the sound rate.

**Non-Goals:**
- Sub-frame timing. A precision of 31 ms (one telemetry sample) is fine for rhythms.
- Telling claps from knocks by their sound. Only the timing counts.

## Decisions

### D1. Raw peak on the board
- **Firmware:**
  - `SoundProcessor` keeps the last per-burst target, the value before the envelope, and exposes it as `raw()`, which is 0 while calibrating or when the sensor looks stuck;
  - the sound task does `RAW_PEAK.fetch_max(milli)`;
  - `render_loop` does `RAW_PEAK.swap(0)` once per frame and puts the result in `Telemetry.raw`;
  - each telemetry line therefore carries the peak of the about 3 bursts since the previous line, so no short sound is lost between samples.
- **Wire format:** the line becomes `@T <sound> <intensity> <A|M> <raw>`.
  - `TELEMETRY_MAX` grows from 15 to 20.
  - `parse_telemetry` accepts a line without the fourth field and uses raw = sound, so an old board doesn't break a new agent.
- **Alternatives rejected:**
  - shortening the envelope release: it changes the animation the user tuned;
  - a separate "hit" event detected on the board: the user chose detection on the PC, and raw peaks keep the thresholds tunable in the agent.

### D2. Hit detector (agent, `patterns.rs`)
- **States:**
  - `Armed`: when raw rises to at least `threshold` (0.35), a hit starts and the state becomes `InHit(start, peak)`;
  - `InHit`: it tracks the peak until raw drops below `rearm` (threshold / 2), and only then can it arm again;
  - refractory time: nothing new starts within 120 ms of the previous hit's start.
- **Hit time:** the agent's receive time of the sample that crossed the threshold, using `Instant`.
- **Hit strength:** the peak, which is filled in when the hit ends but reported at the start.
- **Configuration:** threshold, re-arm level and refractory time are constants in `patterns.rs`, which this change doesn't make configurable from the page. They are tuned on the hardware.
- **Alternative rejected:** a derivative or spectral-flux onset detector. It is overkill for a single amplitude per frame.

### D3. Phrases and matching
- **Phrase:**
  - hits are appended while each gap is at most `phrase_gap`;
  - a timer closes the phrase once `now - last_hit > phrase_gap`, checked on every sample and on a 100 ms tick, so it also closes in silence;
  - `phrase_gap = clamp(max(1.0 s, 1.5 × longest gap among enabled patterns), ..= 3.0 s)`, recomputed when the patterns change.
- **Match:**
  - the same number of hits;
  - for every gap, `|phrase_gap_i - pattern_gap_i| <= max(tol × pattern_gap_i, 60 ms)`;
  - all matching enabled patterns fire, not only the best one, which keeps it simple and predictable.
- **Latency:** a fire arrives one phrase gap after the last hit, about 1 s by default. That is acceptable for an indicator and stated in the spec.
- **Alternative rejected:** firing as soon as the last hit matches. Then "doble" would also fire in the middle of a "triple".

### D4. Pattern store
- **Fields:** each pattern is `{id, name, enabled, gaps_ms: Vec<u32>, tolerance: f32}` with serde. `id` is a monotonic counter stored with the list.
- **File:**
  - `--patterns <path>`, defaulting to `agent/patterns.json`, which is gitignored;
  - it is written atomically, to a temp file that is then renamed, on every change;
  - when the file is broken, it is renamed to `patterns.json.bad` and the list starts empty.
- **Validation:**
  - 1 to 7 gaps (2 to 8 hits), each from 80 to 3000 ms; a longer gap can't happen because it would close the phrase;
  - tolerance is fixed at 0.25 (the user asked for recording-only patterns, with no manual editing);
  - name from 1 to 40 characters, trimmed.
- **Recording:**
  - `rec_start` creates a new pattern, and `rec_start` with an `id` re-records an existing one;
  - the next closed phrase is captured; with 2 or more hits it is saved at once (a new pattern is named "Patrón N" and enabled, while a re-recorded one keeps its name and enabled flag);
  - phrases don't fire patterns while recording;
  - after 15 s with no phrase, the recording is cancelled.
- **Counters and last-fired times:** kept in memory only.

### D5. Threading and messages
- **Threads:**
  - `link.rs` keeps parsing telemetry and sends each `Telemetry` to the patterns engine through an `mpsc` channel;
  - the engine runs in a tokio task that holds a `Mutex<Engine>` and has a 100 ms tick to close phrases;
  - it broadcasts its events on the existing `events` channel.
- **Agent → page:**
  - `{"t":"hit","s":0.8}` when a hit starts; the page stamps it with `performance.now()` for the graph;
  - `{"t":"phrase","gaps":[...]}`;
  - `{"t":"fire","id":..,"at":"HH:MM:SS","count":..}`;
  - `{"t":"patterns","list":[{id,name,enabled,gaps_ms,tolerance,count,last}]}`, sent on connect and on every change;
  - `{"t":"rec","state":"listening|saved|cancelled|rejected","id"?,"gaps"?}`.
- **Page → agent:**
  - `{"t":"rec_start"}` for a new pattern, `{"t":"rec_start","id"}` to re-record, `{"t":"rec_cancel"}`;
  - `{"t":"pat_rename","id","name"}`, `{"t":"pat_enable","id","enabled"}`, `{"t":"pat_delete","id"}`.
  - Errors reuse `{"t":"error","msg"}`.
- **Graph:** hit marks are vertical white ticks at the hit time, and they scroll with the samples.

### D6. Page
- **Patterns section:** one row per pattern with:
  - a lamp that glows for 2 s on a fire;
  - the name;
  - the rhythm as dots spaced proportionally to the gaps;
  - an enable switch;
  - the counter and last-fired time;
  - edit and delete buttons.
- **Record button:**
  - states: "Grabando… toca el ritmo" (with a cancel button and a 15 s countdown), then "Guardado: 3 golpes · 300 · 450 ms";
  - the new row is highlighted with its name field focused, so it can be renamed right away.
- **Per-row actions:** Re-record (the same listening state on that row), rename (inline), the enable switch, and delete with confirmation. There is no gap or tolerance editor.

## Risks / Trade-offs

- [The sensor's peaks vary a lot with distance, so one threshold may miss soft knocks or catch loud speech] → Tune the 0.35 threshold on the hardware (task). Speech rarely forms a matching rhythm, and patterns need 2 or more hits with exact timing.
- [A 31 ms sample period adds jitter to the gaps] → The 60 ms minimum tolerance covers it.
- [About 1 s latency before a fire] → The phrase must close first to tell 2 hits from 3. Accepted.
- [An old agent with a new board] → The old parser rejects the 4-field line. Both are always updated together in this repo, and a new agent accepts old lines.

## Migration Plan

- Flash the firmware and restart the agent together.
- Rolling back means reverting the change (`901fb01`). The patterns file can stay; it is simply ignored.
