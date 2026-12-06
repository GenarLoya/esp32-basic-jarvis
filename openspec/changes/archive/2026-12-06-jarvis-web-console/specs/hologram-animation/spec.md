# Spec Delta

## MODIFIED Requirements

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
