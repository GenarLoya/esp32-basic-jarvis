# led-matrix Specification

## Purpose

Drives the kit's 8x8 LED matrix (VK16K33 controller over I2C) from the ESP32, so the firmware can show full 8x8 on/off frames at a chosen global brightness.

## Requirements

### Requirement: Matrix discovery at startup
On every boot the firmware SHALL probe the I2C bus (SDA GPIO21, SCL GPIO22), log each address that acknowledges, and select the matrix at `0x70`, or the only device found if `0x70` is absent.

#### Scenario: Matrix at the expected address
- **WHEN** the board boots with the matrix wired and powered
- **THEN** the log lists `0x70` among the responding addresses and reports it as the display address

#### Scenario: Matrix at another address
- **GIVEN** exactly one device acknowledges and it is not at `0x70`
- **WHEN** the board boots
- **THEN** the firmware logs that address and uses it

### Requirement: Clear failure when no matrix is found
If no device acknowledges, the firmware SHALL log a clear error naming the bus pins and keep running in a safe idle state, without rebooting in a loop; the Wi-Fi link and sound processing SHALL NOT depend on the matrix.

#### Scenario: Matrix unplugged
- **WHEN** the board boots with the matrix unplugged
- **THEN** the log shows that no display was found on SDA GPIO21 / SCL GPIO22 and the board does not reset repeatedly

### Requirement: Matrix initialization and orientation
After selecting the address the firmware SHALL turn the matrix on blank, and map frame coordinates so (0,0) is the top-left LED, x grows to the right and y grows downward, as the module is normally mounted.

#### Scenario: Blank after init
- **WHEN** initialization completes
- **THEN** no LED is lit and nothing from a previous run remains

#### Scenario: Orientation check
- **WHEN** the firmware lights only (0,0) and then only (7,7)
- **THEN** the first is the top-left LED and the second the bottom-right LED

### Requirement: Full-frame presentation
The matrix SHALL be driven from an 8x8 on/off frame in memory, and presenting a frame SHALL make every LED match it.

#### Scenario: Test pattern
- **WHEN** a frame with a border and one diagonal is presented
- **THEN** exactly those LEDs are lit, with no missing, shifted or extra LEDs

#### Scenario: Drawing outside the matrix
- **WHEN** a shape extends past the 8x8 area
- **THEN** only the part inside is shown and the firmware does not crash

### Requirement: Global brightness
The firmware SHALL be able to set the matrix's global brightness in 16 steps (0 = dimmest, 15 = brightest) without turning LEDs off or flickering.

#### Scenario: Brightness sweep
- **WHEN** the brightness is stepped from 0 to 15 with all LEDs lit
- **THEN** the matrix gets visibly brighter and no LED turns off at any step

### Requirement: Frame transfer time
Presenting a frame together with its brightness SHALL take no more than 5 ms, so the matrix never limits the frame rate.

#### Scenario: Measured transfer time
- **WHEN** the firmware logs the average transfer time over 5 seconds of animation
- **THEN** the logged average is 5 ms or less
