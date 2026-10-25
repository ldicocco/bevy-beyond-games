//! The MQTT link: Wi-Fi (`esp-radio`), TCP/IP (`embassy-net`), and the
//! node's MQTT session from `ch14-node-logic`, which the host simulation
//! runs too.
//!
//! The network's name and password, the broker's address and the name of
//! the application whose heartbeat the node watches are compiled in from
//! environment variables: `WIFI_SSID`, `WIFI_PASSWORD`, `MQTT_BROKER` (an
//! IPv4 address; port 1883) and `MQTT_APP`. MQTT runs without TLS here, so
//! the broker belongs on a trusted segment of the plant network.

use ch14_node_logic::mqtt;
use embassy_executor::Spawner;
use embassy_net::tcp::TcpSocket;
use embassy_net::{Config, Ipv4Address, Runner, Stack, StackResources};
use embassy_time::{Duration, Timer};
use esp_hal::peripherals::WIFI;
use esp_hal::rng::Rng;
use esp_radio::wifi::sta::StationConfig;
use esp_radio::wifi::{AuthenticationMethodConfig, Config as WifiConfig};
use esp_radio::wifi::{Interface, WifiController};
use log::{info, warn};
use static_cell::StaticCell;

use crate::{INBOX, NODE_NAME, OUTBOX};

const SSID: &str = match option_env!("WIFI_SSID") {
    Some(ssid) => ssid,
    None => "bench-net",
};
const PASSWORD: &str = match option_env!("WIFI_PASSWORD") {
    Some(password) => password,
    None => "change-me",
};
const BROKER: &str = match option_env!("MQTT_BROKER") {
    Some(address) => address,
    None => "192.168.1.10",
};
const APP: &str = match option_env!("MQTT_APP") {
    Some(app) => app,
    None => "twin",
};

pub fn start(spawner: &Spawner, wifi: WIFI<'static>) {
    // The Wi-Fi driver allocates its buffers: give it a heap of 64 KiB.
    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 64 * 1024);
    let controller = WifiController::new(wifi, Default::default()).expect("Wi-Fi");
    let interface = Interface::station();

    static RESOURCES: StaticCell<StackResources<3>> = StaticCell::new();
    let rng = Rng::new();
    let seed = u64::from(rng.random()) << 32 | u64::from(rng.random());
    let (stack, runner) = embassy_net::new(
        interface,
        Config::dhcpv4(Default::default()),
        RESOURCES.init(StackResources::new()),
        seed,
    );
    spawner.spawn(wifi_task(controller).expect("wifi task"));
    spawner.spawn(net_task(runner).expect("net task"));
    spawner.spawn(mqtt_task(stack).expect("mqtt task"));
}

// ANCHOR: wifi_task
/// Keeps the station connected to the access point.
#[embassy_executor::task]
async fn wifi_task(mut controller: WifiController<'static>) {
    let config = WifiConfig::Station(
        StationConfig::default()
            .with_ssid(SSID.try_into().expect("SSID"))
            .with_authentication(AuthenticationMethodConfig::Wpa2Personal(
                PASSWORD.try_into().expect("password"),
            )),
    );
    controller.set_config(&config).expect("Wi-Fi configuration");
    loop {
        match controller.connect_async().await {
            Ok(_) => {
                info!("Wi-Fi: connected to {SSID}");
                let _ = controller.wait_for_disconnect_async().await;
                warn!("Wi-Fi: disconnected");
            }
            Err(error) => warn!("Wi-Fi: {error:?}"),
        }
        Timer::after(Duration::from_secs(2)).await;
    }
}

/// The network stack's own task: moves packets between Wi-Fi and sockets.
#[embassy_executor::task]
async fn net_task(mut runner: Runner<'static, Interface>) {
    runner.run().await
}
// ANCHOR_END: wifi_task

// ANCHOR: mqtt_task
/// Waits for an address, connects a socket to the broker, and serves the
/// MQTT session on it; after a failure, tries again.
#[embassy_executor::task]
async fn mqtt_task(stack: Stack<'static>) {
    let broker: Ipv4Address = BROKER.parse().expect("MQTT_BROKER is an IPv4 address");
    let (mut rx, mut tx) = ([0u8; 512], [0u8; 1024]);
    let mut session = mqtt::session(NODE_NAME, &mut rx, &mut tx);
    let (mut socket_rx, mut socket_tx) = ([0u8; 1024], [0u8; 1024]);
    loop {
        stack.wait_config_up().await;
        let mut socket = TcpSocket::new(stack, &mut socket_rx, &mut socket_tx);
        socket.set_timeout(Some(Duration::from_secs(15)));
        match socket.connect((broker, 1883)).await {
            Ok(()) => {
                info!("MQTT: connected to {broker}");
                let served =
                    mqtt::serve(&mut session, socket, NODE_NAME, APP, &INBOX, &OUTBOX);
                if let Err(ended) = served.await {
                    warn!("MQTT: {ended:?}");
                }
            }
            Err(error) => warn!("MQTT: cannot reach the broker: {error:?}"),
        }
        Timer::after(Duration::from_secs(2)).await;
    }
}
// ANCHOR_END: mqtt_task
