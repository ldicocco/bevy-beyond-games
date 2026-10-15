//! The twin's signal layer (Volume 2, Chapter 6): every station and belt has
//! its signals, they follow the plant step by step, and sensors never change
//! what the plant does.

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_core::prelude::*;
use twin2_signals::prelude::*;
use twin2_signals::tags::parse_tag_rows;

const STEPS_PER_UPDATE: u32 = 600;

fn test_app(config: LineConfig, tags: Option<TagMap>) -> App {
    let mut app = App::new();
    let core = TwinCorePlugin {
        config: Some(config),
    };
    app.add_plugins((MinimalPlugins, StatesPlugin, core))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE));
    if let Some(tags) = tags {
        app.insert_resource(tags);
    }
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);
    app.finish();
    app.cleanup();
    app
}

fn run_hours(app: &mut App, hours: f64) {
    let target = app.world().resource::<LineKpis>().sim_seconds + hours * 3600.0;
    while app.world().resource::<LineKpis>().sim_seconds < target - 1e-6 {
        app.update();
    }
}

fn tag(app: &App, tag: &str) -> Entity {
    app.world()
        .resource::<SignalIndex>()
        .tag(tag)
        .unwrap_or_else(|| panic!("no signal `{tag}`"))
}

#[test]
fn every_station_and_belt_has_its_signals() {
    let mut app = test_app(LineConfig::default(), None);
    run_hours(&mut app, 0.1);
    // Eight per station, three per belt.
    assert_eq!(app.world().resource::<SignalIndex>().len(), 5 * 8 + 4 * 3);
    let mill = tag(&app, "mill.busy");
    let world = app.world();
    let mounted = world.get::<MountedOn>(mill).unwrap().0;
    assert_eq!(world.get::<Name>(mounted).unwrap().as_str(), "Mill");
    // A belt's signals are named after the station they feed and mounted
    // on the belt.
    let arrived = tag(&app, "drill.infeed_arrived");
    let belt = app.world().get::<MountedOn>(arrived).unwrap().0;
    assert!(app.world().get::<Conveyor>(belt).is_some());
    assert!(
        app.world()
            .resource::<SignalIndex>()
            .tag("saw.infeed_arrived")
            .is_none()
    );
    let reading = app.world().get::<Reading>(mill).unwrap();
    assert!(reading.quality.is_good());
}

/// Counts, in `Publish`, the steps in which a station's sensors disagree
/// with its state. Signals run before the tick, so the state they measured
/// is still the state at that point.
#[derive(Resource, Default)]
struct Disagreements {
    steps: u64,
    wrong: u64,
}

fn compare_with_plant(
    stations: Query<(&StationStatus, &WorkSlot, &StationSignals)>,
    readings: Query<&Reading>,
    mut seen: ResMut<Disagreements>,
) {
    for (status, slot, signals) in &stations {
        let reads = |entity| readings.get(entity).ok().and_then(|r| r.value.as_bool());
        seen.steps += 1;
        let expected = [
            (signals.busy, *status == StationStatus::Working),
            (signals.fault, *status == StationStatus::Down),
            (signals.blocked, *status == StationStatus::Blocked),
            (signals.part_present, slot.part.is_some()),
        ];
        if expected.iter().any(|&(e, value)| reads(e) != Some(value)) {
            seen.wrong += 1;
        }
    }
}

#[test]
fn sensors_follow_the_plant_step_by_step() {
    let mut app = test_app(LineConfig::default(), None);
    app.init_resource::<Disagreements>().add_systems(
        FixedUpdate,
        compare_with_plant
            .in_set(SignalSystems::Publish)
            .run_if(in_state(SimState::Running)),
    );
    run_hours(&mut app, 4.0);
    let seen = app.world().resource::<Disagreements>();
    assert!(seen.steps > 100_000, "{} steps", seen.steps);
    assert_eq!(seen.wrong, 0);
    // The counters agree with the stations' statistics at the end of a step.
    let good = app.world().get::<Reading>(tag(&app, "inspect.good_count"));
    assert!(good.unwrap().value.as_number().unwrap() > 100.0);
}

/// What a run produced, compared bit for bit.
fn outcome(app: &App) -> (u64, u64, u64, u64) {
    let kpis = app.world().resource::<LineKpis>();
    (
        kpis.completed,
        kpis.scrapped,
        kpis.lead_time_sum_s.to_bits(),
        kpis.wip_area.to_bits(),
    )
}

// ANCHOR: noise_test
#[test]
fn more_sensors_and_more_noise_change_nothing_in_the_plant() {
    let config = LineConfig::default();
    let mut plain = test_app(config.clone(), None);
    run_hours(&mut plain, 8.0);
    // Three noisy process values more, each with its own stream.
    let rows = parse_tag_rows(
        "tag,station,kind,unit,address,scale,offset,period_s,timeout_s,deadband,low,high
mill.spindle_temp,Mill,sensor,degC,ir:100,0.1,,1,,1,,70
mill.spindle_speed,Mill,sensor,rpm,ir:101,,,1,,,,
wash.tank_temp,Wash,sensor,degC,ir:102,0.1,,1,,1,50,
",
    )
    .unwrap();
    let tags = twin_tag_map(&config, &rows).unwrap();
    let mut instrumented = test_app(config, Some(tags));
    run_hours(&mut instrumented, 8.0);
    assert_eq!(outcome(&plain), outcome(&instrumented));
    let temperature = tag(&instrumented, "mill.spindle_temp");
    let reading = instrumented.world().get::<Reading>(temperature).unwrap();
    let celsius = reading.value.as_number().unwrap();
    assert!((25.0..=66.0).contains(&celsius), "{celsius}");
}
// ANCHOR_END: noise_test

#[test]
fn a_rebuilt_line_gets_new_signals() {
    let mut app = test_app(LineConfig::default(), None);
    run_hours(&mut app, 0.5);
    let before = tag(&app, "mill.busy");
    // A sixth station: a structural change, so the line is rebuilt.
    let mut config = app.world().resource::<LineConfig>().clone();
    let deburr = StationConfig::new("Deburr", 20.0, 0.1, 5.0, 5.0, 0.0).at(21.0, 0.0);
    config.stations.push(deburr);
    config.conveyors.push(config.conveyors[0]);
    app.insert_resource(config);
    run_hours(&mut app, 0.5);
    assert!(
        app.world().get_entity(before).is_err(),
        "old signals despawned"
    );
    assert_ne!(tag(&app, "mill.busy"), before);
    assert_eq!(app.world().resource::<SignalIndex>().len(), 6 * 8 + 5 * 3);
    tag(&app, "deburr.infeed_count");
}
