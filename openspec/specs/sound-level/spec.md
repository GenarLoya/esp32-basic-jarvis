# sound-level Specification

## Purpose

Turns the kit's analog sound sensor into a calibrated, smoothed sound level from 0.0 (silence) to 1.0 (very loud) that other parts of the firmware, starting with the hologram, can react to.

## Requirements

### Requirement: Continuous sound sampling
The firmware SHALL read the sound sensor's analog output on io36 continuously while it runs and SHALL update the sound level at least 50 times per second.

#### Scenario: Level keeps updating
- **WHEN** the firmware has been running for 10 seconds with the sensor connected
- **THEN** the serial statistics show that the sound level was updated at least 50 times per second over that period

### Requirement: Noise floor calibration at boot
During the first second after boot, the firmware SHALL measure the background noise and use it as the noise floor, so that the room's normal background reads as silence. It SHALL log the measured floor.

#### Scenario: Quiet room at boot
- **GIVEN** the room is quiet while the board boots
- **WHEN** calibration finishes
- **THEN** the serial log shows the measured noise floor
- **AND** the sound level stays at 0.05 or below while the room stays quiet

### Requirement: Noise floor tracking
After boot, the firmware SHALL slowly adapt the noise floor to steady changes in background noise. The floor SHALL adapt to a constant new background within 30 seconds, but SHALL NOT rise noticeably during a few seconds of speech.

#### Scenario: Constant background hum
- **GIVEN** a steady background sound (for example a fan) starts after boot
- **WHEN** it has been running for 30 seconds
- **THEN** the sound level has returned to 0.1 or below

#### Scenario: Talking does not raise the floor
- **WHEN** someone talks continuously near the board for 5 seconds
- **THEN** the logged noise floor rises by no more than 10% of its value before the talking

### Requirement: Sound level range
The sound level SHALL be a value from 0.0 to 1.0, where silence (at the noise floor) is 0.0 and sound louder than the full-scale point is clamped to 1.0. Normal speech at about 30 cm from the sensor SHALL produce a level of at least 0.3.

#### Scenario: Speaking near the sensor
- **WHEN** someone speaks at normal volume about 30 cm from the sensor
- **THEN** the logged peak sound level is 0.3 or higher

#### Scenario: Very loud sound
- **WHEN** someone claps loudly next to the sensor
- **THEN** the sound level reaches 1.0 and does not exceed it

### Requirement: Fast attack, slower release
The sound level SHALL rise quickly when a sound starts, reaching at least 90% of its target within 50 ms. It SHALL then stay up briefly and fall back gradually when the sound stops, so each reaction lasts visibly longer than the sound itself, returning to 0.05 or below within 3 seconds of silence.

#### Scenario: Clap then silence
- **WHEN** a single clap is followed by silence
- **THEN** the level jumps up within 50 ms of the clap
- **AND** it is still above half of its peak 0.5 seconds after the clap
- **AND** it decays back to 0.05 or below within 3 seconds, without dropping straight to zero in a single update

### Requirement: Sound statistics in the log
At least every 5 seconds, the firmware SHALL log the current noise floor, the average and peak sound level over that period, and the number of level updates.

#### Scenario: Periodic log line
- **WHEN** the firmware has been running for 15 seconds
- **THEN** at least two log lines show the noise floor, the average level, the peak level and the update count

### Requirement: Stuck sensor detection
If the raw sensor reading stays pinned at the top of the ADC range, or stays flat at a non-zero value, for 5 seconds, the firmware SHALL log a warning that the sensor looks shorted or saturated and SHALL report a sound level of 0.0 until the reading recovers. A constant 0 is normal silence for this sensor and SHALL NOT trigger the warning.

#### Scenario: Reading pinned high
- **WHEN** the sensor's S pin is held at 3V3 while the firmware runs
- **THEN** within 5 seconds the log shows a warning about the sound sensor
- **AND** the sound level stays at 0.0

#### Scenario: Silence is not a fault
- **WHEN** the room is silent and the reading stays at 0 for more than 5 seconds
- **THEN** no stuck-sensor warning is logged

#### Scenario: Reading recovers
- **GIVEN** the stuck-sensor warning has been logged
- **WHEN** the reading changes normally again
- **THEN** the warning stops and the sound level reacts to sound again
