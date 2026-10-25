//! Chapter 14, ESP32 Nodes: the application's side of the chapter's node.
//!
//! - [`mapping`]: the node's messages (`twin2-messages`) to the device
//!   source's (`twin2-signals`), and back, for every link;
//! - [`serial`]: the serial link, a `twin2-io` driver for COBS frames;
//! - [`mqtt`]: the MQTT link, a small `twin2-io` driver with `rumqttc`
//!   (these three re-export `twin2_protocols::node`, where they moved in
//!   the twin's turn of Chapter 14);
//! - [`sim`]: a simulated node, for readers without a board: the node's own
//!   logic (`ch14-node-logic`) on a simulated bench, behind a
//!   pseudo-terminal or an MQTT connection;
//! - [`emu`]: the firmware itself, its unmodified flash image, run by an
//!   emulator of the ESP32-S3 on the same simulated bench;
//! - [`story`]: the bench's scripted story, which the examples of both tell.

pub mod emu;
pub mod mapping;
pub mod mqtt;
pub mod serial;
pub mod sim;
pub mod story;

/// The tag map of the chapter's bench: the node's six points.
pub const BENCH_TAGS: &str = include_str!("../assets/bench.tags.csv");

/// A free TCP port on localhost, for a broker in the process.
pub fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.local_addr().expect("address").port()
}
