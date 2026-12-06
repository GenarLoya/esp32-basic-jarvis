# hologram-animation Specification

## Purpose

Renders the animated Jarvis "hologram" on the 8x8 LED matrix in one of three selectable styles (core, waves, equalizer), driven by an intensity level that comes from the sound sensor, the manual level and impulses.

## Requirements

### Requirement: Hologram starts automatically
After the matrix is initialized, the firmware SHALL start showing the animation without any user input or host connection.

#### Scenario: Power-on
- **WHEN** the board is powered with the LED matrix connected and no PC attached
- **THEN** the animation appears on the matrix within 2 seconds of power-on

### Requirement: Sustained frame rate
The animation SHALL run at an average of at least 30 frames per second, measured over each 1-second window, and the firmware SHALL log the measured frame rate over the serial console at least every 5 seconds.

#### Scenario: Frame rate log
- **WHEN** the animation has been running for 30 seconds
- **THEN** every logged frame rate is 30 fps or higher

### Requirement: Animation intensity level
The animation SHALL take an intensity level from 0.0 (calm) to 1.0 (maximum), and higher intensity SHALL make the current style visibly more energetic (as each style defines) and brighter. The intensity SHALL be the base for the current mode (Auto: sound level; Manual: manual level from the host) plus any decaying impulses, clamped to 1.0.

#### Scenario: Calm versus energetic
- **WHEN** any style is drawn at intensity 0.0 and then at intensity 1.0
- **THEN** at 1.0 the style is visibly more energetic and the matrix is brighter than at 0.0

#### Scenario: Intensity follows the sound level
- **WHEN** the firmware runs in Auto mode (the default, and whenever no host is connected) without a test override and with no impulses active
- **THEN** the intensity used for each frame is the current sound level from the sound sensor

#### Scenario: Default intensity without audio
- **WHEN** the firmware is in Auto mode and there is no sound to react to (a quiet room, or a sensor reported as stuck) and no impulses are active
- **THEN** the intensity stays at 0.05 or below, with no built-in "breathing" variation, so the current style shows its calmest form while still moving

#### Scenario: Manual level from the host
- **WHEN** the host has selected Manual mode with a manual level
- **THEN** the intensity is that manual level (plus any active impulses) and the sound level is ignored

#### Scenario: Impulses on top of the base
- **WHEN** the host sends an impulse
- **THEN** the intensity rises above the current base by the impulse strength (clamped to 1.0) and decays back to the base

#### Scenario: Test override
- **WHEN** the firmware is built with a fixed test intensity
- **THEN** the animation uses that fixed intensity and ignores the sound level, the mode and impulses

### Requirement: Long-running stability
The animation SHALL run continuously for at least 1 hour without freezing, resetting, or leaving visual artifacts.

#### Scenario: One-hour soak
- **WHEN** the board runs the animation for 1 hour
- **THEN** the animation is still moving, the serial log shows no resets or panics, and frame-rate logs remain at or above 30 fps

### Requirement: Visible reaction to sound
The animation SHALL visibly change within 100 ms of a sudden sound near the sensor, in every style, and SHALL keep the frame rate at 30 fps or more while reacting to sound.

#### Scenario: Clap reaction
- **WHEN** someone claps near the sensor
- **THEN** within 100 ms the matrix gets brighter and the current style becomes more energetic (bigger core and sparks, more and faster waves, or a tall new equalizer bar)

#### Scenario: Frame rate while talking
- **WHEN** someone talks near the sensor for 30 seconds
- **THEN** every frame-rate log line during that time shows 30 fps or more

### Requirement: Selectable animation styles
The animation SHALL have three styles, **core**, **waves** and **equalizer**, and SHALL draw the currently selected one. **Waves** SHALL be used at power-on and whenever no style has been chosen by a host. Changing style SHALL take effect on the next frame without a restart.

#### Scenario: Default style
- **WHEN** the board powers on with no host connected
- **THEN** the matrix shows the waves style

#### Scenario: Switching style
- **WHEN** the host selects another style
- **THEN** within 200 ms the matrix shows that style, with no reboot and the frame rate still at 30 fps or more

### Requirement: Core style
In the core style the matrix SHALL show a centred core whose size grows with intensity (at least 2x2 LEDs at 0.0 and at least 6x6 at 1.0), a dot that keeps orbiting around it, and short-lived sparks whose number grows with intensity.

#### Scenario: Calm core
- **WHEN** the core style is drawn at intensity 0.0 for 2 seconds
- **THEN** a small centred core is lit and an orbiting dot visibly moves around it

#### Scenario: Energetic core
- **WHEN** the core style is drawn at intensity 1.0
- **THEN** the core spans at least 6x6 LEDs and sparks appear around it

### Requirement: Waves style
In the waves style, above the idle level (intensity 0.06), rings SHALL be born at the centre and expand until they leave the matrix, with more and faster rings at higher intensity. At or below the idle level no new rings SHALL start, and the style SHALL breathe inside the centre 4x4 only: a disc growing from the centre 2x2 to the full 4x4 and back about every 3 seconds, with the brightness rising and falling with it.

#### Scenario: Idle breathing
- **WHEN** the waves style runs at intensity 0.0 for 5 seconds (after any ring in flight has left)
- **THEN** only LEDs of the centre 4x4 are lit, the lit area grows and shrinks between 2x2 and 4x4, and the brightness varies with it

#### Scenario: Low activity
- **WHEN** the waves style runs at intensity 0.1
- **THEN** rings appear and each one reaches the edge within 5 seconds

#### Scenario: Energetic waves
- **WHEN** the waves style runs at intensity 1.0
- **THEN** at least two rings are visible at the same time and each one reaches the edge faster than at 0.1

### Requirement: Equalizer style
In the equalizer style the matrix SHALL show 8 vertical bars growing symmetrically from the middle rows; the right-most column is the current intensity and older values scroll left at 8 to 20 columns per second. Bar height SHALL follow a curve that keeps medium values short and fills a column only near the maximum, and silence SHALL leave a single centre line, so the matrix is never a solid block except on strong peaks.

#### Scenario: Scrolling history
- **WHEN** a short loud sound happens near the sensor in the equalizer style
- **THEN** a tall bar appears at the right edge and moves to the left over the next second

#### Scenario: Silence
- **WHEN** the room is quiet in Auto mode with no impulses
- **THEN** each column shows at most 1 LED, on the centre line

#### Scenario: Medium level
- **WHEN** the intensity stays at 0.5
- **THEN** every bar is at most 2 LEDs tall

### Requirement: Brightness follows intensity
In every style the matrix's global brightness SHALL rise with the intensity, from a dim but visible level at 0.0 to the maximum at 1.0 (the idle waves breath may add a few steps on top), and SHALL never be fully off while the animation runs.

#### Scenario: Calm versus loud brightness
- **WHEN** the intensity goes from 0.0 to 1.0
- **THEN** the matrix becomes visibly brighter, and at 0.0 the lit LEDs are still visible in a normally lit room
