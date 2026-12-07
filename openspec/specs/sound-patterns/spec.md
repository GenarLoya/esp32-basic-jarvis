# sound-patterns Specification

## Purpose

Lets Jarvis recognize rhythms played near the sound sensor (claps, knocks): the agent turns the board's raw sound peaks into hits, groups them into phrases, and fires the user's saved rhythm patterns when a phrase matches.

## Requirements

### Requirement: Hit detection
The agent SHALL detect a hit when the raw sound peak rises above the hit threshold (0.35 by default) after having fallen below the re-arm level (half the threshold), and SHALL NOT detect another hit within 120 ms of the previous one. Each hit SHALL have the time it was detected and its strength (the raw peak that started it).

#### Scenario: Single clap
- **WHEN** someone claps once near the sensor
- **THEN** exactly one hit is detected

#### Scenario: Fast claps
- **WHEN** someone claps twice 250 ms apart
- **THEN** two hits are detected about 250 ms apart (within 60 ms)

#### Scenario: Talking quietly
- **WHEN** someone talks at normal volume a metre from the sensor and the raw peak stays below the threshold
- **THEN** no hits are detected

### Requirement: Phrases
The agent SHALL group consecutive hits into a phrase while each hit follows the previous one within the phrase gap, and SHALL close the phrase when no new hit arrives within that gap. The phrase gap SHALL be 1.0 second, or 1.5 times the longest gap of any enabled pattern if that is longer, capped at 3 seconds. A phrase is its list of gaps between hits.

#### Scenario: Phrase closes after silence
- **WHEN** someone claps three times about 300 ms apart and then stays quiet
- **THEN** about one phrase gap after the last clap, a phrase with 3 hits and 2 gaps of about 300 ms is closed

#### Scenario: Two separate phrases
- **WHEN** someone claps twice, waits 3 seconds, and claps twice again
- **THEN** two phrases of 2 hits each are closed

### Requirement: Rhythm patterns
The agent SHALL keep a list of rhythm patterns, each with a unique id, a name, an enabled flag, 2 to 8 hits given as the gaps between them (each from 80 ms to 3000 ms) and a tolerance of 25 %. Patterns SHALL only be created or have their rhythm changed by recording. The agent SHALL save the list to a JSON file on every change, load it at startup, and reject invalid recordings without changing the list.

#### Scenario: Survives a restart
- **WHEN** the user saves a pattern and the agent is restarted
- **THEN** the pattern is listed again with the same name, gaps, tolerance and enabled flag

#### Scenario: Invalid recording
- **WHEN** a recording captures a single hit
- **THEN** it is rejected with a message asking to play at least 2 hits, and the list stays the same

#### Scenario: Missing or broken file
- **WHEN** the agent starts and the patterns file is missing or not valid JSON
- **THEN** it starts with an empty list (keeping a broken file as a backup) and logs a warning

### Requirement: Pattern matching
When a phrase closes, the agent SHALL fire every enabled pattern that has the same number of hits and whose every gap is within its tolerance of the phrase's gap (the tolerance is a fraction of the pattern's gap, never less than 60 ms). Disabled patterns SHALL never fire. Each fire SHALL record the time, increase that pattern's counter, and be reported to every connected console.

#### Scenario: Match
- **GIVEN** an enabled pattern "doble" with one gap of 300 ms and 25 % tolerance
- **WHEN** someone claps twice about 340 ms apart and stops
- **THEN** "doble" fires once, about one phrase gap after the second clap

#### Scenario: Different count does not match
- **GIVEN** the pattern "doble" with 2 hits
- **WHEN** someone claps three times
- **THEN** "doble" does not fire

#### Scenario: Gap out of tolerance
- **GIVEN** the pattern "doble" with one gap of 300 ms and 25 % tolerance
- **WHEN** someone claps twice 600 ms apart
- **THEN** "doble" does not fire

#### Scenario: Disabled pattern
- **WHEN** a disabled pattern's rhythm is played
- **THEN** it does not fire

### Requirement: Recording a pattern
The agent SHALL offer a recording mode that captures the next phrase closed after recording starts and turns it directly into a pattern: a new one (enabled, named "Patrón N" until renamed), or, when re-recording, the same pattern with the new rhythm. While recording, phrases SHALL NOT fire patterns. A recording SHALL be cancelled if no phrase closes within 15 seconds, and a phrase with fewer than 2 hits SHALL be rejected.

#### Scenario: Record a new pattern
- **WHEN** the user starts recording and claps "clap · clap clap"
- **THEN** after the phrase closes, a new enabled pattern with 3 hits and the 2 recorded gaps is saved and listed

#### Scenario: Re-record a pattern
- **GIVEN** a pattern "doble"
- **WHEN** the user re-records "doble" and claps a new rhythm
- **THEN** "doble" keeps its name and enabled flag and now has the new rhythm

#### Scenario: Nothing played
- **WHEN** the user starts recording and stays quiet for 15 seconds
- **THEN** the recording is cancelled, the console is told so, and no pattern is added
