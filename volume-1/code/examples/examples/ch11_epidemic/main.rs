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

#[cfg(test)]
mod tests {
    use super::*;
    use metrics::{DailyCounts, TimeSeries};

    const POPULATION: u32 = 400;

    /// A small epidemic, run to the end without the CSV output.
    fn epidemic_curve(seed: u64) -> Vec<DailyCounts> {
        let params = SimParams {
            seed,
            grid_width: 20,
            grid_height: 20,
            population: POPULATION,
            initial_infected: 5,
            infection_probability: 0.25,
            mean_infectious_days: 8.0,
            mobility: Mobility::RandomWalk,
            max_days: 200,
        };
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_plugins((
            ModelPlugin { params },
            DynamicsPlugin,
            MetricsPlugin,
        ));
        app.finish();
        app.cleanup();
        while app.should_exit().is_none() {
            app.update();
        }
        app.world_mut()
            .remove_resource::<TimeSeries>()
            .expect("MetricsPlugin adds the time series")
            .0
    }

    #[test]
    fn same_seed_gives_the_same_curve_despite_par_iter_mut() {
        let curve = epidemic_curve(7);
        assert_eq!(curve, epidemic_curve(7));
        assert_ne!(curve, epidemic_curve(8));
    }

    #[test]
    fn agents_only_move_from_s_to_i_to_r() {
        let curve = epidemic_curve(7);
        for (day, counts) in curve.iter().enumerate() {
            assert_eq!(counts.day as usize, day);
            let total = counts.susceptible + counts.infected + counts.recovered;
            assert_eq!(total, POPULATION, "{counts:?}");
        }
        for pair in curve.windows(2) {
            assert!(pair[1].susceptible <= pair[0].susceptible, "{pair:?}");
            assert!(pair[1].recovered >= pair[0].recovered, "{pair:?}");
        }
    }
}
