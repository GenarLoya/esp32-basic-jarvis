# Tasks

## 1. Raw peak in telemetry

- [x] 1.1 `protocol/`: add `raw` to `Telemetry`, format `@T <sound> <intensity> <A|M> <raw>`, `TELEMETRY_MAX` = 20, parser accepts the old 3-field line (raw = sound); verify `cargo test` passes with round-trip, max-length and old-format tests
- [x] 1.2 Firmware: `SoundProcessor::raw()` (per-burst level before the envelope, 0 while calibrating or stuck), `RAW_PEAK` fetch_max in the sound task, swapped into each telemetry sample in `render_loop`; verify with a TCP client that lines carry 4 fields, raw ≤ 50 in a quiet room, and two claps ~250 ms apart give two raw rises separated by a dip below half, while the log still shows ≥ 30 fps and ≥ 50 sound updates/s

## 2. Pattern engine in the agent

- [x] 2.1 `agent/src/patterns.rs`: hit detector (threshold 0.35, re-arm at half, 120 ms refractory) and phrase grouping (gap rule from design D3, closing on a tick); verify unit tests with synthetic peak sequences: one clap → 1 hit, two peaks 250 ms apart → 2 hits, peaks below threshold → none, 3 hits then silence → one phrase with 2 gaps, two groups 3 s apart → two phrases
- [x] 2.2 Pattern store, recorder and matcher (recording creates or re-records a pattern from the next phrase, 1-hit phrase rejected, 15 s timeout, no fires while recording; fixed 25 % tolerance with 60 ms minimum; disabled never fires; all matching patterns fire; counters; JSON load/save with atomic write and `.bad` backup); verify unit tests for record new, re-record keeps name/enabled, 1-hit rejected, timeout, match, wrong count, out of tolerance, disabled, save→load round trip, broken file → empty list + backup
- [x] 2.3 Wire the engine into the agent (`--patterns` option, default `agent/patterns.json` gitignored, telemetry fed from `link.rs`, 100 ms tick, recording with 15 s timeout, WebSocket messages from design D5); verify with a WebSocket client and the board: claps produce `hit` and `phrase` messages, `rec_start` + claps saves a pattern and broadcasts `patterns` to two tabs, playing it produces `fire`, rename/enable/delete work, invalid input returns `error`, restart keeps the pattern

## 3. Console

- [x] 3.1 Page: hit marks on the graph and the last phrase display; verify with the user that each clap shows a mark and the phrase shows the right count and gaps
- [x] 3.2 Page: Patterns panel (lamps, rhythm dots, enable switch, counter, last fired, Record with listening state/countdown/cancel, per-row Re-record, inline rename, delete with confirmation, errors; no gap editor); verify with the user: record "doble" and "triple", each lights only for its own rhythm, re-recording changes the rhythm, disabling stops it, deleting removes it, two tabs stay in sync

## 4. Tuning, docs and checks

- [x] 4.1 Tune the hit threshold / re-arm / refractory on the hardware with the user (claps and knocks at ~0.5 m and ~1.5 m, plus normal speech nearby), record the chosen values in `patterns.rs` and the README
- [x] 4.2 Update `agent/README.md` (patterns panel, how detection works, `--patterns`, WebSocket messages, telemetry raw field) and `firmware/README.md` (telemetry line); verify the documented commands run
- [x] 4.3 Run `openspec validate sound-patterns --strict` and verify it passes

## Workflow follow-up

- Archive the change after the checks pass and the user reviews the result.
