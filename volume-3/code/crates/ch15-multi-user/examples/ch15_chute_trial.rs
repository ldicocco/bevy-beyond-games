// harness: headless timeout=120
//! Physics on a client: snapping to updates, a hand-written snapshot buffer
//! over Replicon, and lightyear's interpolation, against the server's truth.
//!
//! Run with: `cargo run -p ch15-multi-user --example ch15_chute_trial`

use bevy::prelude::*;
use ch15_multi_user::chute_trial::{Method, run};

fn main() -> Result<()> {
    println!(
        "{:<20}{:>10}{:>13}{:>13}{:>10}",
        "method", "delay", "mean error", "95 % below", "frozen"
    );
    for (method, port) in Method::ALL.into_iter().zip(5810..) {
        let f = run(method, port, 12.0)?;
        println!(
            "{:<20}{:>7.0} ms{:>10.1} mm{:>10.1} mm{:>8.0} %",
            method.label(),
            f.delay.as_secs_f64() * 1000.0,
            f.mean_error * 1000.0,
            f.p95_error * 1000.0,
            f.frozen * 100.0,
        );
    }
    Ok(())
}
