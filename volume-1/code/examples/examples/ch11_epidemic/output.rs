//! Output: stream the epidemic curve to a CSV file and print a report when
//! the run ends.

use std::{fs::File, path::PathBuf};

use bevy::prelude::*;

use crate::{
    metrics::TimeSeries,
    model::{SimParams, SimSet},
};

// ANCHOR: output_plugin
/// Writes one CSV row per simulated day to `path`.
pub struct CsvOutputPlugin {
    pub path: PathBuf,
}

/// The open CSV file. Wrapping it in a resource ties its lifetime to the
/// World: it is created by the plugin and lives as long as the app.
#[derive(Resource)]
struct CsvSink {
    writer: csv::Writer<File>,
    rows_written: usize,
}

impl Plugin for CsvOutputPlugin {
    fn build(&self, app: &mut App) {
        // Failing to create the output file is a configuration error: report
        // it immediately instead of after a long simulation.
        let writer = csv::Writer::from_path(&self.path)
            .unwrap_or_else(|e| panic!("cannot create {}: {e}", self.path.display()));
        app.insert_resource(CsvSink {
            writer,
            rows_written: 0,
        })
        .add_systems(PostStartup, write_new_rows)
        .add_systems(Update, write_new_rows.in_set(SimSet::Output))
        .add_systems(Last, finish_on_exit);
    }
}

/// Appends every day that has not been written yet. Rows are buffered by
/// the CSV writer, so this does not hit the disk every day.
fn write_new_rows(mut sink: ResMut<CsvSink>, series: Res<TimeSeries>) -> Result {
    let start = sink.rows_written;
    for row in &series.0[start..] {
        sink.writer.serialize(row)?;
    }
    sink.rows_written = series.0.len();
    Ok(())
}

/// Runs in `Last`, after the metrics plugin may have requested an exit in
/// `Update`: flush the file and print the summary while the World still
/// exists. (`App::run` consumes the app, so `main` cannot do it afterwards.)
fn finish_on_exit(
    mut exits: MessageReader<AppExit>,
    mut sink: ResMut<CsvSink>,
    series: Res<TimeSeries>,
    params: Res<SimParams>,
) -> Result {
    if exits.read().next().is_none() {
        return Ok(());
    }
    sink.writer.flush()?;
    let s = series.summary();
    let last = series.0.last().expect("at least day 0 is recorded");
    let reason = if last.infected == 0 {
        "no infected agents left"
    } else {
        "day limit reached"
    };
    println!("Finished after {} days ({reason}).", s.days);
    println!(
        "  peak: {} infected agents ({:.1} %) on day {}",
        s.peak_infected,
        100.0 * f64::from(s.peak_infected) / f64::from(params.population),
        s.peak_day
    );
    println!(
        "  attack rate: {:.1} % of the population was infected",
        100.0 * s.attack_rate
    );
    Ok(())
}
// ANCHOR_END: output_plugin
