# Spec Delta

## ADDED Requirements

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
