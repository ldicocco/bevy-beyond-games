//! A stand-in for the bench's operator panel (Chapter 14's application): it
//! sends the heartbeat the node watches and switches the heater's relay.
//! Without it, the node holds its relay off ("no heartbeat").

use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;

use rumqttc::v5::mqttbytes::QoS;
use rumqttc::v5::mqttbytes::v5::LastWill;
use rumqttc::v5::{AsyncClient, MqttOptions};
use twin2_messages::topics;
use twin2_messages::{HostMessage, Value};

/// The panel on a thread of its own. Dropping it stops the heartbeat, and
/// the node drops its relay a second later.
pub struct Operator {
    commands: mpsc::Sender<bool>,
    thread: Option<JoinHandle<()>>,
}

impl Operator {
    /// Connects as `app` to the broker at `host:port` and sends heartbeats
    /// every 250 ms to the node named `node`.
    pub fn start(broker: &str, app: &str, node: &str) -> Self {
        let (host, port) = broker.rsplit_once(':').expect("broker: host:port");
        let mut options = MqttOptions::new(app, host, port.parse().expect("port"));
        let will = LastWill::new(
            topics::status(app).as_str(),
            "offline",
            QoS::AtLeastOnce,
            true,
            None,
        );
        options.set_last_will(will);
        let (commands, received) = mpsc::channel();
        let (app, node) = (app.to_string(), node.to_string());
        let thread = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime");
            runtime.block_on(panel(options, app, node, received));
        });
        Self {
            commands,
            thread: Some(thread),
        }
    }

    /// Asks the node to switch its relay.
    pub fn switch_relay(&self, on: bool) {
        let _ = self.commands.send(on);
    }
}

impl Drop for Operator {
    fn drop(&mut self) {
        // Closing the channel ends the panel's loop.
        let (closed, _) = mpsc::channel();
        drop(std::mem::replace(&mut self.commands, closed));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

async fn panel(
    options: MqttOptions,
    app: String,
    node: String,
    commands: mpsc::Receiver<bool>,
) {
    let (client, mut events) = AsyncClient::new(options, 32);
    let mut beat = tokio::time::interval(Duration::from_millis(250));
    let (mut seq, mut write_seq) = (0u64, 0u64);
    let _ = client.try_publish(
        topics::status(&app).as_str(),
        QoS::AtLeastOnce,
        true,
        "online",
    );
    loop {
        tokio::select! {
            event = events.poll() => {
                if event.is_err() {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
            _ = beat.tick() => {
                seq += 1;
                let topic = topics::heartbeat(&app);
                let _ = client.try_publish(topic.as_str(), QoS::AtMostOnce, false, seq.to_string());
                loop {
                    match commands.try_recv() {
                        Ok(on) => {
                            write_seq += 1;
                            let write = HostMessage::Write {
                                seq: write_seq,
                                point: ch14_node_logic::RELAY,
                                value: Value::Bool(on),
                            };
                            let payload = postcard::to_stdvec(&write).expect("encode");
                            let topic = topics::set(&node, "relay");
                            let _ = client.try_publish(topic.as_str(), QoS::AtLeastOnce, false, payload);
                        }
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            let status = topics::status(&app);
                            let _ = client.try_publish(status.as_str(), QoS::AtLeastOnce, true, "offline");
                            let _ = client.try_disconnect();
                            // Let the event loop send the last two requests.
                            let deadline = tokio::time::Instant::now() + Duration::from_millis(200);
                            while tokio::time::timeout_at(deadline, events.poll()).await.is_ok_and(|e| e.is_ok()) {}
                            return;
                        }
                    }
                }
            }
        }
    }
}
