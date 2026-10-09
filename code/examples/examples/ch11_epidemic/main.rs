// harness: headless
//! Agent-based SIR epidemic on a grid: a headless, deterministic simulation
//! that writes its epidemic curve to a CSV file.
//!
//! Demonstrates: a simulation split into plugins (model, dynamics, metrics,
//! output), per-agent seeded RNG streams that make `par_iter_mut`
//! reproducible, a resource used as a spatial index, ending a headless run
//! with `AppExit`, CSV export.
//!
//! Run with: `cargo run --example ch11_epidemic`
//! (add `-- --well-mixed` to let agents jump to random cells every day)

mod dynamics;
mod metrics;
mod model;
mod output;

use bevy::prelude::*;

use dynamics::DynamicsPlugin;
use metrics::MetricsPlugin;
use model::{Mobility, ModelPlugin, SimParams};
use output::CsvOutputPlugin;

// ANCHOR: main
fn main() -> anyhow::Result<()> {
    let mobility = if std::env::args().any(|arg| arg == "--well-mixed") {
        Mobility::WellMixed
    } else {
        Mobility::RandomWalk
    };
    let params = SimParams {
        seed: 42,
        grid_width: 100,
        grid_height: 100,
        population: 10_000,
        initial_infected: 20,
        infection_probability: 0.25,
        mean_infectious_days: 8.0,
        mobility,
        max_days: 730,
    };
    let csv_path = std::env::temp_dir().join("ch11_epidemic.csv");

    println!(
        "SIR on a {}x{} grid: {} agents ({:?}), p = {}, \
         infectious for {} days on average, seed {}",
        params.grid_width,
        params.grid_height,
        params.population,
        params.mobility,
        params.infection_probability,
        params.mean_infectious_days,
        params.seed
    );

    // The composition root: Bevy's minimal headless plugins plus our four
    // simulation plugins. `run()` loops until a system sends `AppExit`.
    let exit = App::new()
        .add_plugins(MinimalPlugins)
        .add_plugins((
            ModelPlugin { params },
            DynamicsPlugin,
            MetricsPlugin,
            CsvOutputPlugin {
                path: csv_path.clone(),
            },
        ))
        .run();
    anyhow::ensure!(exit.is_success(), "simulation failed: {exit:?}");

    // The CSV file is the run's only artifact; read it back like any
    // downstream tool (a notebook, a spreadsheet) would.
    let csv = std::fs::read_to_string(&csv_path)?;
    println!(
        "Wrote {} rows to {}",
        csv.lines().count() - 1,
        csv_path.display()
    );
    println!("First rows:");
    for line in csv.lines().take(5) {
        println!("  {line}");
    }
    print_curve(&csv)?;
    Ok(())
}
// ANCHOR_END: main

/// Prints the number of infected agents every 21 days as a text bar chart.
fn print_curve(csv: &str) -> anyhow::Result<()> {
    let mut reader = csv::Reader::from_reader(csv.as_bytes());
    let rows: Vec<(u32, u32)> = reader
        .records()
        .map(|record| {
            let record = record?;
            Ok((record[0].parse()?, record[2].parse()?))
        })
        .collect::<anyhow::Result<_>>()?;
    let peak = rows
        .iter()
        .map(|&(_, infected)| infected)
        .max()
        .unwrap_or(1);
    println!("Infected agents over time:");
    for &(day, infected) in rows.iter().step_by(21) {
        let bar = "#".repeat((50 * infected / peak.max(1)) as usize);
        println!("  day {day:>3} {infected:>5} {bar}");
    }
    Ok(())
}
