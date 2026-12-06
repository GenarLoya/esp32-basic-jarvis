# Design

## Context

See proposal.md for motivation and specs/ for the required behavior.

- **Firmware today** (`firmware/`, esp-hal 1.2 + esp-rtos/Embassy):
  - `render_loop` runs at ~32 fps. Each frame does a blocking I2C flush of ~12.8 ms;
  - `sound_task` publishes the level through an atomic about 65 times per second;
  - logs go out through `esp-println` on UART0 (CP2102 → `/dev/ttyUSB0`) at 115200.
- **Already built in this change before the switch to Wi-Fi** (kept unless noted):
  - `protocol/`: frames, decoder and telemetry, 14 host tests;
  - `firmware/src/host.rs`: shared control state;
  - intensity mixing and the 3 s watchdog in `render_loop`;
  - `agent/`: axum, WebSocket, shared state, burst, and `web/index.html`;
  - **replaced:** the UART `link_task` and telemetry over `esp_println`, and the agent's serial thread.
- **Wi-Fi reference** (`esp32-practices/0011-dot-display-web/firmware-wifi`, the user's own, working on this same board model):
  - credentials via `option_env!("SSID"/"PASSWORD")`, loaded from `wifi.env` by its `flash.sh`;
  - a heap from `esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 98768)`;
  - `WifiController` + `Interface::station()`, `embassy_net::new` with DHCP, `wifi_task` (connect/reconnect loop) and `net_task` (runner);
  - dependency versions: esp-radio 1.0.0-beta.1, embassy-net 0.9.1, smoltcp 0.14.

## Goals / Non-Goals

**Goals:**
- Reuse 0011's Wi-Fi setup almost verbatim (same versions and features) to avoid fighting radio and allocator configuration.
- Keep the wire format in `protocol/` (frames, telemetry lines, beacon) with host tests.
- The board works without Wi-Fi. The hologram never depends on the network.

**Non-Goals:**
- Security on the board's TCP port, mDNS, or a web server on the board.
- A serial fallback for the link (the user chose Wi-Fi only).

## Decisions

### D1. Crate layout
```
esp32-basic-jarvis/
  firmware/   (esp toolchain)  --path-->  protocol/
    wifi.env  (gitignored; may be a link to 0011's)
  agent/      (stable, host)   --path-->  protocol/
    web/index.html   (read from disk on every request)
  protocol/   (#![no_std], no dependencies, host tests)
```

### D2. Wire format (`protocol/`)

**Host → board: binary frames**, the same as before: `0xAA, type, payload…, xor`.

| Type | Name | Payload |
|---|---|---|
| `0x10` | HEARTBEAT | none |
| `0x11` | MODE | 1 byte: 0 = Auto, 1 = Manual |
| `0x12` | MANUAL_LEVEL | 1 byte, value / 255 |
| `0x13` | IMPULSE | 1 byte, value / 255 |

**Board → host: telemetry lines** `@T <sound> <intensity> <A|M>\n`, in thousandths, sent over the TCP connection.

**Beacon (new):** a UDP broadcast to `255.255.255.255:7778` with the text `JARVIS <tcp-port>\n`, for example `JARVIS 7777`. `protocol` adds `LINK_PORT = 7777`, `BEACON_PORT = 7778`, `format_beacon` and `parse_beacon`.
- **Why a beacon:** the board's IP changes with DHCP. A beacon makes discovery zero-config without mDNS on the ESP32.
- **Fallback:** `--board <ip>` on the agent.

### D3. Firmware Wi-Fi and network stack (from 0011)
- **Dependencies and features:** copied from 0011's `Cargo.toml`: `esp-radio` (wifi, esp-alloc, unstable), `esp-alloc`, `embassy-net` (dhcpv4, tcp, udp, medium-ethernet), `smoltcp`, `static_cell`, `embassy-futures`, and `esp-rtos` with `esp-alloc` and `esp-radio`.
- **Heap:** `heap_allocator!(#[ram(reclaimed)] size: 98768)`, as in 0011.
- **Credentials:** `const SSID/PASSWORD: Option<&str> = option_env!(…)`. Without them, the firmware logs "Wi-Fi disabled" and skips the network tasks, while sound and the hologram keep running (spec).
- **Tasks:**
  - `wifi_task`: 0011's connect/reconnect loop;
  - `net_task`: the runner;
  - `beacon_task`: a UDP socket that broadcasts every second once the configuration is up;
  - `link_task` × 2 (see D4).
- **`StackResources<6>`:** DHCP, two TCP sockets, one UDP socket, plus spare.
- **Order in `main`:** the display and sound start **before** Wi-Fi, so the hologram shows up right away and doesn't wait for DHCP.

### D4. Host link over TCP (`link_task`, pool of 2)
- **Pool:** two `link_task` instances each listen on port 7777, so a new connection is accepted while an old one is still open.
- **Replacing the connection:** whichever task accepts bumps a global `GENERATION` atomic. The other task sees a different generation and closes its socket. Only one host is ever served (spec: "a new connection replaces the previous one").
- **Per connection:** `select` between:
  - **reading:** bytes go to `Decoder`, and each valid command goes to `host::apply`. Bad frames are counted and warned about at most once per second;
  - **telemetry:** received from a `Channel<Telemetry, 8>`, formatted with `format_telemetry` and written to the socket.
- The socket has a 3 s timeout (`set_timeout`), so a silent host gets closed.
- **When a connection ends:** `host::link_closed()` marks the link as lost, and the render watchdog switches to Auto and logs it on the next frame (spec: back to Auto when the host goes away).
- **Telemetry source:** `render_loop` calls `TELEMETRY.try_send(…)` each frame, dropping the sample if the channel is full or there's no host. It never blocks the render.
- **Removed:** the UART `link_task` and the `@T` lines on `esp_println`. USB carries only logs (spec).

### D5. Intensity mixing in `render_loop`
Unchanged from the first implementation:
```
base      = forced  |  Manual: manual_level  |  Auto: sound level
boost     = boost * exp(-dt / 0.3 s) + take(PENDING_IMPULSE), capped at 1.0
intensity = clamp(base + boost, 0, 1)
```
The watchdog switches to Auto when there's no valid frame for 3 s or the link is closed.

### D6. Agent: board link thread (replaces the serial thread)
A std thread with the same shape as 0012's serial thread:
1. **Find the board:** if `--board` was given, use it. Otherwise listen on UDP `0.0.0.0:7778` (with `SO_REUSEADDR`) for a `JARVIS <port>` beacon, waiting up to 2 s at a time and logging "waiting for the board's beacon…" once.
2. **Connect:** `TcpStream::connect_timeout(addr, 2 s)`, with nodelay. On failure, retry in 2 s.
3. **Reader thread:** `@T` lines become telemetry events. Anything else is ignored, because logs go over USB now.
4. **Writer loop:**
   - mode + level + heartbeat every 500 ms and on every change;
   - each impulse as soon as it arrives;
   - on a write error or EOF, reconnect, which includes searching for the beacon again, since the IP may have changed.
- **CLI:** `--board <ip[:port]>` (optional) and `--listen 127.0.0.1:8080`. `--serial` and `--baud` are removed.
- **Status:** `{"t":"status","link":bool,"board":bool}`. `link` means the TCP connection is open, and `board` means telemetry arrived in the last 1 s. The page shows "Agent / Link / Board".

### D7. Console page
As before:
- a 10 s canvas graph;
- the Auto/Manual switch with slider, throttled to ~20 messages per second;
- strength, Impulse and Burst, plus keyboard shortcuts;
- status indicators, with the second one now labeled "Wi-Fi link".

### D8. Flashing and credentials
- `flash.sh` sources `firmware/wifi.env` when it exists and exports `SSID`/`PASSWORD` so the build picks them up. Without the file it still builds, with Wi-Fi disabled.
- `firmware/.gitignore` lists `wifi.env`. For this project, `firmware/wifi.env` is a symlink to 0011's file, so the credentials aren't duplicated.
- The agent no longer holds the USB port, so flashing and the monitor work while the agent runs. The agent reconnects when the board comes back.

### D9. Board status over HTTP (`http_task`)
- One more embassy-net task, `http_task`, with its own `TcpSocket` on port 80 (the stack has 6 socket slots: DHCP, beacon, 2 link sockets and HTTP fit).
- One request at a time: read until the end of the headers (512 B max), take the method and path from the first line, reply and close (`Connection: close`). 3 s socket timeout, so a stuck client can't block it for long.
- `GET /` and `GET /info` → `200` JSON; anything else → `404` JSON. Headers: `Content-Type: application/json`, `Access-Control-Allow-Origin: *`, `Cache-Control: no-store`.
- The JSON is built with `alloc::format!` (the heap already exists for Wi-Fi). Values come from atomics: the render loop stores fps ×10 and intensity, the sound task stores updates/s, `wifi_task` reads the RSSI every 2 s while connected, the link task stores the host's IP. IP, prefix, gateway and MAC come from the stack, and free heap from `esp_alloc::HEAP`.
- Fields: `name`, `firmware`, `ip`, `prefix`, `gateway`, `mac`, `ssid`, `rssi` (null when unknown), `uptime_s`, `heap_free`, `heap_used`, `fps`, `sound_rate`, `mode`, `intensity`, `sound`, `host_connected`, `host` (IP or null), `link_port`, `http_port`. Never the password.

### D10. Board address from the console
- The board target is a `watch` channel of `Option<String>` (None = discovery by beacon), seeded from `--board`.
- The link thread reads the target at the top of each connection attempt and leaves the writer loop when the target changes, so the change takes effect within ~20 ms. The beacon socket is bound lazily the first time discovery is needed.
- Each connection gets a number; the reader thread only marks the link closed if its connection is still the current one, so a dropped old connection can't close the new one.
- The agent remembers the address of the current connection. A tokio task fetches `http://<that ip>/info` every 2 s (plain `GET` over `TcpStream`, 1.5 s timeout, no new dependencies) and broadcasts `{"t":"board","info":{…}|null}`.
- WebSocket: `{"t":"target","addr":"192.168.0.205"}` or `{"t":"target","addr":""}` (auto). The agent validates the address (IP or `ip:port`); on error it replies to that tab with `{"t":"error","msg":…}`. Every tab gets `{"t":"target","addr":…,"auto":bool}` on connect and on change.
- The target is kept in memory only; `--board` sets the starting value.

## Risks / Trade-offs

- [Wi-Fi uses CPU and RAM and could lower the fps or the sound updates] → 0011 ran Wi-Fi alongside a display on the same chip. Measure fps and updates/s with Wi-Fi on (spec, task). If they drop: smaller TCP buffers, sending two samples per TCP write instead of one, or an async I2C flush. The telemetry rate must stay at 20 or more per second.
- [The ESP32 has a single 2.4 GHz radio, and ADC2 is unusable with Wi-Fi] → The sound sensor is on ADC1 (io36), so it isn't affected.
- [The beacon is blocked by the PC firewall, or the router isolates clients] → `--board <ip>`. The board logs its IP on the USB serial.
- [Anyone on the LAN can send commands] → Accepted for home use (proposal, out of scope).
- [Credentials leak into git] → Gitignored, and the README warns about it. The symlink means the secret file never lives inside this repo.
- [Partial TCP writes or slow clients block the link task] → Only the link task waits on the socket. The render loop uses `try_send`, so it never waits.

- [Port 80 is open to the LAN] → Read-only status with no secrets; commands stay on the TCP link.

## Migration Plan

- Without credentials or without a PC, the board behaves like `mic-reactive-hologram`.
- Rolling back means reflashing commit `2e7528b`.

## Open Questions

- Page styling details: tuned while building.
