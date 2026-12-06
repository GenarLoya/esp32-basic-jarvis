//! Driver for the KS5010 8x8 LED matrix: VK16K33 (HT16K33-compatible) over I2C (design D2).
//!
//! RAM map, as found in `esp32-practices/0010-dot-display`: a write to register `0x00` with 16
//! bytes, where byte `2*row` is the row and bit 0 is the left column; the odd bytes (second
//! half of a 16x8 panel) stay 0. Brightness is global, 16 steps (`0xE0 | 0..15`).

use anim::Frame;
use embedded_hal::i2c::I2c;

/// Mirror the image left-right / top-bottom if the module is mounted that way.
pub const FLIP_X: bool = false;
pub const FLIP_Y: bool = false;

const CMD_OSCILLATOR_ON: u8 = 0x21;
const CMD_DISPLAY_ON: u8 = 0x81; // display on, no blinking
const CMD_BRIGHTNESS: u8 = 0xE0;
const RAM_START: u8 = 0x00;

pub struct Matrix<I> {
    i2c: I,
    addr: u8,
    /// Brightness last written (None = unknown, write it next time).
    brightness: Option<u8>,
}

impl<I: I2c> Matrix<I> {
    pub fn new(i2c: I, addr: u8) -> Self {
        Self { i2c, addr, brightness: None }
    }

    /// Oscillator on, RAM blank, dimmest brightness, display on (spec: blank after init).
    pub fn init(&mut self) -> Result<(), I::Error> {
        self.i2c.write(self.addr, &[CMD_OSCILLATOR_ON])?;
        self.write_ram(&Frame::default())?;
        self.set_brightness(0)?;
        self.i2c.write(self.addr, &[CMD_DISPLAY_ON])
    }

    /// Shows `frame` at `brightness` (0..=15); the brightness is only sent when it changes.
    pub fn present(&mut self, frame: &Frame, brightness: u8) -> Result<(), I::Error> {
        let b = brightness.min(15);
        if self.brightness != Some(b) {
            self.set_brightness(b)?;
        }
        self.write_ram(frame)
    }

    fn set_brightness(&mut self, b: u8) -> Result<(), I::Error> {
        self.brightness = None;
        self.i2c.write(self.addr, &[CMD_BRIGHTNESS | b])?;
        self.brightness = Some(b);
        Ok(())
    }

    fn write_ram(&mut self, frame: &Frame) -> Result<(), I::Error> {
        let mut buf = [0u8; 17];
        buf[0] = RAM_START;
        for y in 0..8 {
            let row = frame.rows()[if FLIP_Y { 7 - y } else { y }];
            buf[1 + 2 * y] = if FLIP_X { row.reverse_bits() } else { row };
        }
        self.i2c.write(self.addr, &buf)
    }
}
