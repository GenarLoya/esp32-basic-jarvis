# web-console Specification

## Purpose

A web console on the PC to watch what Jarvis hears and to steer it by hand: a live graph of the sound level, an Auto/Manual "breath level" control, impulses, and the state of the link to the board.

## Requirements

### Requirement: Local web server
The agent SHALL serve the console page and its WebSocket on `127.0.0.1:8080` by default, with command-line options to choose the listen address and the board's address.

#### Scenario: Open the console
- **WHEN** the agent is started with no options and the user opens `http://localhost:8080`
- **THEN** the console page loads and its WebSocket connects

#### Scenario: Other port and explicit board address
- **WHEN** the agent is started with a different listen address and an explicit board address
- **THEN** it serves on that address and connects to that board without waiting for a beacon

### Requirement: Board link over Wi-Fi with reconnection
The agent SHALL find the board through its discovery beacon (or use the address given on the command line or set from the console), connect to it over the network, retry every 2 seconds while it can't, and reconnect on its own after the board resets, is reflashed or loses Wi-Fi. While connected it SHALL send a heartbeat to the board at least once per second.

#### Scenario: Board powered after the agent
- **GIVEN** the agent is running and the board is off
- **WHEN** the board is powered and joins Wi-Fi
- **THEN** within 5 seconds of the board getting its address, the console shows it as connected and the graph starts moving

#### Scenario: Board resets
- **WHEN** the board is reset or reflashed while the agent runs
- **THEN** the agent reconnects on its own once the board is back, without being restarted

### Requirement: Connection status
The console SHALL show whether the agent has a connection to the board and whether telemetry is arriving, updating within 2 seconds of a change.

#### Scenario: Board stops sending
- **WHEN** the board is powered off while the console is open
- **THEN** within 2 seconds the console shows the board as disconnected

### Requirement: Live sound-level history graph
The console SHALL show a graph of the last 10 seconds of sound level received from the board, scrolling continuously, with the hologram intensity drawn as a second line. It SHALL show the current values as numbers too.

#### Scenario: Talking near the sensor
- **WHEN** someone talks near the sensor while the console is open
- **THEN** within half a second the sound-level line rises on the right edge of the graph and older values scroll to the left

#### Scenario: Manual mode on the graph
- **WHEN** the console is in Manual mode with the slider at 0.6 and the room is quiet
- **THEN** the sound line stays near 0 while the intensity line stays at 0.6

### Requirement: Auto/Manual breath level control
The console SHALL offer an Auto/Manual switch and a level slider from 0.0 to 1.0. In Manual, moving the slider SHALL change the hologram intensity on the board while the microphone is ignored. In Auto, the board SHALL follow the sound level and the slider SHALL have no effect.

#### Scenario: Manual control
- **WHEN** the user switches to Manual and moves the slider from 0.2 to 0.9
- **THEN** the hologram grows accordingly within 200 ms and ignores sound

#### Scenario: Return to Auto
- **WHEN** the user switches back to Auto
- **THEN** the hologram follows the sound level again

### Requirement: Impulse and burst controls
The console SHALL offer an Impulse button with a strength setting and a Burst button that sends several impulses in quick succession. Both SHALL work in either mode.

#### Scenario: Impulse
- **WHEN** the user presses Impulse with strength 0.8
- **THEN** the intensity line on the graph jumps up and decays back within about 1.5 seconds, and the hologram reacts the same way

#### Scenario: Burst
- **WHEN** the user presses Burst
- **THEN** the hologram reacts with several visible pulses within about 2 seconds

### Requirement: Shared state across browser tabs
All open console tabs SHALL show the same mode, slider value and graph, and a change made in one tab SHALL appear in the others.

#### Scenario: Two tabs
- **GIVEN** two tabs have the console open
- **WHEN** the mode is switched to Manual in one of them
- **THEN** the other tab shows Manual within 1 second

### Requirement: Board info panel
The console SHALL show the board's status JSON (from its HTTP endpoint, fetched by the agent) in a "Board" panel, with at least its IP, MAC, Wi-Fi signal, uptime and free heap, refreshed at least every 5 seconds while the board is reachable, and SHALL show that the info is unavailable when it is not.

#### Scenario: Board reachable
- **WHEN** the agent is connected to the board
- **THEN** within 5 seconds the Board panel shows the board's IP and the other fields from its status JSON

#### Scenario: Board unreachable
- **WHEN** the board is powered off
- **THEN** the Board panel shows the info as unavailable instead of stale values

### Requirement: Board address configuration
The console SHALL let the user set the board's address (IP, optionally with `:port`) or choose automatic discovery. On a change the agent SHALL drop its current board connection and connect to the new target without being restarted, and every open tab SHALL show the current target. An invalid address SHALL be rejected with a message and SHALL NOT change the target.

#### Scenario: Setting an address
- **WHEN** the user enters the board's IP and applies it
- **THEN** the agent connects to that address and the status shows the link up within 5 seconds

#### Scenario: Back to automatic
- **WHEN** the user chooses automatic discovery
- **THEN** the agent finds the board by its beacon again

#### Scenario: Invalid address
- **WHEN** the user enters text that is not an IP or `ip:port`
- **THEN** the console shows an error and the current target stays the same

### Requirement: Animation style selector
The console SHALL offer a selector with the three animation styles (core, waves, equalizer) showing the current one. Choosing a style SHALL change it on the board within 200 ms, SHALL be reflected in every open tab within 1 second, and the agent SHALL send the current style again whenever it (re)connects to the board, so a board reset doesn't lose the choice while the agent runs. The agent SHALL start with waves.

#### Scenario: Choosing a style
- **WHEN** the user picks "equalizer" in the console
- **THEN** the matrix shows the equalizer within 200 ms and every open tab shows equalizer as selected

#### Scenario: Board resets
- **GIVEN** the user selected the core style
- **WHEN** the board resets and the agent reconnects
- **THEN** the board shows the core style again without the user touching the console

### Requirement: Patterns panel
The console SHALL show a Patterns panel listing every pattern with its name, its rhythm drawn as dots spaced by its gaps, whether it is enabled, the time it last fired and how many times it fired since the agent started. When a pattern fires, its indicator SHALL light up within 0.5 seconds of the phrase closing and stay lit for about 2 seconds, in every open tab.

#### Scenario: Indicator lights up
- **GIVEN** an enabled pattern "doble"
- **WHEN** its rhythm is played near the sensor
- **THEN** "doble" lights up in the panel, its counter increases by one and its last-fired time updates, in every open tab

### Requirement: Recording patterns from the console
The console SHALL add patterns only through a recording mode: a Record button starts it, the console shows that it is listening, and once the rhythm has been played the new pattern appears in the list, ready to rename. Each pattern SHALL also offer Re-record, rename, enable/disable, and delete after confirmation; there SHALL be no manual editing of gaps or tolerance. Changes SHALL show in every open tab within 1 second, and agent errors next to the panel.

#### Scenario: Record a pattern
- **WHEN** the user presses Record and claps a rhythm
- **THEN** a new pattern with that rhythm appears in every tab's list, enabled, and the user can rename it to "triple"

#### Scenario: Re-record, disable and delete
- **WHEN** the user re-records "triple" with a new rhythm, then disables it, and later deletes it
- **THEN** it fires only on the new rhythm, stops firing while disabled, and after deletion disappears from every tab and from the saved file

### Requirement: Hits on the live graph
The console SHALL mark each detected hit on the live sound graph at the time it happened, and SHALL show the last closed phrase (hit count and gaps in milliseconds), so the user can see what the agent heard.

#### Scenario: Seeing the hits
- **WHEN** someone claps three times
- **THEN** three marks appear on the graph at the claps, and after the phrase closes the panel shows "3 golpes" with its two gaps

### Requirement: Pattern connection panel
Each pattern row SHALL have a connection panel to pick a tool (or none) and one of its actions, and to fill in that tool's parameters. For the Roku TV this is the IP, with a Search button listing the TVs found, and for open app the app, with a button listing the TV's apps by name. The panel SHALL have Save and Test buttons, and SHALL show the status of the connected device and the result of the last action. Changes SHALL show in every open tab within 1 second, and errors next to the panel.

#### Scenario: Connect and fire
- **WHEN** the user opens the connection panel of "doble", picks Roku TV · toggle, presses Search, picks the TV found and saves, then claps "doble"
- **THEN** every tab shows "doble" connected to Roku TV · toggle with the TV's status, its indicator lights up, the TV changes power state, and the row shows the action succeeded

#### Scenario: Test shows an error
- **WHEN** the user presses Test and the TV does not answer
- **THEN** the row shows the action failed with the error message

#### Scenario: Disconnect
- **WHEN** the user picks "no tool" and saves
- **THEN** the pattern shows no connection in every tab and only lights its indicator when it fires

### Requirement: Usable on phones
The console SHALL be usable on screens from 320 px wide without horizontal scrolling: every panel, pattern row and connection panel SHALL fit the screen width, with pattern rows wrapping onto several lines on narrow screens. On narrow screens, buttons and selects SHALL be at least 40 px high, and keyboard-shortcut hints SHALL be hidden on touch-only devices.

#### Scenario: Phone in portrait
- **WHEN** the console is opened on a phone 390 px wide with two patterns, one of them connected to a tool
- **THEN** the page does not scroll sideways, and each pattern shows its lamp, name, enable switch, rhythm, counter, connection button, Re-record and Delete inside its card

#### Scenario: Connection panel on a phone
- **WHEN** the user opens a pattern's connection panel on a phone 390 px wide
- **THEN** the tool, action, parameters, Search, Save and Test fit the screen width and can be tapped

#### Scenario: Desktop unchanged
- **WHEN** the console is opened on a screen 1200 px wide
- **THEN** each pattern stays on a single line as before
