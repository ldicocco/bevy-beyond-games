//! Control over signals (Volume 2, Chapter 6): stations whose rules are
//! `external` take their decisions from their `load` and `service`
//! actuators. Driven by the twin's own program, `line1-signals` reproduces
//! `line1` bit for bit; driven by a controller of a test's own, a station
//! does what that controller says.

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_app::load_plant;
use twin2_control::prelude::*;
use twin2_core::prelude::*;
use twin2_scenarios::prelude::*;
use twin2_signals::prelude::*;

const STEPS_PER_UPDATE: u32 = 7200;

/// A batch twin as `twin2-headless` builds it, loading `plant` from the
/// binaries' asset folder.
fn plant_app(plant: &str, seed: u64) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        StatesPlugin,
        TwinCorePlugin::default(),
        TwinScenariosPlugin {
            plant: plant.to_string(),
            seed: Some(seed),
        },
        TwinControlPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE));
    app.finish();
    app.cleanup();
    load_plant(&mut app).expect("the plant loads");
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);
    app
}

fn run_hours(app: &mut App, hours: f64) {
    let target = app.world().resource::<LineKpis>().sim_seconds + hours * 3600.0;
    while app.world().resource::<LineKpis>().sim_seconds < target - 1e-6 {
        app.update();
    }
}

/// What a run produced, compared bit for bit.
fn outcome(app: &mut App) -> (u64, u64, u64, u64, Vec<(u32, u32)>) {
    let kpis = app.world().resource::<LineKpis>().clone();
    let mut stations = app.world_mut().query::<(&Station, &StationStats)>();
    let mut per_station: Vec<_> = stations
        .iter(app.world())
        .map(|(station, stats)| (station.index, (stats.good, stats.failures)))
        .collect();
    per_station.sort();
    (
        kpis.completed,
        kpis.scrapped,
        kpis.lead_time_sum_s.to_bits(),
        kpis.wip_area.to_bits(),
        per_station.into_iter().map(|(_, s)| s).collect(),
    )
}

// ANCHOR: same_kpis_test
#[test]
fn the_built_in_rules_over_signals_give_the_same_run() {
    for seed in [7, 42] {
        let mut direct = plant_app("line1", seed);
        run_hours(&mut direct, 8.0);
        let mut over_signals = plant_app("line1-signals", seed);
        run_hours(&mut over_signals, 8.0);
        assert_eq!(
            outcome(&mut direct),
            outcome(&mut over_signals),
            "seed {seed}"
        );
    }
}
// ANCHOR_END: same_kpis_test

/// A controller outside the twin, as a PLC would be: it lets the drill load
/// parts during the first hour of the run, and then no more.
fn drill_for_an_hour(
    clock: Res<SignalClock>,
    index: Res<SignalIndex>,
    mut actuators: Query<&mut ActuatorCommand>,
) {
    let Some(load) = index.tag("drill.load") else {
        return;
    };
    if let Ok(mut command) = actuators.get_mut(load) {
        command.set(Value::Bool(clock.now_s < 3600.0));
    }
}

#[test]
fn an_outside_controller_drives_a_station_over_its_signals() {
    let mut app = plant_app("line1", 42);
    // The drill becomes `external`; nobody inside the twin drives it.
    let mut config = app.world().resource::<LineConfig>().clone();
    config.stations[2].rules.dispatch = "external".to_string();
    app.insert_resource(config);
    app.add_systems(
        FixedUpdate,
        drill_for_an_hour.in_set(SignalSystems::Control),
    );
    let drilled = |app: &mut App| {
        let mut stations = app.world_mut().query::<(&Name, &StationStats)>();
        stations
            .iter(app.world())
            .find(|(name, _)| name.as_str() == "Drill")
            .map_or(0, |(_, stats)| stats.good)
    };
    run_hours(&mut app, 1.0);
    let after_an_hour = drilled(&mut app);
    assert!(after_an_hour > 50, "{after_an_hour}");
    run_hours(&mut app, 2.0);
    // At most the part that was on the drill when the permission ended.
    assert!(drilled(&mut app) <= after_an_hour + 1);
    // The command reached the station: its feedback says so.
    let load = app
        .world()
        .resource::<SignalIndex>()
        .tag("drill.load")
        .unwrap();
    let state = app.world().get::<ActuatorCommand>(load).unwrap().state;
    assert_eq!(state, CommandState::Confirmed);
}
