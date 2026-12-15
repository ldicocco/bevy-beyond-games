//! The twin's station node (Volume 2, Chapter 14): an ESP32 on one station of
//! the real line, measuring what the twin's model predicts. A light barrier
//! on the station's good-part exit counts finished parts, and the machine's
//! "cycle running" contact says when it works; both feed the twin's
//! `<station>.good_count` and `<station>.busy` in shadow mode.
//!
//! The decisions are in `twin2-node-logic`; this crate gives it two pins and
//! a link. The node only measures: it drives nothing, so it needs no
//! heartbeat and keeps no safe state.
//!
//! Build and flash, from `firmware/` (the board on USB):
//!
//! ```text
//! cargo run --release -p twin2-node                         # USB serial
//! NODE_NAME=line1-mill WIFI_SSID=... WIFI_PASSWORD=... MQTT_BROKER=192.168.1.10 \
//!   cargo run --release -p twin2-node --no-default-features --features mqtt
//! ```

#![no_std]
#![no_main]
#![deny(clippy::mem_forget)]

#[cfg(not(any(feature = "serial", feature = "mqtt")))]
compile_error!("choose a link: the feature `serial` or `mqtt`");
#[cfg(all(feature = "serial", feature = "mqtt"))]
compile_error!("choose one link only");

#[cfg(feature = "mqtt")]
mod link_mqtt;
#[cfg(feature = "serial")]
mod link_serial;

use embassy_executor::Spawner;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Instant, Ticker, Timer};
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::gpio::{Input, InputConfig, Pull};
use esp_hal::interrupt::Priority;
use esp_hal::peripherals::TIMG1;
use esp_hal::timer::timg::{MwdtStage, TimerGroup, Wdt};
use esp_rtos::embassy::InterruptExecutor;
use log::info;
use static_cell::StaticCell;
use twin2_messages::{HostMessage, NodeMessage};
use twin2_node_logic::{LIMITS, NodeIo, StationNode};

esp_bootloader_esp_idf::esp_app_desc!();

/// The node's name, which the twin's tag map uses in its addresses
/// (`line1-mill/parts`): compiled in from `NODE_NAME`.
pub const NODE_NAME: &str = match option_env!("NODE_NAME") {
    Some(name) => name,
    None => "line1-mill",
};

pub static INBOX: Channel<CriticalSectionRawMutex, HostMessage, 8> = Channel::new();
pub static OUTBOX: Channel<CriticalSectionRawMutex, NodeMessage, 16> = Channel::new();

/// The scan task runs above every thread, as in Chapter 14's node, so that
/// the Wi-Fi's threads cannot hold up the scan or the watchdog.
static SCAN_EXECUTOR: StaticCell<InterruptExecutor<2>> = StaticCell::new();

// ANCHOR: station_io
/// Two inputs, both switching to ground with the internal pull-up: the exit
/// light barrier on GPIO4, the machine's "cycle running" contact on GPIO10.
struct StationIo {
    barrier: Input<'static>,
    busy: Input<'static>,
}

impl NodeIo for StationIo {
    fn now_us(&self) -> u64 {
        Instant::now().as_micros()
    }

    fn barrier(&mut self) -> bool {
        self.barrier.is_low()
    }

    fn busy(&mut self) -> bool {
        self.busy.is_low()
    }
}
// ANCHOR_END: station_io

/// Every 2 ms: the application's messages, a scan, the watchdog.
#[embassy_executor::task]
async fn scan_task(
    mut node: StationNode,
    mut io: StationIo,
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
    let peripherals = esp_hal::init(config);
    let pull_up = InputConfig::default().with_pull(Pull::Up);
    let io = StationIo {
        barrier: Input::new(peripherals.GPIO4, pull_up),
        busy: Input::new(peripherals.GPIO10, pull_up),
    };

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0);

    #[cfg(feature = "serial")]
    link_serial::start(
        &spawner,
        peripherals.USB_DEVICE,
        peripherals.GPIO20,
        peripherals.GPIO19,
    );
    #[cfg(feature = "mqtt")]
    link_mqtt::start(&spawner, peripherals.WIFI);

    let mut watchdog = TimerGroup::new(peripherals.TIMG1).wdt;
    watchdog.set_timeout(MwdtStage::Stage0, esp_hal::time::Duration::from_millis(500));
    watchdog.enable();
    info!("{NODE_NAME}: up at {} us", io.now_us());
    let node = StationNode::new(NODE_NAME, LIMITS);
    let scan = SCAN_EXECUTOR
        .init(InterruptExecutor::new(peripherals.FROM_CPU_INTR2))
        .start(Priority::Priority1);
    scan.spawn(scan_task(node, io, watchdog).expect("scan task"));
    loop {
        Timer::after(Duration::from_secs(3600)).await;
    }
}
