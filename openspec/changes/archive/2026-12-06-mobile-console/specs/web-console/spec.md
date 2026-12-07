# Spec Delta

## ADDED Requirements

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
