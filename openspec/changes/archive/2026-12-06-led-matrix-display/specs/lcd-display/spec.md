# Spec Delta

## REMOVED Requirements

### Requirement: I2C bus discovery at startup
**Reason**: The LCD is replaced by the 8x8 LED matrix.
**Migration**: See `led-matrix` "Matrix discovery at startup".

### Requirement: Clear failure when no display is found
**Reason**: The LCD is replaced by the 8x8 LED matrix.
**Migration**: See `led-matrix` "Clear failure when no matrix is found".

### Requirement: Panel initialization
**Reason**: The LCD is replaced by the 8x8 LED matrix.
**Migration**: See `led-matrix` "Matrix initialization and orientation".

### Requirement: Full-frame 1-bit presentation
**Reason**: The LCD is replaced by the 8x8 LED matrix.
**Migration**: See `led-matrix` "Full-frame presentation".

### Requirement: Frame transfer fast enough for animation
**Reason**: The LCD is replaced by the 8x8 LED matrix.
**Migration**: See `led-matrix` "Frame transfer time".
