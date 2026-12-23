// harness: headless timeout=180
//! The trial behind the choice of a replication stack (decision 4).
//!
//! Runs the chapter's line over `bevy_replicon` with renet2, over
//! `bevy_replicon` with quinnet, and over lightyear, each with a viewer
//! (through a relay that counts the bytes on the wire) and an operator, and
//! prints what each stack did with the same line and the same commands.
//!
//! Run with: `cargo run -p ch15-multi-user --example ch15_stack_trial`

use std::time::Duration;

use bevy::prelude::*;
use ch15_multi_user::commands::Outcome;
use ch15_multi_user::stack::Stack;
use ch15_multi_user::trial::{Results, run};

fn main() -> Result<()> {
    let all = Stack::ALL
        .into_iter()
        .zip(5800..)
        .map(|(stack, port)| run(stack, port, Duration::from_secs(5), 10))
        .collect::<Result<Vec<_>>>()?;
    print!("{:<28}", "");
    for stack in Stack::ALL {
        print!("{:>18}", stack.label());
    }
    println!();
    let row = |label: &str, cell: &dyn Fn(&Results) -> String| {
        print!("{label:<28}");
        for results in &all {
            print!("{:>18}", cell(results));
        }
        println!();
    };
    row("connected after", &|r| {
        format!("{:.2} s", r.connected_after.as_secs_f64())
    });
    for (s, speed) in ["1x", "10x"].into_iter().enumerate() {
        println!("speed {speed}");
        row("  updates/s", &|r| format!("{:.1}", r.updates_per_s[s]));
        row("  replicon bytes/s", &|r| {
            format!("{:.0}", r.replication_bytes_per_s[s])
        });
        row("  bytes/s down (wire)", &|r| {
            format!("{:.0}", r.down_bytes_per_s[s])
        });
        row("  packets/s down", &|r| {
            format!("{:.0}", r.down_packets_per_s[s])
        });
        row("  bytes/s up (wire)", &|r| {
            format!("{:.0}", r.up_bytes_per_s[s])
        });
        row("  packets/s up", &|r| {
            format!("{:.0}", r.up_packets_per_s[s])
        });
    }
    row("entity mapping", &|r| {
        format!(
            "{} ({} refs)",
            if r.mapping.0 { "ok" } else { "BROKEN" },
            r.mapping.1
        )
    });
    row("viewer's pause", &|r| match &r.viewer_pause {
        Some(Outcome::Applied) => "applied".into(),
        Some(Outcome::Rejected(_)) => "rejected".into(),
        None => "-".into(),
    });
    row("reply after (median)", &|r| {
        r.reply_after.map_or("-".into(), |d| {
            format!("{:.0} ms", d.as_secs_f64() * 1000.0)
        })
    });
    row("replies before the change", &|r| {
        r.early_replies
            .map_or("-".into(), |(n, of)| format!("{n} of {of}"))
    });
    Ok(())
}
