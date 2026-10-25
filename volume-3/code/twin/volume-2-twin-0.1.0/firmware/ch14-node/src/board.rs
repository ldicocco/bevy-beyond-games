//! The board: pins, the sensor, and the clock, behind the logic's `NodeIo`.
//!
//! Pins of the reference board (ESP32-S3-DevKitC-1). None of them is a
//! strapping pin (GPIO0, 3, 45, 46), a USB pin (GPIO19, 20), a UART0 pin
//! (GPIO43, 44), or taken by the module's flash and PSRAM (GPIO26 to 37).
//!
//! | Signal        | Pin    | Wiring                                         |
//! |---------------|--------|------------------------------------------------|
//! | light barrier | GPIO4  | switching output to GND, internal pull-up      |
//! | relay         | GPIO10 | relay module input, pull-down on the module    |
//! | I2C SDA       | GPIO6  | SHT40 breakout (address 0x44), 3.3 V           |
//! | I2C SCL       | GPIO7  |                                                |

use ch14_node_logic::{Climate, NodeIo, SensorFault};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Delay, Duration, Instant, Ticker};
use esp_hal::Async;
use esp_hal::gpio::{Input, Level, Output};
use esp_hal::i2c::master::I2c;
use sht4x::{Precision, Sht4xAsync};

// ANCHOR: climate_task
/// The newest measurement, handed from the sensor task to the scan task.
/// A `Signal` keeps only the latest value, like a PLC's analog input.
static CLIMATE: Signal<CriticalSectionRawMutex, Result<Climate, SensorFault>> =
    Signal::new();

/// Measures once a second. A measurement takes about 9 ms on the I2C bus;
/// while it waits, the executor runs the other tasks.
#[embassy_executor::task]
pub async fn climate_task(i2c: I2c<'static, Async>) {
    let mut sensor: Sht4xAsync<_, Delay> = Sht4xAsync::new(i2c);
    let mut ticker = Ticker::every(Duration::from_secs(1));
    loop {
        let measured = sensor.measure(Precision::High, &mut Delay).await;
        let result = measured
            .map(|m| Climate {
                milli_celsius: m.temperature_milli_celsius(),
                milli_percent: m.humidity_milli_percent(),
            })
            .map_err(|_| SensorFault);
        CLIMATE.signal(result);
        ticker.next().await;
    }
}
// ANCHOR_END: climate_task

// ANCHOR: board_io
/// The node's I/O on this board.
pub struct BoardIo {
    pub barrier: Input<'static>,
    pub relay: Output<'static>,
}

impl NodeIo for BoardIo {
    fn now_us(&self) -> u64 {
        Instant::now().as_micros()
    }

    fn barrier(&mut self) -> bool {
        // The barrier's output pulls the pin low while the beam is broken.
        self.barrier.is_low()
    }

    fn climate(&mut self) -> Option<Result<Climate, SensorFault>> {
        CLIMATE.try_take()
    }

    fn set_relay(&mut self, on: bool) {
        self.relay
            .set_level(if on { Level::High } else { Level::Low });
    }
}
// ANCHOR_END: board_io
