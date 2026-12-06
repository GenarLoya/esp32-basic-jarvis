//! Driver for the Keyestudio LCD_128X32_DOT module (ST7567A controller, I2C).
//!
//! # Protocol (from Keyestudio's `lcd128_32_io` library, proven on this module by
//! `esp32-practices/0012-lcd-display-web`)
//!
//! Every I2C write starts with a control byte:
//! - `0x00`: the following bytes are commands,
//! - `0x40`: the following bytes are display data.
//!
//! Init sequence, in order:
//!
//! | bytes            | meaning                                             |
//! |------------------|-----------------------------------------------------|
//! | `E2`             | software reset, then wait ~10 ms                    |
//! | `A3`             | LCD bias select                                     |
//! | `A0`             | SEG (column) direction: normal                      |
//! | `C8`             | COM (row) direction: reversed (top-to-bottom)       |
//! | `22`             | internal regulator ratio                            |
//! | `81 nn`          | electronic volume (contrast), `nn` = 0..63          |
//! | `2C` `2E` `2F`   | power control, booster -> regulator -> follower     |
//! | (wait ~5 ms)     |                                                     |
//! | `FF 72 FE`       | extension command set: display setting mode on      |
//! | `D6 90 9D`       | duty 1/33 and frame rate for this 32-row panel      |
//! | `40`             | display start line 0                                |
//! | `A6`             | normal (not inverted)                               |
//! | `A4`             | show RAM contents (not all-on)                      |
//! | `AF`             | display on                                          |
//!
//! Display RAM: 4 pages x 128 columns; each byte is a column of 8 vertical pixels
//! of one page, bit 0 = top pixel. Writing a page = `B0|page`, `10|col_hi`,
//! `00|col_lo` commands, then the data bytes (the column auto-increments).
//! On this module the visible area starts at column 0, page 0.

use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

pub const WIDTH: usize = 128;
pub const HEIGHT: usize = 32;
pub const PAGES: usize = HEIGHT / 8;
pub const FRAME_BYTES: usize = WIDTH * PAGES;

/// Default contrast (electronic volume), the value Keyestudio's library uses.
pub const DEFAULT_CONTRAST: u8 = 0x30;

const CTRL_CMD: u8 = 0x00;
const CTRL_DATA: u8 = 0x40;

/// Orientation/offset knobs, adjusted with the test pattern (spec: orientation check).
const SEG_DIRECTION: u8 = 0xA0; // 0xA0 normal, 0xA1 mirrored horizontally
const COM_DIRECTION: u8 = 0xC8; // 0xC8 top-to-bottom, 0xC0 mirrored vertically
const COLUMN_OFFSET: u8 = 0;
const PAGE_OFFSET: u8 = 0;

/// 1-bit 128x32 framebuffer in the controller's native page layout.
pub struct Framebuffer {
    buf: [u8; FRAME_BYTES],
}

impl Default for Framebuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl Framebuffer {
    pub const fn new() -> Self {
        Self { buf: [0; FRAME_BYTES] }
    }

    pub fn clear_all(&mut self) {
        self.buf.fill(0);
    }

    /// Sets one pixel; coordinates outside the screen are ignored.
    #[inline]
    pub fn set(&mut self, x: i32, y: i32, on: bool) {
        if x < 0 || y < 0 || x >= WIDTH as i32 || y >= HEIGHT as i32 {
            return;
        }
        let (x, y) = (x as usize, y as usize);
        let idx = (y / 8) * WIDTH + x;
        let bit = 1u8 << (y % 8);
        if on {
            self.buf[idx] |= bit;
        } else {
            self.buf[idx] &= !bit;
        }
    }

    /// Bresenham line, clipped per pixel. With `dotted`, only every other pixel is drawn
    /// (used for the far side of 3D shapes).
    pub fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, dotted: bool) {
        let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
        let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
        let (mut x, mut y, mut err) = (x0, y0, dx + dy);
        let mut n = 0u32;
        loop {
            if !dotted || n % 2 == 0 {
                self.set(x, y, true);
            }
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
            n += 1;
        }
    }

    pub fn page(&self, page: usize) -> &[u8] {
        &self.buf[page * WIDTH..(page + 1) * WIDTH]
    }
}

impl OriginDimensions for Framebuffer {
    fn size(&self) -> Size {
        Size::new(WIDTH as u32, HEIGHT as u32)
    }
}

impl DrawTarget for Framebuffer {
    type Color = BinaryColor;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(p, c) in pixels {
            self.set(p.x, p.y, c.is_on());
        }
        Ok(())
    }

    fn clear(&mut self, color: Self::Color) -> Result<(), Self::Error> {
        self.buf.fill(if color.is_on() { 0xFF } else { 0x00 });
        Ok(())
    }
}

/// The panel itself: knows how to initialize it and push a framebuffer to it.
pub struct St7567<I> {
    i2c: I,
    addr: u8,
    contrast: u8,
}

impl<I: I2c> St7567<I> {
    pub fn new(i2c: I, addr: u8) -> Self {
        Self { i2c, addr, contrast: DEFAULT_CONTRAST }
    }

    fn commands(&mut self, cmds: &[u8]) -> Result<(), I::Error> {
        let mut buf = [0u8; 16];
        buf[0] = CTRL_CMD;
        buf[1..=cmds.len()].copy_from_slice(cmds);
        self.i2c.write(self.addr, &buf[..=cmds.len()])
    }

    /// Runs the init sequence and blanks the screen (spec: blank screen after init).
    pub fn init(&mut self, delay: &mut impl DelayNs) -> Result<(), I::Error> {
        self.commands(&[0xE2])?;
        delay.delay_ms(10);
        self.commands(&[
            0xA3,
            SEG_DIRECTION,
            COM_DIRECTION,
            0x22,
            0x81,
            self.contrast,
            0x2C,
            0x2E,
            0x2F,
        ])?;
        delay.delay_ms(5);
        // Clear RAM before turning the display on, so no stale image flashes up.
        self.flush(&Framebuffer::new())?;
        self.commands(&[0xFF, 0x72, 0xFE, 0xD6, 0x90, 0x9D, 0x40, 0xA6, 0xA4, 0xAF])
    }

    /// Sends the whole framebuffer: 4 page writes of 128 bytes.
    pub fn flush(&mut self, fb: &Framebuffer) -> Result<(), I::Error> {
        let col = COLUMN_OFFSET;
        let mut data = [0u8; 1 + WIDTH];
        data[0] = CTRL_DATA;
        for page in 0..PAGES {
            self.commands(&[0xB0 | (page as u8 + PAGE_OFFSET), 0x10 | (col >> 4), col & 0x0F])?;
            data[1..].copy_from_slice(fb.page(page));
            self.i2c.write(self.addr, &data)?;
        }
        Ok(())
    }

    /// Contrast (electronic volume), clamped to 0..=63.
    pub fn set_contrast(&mut self, value: u8) -> Result<(), I::Error> {
        self.contrast = value.min(63);
        self.commands(&[0x81, self.contrast])
    }
}
