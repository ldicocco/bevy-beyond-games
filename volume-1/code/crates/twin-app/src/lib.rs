//! Shared code of the `twin-app` and `twin-headless` binaries: command-line
//! options and the plain-text / CSV reports.

use std::fmt::Write as _;
use std::path::PathBuf;

use bevy::prelude::*;
use twin_core::prelude::*;

/// Command-line options (`--name value` pairs; no external parser needed).
#[derive(Debug, Clone)]
pub struct Args {
    /// Seed of the random streams.
    pub seed: u64,
    /// Headless: simulated hours to run.
    pub hours: f64,
    /// Simulation speed (simulated seconds per real second).
    pub speed: f64,
    /// Window: simulated hours to fast-forward before the first frame.
    pub warmup_hours: f64,
    /// Headless: where to write the hourly KPI table.
    pub csv: PathBuf,
    /// Headless: run in (scaled) real time with a BRP server.
    pub serve: bool,
    /// Window: name of a station to select at start-up.
    pub inspect: Option<String>,
}

impl Args {
    pub fn from_env(default_speed: f64) -> Self {
        let mut args = Args {
            seed: 42,
            hours: 8.0,
            speed: default_speed,
            warmup_hours: 2.0,
            csv: PathBuf::from("twin_kpis.csv"),
            serve: false,
            inspect: None,
        };
        let mut it = std::env::args().skip(1);
        while let Some(flag) = it.next() {
            if flag == "--serve" {
                args.serve = true;
                continue;
            }
            let value = it.next().unwrap_or_else(|| panic!("{flag} needs a value"));
            match flag.as_str() {
                "--seed" => args.seed = parse(&flag, &value),
                "--hours" => args.hours = parse(&flag, &value),
                "--speed" => args.speed = parse(&flag, &value),
                "--warmup-hours" => args.warmup_hours = parse(&flag, &value),
                "--csv" => args.csv = PathBuf::from(&value),
                "--inspect" => args.inspect = Some(value),
                _ => panic!("unknown option {flag}"),
            }
        }
        args
    }

    /// The demo line, with this run's seed.
    pub fn line_config(&self) -> LineConfig {
        LineConfig {
            seed: self.seed,
            ..default()
        }
    }
}

fn parse<T: std::str::FromStr>(flag: &str, value: &str) -> T {
    value
        .parse()
        .unwrap_or_else(|_| panic!("invalid value for {flag}: {value}"))
}

// ANCHOR: report
/// A plain-text KPI report of the current state of the twin.
pub fn kpi_report(world: &mut World) -> String {
    let kpis = world.resource::<LineKpis>().clone();
    let alarms = world.resource::<AlarmLog>().failures;
    let mut out = String::new();
    let _ = writeln!(out, "Line KPIs after {:.1} h", kpis.sim_seconds / 3600.0);
    let _ = writeln!(
        out,
        "  output        {} good, {} scrapped, {} failures",
        kpis.completed, kpis.scrapped, alarms
    );
    let _ = writeln!(
        out,
        "  throughput    {:.1} parts/h",
        kpis.throughput_per_hour
    );
    let _ = writeln!(
        out,
        "  lead time     {:.1} min (average)",
        kpis.avg_lead_time_min
    );
    let _ = writeln!(
        out,
        "  WIP           {} now, {:.2} average",
        kpis.wip, kpis.avg_wip
    );
    let _ = writeln!(out, "  line OEE      {:.1} %", kpis.line_oee * 100.0);
    // Little's law: average WIP = departure rate x average time in line,
    // i.e. (departed / T) x (time_sum / departed) = time_sum / T.
    let little = kpis.departed_time_sum_s / kpis.sim_seconds;
    let _ = writeln!(
        out,
        "  Little's law  L = {:.2}, lambda * W = {little:.2}",
        kpis.avg_wip
    );
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "{:<8} {:>6} {:>6} {:>6} {:>6} {:>6} {:>7} {:>7} {:>5}",
        "station",
        "avail",
        "perf",
        "qual",
        "OEE",
        "util",
        "starved",
        "blocked",
        "fails"
    );
    let mut query = world.query::<(&Station, &Name, &StationParams, &StationStats)>();
    let mut rows: Vec<_> = query.iter(world).collect();
    rows.sort_by_key(|(station, ..)| station.index);
    for (_, name, params, stats) in rows {
        let oee = stats.oee(params.ideal_cycle_s);
        let pct = |seconds: f64| 100.0 * seconds / stats.planned_s();
        let _ = writeln!(
            out,
            concat!(
                "{:<8} {:>5.1}% {:>5.1}% {:>5.1}% {:>5.1}%",
                " {:>5.1}% {:>6.1}% {:>6.1}% {:>5}"
            ),
            name.as_str(),
            oee.availability * 100.0,
            oee.performance * 100.0,
            oee.quality * 100.0,
            oee.overall() * 100.0,
            stats.utilization() * 100.0,
            pct(stats.starved_s),
            pct(stats.blocked_s),
            stats.failures
        );
    }
    out
}
// ANCHOR_END: report

/// The hourly history as CSV (all numeric, so no quoting is needed).
pub fn history_csv(history: &KpiHistory) -> String {
    let mut csv = String::from(concat!(
        "hour,good_in_hour,scrapped_in_hour,wip,",
        "throughput_per_hour,avg_lead_time_min,line_oee\n"
    ));
    for row in &history.hours {
        let _ = writeln!(
            csv,
            "{},{},{},{},{:.2},{:.2},{:.4}",
            row.hour,
            row.good_in_hour,
            row.scrapped_in_hour,
            row.wip,
            row.throughput_per_hour,
            row.avg_lead_time_min,
            row.line_oee
        );
    }
    csv
}
