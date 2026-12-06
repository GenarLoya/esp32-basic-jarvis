# Proposal

## Why

The hologram now reacts to the sound sensor (`mic-reactive-hologram`), but nothing shows what the sensor is hearing or lets you steer Jarvis by hand, which makes it hard to tune and demo. A web console on the PC is the quickest way to watch the sound level live and take manual control, and it's the first piece of the PC-side Jarvis agent.

It replaces the earlier `ble-impulse-console` idea. The link between the PC and the board is **Wi-Fi**, so Jarvis doesn't depend on a USB cable to the PC. The board joins the home network using the same `wifi.env` credentials as `esp32-practices/0011-dot-display-web/firmware-wifi`. The console follows the shape of `0012-lcd-display-web`: a browser talking to a Rust agent on the PC over a WebSocket.

## What Changes

- **Firmware joins Wi-Fi.**
  - The SSID and password are read at build time from `wifi.env`, as in 0011.
  - The board gets an address by DHCP, logs its IP, and reconnects if the network drops.
  - The hologram keeps working with no Wi-Fi.
- **Firmware host link over the network.**
  - A TCP server on the board (port 7777) accepts the agent.
  - The board receives framed commands: mode, manual level, impulse and heartbeat. The framing is sync, type, payload and XOR checksum, as in 0012.
  - It sends telemetry lines with the sound level, the intensity and the mode about 30 times per second.
  - It broadcasts a **UDP discovery beacon**, so the agent finds it without knowing its IP.
  - **Safety:** if the agent disconnects or goes silent, the board returns to Auto on its own.
- **New `agent/` crate** (Rust, runs on the PC):
  - a local web server (`axum`, `localhost:8080` by default) that serves the console page and a WebSocket;
  - a network link to the board that finds it through the beacon or an explicit `--board` address and reconnects automatically.
- **Console page:**
  - a **live, scrolling graph of the last ~10 s of sound level**, with the hologram's actual intensity on top;
  - an **Auto / Manual switch** with a **level slider**, which is Jarvis' manual "breath level". In Manual the slider sets the intensity and the microphone is ignored;
  - **Impulse** (with strength) and **Burst** buttons, each giving a decaying boost on top of either mode;
  - **connection status** (agent, link to the board, telemetry arriving).
- **Board status over HTTP:**
  - the board serves `GET /info` on port 80 with a JSON of its important data: IP, MAC, gateway, Wi-Fi network and signal (RSSI), uptime, free heap, fps, sound updates per second, mode, intensity and whether a host is connected;
  - any browser or script on the LAN can read it; it is read-only.
- **Board address from the console:**
  - a "Board" panel shows that JSON, refreshed every few seconds;
  - the user can type the board's IP (optionally `:port`) and connect to it, or go back to automatic discovery by beacon, without restarting the agent.
- **Intensity mixing in the firmware:**
  - the base is the sound level (Auto) or the manual level (Manual);
  - impulses add a decaying boost;
  - the result is clamped to 0..1;
  - `JARVIS_INTENSITY` still overrides everything.
- **New shared `protocol/` crate** (no_std): the frame format, message types, telemetry line, beacon and limits, used by both sides.
- **USB stays for flashing and logs only.** No commands or telemetry go over serial. `flash.sh` loads `wifi.env` so the credentials get into the build.
- **Removed:** the `ble-impulse-console` change, which was superseded.
- **Out of scope:**
  - Bluetooth;
  - a serial fallback for the link;
  - opening the console from other machines (localhost by default);
  - security on the board's port (anyone on the LAN could send commands, which is acceptable at home);
  - speech or AI;
  - text on the LCD.

## Capabilities

### New Capabilities
- `host-link`: The board's side of the link with the PC over Wi-Fi: joining the network, the discovery beacon, the read-only HTTP status endpoint, the TCP connection, the commands it accepts, the telemetry it sends, falling back to Auto when the host goes away, and keeping the animation smooth.
- `web-console`: The PC agent's console: serving the page and WebSocket, finding and connecting to the board over Wi-Fi with reconnection, the board info panel and the board address setting, the live sound-level history graph, the Auto/Manual control with slider, impulses and burst, and the connection status.

### Modified Capabilities
- `hologram-animation`: The intensity comes from the current mode (Auto: sound level; Manual: manual level from the host) plus decaying impulses, instead of always the sound level.

## Impact

- **Firmware dependencies:** Wi-Fi and networking, matching 0011: `esp-radio` (wifi), `esp-alloc` (heap of ~96 KB from reclaimed RAM), `embassy-net` (DHCP, TCP, UDP), `smoltcp`, `static_cell`, and `esp-rtos` with its `esp-radio`/`esp-alloc` features. RAM use goes up substantially, and the frame rate has to be checked again with Wi-Fi active.
- **Firmware code:**
  - new Wi-Fi, network, beacon and link tasks;
  - `host.rs` (shared control state) and the intensity mixing in `render_loop`;
  - the UART link written earlier in this change is removed;
  - `scene.rs`, the display driver and `sound.rs` don't change.
- **New crates:** `agent/` (host, stable toolchain: `tokio`, `axum` with ws, `clap`, `serde`/`serde_json`) and `protocol/`.
- **Credentials:** `firmware/wifi.env` is gitignored and never committed. It can be a link to 0011's `wifi.env`.
- **Board HTTP port:** port 80 serves read-only status, with no commands and no secrets (never the Wi-Fi password).
- **Network:** the PC and the board must be on the same LAN. The PC's firewall must allow the UDP beacon (port 7778) for discovery; otherwise use `--board <ip>`.
