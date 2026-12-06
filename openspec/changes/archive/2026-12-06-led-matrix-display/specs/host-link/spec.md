# Spec Delta

## ADDED Requirements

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

## MODIFIED Requirements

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
