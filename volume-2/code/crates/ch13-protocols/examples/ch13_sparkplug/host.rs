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
