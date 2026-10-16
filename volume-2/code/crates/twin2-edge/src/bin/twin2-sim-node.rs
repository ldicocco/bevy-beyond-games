// harness: build-only
//! Chapter 14's station node, simulated, publishing through a broker as the
//! ESP32 at the Mill would: for trying the edge twin without a board. It
//! runs the firmware's own logic (`twin2-node-logic`) on a simulated station,
//! with its MQTT topics under `plant` and its last will.
//!
//! It needs a broker, so the book's checks only build it; the crate's test
//! runs it against one.
//!
//! Run with: `cargo run -p twin2-edge --bin twin2-sim-node -- --broker
//! 127.0.0.1:1883`
//! Options: `--name NAME` (default `line1-mill`), `--seed N`, `--for SECONDS`
//! (stop by itself; otherwise Ctrl+C or SIGTERM).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use twin2_protocols::Topics;
use twin2_protocols::node::sim::{SimLink, SimNodeConfig, SimStationNode};

fn main() -> std::process::ExitCode {
    let (mut name, mut broker, mut seed, mut run_for) =
        ("line1-mill".to_string(), None, 14, None);
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .unwrap_or_else(|| panic!("{flag} needs a value"));
        match flag.as_str() {
            "--name" => name = value,
            "--broker" => broker = Some(value),
            "--seed" => seed = value.parse().expect("--seed: a number"),
            "--for" => {
                run_for = Some(Duration::from_secs_f64(
                    value.parse().expect("--for: seconds"),
                ))
            }
            _ => panic!("unknown option {flag}"),
        }
    }
    let Some(broker) = broker else {
        eprintln!("twin2-sim-node needs --broker HOST:PORT");
        return std::process::ExitCode::FAILURE;
    };
    let (host, port) = broker.rsplit_once(':').expect("--broker: HOST:PORT");
    let link = SimLink::Mqtt {
        host: host.to_string(),
        port: port.parse().expect("--broker: a port"),
        topics: Topics::new("plant"),
    };
    let stop = Arc::new(AtomicBool::new(false));
    let signalled = stop.clone();
    ctrlc::set_handler(move || signalled.store(true, Ordering::Relaxed))
        .expect("signal handler");
    let node = SimStationNode::start(SimNodeConfig {
        seed,
        link,
        ..SimNodeConfig::new(name.clone())
    });
    println!("{name}: simulated station node, publishing through {broker}");
    let started = Instant::now();
    let mut shown = 0;
    while !stop.load(Ordering::Relaxed) && run_for.is_none_or(|d| started.elapsed() < d)
    {
        std::thread::sleep(Duration::from_millis(100));
        let parts = node.parts();
        if parts != shown {
            shown = parts;
            println!(
                "{:7.1} s  {name}: {parts} good parts",
                started.elapsed().as_secs_f64()
            );
        }
    }
    // Dropping the node ends it without a goodbye: the broker publishes its
    // last will, as for a board that loses power.
    drop(node);
    println!("{name}: stopped");
    std::process::ExitCode::SUCCESS
}
