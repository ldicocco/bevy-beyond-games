//! The ESP32 that controls the twin's robot cell (Volume 2, Chapter 19):
//! the pick-and-place sequence of `twin2-cell-logic` every 2 ms, its
//! inputs from the cell's switches or from the twin, and a serial link on
//! which it reports its outputs and its step.
//!
//! Two builds, never both:
//!
//! - `pins` (the default): the board is wired to the cell. It runs the cell
//!   on its own; the application only watches.
//! - `loop`: hardware in the loop. The twin writes the inputs from its
//!   simulated cell and takes the outputs; the firmware drives no pin.
//!
//! Build and flash, from `firmware/` (the board on USB):
//!
//! ```text
//! cargo run --release -p twin2-cell                                     # pins
//! cargo run --release -p twin2-cell --no-default-features --features loop
//! ```

#![no_std]
#![no_main]
#![deny(clippy::mem_forget)]

// ANCHOR: exclusive
#[cfg(not(any(feature = "pins", feature = "loop")))]
compile_error!("choose where the inputs come from: the feature `pins` or `loop`");
#[cfg(all(feature = "pins", feature = "loop"))]
compile_error!(
    "`pins` and `loop` exclude each other: firmware in the loop drives no pin"
);
// ANCHOR_END: exclusive

mod io;
mod link_serial;

use embassy_executor::Spawner;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Ticker, Timer};
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::peripherals::TIMG1;
use esp_hal::timer::timg::{MwdtStage, TimerGroup, Wdt};
use log::info;
use twin2_cell_logic::CellNode;
use twin2_messages::{HostMessage, NodeMessage};

#[cfg(feature = "pins")]
use io::PinIo as CellBoard;
#[cfg(feature = "loop")]
use io::TwinIo as CellBoard;

esp_bootloader_esp_idf::esp_app_desc!();

/// The node's name in its `Hello`.
pub const NODE_NAME: &str = "cell-ctl";

pub static INBOX: Channel<CriticalSectionRawMutex, HostMessage, 8> = Channel::new();
pub static OUTBOX: Channel<CriticalSectionRawMutex, NodeMessage, 16> = Channel::new();

/// Every 2 ms: the application's messages, a scan, the watchdog.
#[embassy_executor::task]
async fn scan_task(
    mut node: CellNode,
    mut io: CellBoard,
    mut watchdog: Wdt<TIMG1<'static>>,
) {
    let mut send = |message| {
        let _ = OUTBOX.try_send(message);
    };
    let mut ticker = Ticker::every(Duration::from_millis(2));
    loop {
        while let Ok(message) = INBOX.try_receive() {
            node.receive(message, &mut io, &mut send);
        }
        node.scan(&mut io, &mut send);
        watchdog.feed();
        ticker.next().await;
    }
}

#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    esp_println::logger::init_logger_from_env();
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let p = esp_hal::init(config);

    // ANCHOR: board
    // The cell's wiring on an ESP32-S3-DevKitC-1: inputs on GPIO4 to GPIO12,
    // switching to ground; outputs on GPIO13 to GPIO16, low at start: valves
    // closed, home selected. None is a strapping or USB pin.
    #[cfg(feature = "pins")]
    let io = {
        use esp_hal::gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull};
        let input = InputConfig::default().with_pull(Pull::Up);
        let output = OutputConfig::default();
        CellBoard {
            switches: [
                Input::new(p.GPIO4, input),
                Input::new(p.GPIO5, input),
                Input::new(p.GPIO6, input),
                Input::new(p.GPIO7, input),
                Input::new(p.GPIO8, input),
                Input::new(p.GPIO9, input),
            ],
            in_position: Input::new(p.GPIO10, input),
            position_bits: [Input::new(p.GPIO11, input), Input::new(p.GPIO12, input)],
            quill: Output::new(p.GPIO13, Level::Low, output),
            vacuum: Output::new(p.GPIO14, Level::Low, output),
            select_bits: [
                Output::new(p.GPIO15, Level::Low, output),
                Output::new(p.GPIO16, Level::Low, output),
            ],
        }
    };
    // ANCHOR_END: board
    #[cfg(feature = "loop")]
    let io = CellBoard::default();

    let timg0 = TimerGroup::new(p.TIMG0);
    esp_rtos::start(timg0.timer0);
    link_serial::start(&spawner, p.USB_DEVICE, p.GPIO20, p.GPIO19);

    let mut watchdog = TimerGroup::new(p.TIMG1).wdt;
    watchdog.set_timeout(MwdtStage::Stage0, esp_hal::time::Duration::from_millis(500));
    watchdog.enable();
    let inputs = if cfg!(feature = "loop") {
        "the twin"
    } else {
        "pins"
    };
    info!("{NODE_NAME}: inputs from {inputs}");
    let node = CellNode::new(NODE_NAME);
    spawner.spawn(scan_task(node, io, watchdog).expect("scan task"));
    loop {
        Timer::after(Duration::from_secs(3600)).await;
    }
}
