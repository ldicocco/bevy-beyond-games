//! The twin's signals (Volume 2, Chapter 6) and saved scenarios: signals are
//! derived from the line and the tag map, so a scenario does not save them,
//! and a loaded scenario gets fresh ones.

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_core::prelude::*;
use twin2_scenarios::prelude::*;
use twin2_signals::prelude::*;

const STEPS_PER_UPDATE: u32 = 7200;

fn twin() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        AssetPlugin {
            watch_for_changes_override: Some(false),
            ..default()
        },
        TwinCorePlugin {
            config: Some(LineConfig::default()),
            ..default()
        },
        ScenarioPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE));
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);
    app.finish();
    app.cleanup();
    app.update();
    app
}

/// Runs the line for `hours` of simulated time (one hour per update); fails
/// instead of hanging if it does not move.
fn run_hours(app: &mut App, hours: f64) {
    let target = run_time_s(app.world()) + hours * 3600.0;
    for _ in 0..(hours.ceil() as usize + 3) {
        if run_time_s(app.world()) >= target - 1e-6 {
            return;
        }
        app.update();
    }
    panic!("the line did not reach {target} s: is it paused?");
}

fn busy(app: &App) -> Entity {
    app.world()
        .resource::<SignalIndex>()
        .tag("mill.busy")
        .unwrap()
}

#[test]
fn a_loaded_scenario_gets_fresh_signals() {
    let folder = std::env::temp_dir().join("twin2_scenarios_tests");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("signals.scn.ron");
    let mut app = twin();
    run_hours(&mut app, 1.0);
    let before = busy(&app);
    save_scenario(app.world_mut(), &path, "signals", "").unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    for absent in ["twin2_signals", "StationSignals", "Reading"] {
        assert!(!text.contains(absent), "{absent} was saved");
    }

    load_scenario(app.world_mut(), &path).unwrap();
    run_hours(&mut app, 0.5);
    // The old stations went, and their signals with them; the new ones got
    // signals of their own, which report again.
    assert!(app.world().get_entity(before).is_err());
    assert_eq!(app.world().resource::<SignalIndex>().len(), 5 * 8 + 4 * 3);
    let reading = app.world().get::<Reading>(busy(&app)).unwrap();
    assert!(reading.quality.is_good());
    assert!(reading.at_s >= 3600.0, "signal time is the loaded line's");
}
