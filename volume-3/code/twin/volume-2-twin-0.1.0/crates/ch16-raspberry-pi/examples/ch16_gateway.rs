// harness: headless
//! The Pi as a gateway: it follows Chapter 14's nodes on the broker next to
//! them and republishes their readings as Chapter 13's JSON values, scaled
//! by the tag map and dated on the wall clock, for the plant's software.
//!
//! Without options the whole story runs in one process: a broker (rumqttd),
//! the simulated node `bench-1` (Chapter 14's logic and MQTT session), the
//! gateway, and a spy that prints what the plant receives. The node's reset
//! button is pressed at 3 s, and its network cable is out from 5 to 6.5 s.
//!
//! Run with: `cargo run -p ch16-raspberry-pi --example ch16_gateway`
//!
//! On the Pi, as a service: `ch16_gateway --serve --broker 127.0.0.1:1883
//! --tags bench.tags.csv` (also `--name NAME`, `--root ROOT`). For a broker
//! in a container: `ch16_gateway --sim-node bench-1 --broker HOST:PORT`.

use std::error::Error;
use std::time::{Duration, Instant};

use ch16_raspberry_pi::gateway::Gateway;
use ch16_raspberry_pi::sim::{SimNode, SimNodeConfig, start_broker};
use ch16_raspberry_pi::tags::TagMap;
use ch16_raspberry_pi::{BENCH_TAGS, unix_now_s};
use rumqttc::v5::mqttbytes::QoS;
use rumqttc::v5::mqttbytes::v5::{LastWill, Packet};
use rumqttc::v5::{AsyncClient, Event, MqttOptions};
use twin2_messages::topics;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

struct Config {
    broker: String,
    tags: TagMap,
    name: String,
    root: String,
    epoch: Instant,
}

fn say(epoch: Instant, who: &str, what: &str) {
    println!("{:5.2}  {who}: {what}", epoch.elapsed().as_secs_f64());
}

fn options(id: &str, broker: &str) -> MqttOptions {
    let (host, port) = broker.rsplit_once(':').expect("broker: HOST:PORT");
    let mut options = MqttOptions::new(id, host, port.parse().expect("broker port"));
    options.set_keep_alive(Duration::from_secs(5));
    options
}

// ANCHOR: serve
/// The gateway: one MQTT connection to the broker on the Pi, a last will of
/// its own, and the translation of every node message it receives.
async fn serve(config: Config, stop: impl Future<Output = ()>) -> Result<()> {
    let mut gateway = Gateway::new(config.tags, config.root.as_str());
    let status = topics::status(&config.name);
    let mut options = options(&config.name, &config.broker);
    let will = LastWill::new(status.as_str(), "offline", QoS::AtLeastOnce, true, None);
    options.set_last_will(will);
    let (client, mut events) = AsyncClient::new(options, 256);
    let log = |what: &str| say(config.epoch, "gateway", what);
    tokio::pin!(stop);
    loop {
        tokio::select! {
            event = events.poll() => match event {
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    // A new session after every reconnect: subscribe again.
                    for filter in gateway.subscriptions() {
                        client.try_subscribe(filter, QoS::AtLeastOnce)?;
                    }
                    client.try_publish(status.as_str(), QoS::AtLeastOnce, true, "online")?;
                    log(&format!("connected to {}", config.broker));
                }
                Ok(Event::Incoming(Packet::Publish(publish))) => {
                    let topic = String::from_utf8_lossy(&publish.topic);
                    let handled = gateway.handle(&topic, &publish.payload, unix_now_s());
                    if let Some(note) = handled.note {
                        log(&note);
                    }
                    for out in handled.publish {
                        // Retained, as Chapter 13's values are; QoS 1, so that
                        // a bridge keeps every one while its uplink is down.
                        client.try_publish(out.topic, QoS::AtLeastOnce, true, out.payload)?;
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    // The next poll reconnects; do not spin while the
                    // broker is away.
                    log(&format!("broker: {error}"));
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            },
            _ = &mut stop => break,
        }
    }
    // Leaving cleanly discards the will, so say `offline` ourselves.
    client.try_publish(status.as_str(), QoS::AtLeastOnce, true, "offline")?;
    client.try_disconnect()?;
    let deadline = tokio::time::Instant::now() + Duration::from_millis(500);
    while let Ok(Ok(event)) = tokio::time::timeout_at(deadline, events.poll()).await {
        if let Event::Outgoing(rumqttc::Outgoing::Disconnect) = event {
            break;
        }
    }
    log("stopped");
    Ok(())
}
// ANCHOR_END: serve

/// Ctrl+C, or SIGTERM from `systemctl stop`.
async fn signalled() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut terminate = signal(SignalKind::terminate()).expect("SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

// ANCHOR: spy
/// What the plant receives, printed after `>`: statuses, every value that is
/// not good, and the temperature once a second (the node sends it twice: when it measures and
/// when it refreshes every point).
async fn spy(broker: String, epoch: Instant) -> Result<()> {
    let (client, mut events) = AsyncClient::new(options("plant-spy", &broker), 64);
    client.subscribe("plant/status/#", QoS::AtLeastOnce).await?;
    client.subscribe("plant/bench/#", QoS::AtLeastOnce).await?;
    let mut temp_shown = epoch;
    loop {
        if let Event::Incoming(Packet::Publish(publish)) = events.poll().await? {
            let topic = String::from_utf8_lossy(&publish.topic);
            let payload = String::from_utf8_lossy(&publish.payload);
            let good = payload.contains(r#""quality":"good""#);
            let temp =
                topic.ends_with("/temp") && temp_shown.elapsed().as_secs_f64() > 0.5;
            if topic.contains("/status/") || !good || temp {
                if topic.ends_with("/temp") {
                    temp_shown = Instant::now();
                }
                // Topics without the root, to keep the lines short.
                let topic = topic.trim_start_matches("plant/");
                println!("{:5.2}  > {topic} {payload}", epoch.elapsed().as_secs_f64());
            }
        }
    }
}
// ANCHOR_END: spy

// ANCHOR: demo
async fn demo() -> Result<()> {
    let epoch = Instant::now();
    let broker = start_broker()?.to_string();
    let node = SimNode::start(SimNodeConfig {
        name: "bench-1".into(),
        seed: 16,
        broker: broker.clone(),
        app: "bench-panel".into(),
        verbose: true,
        epoch,
    });
    let spy = tokio::spawn(spy(broker.clone(), epoch));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let config = Config {
        broker,
        tags: TagMap::parse(BENCH_TAGS)?,
        name: "gateway".into(),
        root: "plant".into(),
        epoch,
    };
    let at =
        |s: f64| tokio::time::sleep_until((epoch + Duration::from_secs_f64(s)).into());
    let script = async {
        at(3.0).await;
        say(epoch, "bench", "the node's reset button is pressed");
        node.restart();
        at(5.0).await;
        say(epoch, "bench", "the node's network cable is pulled");
        node.set_cable(false);
        at(6.5).await;
        say(epoch, "bench", "the cable is back");
        node.set_cable(true);
        at(8.5).await;
    };
    serve(config, script).await?;
    tokio::time::sleep(Duration::from_millis(100)).await;
    spy.abort();
    Ok(())
}
// ANCHOR_END: demo

fn main() -> std::process::ExitCode {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let mut args = std::env::args().skip(1);
    let (mut serve_mode, mut sim_node) = (false, None);
    let mut config = Config {
        broker: "127.0.0.1:1883".into(),
        tags: TagMap::default(),
        name: "gateway".into(),
        root: "plant".into(),
        epoch: Instant::now(),
    };
    let mut tags_text = BENCH_TAGS.to_string();
    while let Some(flag) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| panic!("{flag}: a value"));
        match flag.as_str() {
            "--serve" => serve_mode = true,
            "--sim-node" => sim_node = Some(value()),
            "--broker" => config.broker = value(),
            "--name" => config.name = value(),
            "--root" => config.root = value(),
            "--tags" => {
                let path = value();
                tags_text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("--tags {path}: {e}"));
            }
            _ => panic!("unknown option {flag}"),
        }
    }
    let result = runtime.block_on(async {
        if let Some(name) = sim_node {
            let _node = SimNode::start(SimNodeConfig {
                name,
                seed: 16,
                broker: config.broker.clone(),
                app: "bench-panel".into(),
                verbose: true,
                epoch: config.epoch,
            });
            signalled().await;
            Ok(())
        } else if serve_mode {
            config.tags = TagMap::parse(&tags_text)?;
            serve(config, signalled()).await
        } else {
            demo().await
        }
    });
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ch16_gateway: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
