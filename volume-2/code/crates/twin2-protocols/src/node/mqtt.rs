//! A node behind a broker: a `twin2-io` driver for one of the book's nodes
//! over MQTT 5 (`rumqttc`), with the topics of `twin2_messages::topics`
//! under the root of a [`Topics`]:
//!
//! - `<root>/status/<node>`: `online`, or `offline` (the node's last will);
//! - `<root>/<node>/hello` (retained), `<root>/<node>/<point>` and
//!   `<root>/<node>/ack`: the node's postcard messages;
//! - `<root>/<node>/<point>/set` and `<root>/<node>/describe`: the
//!   application's; `<root>/heartbeat/<app>`: its heartbeat, as text.
//!
//! The node's payloads are postcard, not the JSON of [`MqttSource`]: they are
//! the same messages as on its serial line.
//!
//! [`MqttSource`]: crate::MqttSource

use std::time::Duration;

use rumqttc::v5::mqttbytes::QoS;
use rumqttc::v5::mqttbytes::v5::{LastWill, Packet, Publish};
use rumqttc::v5::{AsyncClient, Event, EventLoop, MqttOptions};
use tokio::time::{Instant, timeout_at};
use twin2_io::prelude::*;
use twin2_messages::topics::{OFFLINE, ONLINE};
use twin2_messages::{HostMessage, NodeMessage};
use twin2_signals::prelude::*;

use super::NodeMap;
use crate::Topics;

// ANCHOR: mqtt_node
/// One node behind a broker. The application connects as the options'
/// client id, with a last will of its own, and publishes its heartbeat for
/// the nodes it writes to. The link is up while the node's status says
/// `online`: its last will ends the session, and the device source marks
/// the node's signals uncertain, then bad.
pub struct MqttNode {
    options: MqttOptions,
    topics: Topics,
    node: String,
}

impl MqttNode {
    pub fn new(options: MqttOptions, topics: Topics, node: impl Into<String>) -> Self {
        Self {
            options,
            topics,
            node: node.into(),
        }
    }

    /// The node's own topics, below the root: `<root>/<node>/<rest>`.
    fn topic(&self, rest: &str) -> String {
        format!("{}/{}/{rest}", self.topics.root, self.node)
    }

    fn publish(
        &self,
        client: &AsyncClient,
        rest: &str,
        message: &HostMessage,
    ) -> Result<(), DriverError> {
        let payload = postcard::to_stdvec(message)?;
        client.try_publish(self.topic(rest), QoS::AtLeastOnce, false, payload)?;
        Ok(())
    }

    /// What one publication means to the driver.
    fn decode(&self, publish: &Publish) -> Incoming {
        let topic = String::from_utf8_lossy(&publish.topic);
        if topic == self.topics.status(&self.node) {
            return Incoming::Status(String::from_utf8_lossy(&publish.payload).into());
        }
        let Some(rest) = topic.strip_prefix(&self.topic("")) else {
            return Incoming::Other;
        };
        // Readings, `hello` and `ack` come from the node; `set` and
        // `describe` are the application's own, echoed by the broker.
        if rest.contains('/') || rest == "describe" {
            return Incoming::Other;
        }
        match postcard::from_bytes(&publish.payload) {
            Ok(message) => Incoming::Node(message),
            Err(_) => Incoming::Other,
        }
    }
}

#[allow(clippy::large_enum_variant)] // short-lived, on the stack
enum Incoming {
    Node(NodeMessage),
    Status(String),
    Other,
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
        let app = self.options.client_id();
        let mut options = self.options.clone();
        let will = LastWill::new(
            self.topics.status(&app),
            OFFLINE,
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
        let node = self.node.clone();
        client.try_subscribe(self.topics.status(&node), QoS::AtLeastOnce)?;
        client.try_subscribe(self.topic("#"), QoS::AtLeastOnce)?;
        client.try_publish(self.topics.status(&app), QoS::AtLeastOnce, true, ONLINE)?;
        self.publish(&client, "describe", &HostMessage::Describe)?;
        let (mut online, mut hello, mut early) = (false, None, Vec::new());
        let deadline = Instant::now() + Duration::from_secs(3);
        let map = loop {
            if online && let Some(hello) = &hello {
                break NodeMap::from_hello(hello)?;
            }
            let event = timeout_at(deadline, events.poll())
                .await
                .map_err(|_| format!("no answer from {node}"))??;
            let Event::Incoming(Packet::Publish(publish)) = event else {
                continue;
            };
            match self.decode(&publish) {
                Incoming::Status(status) if status == ONLINE => online = true,
                Incoming::Status(status) => {
                    return Err(format!("{node} is {status}").into());
                }
                Incoming::Node(NodeMessage::Hello(h)) => hello = Some(h),
                Incoming::Node(message) if hello.is_some() => early.push(message),
                _ => {}
            }
        };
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
        let app = self.options.client_id();
        let stopping = session.stopping();
        tokio::pin!(stopping);
        loop {
            tokio::select! {
                event = events.poll() => {
                    let Event::Incoming(Packet::Publish(publish)) = event? else {
                        continue;
                    };
                    match self.decode(&publish) {
                        Incoming::Status(status) if status != ONLINE => {
                            let node = &self.node;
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
                        let topic = self.topics.heartbeat(&app);
                        client.try_publish(topic, QoS::AtMostOnce, false, seq.to_string())?;
                    }
                    Ok(message) => {
                        let HostMessage::Write { point, .. } = message else { continue };
                        let name = map.point_name(point).unwrap_or_default().to_string();
                        self.publish(&client, &format!("{name}/set"), &message)?;
                    }
                    Err(refusal) => session.send(refusal).await?,
                },
                _ = &mut stopping => {
                    client.try_publish(self.topics.status(&app), QoS::AtLeastOnce, true, OFFLINE)?;
                    client.try_disconnect()?;
                    return Ok(());
                }
            }
        }
    }
    // ANCHOR_END: mqtt_run
}
