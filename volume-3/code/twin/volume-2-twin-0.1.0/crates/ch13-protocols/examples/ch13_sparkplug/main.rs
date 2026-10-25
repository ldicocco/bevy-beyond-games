// harness: headless timeout=60
//! Sparkplug B over MQTT 5: an edge node publishes the cell's oven and
//! entry barrier as metrics, and the twin follows them as a Sparkplug host,
//! through `twin2-io` and the device source.
//!
//! The node is born before the host subscribes, so the host asks for a
//! rebirth; one data message gets lost, and the gap in the sequence numbers
//! makes the host ask again; then the node crashes, the broker publishes its
//! death certificate, and the host's signals go uncertain, then bad, until
//! the node is born again with the next bdSeq.
//!
//! Files: this one, `spb.rs` (topics and payloads with `sparkplug-rs`),
//! `node.rs` (the edge node) and `host.rs` (the host's driver).
//!
//! Run with: `cargo run -p ch13-protocols --example ch13_sparkplug`

use std::net::SocketAddr;
use std::time::Duration;

use bevy::prelude::*;
use ch13_protocols::broker::start_broker;
use ch13_protocols::monitor::{cell_tag_map, monitor_app, quick_link};
use tokio::sync::mpsc::UnboundedSender;
use twin2_io::prelude::*;
use twin2_signals::prelude::*;

mod host;
mod node;
mod spb;

use node::NodeCommand;

const LOSE_AT_S: f64 = 1.5;
const CRASH_AT_S: f64 = 3.0;
const END_S: f64 = 6.0;

#[derive(Resource)]
struct Scenario {
    broker: SocketAddr,
    node: UnboundedSender<NodeCommand>,
}

// ANCHOR: spawn
/// The host's link and the two signals it feeds.
fn spawn_host(mut commands: Commands, scenario: Res<Scenario>) -> Result {
    let map = cell_tag_map();
    let tags = ["cell.oven_temp", "cell.entry_barrier"];
    let signals: Vec<&Signal> = map
        .signals
        .iter()
        .filter(|s| tags.contains(&s.tag.as_str()))
        .collect();
    let source = host::SparkplugSource::new(scenario.broker, signals.iter().copied());
    let link = commands
        .spawn_link("sparkplug", source, quick_link())
        .insert(DeviceSource::read_only())
        .id();
    let cell = commands.spawn(Name::new("Cell")).id();
    for signal in signals {
        commands.spawn((
            Name::new(signal.tag.clone()),
            signal.clone(),
            Reading::none(signal.value),
            MountedOn(cell),
            FedBy(link),
        ));
    }
    Ok(())
}
// ANCHOR_END: spawn

fn script(time: Res<Time>, scenario: Res<Scenario>, mut exit: MessageWriter<AppExit>) {
    let now = time.elapsed_secs_f64();
    let reached = |t: f64| now >= t && now - time.delta_secs_f64() < t;
    if reached(LOSE_AT_S) {
        let _ = scenario.node.send(NodeCommand::LoseNext);
    }
    if reached(CRASH_AT_S) {
        let _ = scenario.node.send(NodeCommand::Crash);
    }
    if reached(END_S) {
        exit.write(AppExit::Success);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let broker = start_broker()?;
    println!("broker: rumqttd, MQTT 5, on 127.0.0.1 (OS-assigned port)");
    let node = node::start(broker);
    // The node is born before the host listens.
    std::thread::sleep(Duration::from_millis(300));
    monitor_app()
        .insert_resource(Scenario {
            broker,
            node: node.clone(),
        })
        .add_systems(Startup, spawn_host)
        .add_systems(Update, script.in_set(SignalSystems::Control))
        .run();
    let _ = node.send(NodeCommand::Stop);
    std::thread::sleep(Duration::from_millis(300));
    Ok(())
}
