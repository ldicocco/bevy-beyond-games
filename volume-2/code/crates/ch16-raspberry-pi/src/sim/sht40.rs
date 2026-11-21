//! A simulated SHT40 on a simulated I²C bus: it answers the `sht4x`
//! driver's commands as the chip would.
//!
//! A copy of Chapter 14's `ch14-esp32/src/sim/sht40.rs`, which also answers
//! the serial number command: that crate uses the workspace's full Bevy, and
//! depending on it would make this one as large.

use std::cell::Cell;
use std::rc::Rc;

use embedded_hal::i2c::{self, ErrorKind, NoAcknowledgeSource, Operation};

/// What the simulated sensor measures, set by the bench model.
#[derive(Clone, Default)]
pub struct Air {
    pub celsius: Rc<Cell<f64>>,
    pub percent: Rc<Cell<f64>>,
    /// A disconnected sensor does not acknowledge its address.
    pub connected: Rc<Cell<bool>>,
}

/// The chip at address 0x44: a command byte in, two 16-bit words with a
/// CRC-8 each out (Sensirion's datasheet, section 4).
pub struct SimSht40 {
    air: Air,
    measured: Option<[u8; 6]>,
}

impl SimSht40 {
    pub const ADDRESS: u8 = 0x44;
    const MEASURE_HIGH_PRECISION: u8 = 0xfd;
    const READ_SERIAL_NUMBER: u8 = 0x89;
    /// The simulated chip's serial number.
    pub const SERIAL_NUMBER: u32 = 0x0b4f_33c1;

    pub fn new(air: Air) -> Self {
        Self {
            air,
            measured: None,
        }
    }

    fn measure(&self) -> [u8; 6] {
        // The datasheet's conversion, backwards: ticks from a temperature.
        let celsius = self.air.celsius.get();
        let percent = self.air.percent.get();
        let t = ((celsius + 45.0) / 175.0 * 65535.0)
            .round()
            .clamp(0.0, 65535.0) as u16;
        let rh = ((percent + 6.0) / 125.0 * 65535.0)
            .round()
            .clamp(0.0, 65535.0) as u16;
        let [t0, t1] = t.to_be_bytes();
        let [h0, h1] = rh.to_be_bytes();
        [t0, t1, crc8(&[t0, t1]), h0, h1, crc8(&[h0, h1])]
    }
}

/// A 32-bit number as the chip sends it: two words, each with its CRC.
fn serial_words(serial: u32) -> [u8; 6] {
    let [a, b, c, d] = serial.to_be_bytes();
    [a, b, crc8(&[a, b]), c, d, crc8(&[c, d])]
}

/// Sensirion's CRC-8: polynomial 0x31, initial value 0xff.
fn crc8(data: &[u8]) -> u8 {
    let mut crc: u8 = 0xff;
    for byte in data {
        crc ^= byte;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ 0x31
            } else {
                crc << 1
            };
        }
    }
    crc
}

#[derive(Debug)]
pub struct Nack;

impl i2c::Error for Nack {
    fn kind(&self) -> ErrorKind {
        ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address)
    }
}

impl i2c::ErrorType for SimSht40 {
    type Error = Nack;
}

impl i2c::I2c for SimSht40 {
    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Nack> {
        if address != Self::ADDRESS || !self.air.connected.get() {
            return Err(Nack);
        }
        for operation in operations {
            match operation {
                Operation::Write([Self::MEASURE_HIGH_PRECISION]) => {
                    self.measured = Some(self.measure());
                }
                Operation::Write([Self::READ_SERIAL_NUMBER]) => {
                    self.measured = Some(serial_words(Self::SERIAL_NUMBER));
                }
                Operation::Write(_) => return Err(Nack), // not simulated
                Operation::Read(buf) => {
                    let words = self.measured.take().ok_or(Nack)?;
                    let n = buf.len().min(words.len());
                    buf[..n].copy_from_slice(&words[..n]);
                }
            }
        }
        Ok(())
    }
}

/// The driver waits for the measurement to complete; the simulated chip has
/// it at once, and a simulated node must not sleep in its scan.
pub struct NoWait;

impl embedded_hal::delay::DelayNs for NoWait {
    fn delay_ns(&mut self, _ns: u32) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use sht4x::{Precision, Sht4x};

    #[test]
    fn the_driver_reads_what_the_bench_set() {
        let air = Air::default();
        air.celsius.set(21.5);
        air.percent.set(40.0);
        air.connected.set(true);
        let mut sensor: Sht4x<_, NoWait> = Sht4x::new(SimSht40::new(air.clone()));
        let m = sensor.measure(Precision::High, &mut NoWait).unwrap();
        assert!((m.temperature_milli_celsius() - 21_500).abs() <= 2);
        assert!((m.humidity_milli_percent() - 40_000).abs() <= 2);
        air.connected.set(false);
        assert!(sensor.measure(Precision::High, &mut NoWait).is_err());
    }

    #[test]
    fn the_driver_reads_the_serial_number() {
        let air = Air::default();
        air.connected.set(true);
        let mut sensor: Sht4x<_, NoWait> = Sht4x::new(SimSht40::new(air));
        let serial = sensor.serial_number(&mut NoWait).unwrap();
        assert_eq!(serial, SimSht40::SERIAL_NUMBER);
    }

    #[test]
    fn crc_matches_the_datasheet_example() {
        // Sensirion's example: 0xBEEF has the CRC 0x92.
        assert_eq!(crc8(&[0xbe, 0xef]), 0x92);
    }
}
