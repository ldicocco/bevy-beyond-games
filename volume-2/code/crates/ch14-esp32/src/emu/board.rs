//! The bench as the emulated chip's board: the simulated SHT40 of `sim` on
//! its I²C bus. (The barrier and the relay are pins, which the emulated
//! bench drives and reads between two steps of the chip.)

use embedded_hal::i2c::{I2c, Operation};
use esp_periph::i2c::I2cDevice;
use esp_soc::BoardModel;

use crate::sim::{Air, SimSht40};

/// The board: one sensor, at the SHT40's address on I2C0.
pub struct BenchBoard {
    pub air: Air,
}

impl BoardModel for BenchBoard {
    fn name(&self) -> &'static str {
        "bench"
    }

    fn i2c_devices(&mut self) -> Vec<(u8, u8, Box<dyn I2cDevice>)> {
        let sensor = SensorOnBus {
            chip: SimSht40::new(self.air.clone()),
            air: self.air.clone(),
            command: Vec::new(),
            answer: [0xff; 6],
            next: 0,
        };
        vec![(0, SimSht40::ADDRESS, Box::new(sensor))]
    }
}

// ANCHOR: sensor_on_bus
/// The emulator hands a device the bus one byte at a time; the simulated
/// chip answers whole transactions, as the `sht4x` driver makes them on the
/// computer. This collects the bytes of a write and replays them, and asks
/// for the measurement when a read starts.
struct SensorOnBus {
    chip: SimSht40,
    air: Air,
    command: Vec<u8>,
    answer: [u8; 6],
    next: usize,
}

impl I2cDevice for SensorOnBus {
    /// The address phase: a disconnected sensor does not acknowledge it.
    fn start(&mut self, read: bool) -> bool {
        if !self.air.connected.get() {
            return false;
        }
        if read {
            self.answer = [0xff; 6];
            self.next = 0;
            let mut read = [Operation::Read(&mut self.answer)];
            return self.chip.transaction(SimSht40::ADDRESS, &mut read).is_ok();
        }
        self.command.clear();
        true
    }

    fn write(&mut self, byte: u8) -> bool {
        self.command.push(byte);
        true
    }

    fn read(&mut self) -> u8 {
        let byte = self.answer.get(self.next).copied().unwrap_or(0xff);
        self.next += 1;
        byte
    }

    fn stop(&mut self) {
        if !self.command.is_empty() {
            let mut write = [Operation::Write(&self.command)];
            let _ = self.chip.transaction(SimSht40::ADDRESS, &mut write);
            self.command.clear();
        }
    }
}
// ANCHOR_END: sensor_on_bus
