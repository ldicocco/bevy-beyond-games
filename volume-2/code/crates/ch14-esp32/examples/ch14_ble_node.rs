// harness: build-only
//! The Bluetooth LE link, the application's side: `btleplug` as a central.
//! It finds the node by its service, reads its `Hello`, subscribes to its
//! messages, and writes heartbeats and one command, with the same `postcard`
//! messages as the other links.
//!
//! It needs a board running the firmware with the feature `ble` (and a
//! computer with Bluetooth), so the book's checks only build it.
//!
//! Run with: `cargo run -p ch14-esp32 --example ch14_ble_node`

use std::time::Duration;

use btleplug::api::{Central, Manager as _, Peripheral as _, ScanFilter, WriteType};
use btleplug::platform::{Manager, Peripheral};
use ch14_esp32::mapping::NodeMap;
use futures_util::StreamExt;
use tokio::time::{Instant, interval, sleep, timeout};
use twin2_io::DriverError;
use twin2_messages::{HostMessage, NodeMessage};
use twin2_signals::prelude::*;
use uuid::Uuid;

// ANCHOR: uuids
/// The node's service and characteristics (`ch14-node/src/link_ble.rs`).
const SERVICE: Uuid = Uuid::from_u128(0x8a2b1000_1d5e_4c86_9b1a_2f6c3e5d7a01);
const HELLO: Uuid = Uuid::from_u128(0x8a2b1001_1d5e_4c86_9b1a_2f6c3e5d7a01);
const MESSAGES: Uuid = Uuid::from_u128(0x8a2b1002_1d5e_4c86_9b1a_2f6c3e5d7a01);
const COMMANDS: Uuid = Uuid::from_u128(0x8a2b1003_1d5e_4c86_9b1a_2f6c3e5d7a01);
// ANCHOR_END: uuids

/// Scans until a peripheral offers the node's service.
async fn find_node(timeout_after: Duration) -> Result<Peripheral, DriverError> {
    let manager = Manager::new().await?;
    let adapter = manager
        .adapters()
        .await?
        .into_iter()
        .next()
        .ok_or("no adapter")?;
    adapter
        .start_scan(ScanFilter {
            services: vec![SERVICE],
        })
        .await?;
    let deadline = Instant::now() + timeout_after;
    while Instant::now() < deadline {
        for peripheral in adapter.peripherals().await? {
            let properties = peripheral.properties().await?.unwrap_or_default();
            if properties.services.contains(&SERVICE) {
                adapter.stop_scan().await?;
                return Ok(peripheral);
            }
        }
        sleep(Duration::from_millis(200)).await;
    }
    Err("no node found".into())
}

#[tokio::main]
async fn main() -> Result<(), DriverError> {
    // ANCHOR: connect
    let node = find_node(Duration::from_secs(10)).await?;
    node.connect().await?;
    node.discover_services().await?;
    let characteristic = |uuid| {
        let all = node.characteristics();
        all.into_iter()
            .find(|c| c.uuid == uuid)
            .ok_or("missing characteristic")
    };
    let (hello, messages, commands) = (
        characteristic(HELLO)?,
        characteristic(MESSAGES)?,
        characteristic(COMMANDS)?,
    );
    // The Hello is too long for one notification: it is read.
    let NodeMessage::Hello(hello) = postcard::from_bytes(&node.read(&hello).await?)?
    else {
        return Err("not a Hello".into());
    };
    let map = NodeMap::from_hello(&hello)?;
    println!(
        "{}: protocol {}, {} points",
        map.node,
        hello.protocol,
        hello.points.len()
    );
    node.subscribe(&messages).await?;
    let mut notifications = node.notifications().await?;
    // ANCHOR_END: connect

    // ANCHOR: exchange
    let write = |message: HostMessage| {
        let bytes = postcard::to_stdvec(&message).expect("encode");
        let (node, commands) = (node.clone(), commands.clone());
        async move { node.write(&commands, &bytes, WriteType::WithResponse).await }
    };
    let mut relay = map
        .command(DeviceCommand::Write {
            seq: 1,
            address: format!("{}/relay", map.node),
            raw: Value::Bool(true),
        })
        .ok();
    let mut heartbeat = interval(Duration::from_millis(250));
    let mut seq = 1;
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        tokio::select! {
            _ = heartbeat.tick() => {
                seq += 1;
                write(HostMessage::Heartbeat { seq }).await?;
                // The relay, once the node has had a measurement.
                if let Some(command) = relay.take_if(|_| seq > 6) {
                    write(command).await?;
                }
            }
            Ok(Some(notification)) = timeout(Duration::from_secs(1), notifications.next()) => {
                let message: NodeMessage = postcard::from_bytes(&notification.value)?;
                match map.update(message) {
                    Some(DeviceUpdate::Value { address, raw, device_time_s, .. }) => {
                        let at = device_time_s.unwrap_or_default();
                        println!("{address:<18} {raw:>8} at {at:8.3} s (node time)");
                    }
                    Some(DeviceUpdate::Ack { seq, ok }) => println!("ack {seq}: {ok}"),
                    _ => {}
                }
            }
        }
    }
    node.disconnect().await?;
    // ANCHOR_END: exchange
    Ok(())
}
