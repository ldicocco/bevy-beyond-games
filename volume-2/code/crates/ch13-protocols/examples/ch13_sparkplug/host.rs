//! The host side of Sparkplug B: a `twin2-io` driver that feeds signals
//! from one edge node and keeps the session's rules: values only after a
//! birth, a rebirth request when a sequence number is missing, and the end
//! of the session with the node's death.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;

use rumqttc::v5::mqttbytes::QoS;
use rumqttc::v5::mqttbytes::v5::Packet;
use rumqttc::v5::{AsyncClient, Event, EventLoop, MqttOptions};
use sparkplug_rs::NodeMessageType::{NBIRTH, NCMD, NDATA, NDEATH};
use sparkplug_rs::Payload;
use sparkplug_rs::payload::metric::Value as MetricValue;
use tokio::time::{Instant, timeout_at};
use twin2_io::{Driver, DriverError, Session};
use twin2_signals::prelude::*;

use crate::spb::{
    BD_SEQ, GROUP, NODE, REBIRTH, decode, kind, metric, now_ms, payload, topic,
};

// ANCHOR: host_state
/// Feeds the signals whose tags match the node's metric names
/// (`cell/oven_temp` is `cell.oven_temp`).
pub struct SparkplugSource {
    broker: SocketAddr,
    /// Metric name -> the signal's address.
    addresses: HashMap<String, String>,
    /// What the last birth declared: alias -> metric name.
    aliases: HashMap<u64, String>,
    /// The session the last birth belongs to.
    bd_seq: Option<u64>,
    next_seq: u64,
    rebirth_requested: bool,
}
// ANCHOR_END: host_state

impl SparkplugSource {
    pub fn new<'a>(
        broker: SocketAddr,
        signals: impl IntoIterator<Item = &'a Signal>,
    ) -> Self {
        let addresses = signals
            .into_iter()
            .map(|s| (s.tag.replace('.', "/"), s.address.clone()))
            .collect();
        Self {
            broker,
            addresses,
            aliases: HashMap::new(),
            bd_seq: None,
            next_seq: 0,
            rebirth_requested: false,
        }
    }

    fn update(
        &self,
        name: &str,
        value: &Option<MetricValue>,
        ms: u64,
    ) -> Option<DeviceUpdate> {
        let raw = match value.as_ref()? {
            MetricValue::DoubleValue(x) => Value::Number(*x),
            MetricValue::BooleanValue(b) => Value::Bool(*b),
            _ => return None,
        };
        Some(DeviceUpdate::Value {
            address: self.addresses.get(name)?.clone(),
            raw,
            device_time_s: Some(ms as f64 / 1000.0),
            quality: Quality::Good,
        })
    }

    // ANCHOR: birth
    /// A birth starts the data afresh: it declares every metric, its alias
    /// and its current value, and the session (bdSeq) it belongs to.
    fn birth(&mut self, birth: &Payload) -> Vec<DeviceUpdate> {
        self.aliases.clear();
        let mut updates = Vec::new();
        for m in &birth.metrics {
            match m.name() {
                BD_SEQ => self.bd_seq = Some(m.long_value()),
                REBIRTH => {}
                name => {
                    self.aliases.insert(m.alias(), name.to_string());
                    updates.extend(self.update(name, &m.value, m.timestamp()));
                }
            }
        }
        self.next_seq = 1;
        self.rebirth_requested = false;
        println!(
            "host: NBIRTH, bdSeq {}, {} metrics",
            self.bd_seq.unwrap_or_default(),
            self.aliases.len()
        );
        updates
    }
    // ANCHOR_END: birth

    // ANCHOR: data
    /// Data counts 0..=255 and wraps. A gap means a lost message: whatever
    /// it carried is missing from the picture. `None` asks for a new birth;
    /// data is ignored until it comes.
    fn data(&mut self, data: &Payload) -> Option<Vec<DeviceUpdate>> {
        if self.rebirth_requested {
            return Some(Vec::new());
        }
        let seq = data.seq();
        if seq != self.next_seq {
            println!("host: NDATA seq {seq}, expected {}", self.next_seq);
            return None;
        }
        self.next_seq = (seq + 1) % 256;
        let named =
            |m: &sparkplug_rs::payload::Metric| self.aliases.get(&m.alias()).cloned();
        let updates = data.metrics.iter();
        Some(
            updates
                .filter_map(|m| self.update(&named(m)?, &m.value, m.timestamp()))
                .collect(),
        )
    }
    // ANCHOR_END: data

    async fn request_rebirth(
        &mut self,
        client: &AsyncClient,
    ) -> Result<(), DriverError> {
        let ms = now_ms();
        let rebirth = metric(Some(REBIRTH), None, MetricValue::BooleanValue(true), ms);
        let command = payload(None, vec![rebirth], ms);
        client
            .publish(topic(NCMD), QoS::AtLeastOnce, false, command)
            .await?;
        println!("host: rebirth requested");
        self.rebirth_requested = true;
        Ok(())
    }
}

impl Driver for SparkplugSource {
    type In = DeviceUpdate;
    type Out = DeviceCommand;
    type Connection = (AsyncClient, EventLoop, Vec<DeviceUpdate>);

    // ANCHOR: connect
    /// Subscribes to the node's messages and waits for a birth. A node that
    /// was born before the host subscribed sends data without one: ask it
    /// to be born again.
    async fn connect(&mut self) -> Result<Self::Connection, DriverError> {
        self.rebirth_requested = false;
        let host = self.broker.ip().to_string();
        let mut options = MqttOptions::new("twin-host", host, self.broker.port());
        options.set_clean_start(true);
        let (client, mut events) = AsyncClient::new(options, 64);
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            let event = timeout_at(deadline, events.poll())
                .await
                .map_err(|_| format!("no birth from `{NODE}`"))??;
            match event {
                Event::Incoming(Packet::ConnAck(_)) => {
                    let filter = format!("spBv1.0/{GROUP}/+/{NODE}");
                    client.subscribe(filter, QoS::AtLeastOnce).await?;
                }
                Event::Incoming(Packet::Publish(message)) => {
                    let topic = String::from_utf8_lossy(&message.topic).into_owned();
                    let Some(payload) = decode(&message.payload) else {
                        continue;
                    };
                    match kind(&topic) {
                        Some(NBIRTH) => {
                            let updates = self.birth(&payload);
                            return Ok((client, events, updates));
                        }
                        Some(NDATA) if !self.rebirth_requested => {
                            println!("host: NDATA before any NBIRTH");
                            self.request_rebirth(&client).await?;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }
    // ANCHOR_END: connect

    // ANCHOR: run
    async fn run(
        &mut self,
        (client, mut events, born): Self::Connection,
        session: &mut Session<DeviceUpdate, DeviceCommand>,
    ) -> Result<(), DriverError> {
        for update in born {
            session.send(update).await?;
        }
        let stopping = session.stopping();
        tokio::pin!(stopping);
        loop {
            let message = tokio::select! {
                event = events.poll() => match event? {
                    Event::Incoming(Packet::Publish(message)) => message,
                    _ => continue,
                },
                // A read-only host: commands would be NCMD messages.
                Some(_) = session.next_command() => continue,
                _ = &mut stopping => {
                    let _ = client.try_disconnect();
                    return Ok(());
                }
            };
            let topic = String::from_utf8_lossy(&message.topic).into_owned();
            let Some(payload) = decode(&message.payload) else {
                continue;
            };
            let updates = match kind(&topic) {
                Some(NBIRTH) => self.birth(&payload),
                Some(NDATA) => match self.data(&payload) {
                    Some(updates) => updates,
                    None => {
                        self.request_rebirth(&client).await?;
                        continue;
                    }
                },
                Some(NDEATH) => {
                    let bd_seq = payload.metrics.iter().find(|m| m.name() == BD_SEQ);
                    let bd_seq = bd_seq.map(|m| m.long_value());
                    if bd_seq != self.bd_seq {
                        println!("host: NDEATH of an older session, ignored");
                        continue;
                    }
                    println!("host: NDEATH, bdSeq {}", bd_seq.unwrap_or_default());
                    return Err(format!("`{NODE}` died").into());
                }
                _ => continue,
            };
            for update in updates {
                session.send(update).await?;
            }
        }
    }
    // ANCHOR_END: run
}

#[cfg(test)]
mod tests {
    use ch13_protocols::monitor::cell_tag_map;
    use sparkplug_rs::payload::Metric;

    use super::*;

    /// A host that follows the oven and the entry barrier, as `spawn_host`
    /// sets it up.
    fn host() -> SparkplugSource {
        let map = cell_tag_map();
        let tags = ["cell.oven_temp", "cell.entry_barrier"];
        let signals = map
            .signals
            .iter()
            .filter(|s| tags.contains(&s.tag.as_str()));
        SparkplugSource::new("127.0.0.1:1883".parse().unwrap(), signals)
    }

    fn message(seq: u64, metrics: Vec<Metric>) -> Payload {
        decode(&payload(Some(seq), metrics, 0)).unwrap()
    }

    /// The node's birth: bdSeq, the rebirth control and both metrics.
    fn birth(bd_seq: u64, oven_c: f64) -> Payload {
        let metrics = vec![
            metric(Some(BD_SEQ), None, MetricValue::LongValue(bd_seq), 1_000),
            metric(Some(REBIRTH), None, MetricValue::BooleanValue(false), 1_000),
            metric(
                Some("cell/oven_temp"),
                Some(1),
                MetricValue::DoubleValue(oven_c),
                1_000,
            ),
            metric(
                Some("cell/entry_barrier"),
                Some(2),
                MetricValue::BooleanValue(true),
                1_000,
            ),
        ];
        message(0, metrics)
    }

    /// Data: the oven's temperature by its alias, stamped `ms`.
    fn oven(seq: u64, celsius: f64, ms: u64) -> Payload {
        let value = MetricValue::DoubleValue(celsius);
        message(seq, vec![metric(None, Some(1), value, ms)])
    }

    fn value(address: &str, raw: Value, ms: u64) -> DeviceUpdate {
        DeviceUpdate::Value {
            address: address.to_string(),
            raw,
            device_time_s: Some(ms as f64 / 1000.0),
            quality: Quality::Good,
        }
    }

    #[test]
    fn a_birth_declares_the_session_and_every_value() {
        let mut host = host();
        let updates = host.birth(&birth(7, 20.0));
        assert_eq!(host.bd_seq, Some(7));
        assert_eq!(host.next_seq, 1);
        assert_eq!(
            updates,
            [
                value("ir:2:f32", Value::Number(20.0), 1_000),
                value("di:0", Value::Bool(true), 1_000),
            ]
        );
    }

    #[test]
    fn data_is_named_by_the_aliases_of_the_birth() {
        let mut host = host();
        host.birth(&birth(0, 20.0));
        let updates = host.data(&oven(1, 21.5, 1_250)).unwrap();
        assert_eq!(updates, [value("ir:2:f32", Value::Number(21.5), 1_250)]);
        // An alias the birth did not declare, a type the host does not read.
        let unknown = metric(None, Some(9), MetricValue::DoubleValue(1.0), 0);
        let long = metric(None, Some(1), MetricValue::LongValue(5), 0);
        assert_eq!(
            host.data(&message(2, vec![unknown, long])),
            Some(Vec::new())
        );
        assert_eq!(host.next_seq, 3);
    }

    #[test]
    fn a_gap_in_the_sequence_asks_for_a_birth_and_data_waits_for_it() {
        let mut host = host();
        host.birth(&birth(0, 20.0));
        assert!(host.data(&oven(1, 21.5, 0)).is_some());
        // Message 2 was lost.
        assert_eq!(host.data(&oven(3, 24.5, 0)), None);
        host.rebirth_requested = true;
        assert_eq!(host.data(&oven(4, 26.0, 0)), Some(Vec::new()));
        // The new birth starts the count again.
        let updates = host.birth(&birth(0, 26.0));
        assert!(!host.rebirth_requested);
        assert_eq!(updates.len(), 2);
        assert_eq!(host.data(&oven(1, 27.5, 0)).map(|u| u.len()), Some(1));
    }

    #[test]
    fn sequence_numbers_wrap_after_255() {
        let mut host = host();
        host.birth(&birth(0, 20.0));
        host.next_seq = 255;
        assert!(host.data(&oven(255, 21.5, 0)).is_some());
        assert_eq!(host.next_seq, 0);
        assert!(host.data(&oven(0, 23.0, 0)).is_some());
        assert_eq!(host.next_seq, 1);
    }
}
