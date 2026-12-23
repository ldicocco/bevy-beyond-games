//! Signals fed from MQTT topics.

use std::collections::HashMap;
use std::time::Duration;

use bevy::log::warn;
use rumqttc::v5::mqttbytes::QoS;
use rumqttc::v5::mqttbytes::v5::{LastWill, Packet, Publish};
use rumqttc::v5::{AsyncClient, Event, EventLoop, MqttOptions};
use tokio::time::{Instant, timeout_at};
use twin2_io::{Driver, DriverError, Session};
use twin2_signals::prelude::*;

use super::{CommandMessage, Json, Point, Topics, ValueMessage};

// ANCHOR: mqtt_source
/// Feeds signals from the value topics of one publishing node, and
/// publishes commands on their `set` topics.
///
/// A subscriber's own connection says nothing about the publisher behind
/// the broker, so the link is up only while the publisher's status topic
/// says `online`: when its last will announces `offline`, the session ends,
/// and the device source marks the signals uncertain, then bad.
pub struct MqttSource {
    options: MqttOptions,
    topics: Topics,
    publisher: String,
    points: Vec<Point>,
    by_topic: HashMap<String, usize>,
}

impl MqttSource {
    /// A source for the given signals of `publisher`, a node of the plant.
    pub fn new<'a>(
        options: MqttOptions,
        topics: Topics,
        publisher: impl Into<String>,
        signals: impl IntoIterator<Item = &'a Signal>,
    ) -> Self {
        let points: Vec<Point> = signals.into_iter().map(Point::from_signal).collect();
        let by_topic = points
            .iter()
            .enumerate()
            .map(|(i, point)| (topics.value(&point.tag), i))
            .collect();
        Self {
            options,
            topics,
            publisher: publisher.into(),
            points,
            by_topic,
        }
    }
}
// ANCHOR_END: mqtt_source

/// What one incoming message means to the source.
enum Message {
    Update(DeviceUpdate),
    Status(String),
    Other,
}

impl MqttSource {
    fn own_status(&self) -> String {
        self.topics.status(&self.options.client_id())
    }

    // ANCHOR: decode
    fn decode(&self, publish: &Publish) -> Message {
        let topic = String::from_utf8_lossy(&publish.topic);
        if topic == self.topics.status(&self.publisher) {
            return Message::Status(String::from_utf8_lossy(&publish.payload).into());
        }
        let Some(point) = self.by_topic.get(topic.as_ref()).map(|&i| &self.points[i])
        else {
            return Message::Other;
        };
        let message: ValueMessage = match serde_json::from_slice(&publish.payload) {
            Ok(message) => message,
            Err(error) => {
                warn!("{topic}: not a value: {error}");
                return Message::Other;
            }
        };
        let quality = message
            .quality
            .parse()
            .unwrap_or(Quality::Bad(Cause::Device));
        Message::Update(DeviceUpdate::Value {
            address: point.address.clone(),
            // MQTT carries engineering values; the device source scales
            // raw ones with the tag map.
            raw: point.raw(Value::from(message.value)),
            device_time_s: Some(message.time as f64 / 1000.0),
            quality,
        })
    }
    // ANCHOR_END: decode
}

// ANCHOR: source_driver
impl Driver for MqttSource {
    type In = DeviceUpdate;
    type Out = DeviceCommand;
    type Connection = (AsyncClient, EventLoop, Vec<DeviceUpdate>);

    /// Connects, subscribes, and waits for the publisher's retained status:
    /// `online` opens the session, anything else is a failed attempt.
    async fn connect(&mut self) -> Result<Self::Connection, DriverError> {
        // Like every participant, the source has a status with a last will.
        let mut options = self.options.clone();
        let will =
            LastWill::new(self.own_status(), "offline", QoS::AtLeastOnce, true, None);
        options.set_clean_start(true).set_last_will(will);
        let (client, mut events) = AsyncClient::new(options, 256);
        loop {
            if let Event::Incoming(Packet::ConnAck(_)) = events.poll().await? {
                break;
            }
        }
        let status = self.topics.status(&self.publisher);
        client.try_subscribe(status, QoS::AtLeastOnce)?;
        for point in &self.points {
            client.try_subscribe(self.topics.value(&point.tag), QoS::AtMostOnce)?;
        }
        // Retained values may arrive before the status: keep them.
        let mut early = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let event = timeout_at(deadline, events.poll())
                .await
                .map_err(|_| format!("no status from `{}`", self.publisher))??;
            let Event::Incoming(Packet::Publish(publish)) = event else {
                continue;
            };
            match self.decode(&publish) {
                Message::Status(status) if status == "online" => {
                    let own = self.own_status();
                    client.try_publish(own, QoS::AtLeastOnce, true, "online")?;
                    break;
                }
                Message::Status(status) => {
                    return Err(format!("`{}` is {status}", self.publisher).into());
                }
                Message::Update(update) => early.push(update),
                Message::Other => {}
            }
        }
        Ok((client, events, early))
    }

    async fn run(
        &mut self,
        (client, mut events, early): Self::Connection,
        session: &mut Session<DeviceUpdate, DeviceCommand>,
    ) -> Result<(), DriverError> {
        for update in early {
            session.send(update).await?;
        }
        let stopping = session.stopping();
        tokio::pin!(stopping);
        loop {
            tokio::select! {
                event = events.poll() => {
                    let Event::Incoming(Packet::Publish(publish)) = event? else {
                        continue;
                    };
                    match self.decode(&publish) {
                        Message::Update(update) => session.send(update).await?,
                        Message::Status(status) if status != "online" => {
                            return Err(format!("`{}` went {status}", self.publisher).into());
                        }
                        _ => {}
                    }
                }
                command = session.next_command() => match command {
                    Some(DeviceCommand::Write { address, raw, .. }) => {
                        let Some(point) = self.points.iter().find(|p| p.address == address)
                        else {
                            continue;
                        };
                        let message = CommandMessage {
                            value: Json::from(point.engineering(raw)),
                        };
                        let topic = self.topics.command(&point.tag);
                        let payload = serde_json::to_vec(&message)?;
                        client.try_publish(topic, QoS::AtLeastOnce, false, payload)?;
                    }
                    Some(DeviceCommand::Heartbeat { seq }) => {
                        let topic = self.topics.heartbeat(&self.options.client_id());
                        client.try_publish(topic, QoS::AtMostOnce, false, seq.to_string())?;
                    }
                    None => return Ok(()),
                },
                _ = &mut stopping => {
                    // A clean goodbye: a DISCONNECT discards the last will.
                    client.try_publish(self.own_status(), QoS::AtLeastOnce, true, "offline")?;
                    client.try_disconnect()?;
                    let drain = async { while events.poll().await.is_ok() {} };
                    let _ = tokio::time::timeout(Duration::from_millis(200), drain).await;
                    return Ok(());
                }
            }
        }
    }
}
// ANCHOR_END: source_driver

#[cfg(test)]
mod tests {
    use super::*;

    /// A source for one temperature of the node `cell`, sent as raw tenths
    /// of a degree above -40 °C.
    fn source() -> MqttSource {
        let signal = Signal {
            tag: "cell.temp".into(),
            kind: SignalKind::Sensor,
            value: ValueKind::Number,
            unit: "degC".into(),
            address: "cell/temp".into(),
            scale: 0.1,
            offset: -40.0,
            period_s: None,
            timeout_s: None,
            deadband: 0.0,
            low: None,
            high: None,
        };
        let options = MqttOptions::new("panel", "127.0.0.1", 1883);
        MqttSource::new(options, Topics::default(), "cell", [&signal])
    }

    fn publish(topic: &str, payload: &str) -> Publish {
        Publish::new(topic, QoS::AtMostOnce, payload.to_string(), None)
    }

    #[test]
    fn a_value_message_becomes_a_raw_value_with_its_time_and_quality() {
        let source = source();
        let json =
            r#"{"value":182.3,"time":1760531234512,"quality":"uncertain (stale)"}"#;
        let Message::Update(update) = source.decode(&publish("plant/cell/temp", json))
        else {
            panic!("not an update");
        };
        let expected = DeviceUpdate::Value {
            address: "cell/temp".into(),
            raw: Value::Number((182.3 + 40.0) / 0.1),
            device_time_s: Some(1_760_531_234_512.0 / 1000.0),
            quality: Quality::Uncertain(Cause::Stale),
        };
        assert_eq!(update, expected);
        // A quality the twin does not know is the device's fault.
        let odd = r#"{"value":20.0,"time":0,"quality":"so-so"}"#;
        let Message::Update(DeviceUpdate::Value { quality, .. }) =
            source.decode(&publish("plant/cell/temp", odd))
        else {
            panic!("not an update");
        };
        assert_eq!(quality, Quality::Bad(Cause::Device));
    }

    #[test]
    fn statuses_are_the_publishers_and_everything_else_is_ignored() {
        let source = source();
        let status = source.decode(&publish("plant/status/cell", "offline"));
        assert!(matches!(status, Message::Status(text) if text == "offline"));
        // Another node's status, a topic nobody asked for, a payload that is
        // not a value.
        let good = r#"{"value":1.0,"time":0,"quality":"good"}"#;
        for (topic, payload) in [
            ("plant/status/panel", "online"),
            ("plant/cell/speed", good),
            ("plant/cell/temp", "182.3"),
        ] {
            let message = source.decode(&publish(topic, payload));
            assert!(matches!(message, Message::Other), "{topic}: {payload}");
        }
    }
}
