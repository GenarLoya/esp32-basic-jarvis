# hologram-animation Specification

## Purpose

Renders the animated Jarvis "hologram" on the 128x32 display (a rotating wireframe sphere with orbit rings and particles) and exposes an intensity level that later audio input can drive.

## Requirements

### Requirement: Hologram starts automatically
After the display is initialized, the firmware SHALL start showing the hologram animation without any user input or host connection.

#### Scenario: Power-on
- **WHEN** the board is powered with the LCD connected and no PC attached
- **THEN** the hologram animation appears on the screen within 2 seconds of power-on

### Requirement: Rotating wireframe sphere
The scene SHALL show a wireframe sphere, made of latitude and longitude lines and drawn with 3D perspective, that rotates continuously and fits fully inside the 32-pixel screen height.

#### Scenario: Sphere visible and rotating
- **WHEN** the animation runs for 5 seconds
- **THEN** a sphere outline with visible latitude/longitude lines stays fully on screen
- **AND** its lines visibly move as the sphere rotates

### Requirement: Orbit rings
The scene SHALL show at least one elliptical ring around the sphere, tilted relative to the screen and moving independently of the sphere's rotation.

#### Scenario: Ring motion
- **WHEN** the animation runs
- **THEN** at least one tilted ring around the sphere is visible and moves at a different speed or angle than the sphere

### Requirement: Particles
The scene SHALL show small particle pixels around the sphere that appear, move, and fade out over time, so the effect is never static.

#### Scenario: Particles change over time
- **WHEN** two frames one second apart are compared
- **THEN** the particle positions differ between them

### Requirement: Sustained frame rate
The animation SHALL run at an average of at least 30 frames per second, measured over each 1-second window, and the firmware SHALL log the measured frame rate over the serial console at least every 5 seconds.

#### Scenario: Frame rate log
- **WHEN** the animation has been running for 30 seconds
- **THEN** every logged frame rate is 30 fps or higher

### Requirement: Animation intensity level
The scene SHALL take an intensity level from 0.0 (calm) to 1.0 (maximum). Higher intensity SHALL make the animation visibly more energetic, at least through a larger sphere radius and more particles, and the sphere SHALL stay fully on screen at 1.0. The intensity SHALL be the base for the current mode (Auto: sound level; Manual: manual level from the host) plus any decaying impulses, clamped to 1.0.

#### Scenario: Calm versus energetic
- **WHEN** the scene is drawn at intensity 0.0 and then at intensity 1.0
- **THEN** at 1.0 the sphere is larger and there are more particles than at 0.0
- **AND** at 1.0 the sphere still fits fully inside the screen

#### Scenario: Intensity follows the sound level
- **WHEN** the firmware runs in Auto mode (the default, and whenever no host is connected) without a test override and with no impulses active
- **THEN** the intensity used for each frame is the current sound level from the sound sensor

#### Scenario: Default intensity without audio
- **WHEN** the firmware is in Auto mode and there is no sound to react to (a quiet room, or a sensor reported as stuck) and no impulses are active
- **THEN** the intensity stays at 0.05 or below, with no built-in "breathing" variation, so the hologram shows its smallest sphere and fewest particles while still rotating

#### Scenario: Manual level from the host
- **WHEN** the host has selected Manual mode with a manual level
- **THEN** the intensity is that manual level (plus any active impulses) and the sound level is ignored

#### Scenario: Impulses on top of the base
- **WHEN** the host sends an impulse
- **THEN** the intensity rises above the current base by the impulse strength (clamped to 1.0) and decays back to the base

#### Scenario: Test override
- **WHEN** the firmware is built with a fixed test intensity
- **THEN** the hologram uses that fixed intensity and ignores the sound level, the mode and impulses

### Requirement: Long-running stability
The animation SHALL run continuously for at least 1 hour without freezing, resetting, or leaving visual artifacts.

#### Scenario: One-hour soak
- **WHEN** the board runs the animation for 1 hour
- **THEN** the animation is still moving, the serial log shows no resets or panics, and frame-rate logs remain at or above 30 fps

### Requirement: Visible reaction to sound
The hologram SHALL visibly change within 100 ms of a sudden sound near the sensor, and SHALL keep the frame rate at 30 fps or more while reacting to sound.

#### Scenario: Clap reaction
- **WHEN** someone claps near the sensor
- **THEN** within 100 ms the sphere grows and more particles appear on the screen

#### Scenario: Frame rate while talking
- **WHEN** someone talks near the sensor for 30 seconds
- **THEN** every frame-rate log line during that time shows 30 fps or more
