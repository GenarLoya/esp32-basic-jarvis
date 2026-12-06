# Tasks

## 1. Shared protocol crate

- [x] 1.1 Create `protocol/` (`#![no_std]`, no dependencies) with the command types (HEARTBEAT, MODE, MANUAL_LEVEL, IMPULSE), `encode`, a byte-at-a-time `Decoder` with resync on `0xAA`, and `format_telemetry` / `parse_telemetry` for `@T <sound> <intensity> <A|M>` lines, and verify `cargo test` in `protocol/` passes with tests for round-trip encode/decode, wrong checksum, unknown type, truncated frame followed by a valid one, garbage before a frame, and telemetry format/parse including out-of-range values
- [x] 1.2 Add `LINK_PORT` (7777), `BEACON_PORT` (7778), `format_beacon` / `parse_beacon` (`JARVIS <port>`) to `protocol/`, and verify `cargo test` passes with beacon round-trip and rejection tests

## 2. Firmware: host state, mixing and Wi-Fi link

- [x] 2.1 Add `protocol` as a path dependency of `firmware/` and create `firmware/src/host.rs` with the shared host-control state (mode, manual level, pending impulse accumulator, last-frame time), and verify `./flash.sh` still builds and the board boots with the hologram reacting to sound as before
- [x] 2.2 Implement intensity mixing in `render_loop` (Auto/Manual base, impulse boost with 0.3 s decay, clamp, `JARVIS_INTENSITY` overrides everything) and the 3 s watchdog fallback to Auto with a log line, and verify with raw frames that Manual 0.7 gives intensity ~700, an impulse of 0.8 decays to ≤ 50 within 1.5 s, a corrupted frame is warned once, and 3 s of silence returns to Auto (verified over the earlier UART link)
- [x] 2.3 `flash.sh` loads `firmware/wifi.env` (SSID/PASSWORD) when present; add `wifi.env` to `firmware/.gitignore` and link `firmware/wifi.env` to 0011's file; and verify `git check-ignore firmware/wifi.env` matches and `./flash.sh` builds with and without the file
- [x] 2.4 Add the Wi-Fi/network dependencies from 0011 (esp-radio wifi, esp-alloc heap 98768 reclaimed, embassy-net dhcpv4/tcp/udp, smoltcp, static_cell, embassy-futures, esp-rtos esp-radio/esp-alloc features) and the `wifi_task` / `net_task` (display and sound start first), log the IP, and log "Wi-Fi disabled" without credentials, and verify on the board: the IP is logged within 15 s, and the hologram still reacts to sound with fps ≥ 30 and sound ≥ 50 updates/s
- [x] 2.5 Add `beacon_task` (UDP broadcast `JARVIS 7777` every second once the network is up), and verify from the PC with a small UDP listener that beacons arrive from the board's IP at least once per second
- [x] 2.6 Replace the UART link with `link_task` ×2 on TCP 7777 (generation counter so a new connection replaces the old one, 3 s socket timeout, `Decoder` → `host::apply`, telemetry from a `Channel` fed by `render_loop` with `try_send`, `host::link_closed()` on disconnect), remove the UART `link_task` and the `@T` lines on `esp_println`, and verify with a small TCP client: Manual 0.7 → telemetry ~700/`M`; impulse 0.8 → peak then ≤ 50 within 1.5 s; corrupted frame → one warning; closing the client in Manual → "host link lost" and Auto; a second client replaces the first; ≥ 200 telemetry lines in 10 s; the USB monitor shows logs but no `@T` lines

## 3. Agent: server and board link

- [x] 3.1 Create `agent/` (stable toolchain; `tokio`, `axum` with ws, `clap`, `serde`/`serde_json`, `protocol` path dependency) with the CLI, and verify `cargo build --release` succeeds and `--help` shows the options
- [x] 3.2 Implement the shared state (`watch` control, `broadcast` events, status pushed every 500 ms), the `/` route serving `agent/web/index.html` from disk and the `/ws` WebSocket with the JSON messages from design (including burst → 5 impulses 250 ms apart), and verify with a WebSocket client that `tel`, `status` and `state` arrive and that `mode`/`level`/`impulse`/`burst` change the board's telemetry accordingly (verified over the earlier serial bridge)
- [x] 3.3 Replace the serial thread with the board link thread (beacon discovery on UDP 7778 or `--board <ip[:port]>`, TCP connect with 2 s timeout and retry, reader thread for `@T` lines, writer sending MODE + MANUAL_LEVEL + HEARTBEAT every 500 ms and on change plus impulses immediately, reconnect on error re-discovering the board), drop `--serial`/`--baud`, rename status `port` → `link`, and verify with the board: the agent finds it by beacon, the WebSocket checks from 3.2 pass again over Wi-Fi, and `--board <ip>` connects without the beacon
- [ ] 3.4 Verify reconnection: reset the board (or reflash it) while the agent runs and the agent reconnects on its own within 5 s of the board getting its address; power the board off and the console shows it disconnected within 2 s

## 4. Console page

- [ ] 4.1 Update `agent/web/index.html` for the Wi-Fi link (status indicators Agent / Wi-Fi link / Board using `link`), and verify in the browser that talking near the sensor makes the sound line rise at the right edge within half a second while older values scroll left
- [ ] 4.2 Verify with the user on the panel: in Manual the hologram follows the slider within 200 ms and ignores sound; back in Auto it follows sound again; in Manual with a quiet room the graph shows sound near 0 and intensity at the slider value
- [ ] 4.3 Verify with the user: Impulse makes the intensity line and the hologram jump and decay within ~1.5 s in both modes; Burst gives several visible pulses within ~2 s
- [ ] 4.4 Verify shared state across tabs: with two tabs open, switching mode or moving the slider in one is reflected in the other within 1 second

## 5. Documentation

- [ ] 5.1 Write `agent/README.md` (architecture diagram, `cargo run --release` usage and options, discovery and `--board`, firewall note for UDP 7778, the console's controls, wire format summary) and update `firmware/README.md` (Wi-Fi credentials via `wifi.env`, host link over TCP, beacon, telemetry, modes and impulses in the intensity section), and verify every documented command runs as written

## 6. Integration checks

- [ ] 6.1 Busy-link check over Wi-Fi: send an impulse every ~100 ms for 30 s and verify every `scene:` log line (USB monitor) shows ≥ 30 fps and every `sound:` line ≥ 50 updates/s
- [ ] 6.2 Fallback end to end: put the console in Manual at 0.9, stop the agent, and verify the hologram returns to following sound within ~3 s
- [ ] 6.3 Run `openspec validate jarvis-web-console --strict` and verify it passes

## 7. Board status and address from the console

- [x] 7.1 Firmware: add `http_task` on port 80 serving the status JSON from design D9 (`GET /` and `/info`, 404 JSON otherwise, CORS header, never the password), with the atomics it needs (fps, intensity, sound rate, RSSI read in `wifi_task`, host IP), and verify with `curl http://<board-ip>/info` that the JSON is valid and its `ip` is the board's, `curl /nope` gives 404, and the USB log still shows fps ≥ 30 and sound ≥ 50 updates/s
- [x] 7.2 Agent: make the board target a `watch` channel (`--board` seeds it; auto = beacon), reconnect when it changes, number connections so an old reader can't close a new link, fetch the board's `/info` every 2 s and broadcast it, and handle the `target` WebSocket message with validation; verify with a WebSocket client that setting the board IP connects, setting `""` goes back to the beacon, an invalid address returns an error and keeps the target, and `board` messages carry the board's JSON
- [ ] 7.3 Page: add the Board panel (IP, MAC, gateway, network, RSSI, uptime, heap, fps, sound rate, host; "unavailable" when null) and the address field with Connect and Auto buttons and the current target shown in every tab; verify with the user in the browser

## Workflow follow-up

- Archive the change (with spec sync) after the checks pass and the result is reviewed.
