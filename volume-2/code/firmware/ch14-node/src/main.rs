//! Chapter 14's node: a light barrier that counts parts, a temperature and
//! humidity sensor (SHT40 on I2C), and a relay that switches a heater, on an
//! ESP32-S3, linked to the application in one of three ways.
//!
//! The decisions are in `ch14-node-logic`, which also runs on a computer;
//! this crate gives it the board's pins, its sensor and a link.
//!
//! Build and flash, from `firmware/` (the board on USB):
//!
//! ```text
//! cargo run --release                                          # USB serial
//! WIFI_SSID=... WIFI_PASSWORD=... MQTT_BROKER=192.168.1.10 \
//!   cargo run --release --no-default-features --features mqtt
//! cargo run --release --no-default-features --features ble
//! ```

#![no_std]
#![no_main]
#![deny(clippy::mem_forget)]

#[cfg(not(any(feature = "serial", feature = "mqtt", feature = "ble")))]
compile_error!("choose a link: the feature `serial`, `mqtt` or `ble`");
#[cfg(any(
    all(feature = "serial", feature = "mqtt"),
    all(feature = "serial", feature = "ble"),
    all(feature = "mqtt", feature = "ble"),
))]
compile_error!("choose one link only");

mod board;
#[cfg(feature = "ble")]
mod link_ble;
#[cfg(feature = "mqtt")]
mod link_mqtt;
#[cfg(feature = "serial")]
mod link_serial;

use ch14_node_logic::{LIMITS, Node, NodeIo};
use embassy_executor::Spawner;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Ticker, Timer};
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull};
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::interrupt::Priority;
use esp_hal::peripherals::TIMG1;
use esp_hal::timer::timg::{MwdtStage, TimerGroup, Wdt};
use esp_rtos::embassy::InterruptExecutor;
use log::info;
use static_cell::StaticCell;
use twin2_messages::{HostMessage, NodeMessage};

use crate::board::BoardIo;

// The application descriptor that Espressif's second-stage bootloader
// expects in every image.
esp_bootloader_esp_idf::esp_app_desc!();

/// The node's name: in its `Hello`, and in its MQTT topics.
pub const NODE_NAME: &str = "bench-1";

// ANCHOR: channels
/// Messages from the application, for the scan task. Fixed capacity, in a
/// `static`: the firmware has no heap to grow them.
pub static INBOX: Channel<CriticalSectionRawMutex, HostMessage, 8> = Channel::new();
/// Messages for the application, from the scan task to the link.
pub static OUTBOX: Channel<CriticalSectionRawMutex, NodeMessage, 16> = Channel::new();
// ANCHOR_END: channels

/// The scan task's executor: it runs in a software interrupt, above every
/// thread, so the radios' threads cannot hold up the scan or the watchdog.
/// (`FROM_CPU_INTR0` and `1` are `esp-hal`'s own.)
static SCAN_EXECUTOR: StaticCell<InterruptExecutor<2>> = StaticCell::new();

// ANCHOR: scan_task
/// The node's heart: every 2 ms, take the application's messages, scan the
/// inputs, apply the rules, drive the outputs, and feed the watchdog. Never
/// waits for the link: a full outbox drops the message (the next refresh
/// repeats it), so a slow or absent application cannot stall the rules.
#[embassy_executor::task]
async fn scan_task(mut node: Node, mut io: BoardIo, mut watchdog: Wdt<TIMG1<'static>>) {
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
// ANCHOR_END: scan_task

// ANCHOR: main
#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    esp_println::logger::init_logger_from_env();
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    // The relay first, and off: the defined state from the first moment.
    let relay = Output::new(peripherals.GPIO10, Level::Low, OutputConfig::default());
    let barrier = Input::new(
        peripherals.GPIO4,
        InputConfig::default().with_pull(Pull::Up),
    );

    // The scheduler, on timer group 0; Embassy runs on top of it.
    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0);

    let i2c = I2c::new(peripherals.I2C0, I2cConfig::default())
        .expect("I2C configuration")
        .with_sda(peripherals.GPIO6)
        .with_scl(peripherals.GPIO7)
        .into_async();
    spawner.spawn(board::climate_task(i2c).expect("climate task"));

    #[cfg(feature = "serial")]
    link_serial::start(
        &spawner,
        peripherals.USB_DEVICE,
        peripherals.GPIO20,
        peripherals.GPIO19,
    );
    #[cfg(feature = "mqtt")]
    link_mqtt::start(&spawner, peripherals.WIFI);
    #[cfg(feature = "ble")]
    link_ble::start(&spawner, peripherals.BT);

    // A hardware watchdog on timer group 1, armed last (starting the radio
    // takes a while): if the scan task stops feeding it for 500 ms, the chip
    // resets, and the relay starts off again.
    let mut watchdog = TimerGroup::new(peripherals.TIMG1).wdt;
    watchdog.set_timeout(MwdtStage::Stage0, esp_hal::time::Duration::from_millis(500));
    watchdog.enable();

    let io = BoardIo { barrier, relay };
    info!("{NODE_NAME}: up at {} us", io.now_us());
    let node = Node::new(NODE_NAME, LIMITS);
    let scan = SCAN_EXECUTOR
        .init(InterruptExecutor::new(peripherals.FROM_CPU_INTR2))
        .start(Priority::Priority1);
    scan.spawn(scan_task(node, io, watchdog).expect("scan task"));
    loop {
        Timer::after(Duration::from_secs(3600)).await;
    }
}
// ANCHOR_END: main
