//! Scenario files that outlive the code: the files committed in
//! `assets/scenarios/` (one per format, saved while that format was
//! current) must keep loading, and files this program cannot know must be
//! refused before anything is unloaded.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ch03_scenarios::line::*;
use ch03_scenarios::scenario::*;
use moonshine_save::prelude::*;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/scenarios")
}

fn fixture(format: u32) -> PathBuf {
    fixtures().join(format!("demo-line-format{format}.scn.ron"))
}

fn temp_file(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("ch03_scenarios_tests");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("{name}.scn.ron"))
}

// ANCHOR: golden_test
/// Every committed scenario loads, completely, into today's model. A change
/// that breaks an old file fails here, in continuous integration.
#[test]
fn every_committed_scenario_still_loads() {
    let mut formats = Vec::new();
    for entry in std::fs::read_dir(fixtures()).unwrap() {
        let path = entry.unwrap().path();
        let mut app = build_app(demo_setup());
        let info = load_scenario(app.world_mut(), &path)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert_eq!(check_references(app.world_mut()), Vec::<String>::new());
        assert_eq!(app.world().resource::<ScenarioInfo>().format, FORMAT);
        formats.push(info.format);
    }
    formats.sort();
    // One file per format, from the oldest supported to the current one.
    assert_eq!(formats, (OLDEST_FORMAT..=FORMAT).collect::<Vec<_>>());
}
// ANCHOR_END: golden_test

#[test]
fn an_upgraded_file_resumes_exactly_like_the_current_code() {
    let mut upgraded = build_app(demo_setup());
    let info = load_scenario(upgraded.world_mut(), &fixture(1)).unwrap();
    assert_eq!(info.format, 1);
    set_run_state(upgraded.world_mut(), RunState::Running);
    run_until(&mut upgraded, 3.0);

    let mut straight = build_app(demo_setup());
    spawn_line(straight.world_mut());
    run_until(&mut straight, 3.0);
    assert_eq!(
        snapshot(upgraded.world_mut()),
        snapshot(straight.world_mut())
    );
}

/// An app whose own line has run for an hour.
fn running_app() -> (App, LineSnapshot) {
    let mut app = build_app(demo_setup());
    spawn_line(app.world_mut());
    run_until(&mut app, 1.0);
    let before = snapshot(app.world_mut());
    (app, before)
}

#[test]
fn files_from_a_newer_program_are_refused() {
    let text = std::fs::read_to_string(fixture(FORMAT)).unwrap();
    let newer = temp_file("newer");
    let header = format!("format: {FORMAT},");
    std::fs::write(
        &newer,
        text.replace(&header, &format!("format: {},", FORMAT + 1)),
    )
    .unwrap();
    let (mut app, before) = running_app();
    let error = load_scenario(app.world_mut(), &newer).unwrap_err();
    assert_eq!(error, ScenarioError::Newer { found: FORMAT + 1 });
    assert_eq!(snapshot(app.world_mut()), before);
}

#[test]
fn files_of_another_configuration_are_refused() {
    let mut setup = demo_setup();
    setup.conveyor_transit_s = 30.0;
    let other = temp_file("other-configuration");
    let mut source = build_app(setup);
    spawn_line(source.world_mut());
    run_until(&mut source, 1.0);
    save_scenario(source.world_mut(), &other, "other", "");

    let (mut app, before) = running_app();
    let error = load_scenario(app.world_mut(), &other).unwrap_err();
    assert!(
        matches!(error, ScenarioError::Configuration { .. }),
        "{error}"
    );
    assert_eq!(snapshot(app.world_mut()), before);
}

#[test]
fn a_state_that_does_not_fit_is_refused_before_anything_is_unloaded() {
    // A file that says format 2 but names a type this program does not have.
    let text = std::fs::read_to_string(fixture(FORMAT)).unwrap();
    let renamed = temp_file("renamed");
    std::fs::write(
        &renamed,
        text.replace("\"line::Conveyor\"", "\"line::Belt\""),
    )
    .unwrap();
    let (mut app, before) = running_app();
    let error = load_scenario(app.world_mut(), &renamed).unwrap_err();
    assert!(error.to_string().contains("`line::Belt`"), "{error}");
    assert_eq!(snapshot(app.world_mut()), before);
}

// ANCHOR: without_check
/// The format-1 file through `moonshine-save`'s own load, without the
/// header check and the migration: the load fails halfway, after the line
/// was replaced, and the error only reaches the log.
#[test]
fn without_the_migration_an_old_file_loads_halfway() {
    let (mut app, _) = running_app();
    let world = app.world_mut();
    world.trigger_load(LoadWorld::default_from_file(fixture(1)));
    world.flush();
    let line = snapshot(world);
    assert_eq!(line.clock.now_s, 7200.0); // the state of the file...
    assert_eq!(line.counters, LineCounters::default()); // ...without its counters
}
// ANCHOR_END: without_check

// ANCHOR: save_fixture
/// Saves the fixture of the current format. Run it once after raising
/// `FORMAT`: `cargo test -p ch03-scenarios --test versions -- --ignored`.
/// Fixtures are history: the test refuses to overwrite one.
#[test]
#[ignore = "run once per format"]
fn save_the_fixture_of_the_current_format() {
    let path = fixture(FORMAT);
    assert!(
        !path.exists(),
        "{} exists: never rewrite a fixture",
        path.display()
    );
    let mut app = build_app(demo_setup());
    spawn_line(app.world_mut());
    run_until(&mut app, 2.0);
    set_run_state(app.world_mut(), RunState::Paused);
    let note =
        format!("saved by the line of this chapter while it wrote format {FORMAT}");
    save_scenario(app.world_mut(), &path, "demo line after 2 h", &note);
}
// ANCHOR_END: save_fixture
