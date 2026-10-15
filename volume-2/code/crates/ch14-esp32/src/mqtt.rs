//! The MQTT link, the application's side: a `twin2-io` driver for one node
//! behind a broker, with `rumqttc` (MQTT 5, as the node speaks).
//!
//! This is the chapter's own small driver. The twin's MQTT client is
//! Chapter 13's, in `twin2-protocols`; the node's topics follow the same
//! conventions for status and heartbeats.

use std::time::Duration;

use rumqttc::v5::mqttbytes::QoS;
use rumqttc::v5::mqttbytes::v5::{LastWill, Packet, Publish};
use rumqttc::v5::{AsyncClient, Event, EventLoop, MqttOptions};
use tokio::time::{Instant, timeout_at};
use twin2_io::prelude::*;
use twin2_messages::topics::{self, Kind};
use twin2_messages::{HostMessage, NodeMessage};
use twin2_signals::prelude::*;

use crate::mapping::NodeMap;

// ANCHOR: mqtt_node
/// One node behind a broker. The application connects as `app`, with a last
/// will of its own, and publishes its heartbeat for the nodes it writes to.
/// The link is up while the node's status says `online`; its last will
/// (`offline`) ends the session, and the device source marks the signals
/// uncertain, then bad.
pub struct MqttNode {
    pub options: MqttOptions,
    pub node: String,
}

impl MqttNode {
    fn app(&self) -> String {
        self.options.client_id()
    }

    fn publish(
        client: &AsyncClient,
        topic: &str,
        message: &HostMessage,
    ) -> Result<(), DriverError> {
        let payload = postcard::to_stdvec(message)?;
        client.try_publish(topic, QoS::AtLeastOnce, false, payload)?;
        Ok(())
    }
}

/// What one incoming publication means to the driver.
#[allow(clippy::large_enum_variant)] // short-lived, on the stack
enum Incoming {
    Node(NodeMessage),
    Status(String),
    Other,
}

fn decode(node: &str, publish: &Publish) -> Incoming {
    let topic = String::from_utf8_lossy(&publish.topic);
    match topics::parse(&topic) {
        Some((name, Kind::Status)) if name == node => {
            Incoming::Status(String::from_utf8_lossy(&publish.payload).into())
        }
        Some((name, Kind::Hello | Kind::Ack | Kind::Point(_))) if name == node => {
            match postcard::from_bytes(&publish.payload) {
                Ok(message) => Incoming::Node(message),
                Err(_) => Incoming::Other,
            }
        }
        _ => Incoming::Other,
    }
}
// ANCHOR_END: mqtt_node

impl Driver for MqttNode {
    type In = DeviceUpdate;
    type Out = DeviceCommand;
    type Connection = (AsyncClient, EventLoop, NodeMap, Vec<NodeMessage>);

    // ANCHOR: mqtt_connect
    /// Connects with a last will, subscribes to the node's topics, asks it to
    /// describe itself, and waits for its `online` status and its `Hello`.
    async fn connect(&mut self) -> Result<Self::Connection, DriverError> {
        let app = self.app();
        let mut options = self.options.clone();
        let will = LastWill::new(
            topics::status(&app).as_str(),
            "offline",
            QoS::AtLeastOnce,
            true,
            None,
        );
        options.set_clean_start(true).set_last_will(will);
        let (client, mut events) = AsyncClient::new(options, 64);
        loop {
            if let Event::Incoming(Packet::ConnAck(_)) = events.poll().await? {
                break;
            }
        }
        let node = self.node.as_str();
        client.try_subscribe(topics::status(node).as_str(), QoS::AtLeastOnce)?;
        client.try_subscribe(topics::all(node).as_str(), QoS::AtLeastOnce)?;
        client.try_publish(
            topics::status(&app).as_str(),
            QoS::AtLeastOnce,
            true,
            "online",
        )?;
        Self::publish(&client, &topics::describe(node), &HostMessage::Describe)?;
        let (mut online, mut hello, mut early) = (false, None, Vec::new());
        let deadline = Instant::now() + Duration::from_secs(3);
        while !online || hello.is_none() {
            let event = timeout_at(deadline, events.poll())
                .await
                .map_err(|_| format!("no answer from {node}"))??;
            let Event::Incoming(Packet::Publish(publish)) = event else {
                continue;
            };
            match decode(node, &publish) {
                Incoming::Status(status) if status == topics::ONLINE => online = true,
                Incoming::Status(status) => {
                    return Err(format!("{node} is {status}").into());
                }
                Incoming::Node(NodeMessage::Hello(h)) => hello = Some(h),
                Incoming::Node(message) if hello.is_some() => early.push(message),
                _ => {}
            }
        }
        let map = NodeMap::from_hello(&hello.expect("checked above"))?;
        Ok((client, events, map, early))
    }
    // ANCHOR_END: mqtt_connect

    // ANCHOR: mqtt_run
    async fn run(
        &mut self,
        (client, mut events, mut map, early): Self::Connection,
        session: &mut Session<DeviceUpdate, DeviceCommand>,
    ) -> Result<(), DriverError> {
        for message in early {
            if let Some(update) = map.update(message) {
                session.send(update).await?;
            }
        }
        let (node, app) = (self.node.clone(), self.app());
        let stopping = session.stopping();
        tokio::pin!(stopping);
        loop {
            tokio::select! {
                event = events.poll() => {
                    let Event::Incoming(Packet::Publish(publish)) = event? else {
                        continue;
                    };
                    match decode(&node, &publish) {
                        Incoming::Status(status) if status != topics::ONLINE => {
                            return Err(format!("{node} is {status} (its last will)").into());
                        }
                        Incoming::Node(message) => {
                            if let NodeMessage::Hello(hello) = &message {
                                map = NodeMap::from_hello(hello)?;
                            }
                            if let Some(update) = map.update(message) {
                                session.send(update).await?;
                            }
                        }
                        _ => {}
                    }
                }
                Some(command) = session.next_command() => match map.command(command) {
                    Ok(HostMessage::Heartbeat { seq }) => {
                        // The plant's convention: a counter, as text.
                        let topic = topics::heartbeat(&app);
                        client.try_publish(topic.as_str(), QoS::AtMostOnce, false, seq.to_string())?;
                    }
                    Ok(message) => {
                        let HostMessage::Write { point, .. } = message else { continue };
                        let address = map.address(point).unwrap_or_default();
                        let name = address.rsplit('/').next().unwrap_or_default();
                        Self::publish(&client, &topics::set(&node, name), &message)?;
                    }
                    Err(refusal) => session.send(refusal).await?,
                },
                _ = &mut stopping => {
                    client.try_publish(topics::status(&app).as_str(), QoS::AtLeastOnce, true, "offline")?;
                    client.try_disconnect()?;
                    return Ok(());
                }
            }
        }
    }
    // ANCHOR_END: mqtt_run
}
