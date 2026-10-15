//! The process image published over MQTT.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use bevy::log::warn;
use rumqttc::v5::mqttbytes::QoS;
use rumqttc::v5::mqttbytes::v5::{LastWill, Packet, Publish};
use rumqttc::v5::{AsyncClient, Event, EventLoop, MqttOptions};
use tokio::sync::watch;
use twin2_io::{Driver, DriverError, Session};
use twin2_signals::prelude::*;

use super::{CommandMessage, Json, Topics, ValueMessage};
use crate::ProtocolServer;
use crate::image::{ClientRequest, Snapshot, Writes};

// ANCHOR: publisher
/// Publishes every signal of the process image on its topic, retained, as
/// its value or quality changes, and announces itself on its status topic
/// with a last will. Commands for writable actuators arrive on their `set`
/// topics and become client writes.
pub struct MqttPublisher {
    options: MqttOptions,
    topics: Topics,
    image: watch::Receiver<Arc<Snapshot>>,
    writes: Writes,
    /// What was last published for each signal of the layout.
    published: Vec<Option<(Value, f64, Quality)>>,
    commands: HashMap<String, String>,
    layout: u64,
}

impl MqttPublisher {
    /// A publisher that connects with `options` (the client id is the
    /// node's name in the status topic). Read-only until
    /// [`writes`](Self::writes) says otherwise.
    pub fn new(
        options: MqttOptions,
        topics: Topics,
        image: watch::Receiver<Arc<Snapshot>>,
    ) -> Self {
        Self {
            options,
            topics,
            image,
            writes: Writes::None,
            published: Vec::new(),
            commands: HashMap::new(),
            layout: 0,
        }
    }

    pub fn writes(mut self, writes: Writes) -> Self {
        self.writes = writes;
        self
    }
}
// ANCHOR_END: publisher

impl ProtocolServer for MqttPublisher {
    fn writes(&self) -> Writes {
        self.writes.clone()
    }
}

impl MqttPublisher {
    fn status_topic(&self) -> String {
        self.topics.status(&self.options.client_id())
    }

    // ANCHOR: publish_changes
    /// Publishes the points whose value, time or quality changed since they
    /// were last published. Signals without a value yet stay unpublished.
    fn publish_changes(&mut self, client: &AsyncClient, snapshot: &Snapshot) {
        let signals = &snapshot.layout.signals;
        for (i, (signal, point)) in signals.iter().zip(&snapshot.points).enumerate() {
            let state = (point.value, point.at_s, point.quality);
            if point.quality == Quality::Bad(Cause::NoValue)
                || self.published[i] == Some(state)
            {
                continue;
            }
            let time = crate::unix_seconds(snapshot.wall_clock(point.at_s));
            let message = ValueMessage {
                value: Json::from(point.value),
                time: (time * 1000.0).round() as i64,
                quality: point.quality.to_string(),
            };
            let Ok(payload) = serde_json::to_vec(&message) else {
                continue;
            };
            let topic = self.topics.value(&signal.tag);
            // Never wait here: this task also polls the event loop that
            // empties the client's queue.
            if client
                .try_publish(topic, QoS::AtMostOnce, true, payload)
                .is_ok()
            {
                self.published[i] = Some(state);
            }
        }
    }
    // ANCHOR_END: publish_changes

    async fn on_publish(
        &self,
        publish: Publish,
        session: &Session<ClientRequest, ()>,
    ) -> Result<(), DriverError> {
        let topic = String::from_utf8_lossy(&publish.topic).into_owned();
        let Some(tag) = self.commands.get(&topic) else {
            return Ok(());
        };
        match serde_json::from_slice::<CommandMessage>(&publish.payload) {
            Ok(command) => {
                let request = ClientRequest::Write {
                    tag: tag.clone(),
                    value: Value::from(command.value),
                    client: topic,
                };
                session.send(request).await?;
            }
            Err(error) => warn!("{topic}: not a command: {error}"),
        }
        Ok(())
    }
}

// ANCHOR: publisher_driver
impl Driver for MqttPublisher {
    type In = ClientRequest;
    type Out = ();
    type Connection = (AsyncClient, EventLoop);

    /// Waits for the first snapshot, connects with a last will of
    /// `offline` on the status topic, subscribes to the commands it
    /// accepts, and announces `online`.
    async fn connect(&mut self) -> Result<Self::Connection, DriverError> {
        let snapshot = self.image.wait_for(|s| s.step > 0).await?.clone();
        let mut options = self.options.clone();
        let will =
            LastWill::new(self.status_topic(), "offline", QoS::AtLeastOnce, true, None);
        options.set_clean_start(true).set_last_will(will);
        let (client, mut events) = AsyncClient::new(options, 1024);
        loop {
            if let Event::Incoming(Packet::ConnAck(_)) = events.poll().await? {
                break;
            }
        }
        self.commands.clear();
        for signal in &snapshot.layout.signals {
            if self.writes.allows(&signal.tag, signal.kind) {
                let topic = self.topics.command(&signal.tag);
                client.try_subscribe(topic.clone(), QoS::AtLeastOnce)?;
                self.commands.insert(topic, signal.tag.clone());
            }
        }
        client.try_publish(self.status_topic(), QoS::AtLeastOnce, true, "online")?;
        self.published = vec![None; snapshot.layout.signals.len()];
        self.layout = snapshot.layout.version;
        Ok((client, events))
    }

    async fn run(
        &mut self,
        (client, mut events): Self::Connection,
        session: &mut Session<ClientRequest, ()>,
    ) -> Result<(), DriverError> {
        let snapshot = self.image.borrow().clone();
        self.publish_changes(&client, &snapshot);
        let stopping = session.stopping();
        tokio::pin!(stopping);
        loop {
            tokio::select! {
                event = events.poll() => {
                    if let Event::Incoming(Packet::Publish(publish)) = event? {
                        self.on_publish(publish, session).await?;
                    }
                }
                changed = self.image.changed() => {
                    changed?;
                    let snapshot = self.image.borrow().clone();
                    if snapshot.layout.version != self.layout {
                        return Err("the signals changed: publishing them again".into());
                    }
                    self.publish_changes(&client, &snapshot);
                }
                _ = &mut stopping => {
                    // A clean goodbye: `offline` by hand, since a DISCONNECT
                    // makes the broker discard the last will.
                    let topic = self.status_topic();
                    client.try_publish(topic, QoS::AtLeastOnce, true, "offline")?;
                    client.try_disconnect()?;
                    let drain = async { while events.poll().await.is_ok() {} };
                    let _ = tokio::time::timeout(Duration::from_millis(200), drain).await;
                    return Ok(());
                }
            }
        }
    }
}
// ANCHOR_END: publisher_driver
