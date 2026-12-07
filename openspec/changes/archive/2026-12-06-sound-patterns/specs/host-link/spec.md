# Spec Delta

## MODIFIED Requirements

### Requirement: Telemetry
While a host is connected, the board SHALL send it a telemetry line about 30 times per second (at least 20) carrying the current sound level, the current hologram intensity, the current mode, and the raw sound peak: the highest unsmoothed sound level measured since the previous line, so short sounds close together stay separate.

#### Scenario: Telemetry rate
- **WHEN** a host reads the connection for 10 seconds
- **THEN** it receives at least 200 telemetry lines, each with a sound level, an intensity, a mode and a raw peak

#### Scenario: Two quick claps stay separate
- **WHEN** someone claps twice 250 ms apart near the sensor
- **THEN** the raw peak in the telemetry rises, falls below half of its peak, and rises again, while the smoothed sound level may stay high between the claps

#### Scenario: Raw peak in silence
- **WHEN** the room is quiet
- **THEN** the raw peak stays at or below 0.05
