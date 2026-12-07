# host-link Specification

## Purpose

Lets a PC control and observe Jarvis over Wi-Fi: the board joins the local network, announces itself, accepts framed commands (mode, manual level, impulses, heartbeat) from one connected host and streams telemetry (sound level, intensity, mode) back to it.

## Requirements

### Requirement: Wi-Fi connection
When built with Wi-Fi credentials, the board SHALL join that network at boot, obtain an address by DHCP and log it, and SHALL reconnect on its own if the network drops. The hologram and sound reaction SHALL keep working while Wi-Fi is down or when built without credentials.

#### Scenario: Normal boot
- **WHEN** the board boots within range of the configured network
- **THEN** within 15 seconds the serial log shows its IP address

#### Scenario: No credentials
- **WHEN** the firmware is built without Wi-Fi credentials
- **THEN** the log says Wi-Fi is disabled and the hologram still reacts to sound

#### Scenario: Network drops
- **WHEN** the access point goes away and comes back
- **THEN** the board logs the disconnection, keeps animating, and reconnects without a reset

### Requirement: Discovery beacon
While it has an address, the board SHALL broadcast a UDP discovery beacon on the local network at least once per second, identifying it as Jarvis and giving the TCP port of the host link.

#### Scenario: Agent finds the board
- **WHEN** a program on the same LAN listens on the beacon port
- **THEN** within 2 seconds it receives a beacon from the board's IP that names the host-link port

### Requirement: Board status over HTTP
Once it has an address, the board SHALL serve a read-only JSON of its current status on TCP port 80 at `GET /info` and `GET /`: network data (IP, prefix, gateway, MAC, Wi-Fi name, RSSI), uptime, free heap, fps, sound rate, mode, animation style, intensity, sound level and host link state. It SHALL allow cross-origin reads, SHALL never include the Wi-Fi password and SHALL NOT affect the animation.

#### Scenario: Reading the status
- **WHEN** a client on the LAN requests `http://<board-ip>/info`
- **THEN** it gets `200` with `Content-Type: application/json` and an object whose `ip` field is the board's address

#### Scenario: Unknown path
- **WHEN** a client requests any other path
- **THEN** it gets `404` with a JSON error and the board keeps running normally

#### Scenario: No secrets
- **WHEN** the status JSON is read
- **THEN** it contains no Wi-Fi password

#### Scenario: Current style
- **WHEN** the style was set to waves and the status JSON is read
- **THEN** its `style` field is `"waves"`

### Requirement: Host connection
The board SHALL accept a TCP connection from a host on the host-link port. Only one host SHALL be served at a time; a new connection SHALL replace the previous one.

#### Scenario: Agent reconnects
- **GIVEN** an agent is connected
- **WHEN** a new connection arrives (for example the agent restarted)
- **THEN** the board drops the old connection and serves the new one

### Requirement: Command frames
The board SHALL accept commands on the host connection as frames of a sync byte, a message type, a payload of the length that type defines, and an XOR checksum of type and payload. It SHALL act only on complete frames whose checksum matches.

#### Scenario: Valid command
- **WHEN** the host sends a well-formed frame with a correct checksum
- **THEN** the board applies the command it carries

#### Scenario: Corrupted frame
- **WHEN** a frame arrives with a wrong checksum, an unknown type, or is cut short
- **THEN** the board ignores it, logs a warning at most once per second, keeps running, and accepts the next valid frame

### Requirement: Mode and manual level commands
The board SHALL accept a command that selects Auto or Manual mode and a command that sets the manual level from 0.0 to 1.0.

#### Scenario: Switch to Manual
- **WHEN** the host sends "mode Manual" and "manual level 0.7"
- **THEN** the hologram intensity becomes 0.7 and stays there regardless of sound

#### Scenario: Back to Auto
- **GIVEN** the board is in Manual mode
- **WHEN** the host sends "mode Auto"
- **THEN** the hologram intensity follows the sound level again

### Requirement: Impulse command
The board SHALL accept an impulse command with a strength from 0.0 to 1.0 that immediately adds that boost to the intensity, decaying back to nothing within 1.5 seconds. Impulses SHALL apply in both modes and add up, with the total intensity clamped to 1.0.

#### Scenario: Single impulse in silence
- **GIVEN** the board is in Auto mode in a quiet room
- **WHEN** the host sends an impulse of strength 0.8
- **THEN** the intensity jumps to about 0.8 within one frame and returns to 0.05 or below within 1.5 seconds

#### Scenario: Impulse on top of Manual
- **GIVEN** the board is in Manual mode at level 0.5
- **WHEN** the host sends an impulse of strength 0.8
- **THEN** the intensity reaches 1.0 (clamped) and decays back to 0.5

### Requirement: Fallback to Auto when the host goes away
If the host connection closes, or 3 seconds pass without a valid frame, the board SHALL return to Auto mode on its own and log that the host link was lost.

#### Scenario: Agent stopped in Manual mode
- **GIVEN** the board is in Manual mode at level 0.9
- **WHEN** the agent is stopped or the network to the PC is cut
- **THEN** within 3 seconds the board logs that the host link was lost and the hologram follows the sound level again

### Requirement: Telemetry
While a host is connected, the board SHALL send it a telemetry line about 30 times per second (at least 20) carrying the current sound level, the current hologram intensity, the current mode, and the raw sound peak: the highest unsmoothed sound level measured since the previous line, so short sounds close together stay separate.

#### Scenario: Telemetry rate
- **WHEN** a host reads the connection for 10 seconds
- **THEN** it receives at least 200 telemetry lines, each with a sound level, an intensity, a mode and a raw peak

#### Scenario: Two quick claps stay separate
- **WHEN** someone claps twice 250 ms apart near the sensor
- **THEN** the raw peak in the telemetry rises, falls below half of its peak, and rises again, while the smoothed sound level may stay high between the claps

#### Scenario: Raw peak in silence
- **WHEN** the room is quiet
- **THEN** the raw peak stays at or below 0.05

### Requirement: USB serial for logs only
The USB serial port SHALL keep carrying the normal logs, readable with the usual monitor, and SHALL NOT carry commands or telemetry.

#### Scenario: Monitor
- **WHEN** the board runs with `./flash.sh --monitor`
- **THEN** boot, Wi-Fi, sound and scene log lines appear as before, without telemetry lines

### Requirement: No impact on animation
Wi-Fi, the beacon, commands and telemetry SHALL NOT drop the hologram below 30 frames per second or the sound level updates below 50 per second.

#### Scenario: Busy link
- **WHEN** the agent sends an impulse every 100 ms for 30 seconds while telemetry runs over Wi-Fi
- **THEN** every frame-rate log line shows 30 fps or more and every sound log line shows 50 or more updates per second

### Requirement: Animation style command
The board SHALL accept a command that selects the animation style (core, waves or equalizer) and apply it to the next frame. A style value it doesn't know SHALL be ignored with a warning (at most once per second). The selected style SHALL stay in effect when the host disconnects, until the board restarts.

#### Scenario: Selecting a style
- **WHEN** the host sends "style equalizer"
- **THEN** the matrix switches to the equalizer style within 200 ms

#### Scenario: Unknown style
- **WHEN** the host sends a style command with a value that is not a known style
- **THEN** the board keeps the current style, logs a warning and keeps running

#### Scenario: Host leaves
- **GIVEN** the host selected the core style
- **WHEN** the host disconnects
- **THEN** the board returns to Auto mode but keeps showing the core style
