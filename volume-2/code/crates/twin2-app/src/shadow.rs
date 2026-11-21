//! Shadow mode (Volume 2, Chapter 17): the twin runs next to the plant and
//! compares what its model says with what the plant measures.
//!
//! The comparison is per station, on the quantity the line file states for
//! each: the cycle time. A station is in shadow when its `good_count` comes
//! from the plant, a recording (`--replay-signals`) or a device, instead of
//! from the twin's simulation. Each time that counter rises, the plant has
//! finished a good part, and the time the station worked on it, measured
//! with its `busy` signal when the plant measures that too, is compared with
//! the model's. The residual, measured minus model, is itself a signal,
//! `<station>.cycle_residual` (the mean of the last cycles), so the signal
//! panel plots it and the recorder records it.
//!
//! The model is the line file's: a part takes `mean_cycle_s` on average,
//! and a scrapped part's cycle counts toward the next good one, since the
//! plant's counter does not see it: `mean_cycle_s / (1 - scrap_rate)` of
//! work per good part.

use std::collections::VecDeque;
use std::fmt::Write as _;

use bevy::prelude::*;
use twin2_core::prelude::*;
use twin2_signals::prelude::*;

/// The residual on the panel: the mean of this many cycles.
pub const RECENT_CYCLES: usize = 20;

// ANCHOR: cycle_shadow
/// On a station in shadow: the model's cycle, and what the plant measured.
#[derive(Component, Debug, Clone)]
pub struct CycleShadow {
    /// The model's working time per good part.
    pub model_s: f64,
    /// Whether the plant measures `busy` too. If not, the whole time from
    /// one good part to the next counts as work.
    pub busy_measured: bool,
    /// The signal that carries the residual.
    pub residual: Entity,
    /// Good parts compared, and the sums of their measured times.
    pub cycles: u64,
    sum_s: f64,
    sum_sq_s: f64,
    /// The measurement in progress.
    count: Option<f64>,
    busy_since: Option<f64>,
    worked_s: f64,
    last_part_s: Option<f64>,
    recent: VecDeque<f64>,
}
// ANCHOR_END: cycle_shadow

impl CycleShadow {
    fn new(params: &StationParams, busy_measured: bool, residual: Entity) -> Self {
        let scrap = f64::from(params.scrap_rate).min(0.99);
        Self {
            model_s: f64::from(params.mean_cycle_s) / (1.0 - scrap),
            busy_measured,
            residual,
            cycles: 0,
            sum_s: 0.0,
            sum_sq_s: 0.0,
            count: None,
            busy_since: None,
            worked_s: 0.0,
            last_part_s: None,
            recent: VecDeque::new(),
        }
    }

    /// The mean measured working time per good part.
    pub fn measured_s(&self) -> f64 {
        self.sum_s / self.cycles.max(1) as f64
    }

    /// The standard error of that mean.
    pub fn standard_error_s(&self) -> f64 {
        let n = self.cycles as f64;
        if n < 2.0 {
            return f64::NAN;
        }
        let variance = (self.sum_sq_s - self.sum_s * self.sum_s / n) / (n - 1.0);
        (variance.max(0.0) / n).sqrt()
    }

    // ANCHOR: measure
    /// `busy` changed (or was read again) at `at_s`.
    fn busy(&mut self, busy: bool, at_s: f64) {
        match (busy, self.busy_since) {
            (true, None) => self.busy_since = Some(at_s),
            (false, Some(since)) => {
                self.worked_s += (at_s - since).max(0.0);
                self.busy_since = None;
            }
            _ => {}
        }
    }

    /// The counter reads `count` at `at_s`. Returns the working time per
    /// part of the parts it counted since the last reading, if this shadow
    /// saw the work on them start.
    fn counted(&mut self, count: f64, at_s: f64) -> Option<f64> {
        let before = self.count.replace(count)?;
        if count < before {
            // The counter started again (a device restarted): so do we.
            self.last_part_s = None;
            self.worked_s = 0.0;
            return None;
        }
        if count == before {
            return None;
        }
        let worked = if self.busy_measured {
            self.worked_s + self.busy_since.map_or(0.0, |s| (at_s - s).max(0.0))
        } else {
            at_s - self.last_part_s.unwrap_or(at_s)
        };
        let seen_from_start = self.last_part_s.is_some();
        self.worked_s = 0.0;
        if let Some(since) = self.busy_since.as_mut() {
            *since = at_s;
        }
        self.last_part_s = Some(at_s);
        let per_part = worked / (count - before);
        seen_from_start.then_some(per_part)
    }
    // ANCHOR_END: measure

    fn record(&mut self, per_part_s: f64) -> f64 {
        self.cycles += 1;
        self.sum_s += per_part_s;
        self.sum_sq_s += per_part_s * per_part_s;
        self.recent.push_back(per_part_s - self.model_s);
        if self.recent.len() > RECENT_CYCLES {
            self.recent.pop_front();
        }
        self.recent.iter().sum::<f64>() / self.recent.len() as f64
    }
}

/// The source entity of the shadow's own signals, the residuals.
#[derive(Resource, Debug, Clone, Copy)]
pub struct ShadowSource(pub Entity);

// ANCHOR: plugin
/// Shadow mode: every station whose `good_count` comes from the plant gets
/// a [`CycleShadow`] and a `<station>.cycle_residual` signal. Add it after
/// `TwinCorePlugin`.
pub struct ShadowPlugin;

impl Plugin for ShadowPlugin {
    fn build(&self, app: &mut App) {
        let source = app.world_mut().spawn(Name::new("shadow")).id();
        app.insert_resource(ShadowSource(source)).add_systems(
            FixedUpdate,
            (follow_stations, compare_cycles)
                .chain()
                .in_set(SignalSystems::Publish)
                .run_if(in_state(AppState::Ready)),
        );
    }
}
// ANCHOR_END: plugin

type StationRow = (
    Entity,
    &'static Name,
    &'static StationParams,
    &'static mut StationSignals,
    Option<&'static CycleShadow>,
);

// ANCHOR: follow_stations
/// Puts in shadow the stations whose counter the plant feeds, and takes
/// out of it those it no longer feeds. Signals rebuilt by the twin (a new
/// line, a loaded scenario, a changed tag map) take the residual with them,
/// and the station starts again.
fn follow_stations(
    mut commands: Commands,
    sources: Res<TwinSources>,
    shadow: Res<ShadowSource>,
    mut stations: Query<StationRow>,
    fed_by: Query<&FedBy>,
) {
    let from_plant = |signal: Entity| {
        fed_by
            .get(signal)
            .is_ok_and(|f| f.0 != sources.simulation && f.0 != shadow.0)
    };
    for (station, name, params, mut signals, watched) in &mut stations {
        match (from_plant(signals.good_count), watched) {
            (true, Some(watched)) if signals.others.contains(&watched.residual) => {}
            (true, _) => {
                let residual = spawn_signal(
                    &mut commands,
                    &residual_signal(name.as_str()),
                    station,
                    shadow.0,
                );
                signals.others.push(residual);
                let busy = from_plant(signals.busy);
                commands
                    .entity(station)
                    .insert(CycleShadow::new(params, busy, residual));
            }
            (false, Some(watched)) => {
                signals.others.retain(|&e| e != watched.residual);
                commands.entity(watched.residual).try_despawn();
                commands.entity(station).remove::<CycleShadow>();
            }
            (false, None) => {}
        }
    }
}
// ANCHOR_END: follow_stations

/// `<station>.cycle_residual`: seconds, measured minus model.
fn residual_signal(station: &str) -> Signal {
    Signal {
        tag: format!("{}.cycle_residual", station_prefix(station)),
        kind: SignalKind::Sensor,
        value: ValueKind::Number,
        unit: "s".to_string(),
        address: String::new(),
        scale: 1.0,
        offset: 0.0,
        period_s: None,
        timeout_s: None,
        deadband: 0.0,
        low: None,
        high: None,
    }
}

// ANCHOR: compare_cycles
/// `Publish`, when the step's readings are final: follows each shadowed
/// station's `busy` and `good_count`, compares every good part's working
/// time with the model, and publishes the mean residual of the last cycles
/// (applied in the next step, like any computed value).
fn compare_cycles(
    clock: Res<SignalClock>,
    mut stations: Query<(&StationSignals, &mut CycleShadow)>,
    readings: Query<&Reading>,
    mut samples: MessageWriter<Sample>,
) {
    let read = |signal: Entity| readings.get(signal).ok().filter(|r| r.has_value());
    for (signals, mut shadow) in &mut stations {
        if shadow.busy_measured
            && let Some(busy) = read(signals.busy)
        {
            shadow.busy(busy.value == Value::Bool(true), busy.at_s);
        }
        let Some(count) = read(signals.good_count) else {
            continue;
        };
        let Some(number) = count.value.as_number() else {
            continue;
        };
        if let Some(per_part_s) = shadow.counted(number, count.at_s) {
            let recent = shadow.record(per_part_s);
            samples.write(Sample {
                signal: shadow.residual,
                value: Value::Number(recent),
                at_s: count.at_s,
                arrived_s: clock.now_s,
                quality: Quality::Good,
            });
        }
    }
}
// ANCHOR_END: compare_cycles

// ANCHOR: shadow_report
/// What shadow mode found, in lines for the report: per station in shadow,
/// the good parts compared, the measured and the model's working time per
/// part, and the residual with its standard error.
pub fn shadow_report(world: &mut World) -> Vec<String> {
    let mut query = world.query::<(&Station, &Name, &CycleShadow)>();
    let mut rows: Vec<_> = query.iter(world).collect();
    if rows.is_empty() {
        return vec![
            "Shadow mode: no station's good_count comes from the plant \
             (replay a recording, or connect a device)"
                .to_string(),
        ];
    }
    rows.sort_by_key(|(station, ..)| station.index);
    let mut lines = vec![
        "Shadow mode: working time per good part, measured by the plant and \
         predicted by the model"
            .to_string(),
        format!(
            "  {:<8} {:>6} {:>9} {:>9}   {}",
            "station", "parts", "measured", "model", "residual (± standard error)"
        ),
    ];
    for (_, name, shadow) in rows {
        let mut line = String::new();
        let _ = write!(
            line,
            "  {:<8} {:>6} {:>7.2} s {:>7.2} s",
            name.as_str(),
            shadow.cycles,
            shadow.measured_s(),
            shadow.model_s,
        );
        let _ = write!(
            line,
            "   {:>+6.2} ± {:.2} s",
            shadow.measured_s() - shadow.model_s,
            shadow.standard_error_s()
        );
        if !shadow.busy_measured {
            line.push_str(" (busy not measured)");
        }
        lines.push(line);
    }
    lines
}
// ANCHOR_END: shadow_report

#[cfg(test)]
mod tests {
    use super::*;

    fn shadow(busy_measured: bool) -> CycleShadow {
        // A cycle of 50 s, and every other part scrapped.
        let station = StationConfig::new("Mill", 50.0, 0.2, 1.0, 10.0, 0.5);
        CycleShadow::new(&station.params, busy_measured, Entity::PLACEHOLDER)
    }

    #[test]
    fn the_model_counts_scrapped_cycles_toward_the_next_good_part() {
        assert_eq!(shadow(true).model_s, 100.0);
    }

    #[test]
    fn only_busy_time_is_work() {
        let mut shadow = shadow(true);
        // The first reading only sets the count: the work on this part
        // started before the shadow saw it.
        assert_eq!(shadow.counted(0.0, 0.0), None);
        shadow.busy(true, 10.0);
        shadow.busy(false, 40.0);
        // Waiting from 40 s to 70 s is not work.
        shadow.busy(true, 70.0);
        assert_eq!(shadow.counted(0.0, 80.0), None);
        // The first count after the start: its work was not seen whole.
        assert_eq!(shadow.counted(1.0, 90.0), None);
        // From 90 s on, busy all along: two parts in 60 s.
        assert_eq!(shadow.counted(3.0, 150.0), Some(30.0));
    }

    #[test]
    fn without_busy_the_time_between_parts_is_work() {
        let mut shadow = shadow(false);
        assert_eq!(shadow.counted(5.0, 0.0), None);
        assert_eq!(shadow.counted(6.0, 20.0), None);
        assert_eq!(shadow.counted(7.0, 75.0), Some(55.0));
    }

    #[test]
    fn a_counter_that_starts_again_starts_the_measurement_again() {
        let mut shadow = shadow(false);
        shadow.counted(5.0, 0.0);
        shadow.counted(6.0, 20.0);
        assert_eq!(shadow.counted(0.0, 30.0), None);
        assert_eq!(shadow.counted(1.0, 40.0), None);
        assert_eq!(shadow.counted(2.0, 90.0), Some(50.0));
    }

    #[test]
    fn the_residual_is_the_mean_of_the_recent_cycles() {
        let mut shadow = shadow(true);
        assert!(shadow.standard_error_s().is_nan());
        assert_eq!(shadow.record(110.0), 10.0);
        assert_eq!(shadow.record(90.0), 0.0);
        assert_eq!(shadow.measured_s(), 100.0);
        assert!((shadow.standard_error_s() - 10.0).abs() < 1e-12);
        // Only the last RECENT_CYCLES cycles count toward the residual.
        for _ in 0..RECENT_CYCLES {
            shadow.record(104.0);
        }
        assert_eq!(shadow.record(104.0), 4.0);
        assert_eq!(shadow.cycles, 2 + RECENT_CYCLES as u64 + 1);
    }

    #[test]
    fn without_a_shadowed_station_the_report_says_so() {
        let mut world = World::new();
        let lines = shadow_report(&mut world);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("Shadow mode: no station's good_count"));
    }
}
