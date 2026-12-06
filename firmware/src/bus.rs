//! I2C bus discovery for the display bus.

use embedded_hal::i2c::{Error as _, ErrorKind, I2c};
use log::{error, info, warn};

/// Address the Keyestudio LCD_128X32_DOT is expected to answer on.
pub const EXPECTED_DISPLAY_ADDR: u8 = 0x3F;

/// Bitmap of responding 7-bit addresses (bit `n` set = address `n` acknowledged).
#[derive(Default, Clone, Copy)]
pub struct ScanResult(u128);

impl ScanResult {
    pub fn contains(&self, addr: u8) -> bool {
        self.0 & (1u128 << addr) != 0
    }

    pub fn iter(&self) -> impl Iterator<Item = u8> + '_ {
        (0u8..128).filter(move |a| self.contains(*a))
    }

    pub fn count(&self) -> u32 {
        self.0.count_ones()
    }
}

/// Probes every non-reserved 7-bit address (`0x08..=0x77`) with an empty write and logs the ones that ACK.
pub fn scan<B: I2c>(bus: &mut B) -> ScanResult {
    let mut found = ScanResult::default();
    let mut unexpected_errors = 0u32;
    for addr in 0x08u8..=0x77 {
        match bus.write(addr, &[]) {
            Ok(()) => {
                found.0 |= 1u128 << addr;
                info!("i2c: device found at 0x{addr:02X}");
            }
            // NACK is the normal answer for an empty address.
            Err(e) if matches!(e.kind(), ErrorKind::NoAcknowledge(_)) => {}
            Err(e) => {
                // Anything else (bus stuck, timeout, arbitration...) points at wiring/pull-ups.
                if unexpected_errors == 0 {
                    warn!("i2c: probing 0x{addr:02X} failed with {:?} (not a NACK)", e.kind());
                }
                unexpected_errors += 1;
            }
        }
    }
    if unexpected_errors > 0 {
        warn!("i2c: {unexpected_errors} probe(s) failed with bus errors - check SDA/SCL wiring and pull-ups");
    }
    info!("i2c: scan done, {} device(s) found", found.count());
    found
}

/// Picks the display address: `0x3F` if present, else the only device found, else `None`.
pub fn select_display(found: &ScanResult) -> Option<u8> {
    if found.contains(EXPECTED_DISPLAY_ADDR) {
        return Some(EXPECTED_DISPLAY_ADDR);
    }
    if found.count() == 1 {
        return found.iter().next();
    }
    if found.count() > 1 {
        error!("i2c: several devices found and none at 0x{EXPECTED_DISPLAY_ADDR:02X}; cannot tell which one is the display");
    }
    None
}
