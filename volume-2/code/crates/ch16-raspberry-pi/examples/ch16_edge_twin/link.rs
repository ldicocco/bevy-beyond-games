//! The edge twin's link to the broker on the Pi: an MQTT client on a thread
//! of its own, with channels to and from the app (Volume 1, Chapter 13).
//!
//! The twin's version 2 has a richer I/O layer (`twin2-io`, Chapter 5), but
//! that crate uses the workspace's full Bevy; this slim build keeps to the
//! thread-and-channel bridge, which is a few dozen lines.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use ch16_raspberry_pi::clock::DeviceClock;
use ch16_raspberry_pi::node::{NodeEvent, decode};
use crossbeam_channel::{Receiver, Sender};
use rumqttc::v5::mqttbytes::QoS;
use rumqttc::v5::mqttbytes::v5::{LastWill, Packet};
use rumqttc::v5::{AsyncClient, Event, MqttOptions};
use twin2_messages::{Value, topics};

// ANCHOR: link_event
/// What the link thread tells the app.
#[derive(Debug)]
pub enum LinkEvent {
    /// The twin's own connection to the broker.
    Broker(bool),
    /// The node's status: `online`, or `offline` (its last will).
    Node(bool),
    /// A reading of one of the node's points, dated on the app's timeline
    /// (seconds since the program started).
    Reading {
        point: String,
        value: f64,
        at_s: f64,
        good: bool,
    },
}
// ANCHOR_END: link_event

/// The app's end of the link: events in, messages out.
#[derive(Resource)]
pub struct Link {
    pub events: Receiver<LinkEvent>,
    publish: Sender<(String, Vec<u8>)>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Link {
    /// Queues a retained message; never waits.
    pub fn publish(&self, topic: String, payload: Vec<u8>) {
        let _ = self.publish.try_send((topic, payload));
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Starts the link thread: it connects to `broker` as `client_id`, follows
/// the node `node`, and maps its clock onto the app's, counted from `epoch`.
pub fn start(broker: &str, node: &str, client_id: &str, epoch: Instant) -> Link {
    let (host, port) = broker.rsplit_once(':').expect("broker: HOST:PORT");
    let mut options = MqttOptions::new(client_id, host, port.parse().expect("port"));
    options.set_keep_alive(Duration::from_secs(5));
    let status = topics::status(client_id).to_string();
    options.set_last_will(LastWill::new(
        status.as_str(),
        "offline",
        QoS::AtLeastOnce,
        true,
        None,
    ));
    let (events_tx, events) = crossbeam_channel::bounded(1024);
    let (publish, publish_rx) = crossbeam_channel::bounded(256);
    let stop = Arc::new(AtomicBool::new(false));
    let thread = {
        let (stop, node) = (stop.clone(), node.to_string());
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime");
            let run = run(options, status, node, epoch, events_tx, publish_rx, stop);
            runtime.block_on(run);
        })
    };
    Link {
        events,
        publish,
        stop,
        thread: Some(thread),
    }
}

// ANCHOR: run
async fn run(
    options: MqttOptions,
    status: String,
    node: String,
    epoch: Instant,
    events: Sender<LinkEvent>,
    outgoing: Receiver<(String, Vec<u8>)>,
    stop: Arc<AtomicBool>,
) {
    let (client, mut mqtt) = AsyncClient::new(options, 256);
    let mut clock = DeviceClock::default();
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    while !stop.load(Ordering::Relaxed) {
        tokio::select! {
            event = mqtt.poll() => match event {
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    let _ = client.try_subscribe(topics::status(&node).as_str(), QoS::AtLeastOnce);
                    let _ = client.try_subscribe(topics::all(&node).as_str(), QoS::AtLeastOnce);
                    let _ = client.try_publish(status.as_str(), QoS::AtLeastOnce, true, "online");
                    let _ = events.try_send(LinkEvent::Broker(true));
                }
                Ok(Event::Incoming(Packet::Publish(publish))) => {
                    let arrived_s = epoch.elapsed().as_secs_f64();
                    let topic = String::from_utf8_lossy(&publish.topic);
                    let event = match decode(&topic, &publish.payload) {
                        NodeEvent::Status { online, .. } => Some(LinkEvent::Node(online)),
                        NodeEvent::Reading { point, reading, .. } => {
                            let at_s = clock.map(reading.at_us as f64 / 1e6, arrived_s);
                            Some(LinkEvent::Reading {
                                point,
                                value: match reading.value {
                                    Value::Bool(b) => f64::from(u8::from(b)),
                                    Value::Int(i) => f64::from(i),
                                },
                                at_s,
                                good: reading.quality == twin2_messages::Quality::Good,
                            })
                        }
                        _ => None,
                    };
                    if let Some(event) = event {
                        let _ = events.try_send(event);
                    }
                }
                Ok(_) => {}
                Err(_) => {
                    let _ = events.try_send(LinkEvent::Broker(false));
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            },
            _ = tick.tick() => {
                for (topic, payload) in outgoing.try_iter() {
                    let _ = client.try_publish(topic, QoS::AtLeastOnce, true, payload);
                }
            }
        }
    }
    // A clean goodbye: `offline`, then DISCONNECT (which discards the will).
    let _ = client.try_publish(status.as_str(), QoS::AtLeastOnce, true, "offline");
    let _ = client.try_disconnect();
    let deadline = tokio::time::Instant::now() + Duration::from_millis(300);
    while let Ok(Ok(event)) = tokio::time::timeout_at(deadline, mqtt.poll()).await {
        if let Event::Outgoing(rumqttc::Outgoing::Disconnect) = event {
            break;
        }
    }
}
// ANCHOR_END: run
