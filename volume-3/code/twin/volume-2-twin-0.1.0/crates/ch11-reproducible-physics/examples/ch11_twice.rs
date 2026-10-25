// harness: headless timeout=300
//! Is a physics simulation reproducible, and what breaks it? One minute of
//! the chapter's belt scene, run again and again, compared by a hash of
//! every part's state: twice; with the steps sliced into updates
//! differently; with the static scene spawned in another order; on one
//! compute thread; with a noisy sensor on a stream of its own or on the
//! feeder's; with two systems that change the parts' velocities, in either
//! order and without an order.
//!
//! The cargo feature `enhanced-determinism` switches on Avian's feature of
//! that name: compare the hashes and the time of both builds.
//!
//! Run with: `cargo run -p ch11-reproducible-physics --example ch11_twice`
//! and `cargo run -p ch11-reproducible-physics --example ch11_twice
//! --features enhanced-determinism`

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::tasks::{ComputeTaskPool, TaskPoolBuilder};
use ch11_reproducible_physics::{
    BeltScene, Feeder, Pair, SensorStream, Station, Variant, headless_app, run_for,
    state_hash,
};

const SECONDS: f64 = 60.0;

struct Run {
    hash: u64,
    released: u32,
    taken: u32,
    time: Duration,
}

// ANCHOR: run
fn run(variant: Variant, steps_per_update: u32) -> Run {
    let mut app = headless_app();
    app.add_plugins(BeltScene(variant));
    app.finish();
    app.cleanup();
    let start = Instant::now();
    run_for(&mut app, SECONDS, steps_per_update);
    let time = start.elapsed();
    let world = app.world_mut();
    Run {
        hash: state_hash(world),
        released: world.resource::<Feeder>().released,
        taken: world.resource::<Station>().taken,
        time,
    }
}
// ANCHOR_END: run

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // ANCHOR: threads
    // A child process of the experiment below: the same run on one compute
    // thread. The task pools are global, so the parent cannot change them
    // for one run; the apps' `TaskPoolPlugin` keeps a pool that exists.
    if args.iter().any(|a| a == "--one-thread") {
        ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(1).build());
        println!("{:016x}", run(Variant::default(), 1).hash);
        return;
    }
    // ANCHOR_END: threads
    let base = run(Variant::default(), 1);
    println!(
        "-- one minute of the belt scene ({} parts released, {} taken), as a hash",
        base.released, base.taken
    );
    let report = |label: &str, hash: u64| {
        let verdict = if hash == base.hash { "same" } else { "DIFFERS" };
        println!("  {label:<44} {hash:016x}  {verdict}");
    };
    report("run 1, one step per update", base.hash);
    let mut times = vec![base.time];
    for (label, steps) in [
        ("run 2, one step per update", 1),
        ("7 steps per update", 7),
        ("64 steps per update", 64),
    ] {
        let again = run(Variant::default(), steps);
        times.push(again.time);
        report(label, again.hash);
    }
    let reversed = Variant {
        reversed: true,
        ..default()
    };
    report(
        "the static scene spawned in reverse order",
        run(reversed, 1).hash,
    );
    let threads = ComputeTaskPool::get().thread_num();
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--one-thread")
        .output()
        .expect("the program runs itself");
    let child = String::from_utf8_lossy(&child.stdout);
    let one = u64::from_str_radix(child.trim(), 16).expect("a hash");
    report(&format!("1 compute thread instead of {threads}"), one);
    for (label, stream) in [
        ("a noisy sensor with a stream of its own", SensorStream::Own),
        (
            "a noisy sensor on the feeder's stream",
            SensorStream::Feeders,
        ),
    ] {
        let variant = Variant {
            sensor: Some(stream),
            ..default()
        };
        report(label, run(variant, 1).hash);
    }
    // ANCHOR: pair
    let mut hashes = Vec::new();
    for (label, pair) in [
        ("nudge, then cap the speed", Pair::NudgeFirst),
        ("cap the speed, then nudge", Pair::CapFirst),
        ("both, no order, nudge written first", Pair::Unordered(true)),
        ("both, no order, cap written first", Pair::Unordered(false)),
    ] {
        let variant = Variant {
            pair: Some(pair),
            ..default()
        };
        let hash = run(variant, 1).hash;
        hashes.push(hash);
        report(label, hash);
    }
    // ANCHOR_END: pair
    let ran = |hash: u64| match hashes.iter().position(|h| *h == hash) {
        Some(0) => "nudge first",
        Some(1) => "cap first",
        _ => "neither",
    };
    println!(
        "  (without an order, the schedule ran {} and {})",
        ran(hashes[2]),
        ran(hashes[3])
    );
    times.sort();
    println!(
        "enhanced-determinism: {}; a minute in {:.0} ms (median of 4 runs)",
        if cfg!(feature = "enhanced-determinism") {
            "on"
        } else {
            "off"
        },
        times[times.len() / 2].as_secs_f64() * 1000.0
    );
}
