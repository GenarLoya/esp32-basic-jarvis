# Proposal

## Why

The console is now served on the local network (`--listen 0.0.0.0:8090`) so it can be used from a phone, but on a 390 px wide screen the page is 809 px wide. The pattern rows don't fit, so the counter, the connection button, Re-record and Delete end up outside the card, and the page scrolls sideways.

## What Changes

- **No sideways scrolling:** the page fits any screen from 320 px wide up, with no horizontal scroll.
- **Pattern rows on narrow screens** (720 px or less) wrap onto several lines inside the card:
  - the lamp, the name and the enable switch;
  - the rhythm, full width;
  - the counter;
  - the connection button, full width;
  - Re-record / Delete, side by side.
- **Connection panel:** its fields stack one per line and take the full width, so the tool, action, IP and app selectors fit on a phone; Save / Test / Close stay side by side.
- **Touch:**
  - buttons and selects get a touch target of at least 40 px high on narrow screens;
  - keyboard-shortcut hints are hidden on touch-only devices (shortcuts still work with a keyboard).
- **Small screens:**
  - the graph keeps its aspect ratio with a smaller height;
  - the header pills wrap under the title;
  - the board address field and its buttons fit on one or two lines.
- **Out of scope:** an installable app (PWA), offline use, and access control.

## Capabilities

### New Capabilities

### Modified Capabilities
- `web-console`: Adds a requirement that the console is usable on phones: no horizontal scroll, readable pattern rows and connection panel, and touch-sized controls.

## Impact

- **Page:** `agent/web/index.html`, CSS media queries plus small markup tweaks (classes on the pattern row cells and the hint lines). No behavior or WebSocket change.
- **Agent, firmware, protocol:** none.
