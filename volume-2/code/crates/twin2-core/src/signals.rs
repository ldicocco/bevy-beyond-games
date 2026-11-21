//! The twin's signal layer (Volume 2, Chapter 6; refactoring 9 of the plan
//! of this series): every station and every belt gets its sensors and
//! actuators as entities of `twin2-signals`, fed by the simulation, and
//! stations whose rules are `external` take their decisions from them.
//!
//! - **Standard signals.** Every station has the same set, named after it
//!   (`mill.busy`, `mill.load`, ...), and every belt has three, named after
//!   the station it feeds (`drill.infeed_arrived`, ...). The plant's tag map
//!   configures them (addresses, periods, limits) and adds others, such as
//!   process values the model computes (`mill.spindle_temp`) or signals a
//!   device will feed. [`twin_tag_map`] merges the two.
//! - **One step.** The signal sets of `twin2-signals` run before the tick:
//!   sensors are measured on the plant as the previous tick left it, the
//!   control logic decides, and its commands reach the plant in this tick,
//!   as in a PLC's scan (read inputs, run the program, write outputs).
//! - **External stations.** [`dispatch_over_signals`] and
//!   [`service_over_signals`] answer the plant's questions from the
//!   commands that reached a station's `load` and `service` actuators;
//!   `twin2-control` routes `external` stations to them. Who writes those
//!   commands is the line's [`SignalProgram`]: the twin's own program, or a
//!   controller outside (Chapters 13 and 19).
//! - **Derived data.** Signals are rebuilt whenever stations appear (a new
//!   line, a rebuild, a loaded scenario) or the tag map changes, and they
//!   are never saved: a loaded scenario gets fresh signals.

use bevy::prelude::*;
use twin2_signals::prelude::*;
use twin2_signals::tags::Problems;

use crate::SimSystems;
use crate::config::{LineConfig, SignalProgram};
use crate::control::{AppState, SimClock};
use crate::decisions::*;
use crate::model::*;

// ANCHOR: standard_signals
// ANCHOR: suffixes
/// The suffixes of the standard signals. A station's tags are its name in
/// lower case, spaces as `_`, a dot, and one of these: `mill.busy`.
pub mod suffix {
    /// Sensor: the station holds a part (working, finished or broken down).
    pub const PART_PRESENT: &str = "part_present";
    /// Sensor: the station is processing a part.
    pub const BUSY: &str = "busy";
    /// Sensor: a finished part waits for room on the next belt.
    pub const BLOCKED: &str = "blocked";
    /// Sensor: the station is broken down.
    pub const FAULT: &str = "fault";
    /// Sensor: the station is in preventive maintenance.
    pub const MAINTENANCE: &str = "maintenance";
    /// Sensor: good parts finished so far, a counter.
    pub const GOOD_COUNT: &str = "good_count";
    /// Actuator: the station may load the next part that has arrived.
    pub const LOAD: &str = "load";
    /// Actuator: the station should stop for preventive maintenance when it
    /// next asks (once per operating hour).
    pub const SERVICE: &str = "service";
    /// Sensor on the belt into the station: a part has reached its end
    /// (the light barrier in front of the station).
    pub const INFEED_ARRIVED: &str = "infeed_arrived";
    /// Sensor on that belt: it is full.
    pub const INFEED_FULL: &str = "infeed_full";
    /// Sensor on that belt: parts on it, a counter.
    pub const INFEED_COUNT: &str = "infeed_count";
}
// ANCHOR_END: suffixes

/// The tag prefix of a station: its name in lower case, spaces as `_`.
pub fn station_prefix(name: &str) -> String {
    name.trim().to_lowercase().replace(' ', "_")
}

/// The standard signals of the station at `index` in the line, with
/// Modbus-style default addresses in blocks per station: discrete inputs
/// `di:8i` to `di:8i+6`, coils `coil:2i` and `coil:2i+1`, input registers
/// `ir:4i` (a 32-bit counter) and `ir:4i+2`.
pub fn standard_rows(index: usize, station: &str, has_infeed: bool) -> Vec<TagRow> {
    use SignalKind::{Actuator, Sensor};
    use suffix::*;
    let prefix = station_prefix(station);
    let row = |name: &str, kind, unit: &str, address: String| TagRow {
        tag: format!("{prefix}.{name}"),
        station: station.to_string(),
        kind,
        unit: unit.to_string(),
        address,
        scale: None,
        offset: None,
        period_s: None,
        // The actuators' feedback follows within a step.
        timeout_s: (kind == Actuator).then_some(5.0),
        deadband: None,
        low: None,
        high: None,
    };
    let di = |k: usize| format!("di:{}", 8 * index + k);
    let mut rows = vec![
        row(PART_PRESENT, Sensor, "bool", di(0)),
        row(BUSY, Sensor, "bool", di(1)),
        row(BLOCKED, Sensor, "bool", di(2)),
        row(FAULT, Sensor, "bool", di(3)),
        row(MAINTENANCE, Sensor, "bool", di(4)),
        row(GOOD_COUNT, Sensor, "count", format!("ir:{}:u32", 4 * index)),
        row(LOAD, Actuator, "bool", format!("coil:{}", 2 * index)),
        row(SERVICE, Actuator, "bool", format!("coil:{}", 2 * index + 1)),
    ];
    if has_infeed {
        rows.push(row(INFEED_ARRIVED, Sensor, "bool", di(5)));
        rows.push(row(INFEED_FULL, Sensor, "bool", di(6)));
        rows.push(row(
            INFEED_COUNT,
            Sensor,
            "count",
            format!("ir:{}", 4 * index + 2),
        ));
    }
    rows
}
// ANCHOR_END: standard_signals

// ANCHOR: twin_tag_map
/// The twin's tag map: the standard signals of every station and belt, each
/// replaced by the plant's row of the same tag if it has one, followed by
/// the plant's other rows. Reports every problem: a row that changes what a
/// standard signal is, or takes another signal's default address.
pub fn twin_tag_map(config: &LineConfig, file: &[TagRow]) -> Result<TagMap, Problems> {
    let mut problems = match TagMap::new(file) {
        Ok(_) => Vec::new(),
        Err(Problems(problems)) => problems,
    };
    let mut rows: Vec<TagRow> = config
        .stations
        .iter()
        .enumerate()
        .flat_map(|(index, station)| standard_rows(index, &station.name, index > 0))
        .collect();
    let standard = rows.len();
    for (line, row) in file.iter().enumerate() {
        let at = format!("line {} (`{}`)", line + 2, row.tag);
        if !config.stations.iter().any(|s| s.name == row.station) {
            problems.push(format!("{at}: unknown station `{}`", row.station));
        }
        match rows[..standard].iter_mut().find(|r| r.tag == row.tag) {
            Some(default) => {
                let binary = |r: &TagRow| r.unit == "bool";
                if (default.kind, binary(default)) != (row.kind, binary(row)) {
                    problems.push(format!(
                        "{at}: a standard signal of the twin, a {:?} in `{}`",
                        default.kind, default.unit
                    ));
                }
                *default = row.clone();
            }
            None => rows.push(row.clone()),
        }
    }
    // A file row may take an address that a standard signal it does not
    // replace uses by default.
    for row in file {
        let taken = rows
            .iter()
            .find(|r| r.address == row.address && r.tag != row.tag);
        if let Some(other) = taken {
            problems.push(format!(
                "`{}`: address `{}` is `{}`'s; choose another",
                row.tag, row.address, other.tag
            ));
        }
    }
    if !problems.is_empty() {
        problems.dedup();
        return Err(Problems(problems));
    }
    TagMap::new(&rows)
}
// ANCHOR_END: twin_tag_map

// ANCHOR: components
/// On a station: its standard signals, and the others its tag map gives
/// it. Rebuilt with the signals; never saved.
#[derive(Component, Debug, Clone)]
pub struct StationSignals {
    pub part_present: Entity,
    pub busy: Entity,
    pub blocked: Entity,
    pub fault: Entity,
    pub maintenance: Entity,
    pub good_count: Entity,
    pub load: Entity,
    pub service: Entity,
    /// Process values the model computes, and signals only a device feeds.
    pub others: Vec<Entity>,
}

/// On a belt: the signals of the station's infeed.
#[derive(Component, Debug, Clone, Copy)]
pub struct InfeedSignals {
    pub arrived: Entity,
    pub full: Entity,
    pub count: Entity,
}

/// On a signal the model computes from a station's state: which quantity.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq, Eq)]
#[reflect(Component)]
pub enum ProcessValue {
    /// `<station>.spindle_temp`, degC: warms while the station works.
    SpindleTemperature,
    /// `<station>.spindle_speed`, rpm: turns while the station works.
    SpindleSpeed,
    /// `<station>.tank_temp`, degC: a heated bath that cools while the
    /// station is down.
    BathTemperature,
}

/// The systems that keep the twin's signals in step with its line before
/// `SignalSystems::Acquire`: build missing signals, follow the model's clock,
/// measure the plant. Order your own systems that touch signals after it.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TwinSignalsSync;

/// The source entity of the twin's simulation.
#[derive(Resource, Debug, Clone, Copy)]
pub struct TwinSources {
    pub simulation: Entity,
}

/// The controllers that answer an `external` station's questions from its
/// signals. `twin2-control` puts them in its `ExternalControllers`.
#[derive(Resource, Debug, Clone, Copy)]
pub struct SignalControllers {
    pub dispatch: Controller<Dispatch>,
    pub service: Controller<Service>,
}
// ANCHOR_END: components

impl ProcessValue {
    fn for_suffix(suffix: &str) -> Option<Self> {
        match suffix {
            "spindle_temp" => Some(Self::SpindleTemperature),
            "spindle_speed" => Some(Self::SpindleSpeed),
            "tank_temp" => Some(Self::BathTemperature),
            _ => None,
        }
    }

    /// The value at the start of a run.
    fn initial(self) -> f64 {
        match self {
            Self::SpindleTemperature => 25.0,
            Self::SpindleSpeed => 0.0,
            Self::BathTemperature => 60.0,
        }
    }

    /// How a real transmitter of this quantity falls short of perfect.
    fn imperfections(self) -> Imperfections {
        match self {
            Self::SpindleTemperature | Self::BathTemperature => Imperfections {
                noise_sd: 0.3,
                resolution: 0.1,
                dropout: 0.001,
                ..Imperfections::IDEAL
            },
            Self::SpindleSpeed => Imperfections {
                noise_sd: 15.0,
                resolution: 1.0,
                ..Imperfections::IDEAL
            },
        }
    }
}

// ANCHOR: plugin
/// The twin's signals: the layer of `twin2-signals` with the simulation as
/// source, in the fixed step before the tick, driven by the model's clock.
pub struct TwinSignalsPlugin;

impl Plugin for TwinSignalsPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<SignalsPlugin>() {
            // Half an hour of history: a shift's panel shows trends, and a
            // simulation running at 60x shows them for half a minute.
            app.add_plugins(SignalsPlugin {
                settings: SignalSettings {
                    history_s: 1800.0,
                    ..default()
                },
                ..default()
            });
        }
        if !app.is_plugin_added::<SimulationSourcePlugin>() {
            app.add_plugins(SimulationSourcePlugin);
        }
        // Signal time is the model's time, not the process's (Chapter 3).
        app.insert_resource(SignalClock {
            now_s: 0.0,
            follow_time: false,
        });
        let simulation = app
            .world_mut()
            .spawn((Name::new("simulation"), SimulationSource))
            .id();
        let dispatch = app.world_mut().register_system(dispatch_over_signals);
        let service = app.world_mut().register_system(service_over_signals);
        app.insert_resource(TwinSources { simulation })
            .insert_resource(SignalControllers { dispatch, service })
            .register_type::<ProcessValue>()
            // Read the inputs, run the program, write the outputs: then the
            // plant takes its step with them.
            .configure_sets(
                FixedUpdate,
                SignalSystems::Publish.before(SimSystems::Clock),
            )
            .add_systems(
                FixedUpdate,
                (
                    sync_signals,
                    follow_sim_clock,
                    (measure_plant, measure_processes),
                )
                    .chain()
                    .in_set(TwinSignalsSync)
                    .before(SignalSystems::Acquire)
                    .run_if(in_state(AppState::Ready)),
            )
            .add_systems(
                FixedUpdate,
                builtin_program.in_set(SignalSystems::Control).run_if(
                    |config: Res<LineConfig>| {
                        config.signal_program == SignalProgram::Builtin
                    },
                ),
            );
    }
}
// ANCHOR_END: plugin

/// A station, as the signals see it: its infeed, and its signals if any.
type StationRow = (
    Entity,
    &'static Name,
    &'static Station,
    Option<&'static Infeed>,
    Option<&'static StationSignals>,
);

// ANCHOR: sync_signals
/// Gives every station without signals its signals, and replaces them all
/// when the tag map changes. Stations appear with a new line, a rebuilt one
/// and a loaded scenario; their old signals went with the old stations
/// (`MountedSignals` is `linked_spawn`).
fn sync_signals(
    mut commands: Commands,
    config: Res<LineConfig>,
    tag_map: Option<Res<TagMap>>,
    sources: Res<TwinSources>,
    stations: Query<StationRow>,
    infeeds: Query<&InfeedSignals>,
) {
    let changed_map = tag_map
        .as_ref()
        .is_some_and(|map| map.is_changed() && !map.is_added());
    let mut stations: Vec<_> = stations
        .iter()
        .filter(|(.., signals)| changed_map || signals.is_none())
        .collect();
    stations.sort_by_key(|(_, _, station, ..)| station.index);
    for (entity, name, station, infeed, old) in stations {
        let infeed = infeed.map(Infeed::conveyor);
        if let Some(old) = old {
            despawn_signals(
                &mut commands,
                old,
                infeed.and_then(|c| infeeds.get(c).ok()),
            );
        }
        let rows = station_signals(tag_map.as_deref(), station.index, name, infeed);
        let mut ids = SignalIds::default();
        for signal in rows {
            let suffix = signal.tag.rsplit('.').next().unwrap_or_default();
            let mount = match (suffix.starts_with("infeed_"), infeed) {
                (true, Some(conveyor)) => conveyor,
                _ => entity,
            };
            let id = spawn_signal(&mut commands, &signal, mount, sources.simulation);
            let process = ProcessValue::for_suffix(suffix);
            let initial =
                process.map_or(signal.value.zero(), |p| Value::Number(p.initial()));
            let imperfect =
                process.map_or(Imperfections::IDEAL, ProcessValue::imperfections);
            let modeled = process.is_some() || ids.place(suffix, id);
            if modeled {
                let sim = simulated(config.seed, &signal.tag, initial, imperfect);
                commands.entity(id).insert(sim);
            }
            if let Some(process) = process {
                commands.entity(id).insert(process);
            }
            if process.is_some() || !modeled {
                ids.others.push(id);
            }
        }
        let (station_signals, infeed_signals) = ids.finish();
        commands.entity(entity).insert(station_signals);
        if let (Some(conveyor), Some(signals)) = (infeed, infeed_signals) {
            commands.entity(conveyor).insert(signals);
        }
    }
}
// ANCHOR_END: sync_signals

/// The signals of one station: its standard ones, each replaced by the tag
/// map's row of the same tag, then the tag map's other rows for it.
fn station_signals(
    map: Option<&TagMap>,
    index: usize,
    name: &Name,
    infeed: Option<Entity>,
) -> Vec<Signal> {
    let mut signals: Vec<Signal> =
        standard_rows(index, name.as_str(), infeed.is_some())
            .iter()
            .map(Signal::from)
            .collect();
    let mapped = map
        .into_iter()
        .flat_map(|map| map.signals.iter().zip(&map.stations))
        .filter(|(_, station)| station.as_str() == name.as_str());
    for (signal, _) in mapped {
        match signals.iter_mut().find(|s| s.tag == signal.tag) {
            Some(standard) => *standard = signal.clone(),
            // Infeed signals need an infeed: the first station has none.
            None if signal.tag.contains(".infeed_") && infeed.is_none() => {}
            None => signals.push(signal.clone()),
        }
    }
    signals
}

/// Collects the entities of a station's standard signals by suffix.
#[derive(Default)]
struct SignalIds {
    standard: Vec<(&'static str, Entity)>,
    others: Vec<Entity>,
}

impl SignalIds {
    /// Remembers `id` if `suffix` is a standard signal; returns whether the
    /// model feeds it.
    fn place(&mut self, suffix: &str, id: Entity) -> bool {
        use suffix::*;
        let all = [
            PART_PRESENT,
            BUSY,
            BLOCKED,
            FAULT,
            MAINTENANCE,
            GOOD_COUNT,
            LOAD,
            SERVICE,
            INFEED_ARRIVED,
            INFEED_FULL,
            INFEED_COUNT,
        ];
        match all.iter().find(|&&s| s == suffix) {
            Some(&known) => {
                self.standard.push((known, id));
                true
            }
            None => false,
        }
    }

    fn finish(self) -> (StationSignals, Option<InfeedSignals>) {
        use suffix::*;
        let get = |name: &str| {
            self.standard
                .iter()
                .find(|(s, _)| *s == name)
                .map(|(_, id)| *id)
        };
        let station = StationSignals {
            part_present: get(PART_PRESENT).expect("standard"),
            busy: get(BUSY).expect("standard"),
            blocked: get(BLOCKED).expect("standard"),
            fault: get(FAULT).expect("standard"),
            maintenance: get(MAINTENANCE).expect("standard"),
            good_count: get(GOOD_COUNT).expect("standard"),
            load: get(LOAD).expect("standard"),
            service: get(SERVICE).expect("standard"),
            others: self.others,
        };
        let infeed = match (get(INFEED_ARRIVED), get(INFEED_FULL), get(INFEED_COUNT)) {
            (Some(arrived), Some(full), Some(count)) => Some(InfeedSignals {
                arrived,
                full,
                count,
            }),
            _ => None,
        };
        (station, infeed)
    }
}

fn despawn_signals(
    commands: &mut Commands,
    station: &StationSignals,
    infeed: Option<&InfeedSignals>,
) {
    let standard = [
        station.part_present,
        station.busy,
        station.blocked,
        station.fault,
        station.maintenance,
        station.good_count,
        station.load,
        station.service,
    ];
    let infeed = infeed
        .into_iter()
        .flat_map(|i| [i.arrived, i.full, i.count]);
    for entity in standard
        .into_iter()
        .chain(station.others.iter().copied())
        .chain(infeed)
    {
        commands.entity(entity).try_despawn();
    }
}

/// Signal time is the line's simulated time.
fn follow_sim_clock(
    lines: Query<&SimClock, With<ProductionLine>>,
    mut clock: ResMut<SignalClock>,
) {
    if let Some(sim) = lines.iter().next() {
        clock.now_s = sim.now_s;
    }
}

// ANCHOR: measure_plant
/// What perfect sensors on the plant would report, as the last tick left
/// it. An actuator's feedback is the command that reached it, as a PLC
/// reads back its own outputs.
fn measure_plant(
    stations: Query<(&StationStatus, &WorkSlot, &StationStats, &StationSignals)>,
    belts: Query<(&Conveyor, &InfeedSignals)>,
    actuations: Query<&Actuation>,
    mut truths: Query<&mut TrueValue>,
) {
    let mut set = |entity: Entity, value: Value| {
        if let Ok(mut truth) = truths.get_mut(entity) {
            truth.0 = value;
        }
    };
    for (status, slot, stats, signals) in &stations {
        set(signals.part_present, Value::Bool(slot.part.is_some()));
        set(signals.busy, Value::Bool(*status == StationStatus::Working));
        set(
            signals.blocked,
            Value::Bool(*status == StationStatus::Blocked),
        );
        set(signals.fault, Value::Bool(*status == StationStatus::Down));
        let maintenance = *status == StationStatus::Maintenance;
        set(signals.maintenance, Value::Bool(maintenance));
        set(signals.good_count, Value::Number(f64::from(stats.good)));
        for actuator in [signals.load, signals.service] {
            let reached = actuations.get(actuator).map_or(Value::Bool(false), |a| a.0);
            set(actuator, reached);
        }
    }
    for (belt, signals) in &belts {
        // The transport decided which parts are at the end (Chapter 8).
        let arrived = belt.arrived().next().is_some();
        set(signals.arrived, Value::Bool(arrived));
        set(signals.full, Value::Bool(!belt.has_room()));
        set(signals.count, Value::Number(belt.load.len() as f64));
    }
}
// ANCHOR_END: measure_plant

/// The process values: small models of quantities the queueing model does
/// not have, driven by the station's state.
fn measure_processes(
    time: Res<Time>,
    stations: Query<&StationStatus>,
    mut values: Query<(&ProcessValue, &MountedOn, &mut TrueValue)>,
) {
    let dt = time.delta_secs_f64();
    for (process, mounted, mut truth) in &mut values {
        let Ok(status) = stations.get(mounted.0) else {
            continue;
        };
        let working = *status == StationStatus::Working;
        let now = truth.0.as_number().unwrap_or(process.initial());
        let (target, time_constant_s) = match process {
            ProcessValue::SpindleTemperature => {
                (if working { 65.0 } else { 25.0 }, 300.0)
            }
            ProcessValue::SpindleSpeed => (if working { 12_000.0 } else { 0.0 }, 2.0),
            ProcessValue::BathTemperature => {
                let heated = *status != StationStatus::Down;
                (if heated { 60.0 } else { 25.0 }, 900.0)
            }
        };
        let step = (dt / time_constant_s).min(1.0);
        truth.0 = Value::Number(now + (target - now) * step);
    }
}

// ANCHOR: controllers
/// The dispatch controller of `external` stations: take the part that
/// arrived first if the station's `load` actuator says so, else wait. The
/// command is a permissive: the plant's own interlocks (a part has arrived,
/// the station is free) still decide the moment.
pub fn dispatch_over_signals(
    In(question): In<Dispatch>,
    stations: Query<&StationSignals>,
    actuations: Query<&Actuation>,
) -> DispatchDecision {
    let load = stations
        .get(question.station)
        .ok()
        .and_then(|signals| actuations.get(signals.load).ok());
    match question.waiting.first() {
        Some(part) if load.is_some_and(|a| a.0 == Value::Bool(true)) => {
            DispatchDecision::Take(part.serial)
        }
        _ => DispatchDecision::Wait,
    }
}

/// The service controller of `external` stations: service when the
/// station's `service` actuator says so.
pub fn service_over_signals(
    In(question): In<Service>,
    stations: Query<&StationSignals>,
    actuations: Query<&Actuation>,
) -> ServiceDecision {
    let service = stations
        .get(question.station)
        .ok()
        .and_then(|signals| actuations.get(signals.service).ok());
    if service.is_some_and(|a| a.0 == Value::Bool(true)) {
        ServiceDecision::Service
    } else {
        ServiceDecision::Continue
    }
}

/// The twin's own program for `external` stations, with Volume 1's rules:
/// every part may be loaded as soon as it has arrived (`fifo`), and no
/// station stops for service (`run_to_failure`).
fn builtin_program(
    stations: Query<(&StationRules, &StationSignals)>,
    mut actuators: Query<&mut ActuatorCommand>,
) {
    for (rules, signals) in &stations {
        let wanted = [
            (rules.dispatch.trim() == "external", signals.load, true),
            (rules.service.trim() == "external", signals.service, false),
        ];
        for (external, actuator, value) in wanted {
            let Ok(mut command) = actuators.get_mut(actuator) else {
                continue;
            };
            if external && command.value != Some(Value::Bool(value)) {
                command.set(Value::Bool(value));
            }
        }
    }
}
// ANCHOR_END: controllers

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use twin2_signals::tags::parse_tag_rows;

    use super::*;

    const HEADER: &str = "tag,station,kind,unit,address,scale,offset,period_s,timeout_s,deadband,low,high\n";

    #[test]
    fn the_file_configures_standard_signals_and_adds_others() {
        let rows = parse_tag_rows(&format!(
            "{HEADER}mill.busy,Mill,sensor,bool,plc:busy_mill,,,1,,,,\n\
             mill.spindle_temp,Mill,sensor,degC,ir:100,0.1,,1,,1,,70\n"
        ))
        .unwrap();
        let map = twin_tag_map(&LineConfig::default(), &rows).unwrap();
        assert_eq!(map.signals.len(), 52 + 1);
        let busy = map.signals.iter().find(|s| s.tag == "mill.busy").unwrap();
        assert_eq!(
            (busy.address.as_str(), busy.period_s),
            ("plc:busy_mill", Some(1.0))
        );
        let load = map.signals.iter().find(|s| s.tag == "drill.load").unwrap();
        assert_eq!(load.address, "coil:4");
    }

    #[test]
    fn the_file_may_not_change_what_a_standard_signal_is() {
        let rows = parse_tag_rows(&format!(
            "{HEADER}mill.busy,Mill,actuator,bool,coil:90,,,,2,,,\n\
             drill.extra,Drill,sensor,bool,di:8,,,,,,,\n\
             oven.temp,Oven,sensor,degC,ir:200,,,,,,,\n"
        ))
        .unwrap();
        let problems = twin_tag_map(&LineConfig::default(), &rows).unwrap_err();
        assert_eq!(problems.0.len(), 3, "{problems}");
    }

    #[test]
    fn tags_are_named_and_addressed_in_blocks_per_station() {
        assert_eq!(station_prefix(" Final Wash "), "final_wash");
        let rows = standard_rows(2, "Drill", true);
        let row = |suffix: &str| {
            let tag = format!("drill.{suffix}");
            let row = rows.iter().find(|r| r.tag == tag).unwrap();
            (row.address.as_str(), row.kind, row.timeout_s)
        };
        assert_eq!(
            row(suffix::PART_PRESENT),
            ("di:16", SignalKind::Sensor, None)
        );
        assert_eq!(
            row(suffix::INFEED_FULL),
            ("di:22", SignalKind::Sensor, None)
        );
        assert_eq!(row(suffix::GOOD_COUNT).0, "ir:8:u32");
        assert_eq!(row(suffix::INFEED_COUNT).0, "ir:10");
        assert_eq!(
            row(suffix::LOAD),
            ("coil:4", SignalKind::Actuator, Some(5.0))
        );
        assert_eq!(row(suffix::SERVICE).0, "coil:5");
        assert!(rows.iter().all(|r| r.station == "Drill"));
        // The first station has no infeed, and no infeed signals.
        assert_eq!((rows.len(), standard_rows(0, "Saw", false).len()), (11, 8));
    }

    #[test]
    fn external_stations_decide_by_their_actuators() {
        let mut world = World::new();
        let actuator =
            |world: &mut World, on: bool| world.spawn(Actuation(Value::Bool(on))).id();
        let (load, service) = (actuator(&mut world, true), actuator(&mut world, false));
        let other = world.spawn_empty().id();
        let station = world
            .spawn(StationSignals {
                part_present: other,
                busy: other,
                blocked: other,
                fault: other,
                maintenance: other,
                good_count: other,
                load,
                service,
                others: Vec::new(),
            })
            .id();
        let part = |serial| WaitingPart {
            serial,
            released_s: 0.0,
            arrived_s: 10.0,
            due_s: f64::INFINITY,
            work_s: 40.0,
        };
        let dispatch = |station, waiting| Dispatch {
            station,
            station_name: "Mill".to_string(),
            now_s: 20.0,
            waiting,
        };
        let mut ask_dispatch = |question| {
            world
                .run_system_once_with(dispatch_over_signals, question)
                .unwrap()
        };
        // `load` on: the part that arrived first; nothing waiting: wait.
        let decision = ask_dispatch(dispatch(station, vec![part(7), part(3)]));
        assert_eq!(decision, DispatchDecision::Take(7));
        assert_eq!(
            ask_dispatch(dispatch(station, Vec::new())),
            DispatchDecision::Wait
        );
        // A station without signals waits.
        assert_eq!(
            ask_dispatch(dispatch(other, vec![part(1)])),
            DispatchDecision::Wait
        );
        let service_question = Service {
            station,
            station_name: "Mill".to_string(),
            now_s: 3600.0,
            hours_since_service: 1.0,
            service_min: 30.0,
        };
        let decide = |world: &mut World| {
            world
                .run_system_once_with(service_over_signals, service_question.clone())
                .unwrap()
        };
        assert_eq!(decide(&mut world), ServiceDecision::Continue);
        world
            .entity_mut(service)
            .insert(Actuation(Value::Bool(true)));
        assert_eq!(decide(&mut world), ServiceDecision::Service);
    }
}
