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
use ch15_multi_user::trial::run;

fn main() -> Result<()> {
    let mut all = Vec::new();
    for (index, stack) in Stack::ALL.into_iter().enumerate() {
        all.push(run(stack, 5800 + index as u16, Duration::from_secs(5), 10)?);
    }
    print!("{:<28}", "");
    for stack in Stack::ALL {
        print!("{:>18}", stack.label());
    }
    println!();
    let row = |label: &str, cell: &dyn Fn(usize) -> String| {
        print!("{label:<28}");
        for index in 0..all.len() {
            print!("{:>18}", cell(index));
        }
        println!();
    };
    row("connected after", &|i| {
        format!("{:.2} s", all[i].connected_after.as_secs_f64())
    });
    for (s, speed) in ["1x", "10x"].into_iter().enumerate() {
        println!("speed {speed}");
        row("  updates/s", &|i| {
            format!("{:.1}", all[i].updates_per_s[s])
        });
        row("  replicon bytes/s", &|i| {
            format!("{:.0}", all[i].replication_bytes_per_s[s])
        });
        row("  bytes/s down (wire)", &|i| {
            format!("{:.0}", all[i].down_bytes_per_s[s])
        });
        row("  packets/s down", &|i| {
            format!("{:.0}", all[i].down_packets_per_s[s])
        });
        row("  bytes/s up (wire)", &|i| {
            format!("{:.0}", all[i].up_bytes_per_s[s])
        });
        row("  packets/s up", &|i| {
            format!("{:.0}", all[i].up_packets_per_s[s])
        });
    }
    row("entity mapping", &|i| {
        format!(
            "{} ({} refs)",
            if all[i].mapping.0 { "ok" } else { "BROKEN" },
            all[i].mapping.1
        )
    });
    row("viewer's pause", &|i| match &all[i].viewer_pause {
        Some(Outcome::Applied) => "applied".into(),
        Some(Outcome::Rejected(_)) => "rejected".into(),
        None => "-".into(),
    });
    row("reply after (median)", &|i| {
        all[i].reply_after.map_or("-".into(), |d| {
            format!("{:.0} ms", d.as_secs_f64() * 1000.0)
        })
    });
    row("replies before the change", &|i| {
        all[i]
            .early_replies
            .map_or("-".into(), |(n, of)| format!("{n} of {of}"))
    });
    Ok(())
}
