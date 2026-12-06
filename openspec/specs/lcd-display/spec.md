# lcd-display Specification

## Purpose

Brings up the kit's 128x32 monochrome LCD (ST7567A controller over I2C) on the ESP32 and lets the firmware present full 1-bit frames on it, so any scene can be shown on the physical screen.

## Requirements

### Requirement: I2C bus discovery at startup
On every boot, before initializing the panel, the firmware SHALL probe all 7-bit I2C addresses on the display bus (SDA GPIO21, SCL GPIO22) and log each address that acknowledges over the USB serial console.

#### Scenario: Display present at the expected address
- **WHEN** the board boots with the LCD wired and powered
- **THEN** the serial log lists every responding address, including `0x3F`
- **AND** the firmware reports that it selected `0x3F` as the display address

#### Scenario: Display present at a different address
- **GIVEN** exactly one device acknowledges and it is not at `0x3F`
- **WHEN** the board boots
- **THEN** the firmware logs that address and uses it as the display address

### Requirement: Clear failure when no display is found
If no I2C device acknowledges at startup, the firmware SHALL log a clear error naming the bus pins and keep running in a safe idle state, without crashing or rebooting in a loop.

#### Scenario: LCD disconnected
- **WHEN** the board boots with the LCD unplugged
- **THEN** the serial log shows an error that no display was found on SDA GPIO21 / SCL GPIO22
- **AND** the board does not reset repeatedly

### Requirement: Panel initialization
After selecting the display address, the firmware SHALL initialize the panel so that it is on, blank, shows a readable image at normal room viewing, and maps framebuffer coordinates to the screen with (0,0) at the top-left corner, x increasing to the right and y increasing downward.

#### Scenario: Blank screen after init
- **WHEN** initialization completes
- **THEN** the screen shows no pixels lit and no leftover image from a previous run

#### Scenario: Orientation check
- **WHEN** the firmware draws a single pixel at (0,0) and another at (127,31)
- **THEN** the first appears in the top-left corner and the second in the bottom-right corner of the screen as the module is normally mounted

### Requirement: Full-frame 1-bit presentation
The display SHALL be driven from a 128x32, 1-bit-per-pixel frame in memory, and presenting a frame SHALL update every pixel on the screen to match the frame.

#### Scenario: Frame matches screen
- **WHEN** a frame with a known test pattern (border plus diagonal line) is presented
- **THEN** the screen shows exactly that pattern, with no missing, shifted or extra pixels

#### Scenario: Drawing outside the screen
- **WHEN** a shape is drawn that extends past the 128x32 area
- **THEN** only the part inside the area appears on screen and the firmware does not crash

### Requirement: Frame transfer fast enough for animation
Presenting one full frame SHALL take no more than 20 ms, so that the display can sustain at least 30 frames per second.

#### Scenario: Measured transfer time
- **WHEN** the firmware presents 100 consecutive frames and logs the average transfer time
- **THEN** the logged average is 20 ms or less
