# Spec Delta

## ADDED Requirements

### Requirement: Animation style selector
The console SHALL offer a selector with the three animation styles (core, waves, equalizer) showing the current one. Choosing a style SHALL change it on the board within 200 ms, SHALL be reflected in every open tab within 1 second, and the agent SHALL send the current style again whenever it (re)connects to the board, so a board reset doesn't lose the choice while the agent runs. The agent SHALL start with waves.

#### Scenario: Choosing a style
- **WHEN** the user picks "equalizer" in the console
- **THEN** the matrix shows the equalizer within 200 ms and every open tab shows equalizer as selected

#### Scenario: Board resets
- **GIVEN** the user selected the core style
- **WHEN** the board resets and the agent reconnects
- **THEN** the board shows the core style again without the user touching the console
