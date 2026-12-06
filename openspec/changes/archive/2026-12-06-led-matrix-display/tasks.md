# Tasks

## 1. Wiring

- [x] 1.1 Update the circuitwb whiteboard before any hardware test: remove the LCD (DS1) and its wires, add the 8x8 LED matrix (VK16K33, create a component type if the catalog has none) with VCC → 5V, GND → GND, SDA → io21, SCL → io22, and verify with `check_circuit` and `get_netlist` that the matrix is on those pins; then ask the user to rewire

## 2. Scene crate `anim/`

- [x] 2.1 Create `anim/` (`no_std`, `libm` only) with `Frame` (8 row bytes, bit 0 = left column, `set` ignores out-of-range points), `Style` (Core, Waves, Equalizer, default Waves) and `brightness(intensity)` (1..15), and verify `cargo test` passes with tests for `set` bounds, the row/bit layout and brightness 1 at 0.0 / 15 at 1.0
- [x] 2.2 Implement the core style (disc 2x2 → 6x6, orbiting dot, sparks with intensity) and verify with tests: core spans 2x2 at 0.0 and ≥ 6x6 at 1.0, the orbit dot moves between frames at 0.0, sparks appear at 1.0 and none at 0.0
- [x] 2.3 Implement the waves style (rings from the centre, spawn interval and speed from intensity, up to 4 rings) and verify with tests: at 0.0 a ring reaches the edge within 5 s; at 1.0 at least two rings are visible together and a ring reaches the edge faster than at 0.0
- [x] 2.4 Implement the equalizer style (8-column history, 12 scrolls/s, peak per column, rounded heights, min 1 above 0.05) and verify with tests: a short 1.0 pulse makes a full bar at the right edge that moves left over the next second, and constant 0.0 gives no bar taller than 1
- [x] 2.5 Add a `--nocapture` test that prints a few ASCII frames of each style at 0.0 and 1.0, and review them with the user

## 3. Firmware: matrix driver and render loop

- [x] 3.1 Add `firmware/src/matrix.rs` (init `0x21`/`0x81`, blank, `present(frame, brightness)` with brightness written only on change, `FLIP_X`/`FLIP_Y`), set `EXPECTED_DISPLAY_ADDR = 0x70`, remove `display.rs`, the old `scene.rs` and `embedded-graphics`, and wire `anim::Scene` into `render_loop` (style from `host`, waves by default); verify `./flash.sh` builds and, with the matrix connected, the log shows `0x70` selected, `flush` ≤ 5 ms, ≥ 30 fps and ≥ 50 sound updates/s
- [x] 3.2 Verify orientation and failure with the user: a temporary test build lights (0,0) then (7,7) and they appear top-left and bottom-right (fix `FLIP_X`/`FLIP_Y` if not); booting with the matrix unplugged logs "no display found on SDA GPIO21 / SCL GPIO22" without reboot loops, and Wi-Fi + `/info` still work
- [x] 3.3 Verify with the user on the matrix: waves at power-on; a clap makes it brighter and more energetic within 100 ms; brightness visibly rises from calm to loud and the calm image is still visible

## 4. Style over the host link

- [x] 4.1 Add `TYPE_STYLE` (0x14, 0 core / 1 waves / 2 equalizer, other values rejected) to `protocol/`, and verify `cargo test` passes with style round-trip and bad-value tests
- [x] 4.2 Firmware: `host.rs` style atomic (default waves, kept on `link_closed`), `Command::Style` applied, `"style"` in `/info`; verify with a TCP client that "style equalizer" switches the matrix within 200 ms, a bad value logs one warning and keeps the style, disconnecting returns to Auto but keeps the style, and `curl /info` shows the style

## 5. Agent and console

- [x] 5.1 Agent: `Control.style` (default waves) sent with mode/level/heartbeat, `{"t":"style",...}` WebSocket message, `style` in the `state` message; verify with a WebSocket client that choosing a style changes the board's `/info` style, every tab receives it, and after a board reset the style comes back without touching the console
- [x] 5.2 Page: "Estilo" selector (Núcleo / Ondas / Ecualizador, keys 1/2/3 ignored in text fields) synced from `state`; verify with the user in the browser that each style shows on the matrix and two tabs stay in sync

## 6. Docs and checks

- [x] 6.1 Update `firmware/README.md` (matrix wiring and pull-up note, the three styles and their constants in `anim/`, removed LCD) and `agent/README.md` (style selector, WebSocket message, protocol `0x14`), and verify the documented commands run
- [x] 6.2 Busy check: with the agent sending an impulse every ~100 ms for 30 s in each style, every `scene:` log shows ≥ 30 fps and every `sound:` log ≥ 50 updates/s
- [x] 6.3 Run `openspec validate led-matrix-display --strict` and verify it passes

## Workflow follow-up

- Archive the change (spec sync retires `lcd-display`) after the checks pass and the user reviews the result.
