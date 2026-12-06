# Tasks

## 1. Toolchain and project scaffold

- [x] 1.1 In a bash subshell with `~/.cargo/bin` on the PATH and `~/export-esp.sh` sourced, verify `espflash --version`, `esp-generate --version` and `cargo +esp --version` all succeed
- [ ] 1.2 Generate the `firmware/` crate with `esp-generate --chip esp32` (Embassy, `esp-backtrace`, `esp-println`/`log` enabled), add `.gitignore` for `target/`, and verify `cargo build --release` succeeds for `xtensa-esp32-none-elf` in that bash environment
- [ ] 1.3 Set `runner = "espflash flash"` (without `--monitor`) in `firmware/.cargo/config.toml` and verify `cargo run --release` flashes the board on `/dev/ttyUSB0` from the bash environment
- [ ] 1.4 Write the root `flash.sh` based on `esp32-practices/flash.sh` (design D8: loads the environment, checks `espflash`/`cargo`/the crate directory/that the port exists and is writable, `cargo run --release` with `ESPFLASH_PORT`, `--monitor`, `--port`/`ESP_PORT`, `--baud`, optional crate directory, `--help`), and verify from a fresh fish shell that `./flash.sh --monitor` flashes and shows a "boot ok" log line, that `./flash.sh --port /dev/nonexistent` fails with a clear `✗` message, and that `./flash.sh --help` prints the usage
- [ ] 1.5 Add `firmware/README.md` with the prerequisites, wiring (LCD: GND, VCC, SDA GPIO21, SCL GPIO22; GPIO36 reserved for the sound sensor) and the `./flash.sh` usage, and verify the documented commands run as written from a fresh fish shell

## 2. Hardware bring-up: I2C bus discovery

- [ ] 2.1 Check the LCD module's VCC and pull-up voltage (module markings and the Keyestudio wiring diagram for Project 17), decide on 3.3V or 5V supply, and record the decision and reason in `firmware/README.md`
- [ ] 2.2 Configure I2C0 on GPIO21/22 at 400 kHz and implement the startup scan of `0x08..=0x77`, logging each responding address, and verify on the board that the log lists the LCD's address
- [ ] 2.3 Implement display-address selection (prefer `0x3F`, else the only device found) and the no-display idle loop that logs the bus pins every 5 s, and verify both paths on the board: LCD connected (address selected and logged) and LCD unplugged (error logged, no reset loop)

## 3. ST7567A display driver

- [ ] 3.1 Read the Keyestudio `lcd128_32_io` library source and the ST7567A datasheet, write down the init command sequence, I2C control bytes and any column/page offset in the `display` module's doc comment, and verify the sequence matches the datasheet's power-on flow
- [ ] 3.2 Implement the 512-byte page-layout framebuffer with `embedded-graphics` `DrawTarget` (`BinaryColor`, 128x32, pixels outside the screen ignored) and verify on the board that drawing a rectangle partly off-screen does not panic
- [ ] 3.3 Implement `init()` and `flush()` over `embedded-hal` I2C and verify on the board that after init the screen is blank with no leftover image after a reset
- [ ] 3.4 Draw the orientation and test pattern (pixels at (0,0) and (127,31), 1-px border, diagonal line), adjust the direction flags, `COLUMN_OFFSET` and `PAGE_OFFSET` until it matches exactly, then tune the contrast value, and verify by inspecting the panel that no pixels are missing, shifted or mirrored
- [ ] 3.5 Time 100 consecutive `flush()` calls and log the average, and verify the logged average is 20 ms or less (if not, apply the I2C mitigations from design.md before continuing)

## 4. Hologram scene

- [ ] 4.1 Implement the render loop task (33 ms `Ticker`, clear, draw, flush, fps and average-flush-time log every 5 s) with a placeholder scene, and verify the logged fps is 30 or higher
- [ ] 4.2 Implement the rotating wireframe sphere (precomputed latitude/longitude geometry, Y rotation plus X wobble, perspective projection, dotted far side), and verify on the panel that the sphere stays fully on screen and visibly rotates for 5 s
- [ ] 4.3 Add 1-2 tilted orbit rings moving independently of the sphere, and verify on the panel that at least one ring is visible and moves at a different speed or angle than the sphere
- [ ] 4.4 Add the particle pool (xorshift random generator, spawn near the sphere's edge, alternate-frame blink near end of life), and verify on the panel that particle positions differ between frames one second apart
- [ ] 4.5 Add the `intensity` parameter (radius and particle count scale with it) and the `Breathing` generator (about 0.2-0.5, about 4 s period), and verify by temporarily forcing 0.0 and then 1.0 that at 1.0 the sphere is larger with more particles and still fully on screen
- [ ] 4.6 Tune rotation speed, line density and contrast for the STN panel's ghosting so the sphere reads as a sphere at 32 px, and verify fps logs stay at or above 30 after tuning
- [ ] 4.7 Document the scene layout constants and the intensity input (and how a later audio task will feed it) in `firmware/README.md`, and verify the README matches the constants in the code

## 5. Integration checks

- [ ] 5.1 Cold-boot check: power the board from USB with no serial monitor attached, and verify the hologram appears within 2 seconds
- [ ] 5.2 One-hour soak: run the animation for 1 hour with the serial monitor attached, and verify there are no panics or resets in the log, every fps log line is 30 or higher, and the animation is still moving at the end
- [ ] 5.3 Run `openspec validate lcd-hologram-firmware --strict` and verify it passes

## Workflow follow-up

- Archive the change after the checks above pass and the result is reviewed.
