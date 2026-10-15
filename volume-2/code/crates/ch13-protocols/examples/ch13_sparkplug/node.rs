//! A Sparkplug B edge node: the cell's oven and entry barrier as metrics,
//! with the session rules of the specification: a death certificate as the
//! last will, a birth with every metric, numbered data, a rebirth on
//! request. It runs on a thread and a runtime of its own, as a separate
//! device would.

use std::net::SocketAddr;
use std::time::Duration;

use rumqttc::v5::mqttbytes::QoS;
use rumqttc::v5::mqttbytes::v5::{LastWill, Packet};
use rumqttc::v5::{AsyncClient, Event, MqttOptions};
use sparkplug_rs::NodeMessageType::{NBIRTH, NCMD, NDATA, NDEATH};
use sparkplug_rs::payload::metric::Value as MetricValue;
use tokio::sync::mpsc;

use crate::spb::{BD_SEQ, REBIRTH, decode, metric, now_ms, payload, topic};

/// What the scenario does to the node.
pub enum NodeCommand {
    /// The next data message gets lost on its way.
    LoseNext,
    /// The node crashes: its connection drops without a DISCONNECT.
    Crash,
    Stop,
}

/// The process the node measures: an oven heating up, a barrier.
struct Process {
    oven_c: f64,
    barrier: bool,
    ticks: u32,
}

impl Process {
    fn step(&mut self) {
        self.oven_c += 1.5;
        self.ticks += 1;
        self.barrier = self.ticks % 4 < 2;
    }

    fn values(&self) -> [(&'static str, u64, MetricValue); 2] {
        [
            ("cell/oven_temp", 1, MetricValue::DoubleValue(self.oven_c)),
            (
                "cell/entry_barrier",
                2,
                MetricValue::BooleanValue(self.barrier),
            ),
        ]
    }
}

pub fn start(broker: SocketAddr) -> mpsc::UnboundedSender<NodeCommand> {
    let (control, commands) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("the node's runtime");
        runtime.block_on(run(broker, commands));
    });
    control
}

// ANCHOR: birth
/// NBIRTH: sequence number 0, the session's bdSeq, the rebirth control,
/// and every metric with its name, alias, type and current value.
async fn birth(client: &AsyncClient, bd_seq: u64, process: &Process) {
    let ms = now_ms();
    let mut metrics = vec![
        metric(Some(BD_SEQ), None, MetricValue::LongValue(bd_seq), ms),
        metric(Some(REBIRTH), None, MetricValue::BooleanValue(false), ms),
    ];
    for (name, alias, value) in process.values() {
        metrics.push(metric(Some(name), Some(alias), value, ms));
    }
    let birth = payload(Some(0), metrics, ms);
    let _ = client
        .publish(topic(NBIRTH), QoS::AtMostOnce, false, birth)
        .await;
    println!("node: NBIRTH, bdSeq {bd_seq}, seq 0");
}
// ANCHOR_END: birth

enum Ended {
    Crashed,
    Stopped,
}

// ANCHOR: session
async fn run(broker: SocketAddr, mut control: mpsc::UnboundedReceiver<NodeCommand>) {
    let mut process = Process {
        oven_c: 20.0,
        barrier: false,
        ticks: 0,
    };
    let mut bd_seq = 0;
    loop {
        // The death certificate is registered when connecting, with the
        // bdSeq of the session it ends.
        let ms = now_ms();
        let bd = vec![metric(
            Some(BD_SEQ),
            None,
            MetricValue::LongValue(bd_seq),
            ms,
        )];
        let death = LastWill::new(
            topic(NDEATH),
            payload(None, bd, ms),
            QoS::AtLeastOnce,
            false,
            None,
        );
        let mut options =
            MqttOptions::new("cell-node", broker.ip().to_string(), broker.port());
        options.set_clean_start(true).set_last_will(death);
        let (client, mut events) = AsyncClient::new(options, 64);
        loop {
            match events.poll().await {
                Ok(Event::Incoming(Packet::ConnAck(_))) => break,
                Ok(_) => {}
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            }
        }
        let _ = client.subscribe(topic(NCMD), QoS::AtLeastOnce).await;
        birth(&client, bd_seq, &process).await;

        let mut seq: u64 = 0;
        let mut lose_next = false;
        let mut ticks = tokio::time::interval(Duration::from_millis(250));
        let ended = loop {
            tokio::select! {
                _ = ticks.tick() => {
                    process.step();
                    seq = (seq + 1) % 256;
                    if std::mem::take(&mut lose_next) {
                        println!("node: NDATA seq {seq} lost on its way");
                        continue;
                    }
                    let ms = now_ms();
                    let metrics = (process.values().into_iter())
                        .map(|(_, alias, value)| metric(None, Some(alias), value, ms))
                        .collect();
                    let data = payload(Some(seq), metrics, ms);
                    let _ = client.publish(topic(NDATA), QoS::AtMostOnce, false, data).await;
                }
                event = events.poll() => match event {
                    Ok(Event::Incoming(Packet::Publish(command))) => {
                        let rebirth = decode(&command.payload).is_some_and(|p| {
                            p.metrics.iter().any(|m| m.name() == REBIRTH && m.boolean_value())
                        });
                        if rebirth {
                            println!("node: rebirth requested");
                            birth(&client, bd_seq, &process).await;
                            seq = 0;
                        }
                    }
                    Ok(_) => {}
                    Err(_) => break Ended::Crashed,
                },
                command = control.recv() => match command {
                    Some(NodeCommand::LoseNext) => lose_next = true,
                    Some(NodeCommand::Crash) => break Ended::Crashed,
                    Some(NodeCommand::Stop) | None => break Ended::Stopped,
                },
            }
        };
        match ended {
            Ended::Crashed => {
                // Dropping the event loop closes the socket without a
                // DISCONNECT: the broker publishes the death certificate.
                println!("node: crashes");
                drop(events);
                tokio::time::sleep(Duration::from_secs(2)).await;
                bd_seq += 1; // a new MQTT session, a new bdSeq
            }
            Ended::Stopped => {
                // A clean exit publishes its death itself: a DISCONNECT
                // makes the broker discard the will.
                let ms = now_ms();
                let bd = vec![metric(
                    Some(BD_SEQ),
                    None,
                    MetricValue::LongValue(bd_seq),
                    ms,
                )];
                let _ = client
                    .publish(
                        topic(NDEATH),
                        QoS::AtLeastOnce,
                        false,
                        payload(None, bd, ms),
                    )
                    .await;
                let _ = client.disconnect().await;
                let drain = async { while events.poll().await.is_ok() {} };
                let _ = tokio::time::timeout(Duration::from_millis(200), drain).await;
                return;
            }
        }
    }
}
// ANCHOR_END: session
