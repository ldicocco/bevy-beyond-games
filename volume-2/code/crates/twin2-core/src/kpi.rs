//! Key performance indicators, computed from the simulation's messages and
//! per-station statistics. The KPI systems only *read* the model: they could
//! be removed without changing a single simulated part.

use bevy::prelude::*;

use crate::control::{LineRun, SimClock};
use crate::events::{PartCompleted, PartScrapped};
use crate::model::{Part, ProductionLine, StationParams, StationStats};

// ANCHOR: oee
/// Overall Equipment Effectiveness, split into its three classic factors.
#[derive(Reflect, Debug, Default, Clone, Copy, PartialEq)]
pub struct Oee {
    /// Share of planned time the station was not broken down.
    pub availability: f64,
    /// Ideal time for the parts produced / time the station was available.
    pub performance: f64,
    /// Good parts / all parts processed.
    pub quality: f64,
}

impl Oee {
    /// The product of the three factors.
    pub fn overall(&self) -> f64 {
        self.availability * self.performance * self.quality
    }
}

impl StationStats {
    /// Total simulated time accounted so far (the planned production time).
    pub fn planned_s(&self) -> f64 {
        self.starved_s + self.working_s + self.blocked_s + self.down_s
    }

    /// Share of time spent processing parts.
    pub fn utilization(&self) -> f64 {
        ratio(self.working_s, self.planned_s())
    }

    /// The station's OEE, for its design cycle time `ideal_cycle_s`.
    pub fn oee(&self, ideal_cycle_s: f32) -> Oee {
        let planned = self.planned_s();
        let available = planned - self.down_s;
        let processed = f64::from(self.good + self.scrapped);
        Oee {
            availability: ratio(available, planned),
            performance: ratio(processed * f64::from(ideal_cycle_s), available),
            quality: ratio(f64::from(self.good), processed),
        }
    }
}
// ANCHOR_END: oee

fn ratio(numerator: f64, denominator: f64) -> f64 {
    if denominator > 0.0 {
        numerator / denominator
    } else {
        0.0
    }
}

// ANCHOR: line_kpis
/// On the line entity: line-level KPIs. Raw counters plus derived values,
/// all public and reflectable so dashboards and remote clients can read
/// them directly.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component, Default)]
#[type_path = "twin"]
pub struct LineKpis {
    /// Simulated time since the current run started.
    pub sim_seconds: f64,
    pub completed: u64,
    pub scrapped: u64,
    /// Parts currently in the line (work in progress).
    pub wip: usize,
    /// Integral of WIP over time, for the time-averaged WIP.
    pub wip_area: f64,
    pub lead_time_sum_s: f64,
    /// Time in line of every part that left, good or scrapped.
    pub departed_time_sum_s: f64,
    /// Good parts that left after their due date, and by how much in all
    /// (Volume 2, Chapter 4). Older scenario files load as zero.
    #[reflect(default)]
    pub late: u64,
    #[reflect(default)]
    pub lateness_sum_s: f64,
    // Derived values, refreshed every tick:
    pub throughput_per_hour: f64,
    pub avg_lead_time_min: f64,
    pub avg_wip: f64,
    /// Good output x bottleneck ideal cycle time / elapsed time.
    pub line_oee: f64,
}
// ANCHOR_END: line_kpis

/// The simulated time since the current run started, from the line's
/// `LineKpis`; zero while there is no line yet (before the first update).
/// For code that runs a twin for a while: tests, batch runners.
pub fn run_time_s(world: &World) -> f64 {
    world
        .try_query_filtered::<&LineKpis, With<ProductionLine>>()
        .and_then(|mut lines| lines.single(world).ok().map(|kpis| kpis.sim_seconds))
        .unwrap_or(0.0)
}

/// One row per simulated hour, for reports and CSV export: what happened
/// during that hour, plus the cumulative KPIs at its end.
#[derive(Reflect, Debug, Clone)]
#[type_path = "twin"]
pub struct HourlyKpis {
    pub hour: u32,
    pub good_in_hour: u64,
    pub scrapped_in_hour: u64,
    pub wip: usize,
    pub throughput_per_hour: f64,
    pub avg_lead_time_min: f64,
    pub line_oee: f64,
}

/// On the line entity: the run's hourly rows.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component, Default)]
#[type_path = "twin"]
pub struct KpiHistory {
    pub hours: Vec<HourlyKpis>,
}

// ANCHOR: update_kpis
pub(crate) fn update_kpis(
    time: Res<Time>,
    line: Single<(&LineRun, &SimClock, &mut LineKpis)>,
    mut completed: MessageReader<PartCompleted>,
    mut scrapped: MessageReader<PartScrapped>,
    parts: Query<(), With<Part>>,
    stations: Query<&StationParams>,
) {
    let (run, clock, mut kpis) = line.into_inner();
    for done in completed.read() {
        kpis.completed += 1;
        kpis.lead_time_sum_s += done.lead_time_s;
        kpis.departed_time_sum_s += done.lead_time_s;
        if done.late_s > 0.0 {
            kpis.late += 1;
            kpis.lateness_sum_s += done.late_s;
        }
    }
    for scrap in scrapped.read() {
        kpis.scrapped += 1;
        kpis.departed_time_sum_s += scrap.time_in_line_s;
    }
    // Spawns and despawns of this tick were applied at the sync point that
    // Bevy inserted before this system, so counting entities is exact.
    kpis.wip = parts.iter().count();
    kpis.wip_area += kpis.wip as f64 * time.delta_secs_f64();
    // The model's clock, counted from the start of the run: a rebuilt line
    // starts at 0, and a paused line's time stands still.
    kpis.sim_seconds = clock.now_s - run.started_at_s;

    let hours = kpis.sim_seconds / 3600.0;
    let bottleneck_ideal_s = stations
        .iter()
        .map(|params| f64::from(params.ideal_cycle_s))
        .fold(0.0, f64::max);
    kpis.throughput_per_hour = ratio(kpis.completed as f64, hours);
    kpis.avg_lead_time_min = ratio(kpis.lead_time_sum_s, kpis.completed as f64) / 60.0;
    kpis.avg_wip = ratio(kpis.wip_area, kpis.sim_seconds);
    kpis.line_oee = ratio(kpis.completed as f64 * bottleneck_ideal_s, kpis.sim_seconds);
}
// ANCHOR_END: update_kpis

/// Appends a row to the history whenever a full simulated hour has passed.
/// Everything it needs is on the line, so a new run, a new line, starts a
/// new history.
pub(crate) fn record_history(line: Single<(&LineKpis, &mut KpiHistory)>) {
    let (kpis, mut history) = line.into_inner();
    let hour = (kpis.sim_seconds / 3600.0).floor() as u32;
    if hour as usize > history.hours.len() {
        let good_before: u64 = history.hours.iter().map(|row| row.good_in_hour).sum();
        let scrapped_before: u64 =
            history.hours.iter().map(|row| row.scrapped_in_hour).sum();
        history.hours.push(HourlyKpis {
            hour,
            good_in_hour: kpis.completed - good_before,
            scrapped_in_hour: kpis.scrapped - scrapped_before,
            wip: kpis.wip,
            throughput_per_hour: kpis.throughput_per_hour,
            avg_lead_time_min: kpis.avg_lead_time_min,
            line_oee: kpis.line_oee,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oee_matches_hand_calculation() {
        // 8 h shift, 48 min down, 400 parts at 60 s ideal cycle, 8 scrapped.
        let stats = StationStats {
            working_s: 6.0 * 3600.0,
            starved_s: 1.2 * 3600.0,
            down_s: 0.8 * 3600.0,
            good: 392,
            scrapped: 8,
            ..default()
        };
        let oee = stats.oee(60.0);
        assert!((oee.availability - 0.9).abs() < 1e-9);
        assert!((oee.performance - 400.0 * 60.0 / (7.2 * 3600.0)).abs() < 1e-9);
        assert!((oee.quality - 0.98).abs() < 1e-9);
        // OEE simplifies to good parts x ideal cycle / planned time.
        assert!((oee.overall() - 392.0 * 60.0 / (8.0 * 3600.0)).abs() < 1e-9);
    }

    #[test]
    fn empty_stats_do_not_divide_by_zero() {
        assert_eq!(StationStats::default().oee(30.0), Oee::default());
    }
}
