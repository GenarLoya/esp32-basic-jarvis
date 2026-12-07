# Proposal

## Why

Jarvis reacts to *how loud* it is, but not to *what* is happening. The user wants to teach it sound patterns, like "clap · clap" or "knock ·· knock knock", from the web console, and see each pattern light up when it happens. This is the first step toward Jarvis responding to cues.

Today's telemetry can't do this reliably. It carries the **smoothed** sound level, which holds for 0.25 s and fades over about 0.8 s, so two quick claps merge into one bump.

## What Changes

- **Raw peak in telemetry (board):**
  - each telemetry line also carries the **unsmoothed peak** of the sound measured since the previous line (from the 10 ms bursts);
  - the agent can then see each clap or knock as a separate hit;
  - the smoothed level, intensity and mode stay as they are.
- **Hit detection (agent):**
  - the agent turns the raw peaks into **hits** (onsets) using a threshold with hysteresis and a short refractory time;
  - each hit is a time and a strength.
- **Rhythm patterns (agent):**
  - a pattern is a name, an enabled flag, the gaps between its hits (2 to 8 hits) and a timing tolerance;
  - hits closer together than a pause are grouped into a **phrase**;
  - when a phrase ends, it is compared with every enabled pattern: same number of hits, and every gap within tolerance;
  - a match **fires** the pattern;
  - patterns are saved in a JSON file by the agent, survive restarts and are shared by every tab.
- **Console:**
  - a **Patterns** panel lists each pattern with an **indicator that lights up when it fires**, the time it last fired and a counter;
  - **recording mode is the only way to add a pattern:** press Record, play the rhythm in front of the sensor, and the captured phrase becomes the pattern (you then name it, or keep the suggested name);
  - to change a pattern's rhythm you **re-record** it the same way; there is no manual editing of gaps or tolerance;
  - patterns can be renamed, enabled or disabled, and deleted;
  - detected hits are marked on the live graph, and the last phrase is shown, so you can see what Jarvis heard.
- **Out of scope:**
  - actions on the matrix or the PC when a pattern fires (the user chose "panel indicator only");
  - speech or audio streaming;
  - detection on the board;
  - patterns based on loudness or duration rules.

## Capabilities

### New Capabilities
- `sound-patterns`: Turning the board's sound peaks into hits and phrases in the agent; storing rhythm patterns; matching phrases against them; and reporting which pattern fired.

### Modified Capabilities
- `host-link`: Telemetry also carries the raw (unsmoothed) sound peak since the previous line.
- `web-console`: Adds the Patterns panel (indicators, record, edit, enable, delete) and hit markers on the live graph.

## Impact

- **Firmware:**
  - `sound.rs` exposes the per-burst raw level;
  - the sound task keeps a running peak, and `render_loop` takes it into each telemetry sample;
  - the animation doesn't change.
- **Protocol:**
  - the telemetry line becomes `@T <sound> <intensity> <A|M> <raw>`;
  - `TELEMETRY_MAX` grows;
  - the parser still accepts the old 3-field line, with raw = sound;
  - new tests.
- **Agent:**
  - a new `patterns.rs` module (hit detector, phrase grouping, matcher, JSON store), unit-tested;
  - a new `--patterns <file>` option, defaulting to `agent/patterns.json`, which is added to `.gitignore`;
  - new WebSocket messages for hits, phrases, fired patterns, the pattern list and the record, re-record, rename, enable and delete commands.
- **Page:** the Patterns panel and markers on the graph.
- **Hardware:** none; it uses the sound sensor that's already there.
