//! Shared code of the `twin-app` and `twin-headless` binaries: command-line
//! options and the plain-text / CSV reports.

use std::fmt::{self, Write as _};
use std::path::PathBuf;
use std::str::FromStr;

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
    /// Reads the options from the command line. Invalid options end the
    /// program with a message and exit status 2.
    pub fn from_env(default_speed: f64) -> Self {
        Self::parse(std::env::args().skip(1), default_speed).unwrap_or_else(|error| {
            eprintln!("error: {error}");
            std::process::exit(2)
        })
    }

    /// Parses `--name value` pairs and the `--serve` switch.
    pub fn parse(
        args: impl IntoIterator<Item = String>,
        default_speed: f64,
    ) -> Result<Self, String> {
        let mut parsed = Self {
            seed: 42,
            hours: 8.0,
            speed: default_speed,
            warmup_hours: 2.0,
            csv: PathBuf::from("twin_kpis.csv"),
            serve: false,
            inspect: None,
        };
        let mut args = args.into_iter();
        while let Some(flag) = args.next() {
            if flag == "--serve" {
                parsed.serve = true;
                continue;
            }
            let value = args.next().ok_or_else(|| format!("{flag} needs a value"))?;
            match flag.as_str() {
                "--seed" => parsed.seed = parse_value(&flag, &value)?,
                "--hours" => parsed.hours = parse_value(&flag, &value)?,
                "--speed" => parsed.speed = parse_value(&flag, &value)?,
                "--warmup-hours" => parsed.warmup_hours = parse_value(&flag, &value)?,
                "--csv" => parsed.csv = PathBuf::from(value),
                "--inspect" => parsed.inspect = Some(value),
                _ => return Err(format!("unknown option {flag}")),
            }
        }
        Ok(parsed)
    }

    /// The demo line, with this run's seed.
    pub fn line_config(&self) -> LineConfig {
        LineConfig {
            seed: self.seed,
            ..default()
        }
    }
}

fn parse_value<T: FromStr>(flag: &str, value: &str) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| format!("invalid value for {flag}: {value}"))
}

// ANCHOR: report
/// A plain-text KPI report of the current state of the twin.
pub fn kpi_report(world: &mut World) -> String {
    let mut out = String::new();
    write_kpi_report(&mut out, world).expect("writing to a String cannot fail");
    out
}

fn write_kpi_report(out: &mut String, world: &mut World) -> fmt::Result {
    let kpis = world.resource::<LineKpis>().clone();
    let alarms = world.resource::<AlarmLog>().failures;
    writeln!(out, "Line KPIs after {:.1} h", kpis.sim_seconds / 3600.0)?;
    writeln!(
        out,
        "  output        {} good, {} scrapped, {} failures",
        kpis.completed, kpis.scrapped, alarms
    )?;
    writeln!(
        out,
        "  throughput    {:.1} parts/h",
        kpis.throughput_per_hour
    )?;
    writeln!(
        out,
        "  lead time     {:.1} min (average)",
        kpis.avg_lead_time_min
    )?;
    writeln!(
        out,
        "  WIP           {} now, {:.2} average",
        kpis.wip, kpis.avg_wip
    )?;
    writeln!(out, "  line OEE      {:.1} %", kpis.line_oee * 100.0)?;
    // Little's law: average WIP = departure rate x average time in line,
    // i.e. (departed / T) x (time_sum / departed) = time_sum / T.
    let little = kpis.departed_time_sum_s / kpis.sim_seconds;
    writeln!(
        out,
        "  Little's law  L = {:.2}, lambda * W = {little:.2}",
        kpis.avg_wip
    )?;
    writeln!(out)?;
    writeln!(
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
    )?;
    let mut query = world.query::<(&Station, &Name, &StationParams, &StationStats)>();
    let mut rows: Vec<_> = query.iter(world).collect();
    rows.sort_by_key(|(station, ..)| station.index);
    for (_, name, params, stats) in rows {
        let oee = stats.oee(params.ideal_cycle_s);
        let pct = |seconds: f64| 100.0 * seconds / stats.planned_s();
        writeln!(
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
        )?;
    }
    Ok(())
}
// ANCHOR_END: report

/// The hourly history as CSV (all numeric, so no quoting is needed).
pub fn history_csv(history: &KpiHistory) -> String {
    let mut csv = String::from(concat!(
        "hour,good_in_hour,scrapped_in_hour,wip,",
        "throughput_per_hour,avg_lead_time_min,line_oee\n"
    ));
    for row in &history.hours {
        writeln!(
            csv,
            "{},{},{},{},{:.2},{:.2},{:.4}",
            row.hour,
            row.good_in_hour,
            row.scrapped_in_hour,
            row.wip,
            row.throughput_per_hour,
            row.avg_lead_time_min,
            row.line_oee
        )
        .expect("writing to a String cannot fail");
    }
    csv
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::state::app::StatesPlugin;

    use super::*;

    fn parse(command_line: &str) -> Result<Args, String> {
        Args::parse(command_line.split_whitespace().map(String::from), 10.0)
    }

    #[test]
    fn options_override_the_defaults() {
        let defaults = parse("").unwrap();
        assert_eq!(
            (defaults.seed, defaults.hours, defaults.speed),
            (42, 8.0, 10.0)
        );
        assert!(!defaults.serve && defaults.inspect.is_none());

        let args = parse("--seed 7 --serve --hours 1.5 --csv out.csv --inspect Mill");
        let args = args.unwrap();
        assert_eq!((args.seed, args.hours, args.serve), (7, 1.5, true));
        assert_eq!(args.csv, PathBuf::from("out.csv"));
        assert_eq!(args.inspect.as_deref(), Some("Mill"));
        assert_eq!(args.line_config().seed, 7);
    }

    #[test]
    fn invalid_options_are_reported() {
        assert_eq!(parse("--seed").unwrap_err(), "--seed needs a value");
        assert_eq!(
            parse("--hours eight").unwrap_err(),
            "invalid value for --hours: eight"
        );
        assert_eq!(parse("--fast 1").unwrap_err(), "unknown option --fast");
    }

    #[test]
    fn history_csv_has_a_header_and_one_line_per_hour() {
        let history = KpiHistory {
            hours: vec![HourlyKpis {
                hour: 1,
                good_in_hour: 52,
                scrapped_in_hour: 2,
                wip: 12,
                throughput_per_hour: 52.0,
                avg_lead_time_min: 8.456,
                line_oee: 0.71499,
            }],
        };
        let csv = history_csv(&history);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("hour,good_in_hour,"));
        assert_eq!(lines[1], "1,52,2,12,52.00,8.46,0.7150");
    }

    #[test]
    fn the_report_lists_the_stations_in_line_order() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, TwinCorePlugin::default()));
        app.update(); // runs Startup: spawns the line
        fast_forward(app.world_mut(), Duration::from_secs(3600));

        let report = kpi_report(app.world_mut());
        assert!(report.starts_with("Line KPIs after 1.0 h\n"));
        let stations: Vec<&str> = report
            .lines()
            .skip_while(|line| !line.starts_with("station"))
            .skip(1)
            .filter_map(|line| line.split_whitespace().next())
            .collect();
        assert_eq!(stations, ["Saw", "Mill", "Drill", "Wash", "Inspect"]);
    }
}
