# Spec Delta

## MODIFIED Requirements

### Requirement: Animation intensity level
The scene SHALL take an intensity level from 0.0 (calm) to 1.0 (maximum). Higher intensity SHALL make the animation visibly more energetic, at least through a larger sphere radius and more particles, and the sphere SHALL stay fully on screen at 1.0.

#### Scenario: Calm versus energetic
- **WHEN** the scene is drawn at intensity 0.0 and then at intensity 1.0
- **THEN** at 1.0 the sphere is larger and there are more particles than at 0.0
- **AND** at 1.0 the sphere still fits fully inside the screen

#### Scenario: Intensity follows the sound level
- **WHEN** the firmware runs without a test override
- **THEN** the intensity used for each frame is the current sound level from the sound sensor

#### Scenario: Default intensity without audio
- **WHEN** there is no sound to react to (a quiet room, or a sensor reported as stuck)
- **THEN** the intensity stays at 0.05 or below, with no built-in "breathing" variation, so the hologram shows its smallest sphere and fewest particles while still rotating

#### Scenario: Test override
- **WHEN** the firmware is built with a fixed test intensity
- **THEN** the hologram uses that fixed intensity and ignores the sound level

## ADDED Requirements

### Requirement: Visible reaction to sound
The hologram SHALL visibly change within 100 ms of a sudden sound near the sensor, and SHALL keep the frame rate at 30 fps or more while reacting to sound.

#### Scenario: Clap reaction
- **WHEN** someone claps near the sensor
- **THEN** within 100 ms the sphere grows and more particles appear on the screen

#### Scenario: Frame rate while talking
- **WHEN** someone talks near the sensor for 30 seconds
- **THEN** every frame-rate log line during that time shows 30 fps or more
