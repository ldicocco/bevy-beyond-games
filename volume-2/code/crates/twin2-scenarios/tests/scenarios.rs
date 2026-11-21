//! Saved scenarios of the twin (Volume 2, Chapter 3): a loaded scenario
//! resumes exactly, is a new run that the core does not rebuild, takes over
//! the current parameters, keeps the view out of the file, and files this
//! program cannot know are refused before anything changes.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use moonshine_save::prelude::*;
use twin2_core::prelude::*;
use twin2_scenarios::prelude::*;
use twin2_scenarios::scenario::Document;

/// Fixed steps per `app.update()`: 7200 x 0.5 s = one simulated hour.
const STEPS_PER_UPDATE: u32 = 7200;

// ANCHOR: test_app
/// A headless twin with the demo line of `LineConfig::default()` and the
/// scenario plugin, `Ready` and with its line after the first update.
fn twin(config: LineConfig) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        AssetPlugin {
            watch_for_changes_override: Some(false),
            ..default()
        },
        TwinCorePlugin {
            config: Some(config),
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
// ANCHOR_END: test_app

/// Runs the line for `hours` of simulated time; fails if it does not move.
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

fn temp_file(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join("twin2_scenarios_tests");
    std::fs::create_dir_all(&folder).unwrap();
    folder.join(format!("{name}.scn.ron"))
}

fn line(app: &mut App) -> Entity {
    let mut lines = app
        .world_mut()
        .query_filtered::<Entity, With<ProductionLine>>();
    lines.single(app.world()).unwrap()
}

/// One station as it stands, the held part named by its serial.
type StationState = (String, StationStatus, Option<u64>, u32, u32, [u64; 4]);

/// The twin's whole state, with entities replaced by names and serials, and
/// floating-point values as bits: equal only if two runs are identical.
#[derive(Debug, PartialEq)]
struct Snapshot {
    kpis: Vec<u64>,
    released: u64,
    stations: Vec<StationState>,
    streams: Vec<(ChaCha8Rng, ChaCha8Rng, ChaCha8Rng, ChaCha8Rng)>,
    conveyors: Vec<Vec<(u64, u64)>>,
}

fn snapshot(app: &mut App) -> Snapshot {
    let world = app.world_mut();
    let k = line_state::<LineKpis>(world).clone();
    let released = line_state::<PartSerials>(world).released;
    let serial =
        |world: &World, part: Entity| world.get::<Part>(part).map(|p| p.serial);
    let mut query = world.query::<(
        &Station,
        &Name,
        &StationStatus,
        &WorkSlot,
        &StationStats,
        &Reliability,
        (&CycleTimeRng, &QualityRng, &FailureRng, &RepairRng),
    )>();
    let mut rows: Vec<_> = query.iter(world).collect();
    rows.sort_by_key(|row| row.0.index);
    let stations = rows
        .iter()
        .map(|(_, name, status, slot, stats, reliability, _)| {
            let bits = [
                f64::from(slot.remaining_s).to_bits(),
                f64::from(reliability.until_failure_s).to_bits(),
                stats.working_s.to_bits(),
                stats.down_s.to_bits(),
            ];
            let holds = slot.part.and_then(|part| serial(world, part));
            (
                name.to_string(),
                **status,
                holds,
                stats.good,
                stats.failures,
                bits,
            )
        })
        .collect();
    let streams = rows
        .iter()
        .map(|row| {
            let (c, q, f, r) = row.6;
            (c.0.clone(), q.0.clone(), f.0.clone(), r.0.clone())
        })
        .collect();
    let mut belts = world.query::<(&Conveyor, &ToStation)>();
    let mut belts: Vec<_> = belts
        .iter(world)
        .map(|(conveyor, to)| (world.get::<Station>(to.0).unwrap().index, conveyor))
        .collect();
    belts.sort_by_key(|(index, _)| *index);
    let conveyors = belts
        .iter()
        .map(|(_, conveyor)| {
            conveyor
                .load
                .iter()
                .map(|c| (serial(world, c.part).unwrap(), c.entered_at.to_bits()))
                .collect()
        })
        .collect();
    let kpis = vec![
        k.sim_seconds.to_bits(),
        k.completed,
        k.scrapped,
        k.wip_area.to_bits(),
        k.lead_time_sum_s.to_bits(),
    ];
    Snapshot {
        kpis,
        released,
        stations,
        streams,
        conveyors,
    }
}

/// The demo line after two hours, saved into `name`.
fn saved_after_two_hours(name: &str) -> PathBuf {
    let path = temp_file(name);
    let mut app = twin(LineConfig::default());
    run_hours(&mut app, 2.0);
    save_scenario(app.world_mut(), &path, name, "").unwrap();
    path
}

/// A twin whose entity ids differ from the saving one's.
fn crowded_twin(config: LineConfig) -> App {
    let mut app = twin(config);
    let world = app.world_mut();
    let spawned: Vec<Entity> = (0..50).map(|_| world.spawn_empty().id()).collect();
    for entity in spawned.iter().step_by(2) {
        world.despawn(*entity);
    }
    app
}

// ANCHOR: resume_test
#[test]
fn a_loaded_scenario_resumes_exactly() {
    let path = saved_after_two_hours("resume");
    let mut resumed = crowded_twin(LineConfig::default());
    load_scenario(resumed.world_mut(), &path).unwrap();
    run_hours(&mut resumed, 1.0);

    let mut straight = twin(LineConfig::default());
    run_hours(&mut straight, 3.0);
    assert_eq!(snapshot(&mut resumed), snapshot(&mut straight));
}
// ANCHOR_END: resume_test

#[test]
fn every_reference_points_at_an_entity_of_the_right_kind() {
    let path = saved_after_two_hours("references");
    let mut app = crowded_twin(LineConfig::default());
    load_scenario(app.world_mut(), &path).unwrap();
    let world = app.world_mut();
    let mut slots = world.query::<(&WorkSlot, &StationOf)>();
    let mut held = 0;
    for (slot, station_of) in slots.iter(world) {
        assert!(world.get::<ProductionLine>(station_of.0).is_some());
        if let Some(part) = slot.part {
            assert!(world.get::<Part>(part).is_some());
            held += 1;
        }
    }
    let mut conveyors = world.query::<(&Conveyor, &FromStation, &ToStation)>();
    let mut carried = 0;
    for (conveyor, from, to) in conveyors.iter(world) {
        assert!(world.get::<Station>(from.0).is_some());
        assert!(world.get::<Station>(to.0).is_some());
        for c in &conveyor.load {
            assert!(world.get::<Part>(c.part).is_some());
            carried += 1;
        }
    }
    assert!(held > 0 && carried > 0, "the test needs parts in the line");
    let parts = world.query::<&Part>().iter(world).count();
    assert_eq!(parts, held + carried);
}

#[test]
fn a_loaded_scenario_is_a_new_run_that_is_not_rebuilt() {
    let path = saved_after_two_hours("new-run");
    let mut app = twin(LineConfig::default());
    run_hours(&mut app, 1.0);
    load_scenario(app.world_mut(), &path).unwrap();
    let loaded = line(&mut app);
    assert_eq!(app.world().resource::<BuiltLine>().run, 2);
    assert_eq!(app.world().get::<LineRun>(loaded).unwrap().number, 2);
    let completed = line_state::<LineKpis>(app.world()).completed;

    run_hours(&mut app, 1.0);
    assert_eq!(line(&mut app), loaded, "the core did not rebuild the line");
    assert!(line_state::<LineKpis>(app.world()).completed > completed);
}

// ANCHOR: parameters_test
#[test]
fn a_scenario_takes_over_the_current_parameters() {
    let path = saved_after_two_hours("parameters");
    // Since the save, the mill got a faster spindle: a value the core
    // patches into a running line, so the scenario still fits.
    let mut faster = LineConfig::default();
    faster.stations[1].params.mean_cycle_s = 50.0;
    let mut app = twin(faster);
    load_scenario(app.world_mut(), &path).unwrap();
    let mill = |app: &mut App| {
        let mut stations = app.world_mut().query::<(&Station, &StationParams)>();
        stations
            .iter(app.world())
            .find(|(station, _)| station.index == 1)
            .map(|(_, params)| params.mean_cycle_s)
            .unwrap()
    };
    assert_eq!(mill(&mut app), 55.0, "as saved");
    app.update();
    assert_eq!(mill(&mut app), 50.0, "patched in, by Chapter 1's path");
}
// ANCHOR_END: parameters_test

#[test]
fn the_view_stays_out_of_the_file() {
    let path = temp_file("view");
    let mut app = twin(LineConfig::default());
    run_hours(&mut app, 1.0);
    // A view decorates the model's entities with components of its own.
    let world = app.world_mut();
    let stations: Vec<Entity> = world
        .query_filtered::<Entity, With<Station>>()
        .iter(world)
        .collect();
    for station in stations {
        world
            .entity_mut(station)
            .insert(Transform::from_xyz(1.0, 2.0, 3.0));
    }
    save_scenario(world, &path, "view", "").unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    for absent in ["Transform", "RngSeed", "GlobalRng", "AppState", "SimSpeed"] {
        assert!(!text.contains(absent), "{absent} was saved");
    }
    for present in ["twin::ScenarioInfo", "twin::SimClock", "twin::CycleTimeRng"] {
        assert!(text.contains(present), "{present} was not saved");
    }
}

#[test]
fn branches_are_reproducible_and_differ() {
    let path = saved_after_two_hours("branches");
    let run = |seed: Option<u64>| {
        let mut app = twin(LineConfig::default());
        load_scenario(app.world_mut(), &path).unwrap();
        if let Some(seed) = seed {
            branch(app.world_mut(), seed);
        }
        run_hours(&mut app, 1.0);
        snapshot(&mut app)
    };
    let (resumed, a, b, a_again) =
        (run(None), run(Some(1)), run(Some(2)), run(Some(1)));
    assert_ne!(a, resumed);
    assert_ne!(a, b);
    assert_eq!(a, a_again);
}

/// Loads `path` into a twin that has run for an hour, expects a refusal,
/// and checks that the twin did not change.
fn refused(path: &Path) -> ScenarioError {
    let mut app = twin(LineConfig::default());
    run_hours(&mut app, 1.0);
    let (line_before, before) = (line(&mut app), snapshot(&mut app));
    let error = load_scenario(app.world_mut(), path).unwrap_err();
    assert_eq!(line(&mut app), line_before);
    assert_eq!(snapshot(&mut app), before);
    error
}

#[test]
fn files_this_program_cannot_know_are_refused_before_anything_changes() {
    let current = saved_after_two_hours("current");
    let text = std::fs::read_to_string(&current).unwrap();

    let newer = temp_file("newer");
    let header = format!("format: {FORMAT},");
    std::fs::write(
        &newer,
        text.replace(&header, &format!("format: {},", FORMAT + 1)),
    )
    .unwrap();
    assert_eq!(refused(&newer), ScenarioError::Newer { found: FORMAT + 1 });

    // A line with another set of stations.
    let other = temp_file("other-line");
    let mut config = LineConfig::default();
    config.stations.pop();
    config.conveyors.pop();
    let mut app = twin(config);
    run_hours(&mut app, 1.0);
    save_scenario(app.world_mut(), &other, "other", "").unwrap();
    assert!(matches!(
        refused(&other),
        ScenarioError::Configuration { .. }
    ));

    // A world file without a header.
    let plain = temp_file("plain");
    let mut app = twin(LineConfig::default());
    run_hours(&mut app, 1.0);
    app.world_mut()
        .trigger_save(SaveWorld::default_into_file(&plain));
    app.world_mut().flush();
    assert_eq!(refused(&plain), ScenarioError::NoHeader);
}

#[test]
fn requests_save_into_the_folder_and_load_the_newest() {
    let folder = std::env::temp_dir().join("twin2_scenarios_requests");
    let _ = std::fs::remove_dir_all(&folder);
    let mut app = twin(LineConfig::default());
    app.insert_resource(ScenarioFolder(folder.clone()));
    run_hours(&mut app, 1.0);
    app.world_mut().trigger(SaveScenario::default());
    app.world_mut().flush();
    let status = app.world().resource::<ScenarioStatus>().clone();
    assert!(status.ok, "{}", status.message);
    let saved = newest_scenario(&folder).expect("a file in the folder");
    assert!(
        saved.ends_with("run1-1h00m00s.scn.ron"),
        "{}",
        saved.display()
    );

    run_hours(&mut app, 1.0);
    app.world_mut().trigger(LoadScenario::default());
    app.world_mut().flush();
    let status = app.world().resource::<ScenarioStatus>().clone();
    assert!(status.ok, "{}", status.message);
    assert_eq!(run_time_s(app.world()), 3600.0);
}

// ANCHOR: golden_test
/// The scenario files committed with the crate, one per format, still load
/// into today's model. A change that breaks them fails here.
#[test]
fn every_committed_scenario_still_loads() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scenarios");
    let mut formats = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let mut app = twin(LineConfig::default());
        let info = load_scenario(app.world_mut(), &path)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        formats.push(info.format);
        // Saved paused, it comes back paused; resumed, it runs.
        let line = line(&mut app);
        app.world_mut().entity_mut(line).insert(RunState::Running);
        run_hours(&mut app, 1.0);
    }
    formats.sort();
    assert_eq!(formats, (1..=FORMAT).collect::<Vec<_>>());
}

/// Saves the file of the current format. Run it once after raising
/// `FORMAT`: `cargo test -p twin2-scenarios --test scenarios -- --ignored`.
#[test]
#[ignore = "run once per format"]
fn save_the_file_of_the_current_format() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("tests/scenarios/line1-format{FORMAT}.scn.ron"));
    assert!(
        !path.exists(),
        "{} exists: never rewrite it",
        path.display()
    );
    let mut app = twin(LineConfig::default());
    run_hours(&mut app, 2.0);
    let line = line(&mut app);
    app.world_mut().entity_mut(line).insert(RunState::Paused);
    let note = format!("the demo line after 2 h, saved by format {FORMAT}");
    save_scenario(app.world_mut(), &path, "line1 after 2 h", &note).unwrap();
}
// ANCHOR_END: golden_test

// ANCHOR: migration_test
/// A format 1 file kept the line's measurements in resources. Upgraded, its
/// values arrive on the line entity, and no resource of that name is left.
#[test]
fn a_format_1_file_brings_its_measurements_onto_the_line() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/scenarios/line1-format1.scn.ron");
    let mut app = twin(LineConfig::default());
    run_hours(&mut app, 1.0);
    load_scenario(app.world_mut(), &path).unwrap();
    let world = app.world();
    let kpis = line_state::<LineKpis>(world);
    assert_eq!((kpis.completed, kpis.scrapped, kpis.wip), (117, 4, 9));
    assert_eq!(kpis.sim_seconds, 7200.0);
    assert_eq!(line_state::<PartSerials>(world).released, 130);
    assert_eq!(line_state::<KpiHistory>(world).hours.len(), 2);
    assert!(!line_state::<AlarmLog>(world).recent.is_empty());
}
// ANCHOR_END: migration_test

// ANCHOR: rules_tests
/// A file saved before Volume 2, Chapter 4 knows nothing of rules, wear or
/// services: it loads with Volume 1's behavior, and the stations take their
/// rules from today's configuration.
#[test]
fn a_scenario_from_before_rules_loads_with_volume_1s_behavior() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scenarios");
    let mut config = LineConfig::default();
    config.stations[1].rules.dispatch = "edd".to_string();
    let mut app = twin(config);
    load_scenario(app.world_mut(), &folder.join("line1-format1.scn.ron")).unwrap();
    app.update();
    let mut stations =
        app.world_mut()
            .query::<(&Name, &StationParams, &StationStats, &StationRules)>();
    let mut count = 0;
    for (name, params, stats, rules) in stations.iter(app.world()) {
        assert_eq!(params.wear_shape, 1.0, "{name}");
        assert_eq!(params.service_s, 1800.0, "{name}");
        assert_eq!(stats.services, 0, "{name}");
        let expected = if name.as_str() == "Mill" {
            "edd"
        } else {
            "fifo"
        };
        assert_eq!(rules.dispatch, expected, "{name}");
        count += 1;
    }
    assert_eq!(count, 5);
}

/// Rules and the record of rule versions travel with a saved scenario.
#[test]
fn rules_and_rule_versions_are_saved() {
    let mut config = LineConfig::default();
    config.stations[2].rules = StationRules {
        dispatch: "spt".to_string(),
        service: "every_hours(2)".to_string(),
    };
    let mut app = twin(config.clone());
    run_hours(&mut app, 1.0);
    let line = line(&mut app);
    let recorded = RuleVersion {
        path: "rules/edd.rn".to_string(),
        hash: 0x1234,
        since_s: 60.0,
        refused: None,
    };
    app.world_mut().entity_mut(line).insert(RuleVersions {
        entries: vec![recorded.clone()],
    });
    let path = temp_file("rules");
    save_scenario(app.world_mut(), &path, "rules", "").unwrap();
    let mut other = twin(config);
    load_scenario(other.world_mut(), &path).unwrap();
    let mut versions = other.world_mut().query::<&RuleVersions>();
    assert_eq!(
        versions.single(other.world()).unwrap().entries,
        vec![recorded]
    );
    let mut rules = other.world_mut().query::<(&Station, &StationRules)>();
    let drill = rules
        .iter(other.world())
        .find(|(station, _)| station.index == 2)
        .map(|(_, rules)| rules.clone())
        .unwrap();
    assert_eq!(drill.service, "every_hours(2)");
}
// ANCHOR_END: rules_tests

#[test]
fn files_this_program_can_no_longer_upgrade_are_refused_too() {
    let committed = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/scenarios/line1-format1.scn.ron");
    let text = std::fs::read_to_string(committed).unwrap();

    let ancient = temp_file("format-0");
    std::fs::write(&ancient, text.replace("format: 1,", "format: 0,")).unwrap();
    assert_eq!(refused(&ancient), ScenarioError::TooOld { found: 0 });

    // A format 1 file that lost a piece of the line's state on the way.
    let mut document: Document = ron::from_str(&text).unwrap();
    document.resources.remove("twin::AlarmLog");
    let damaged = temp_file("format-1-damaged");
    std::fs::write(&damaged, ron::to_string(&document).unwrap()).unwrap();
    assert_eq!(
        refused(&damaged),
        ScenarioError::Migration {
            to: 2,
            problem: "a format 1 file without `twin::AlarmLog`".to_string(),
        }
    );

    let notes = temp_file("notes");
    std::fs::write(&notes, "shift notes: the saw was slow").unwrap();
    assert!(matches!(refused(&notes), ScenarioError::Unreadable(_)));
}
