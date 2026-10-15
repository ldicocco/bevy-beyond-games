// harness: headless
//! Scenario files that outlive the code: the committed files of every
//! format load, and files this program cannot know are refused before
//! anything is unloaded.
//!
//! The program loads the scenarios in `assets/scenarios/` (one per format;
//! format 1 is upgraded on the way). Then it makes four files it must refuse
//! (one from a newer program, one of another configuration, a world file
//! without a header, and one that names a type this program does not have)
//! and tries each on an app whose own line is running. Last, it loads the
//! format-1 file with `moonshine-save`'s plain load, without the checks.
//!
//! Demonstrates: a format version in a header resource, reading a world
//! file as a document, migrations, refusing before unloading.
//!
//! Run with: `cargo run -p ch03-scenarios --example ch03_versions`

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ch03_scenarios::line::*;
use ch03_scenarios::scenario::*;
use moonshine_save::prelude::*;

fn main() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/scenarios");
    let scratch = std::env::temp_dir().join("ch03_versions");
    std::fs::create_dir_all(&scratch).unwrap();

    println!("== the scenarios committed with the crate ==");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&fixtures)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    for path in &files {
        let mut app = build_app(demo_setup());
        let info = load_scenario(app.world_mut(), path).expect("committed files load");
        let line = snapshot(app.world_mut());
        let format = match info.format {
            FORMAT => format!("format {FORMAT}"),
            old => format!("format {old}, upgraded to {FORMAT}"),
        };
        println!(
            "{:<26} {format}: line at {}, {} parts released",
            name(path),
            hms(line.clock.now_s),
            line.counters.released,
        );
    }

    println!("\n== files this program must refuse ==");
    let current = fixtures.join(format!("demo-line-format{FORMAT}.scn.ron"));
    let refused = [
        newer_program(&current, &scratch),
        other_configuration(&scratch),
        no_header(&scratch),
        renamed_type(&current, &scratch),
    ];
    // ANCHOR: refuse
    // An app whose own line has run for an hour: a refused file must not
    // change it at all.
    let mut app = build_app(demo_setup());
    spawn_line(app.world_mut());
    run_until(&mut app, 1.0);
    let before = snapshot(app.world_mut());
    for path in &refused {
        match load_scenario(app.world_mut(), path) {
            Ok(_) => println!("{}: loaded?!", name(path)),
            Err(error) => println!("{}\n  {error}", name(path)),
        }
    }
    let untouched = snapshot(app.world_mut()) == before;
    // ANCHOR_END: refuse
    println!(
        "the running line, at {}: untouched: {}",
        hms(before.clock.now_s),
        if untouched { "yes" } else { "no" }
    );

    println!("\n== the format-1 file through moonshine-save's own load ==");
    // ANCHOR: plain_load
    let world = app.world_mut();
    world.trigger_load(LoadWorld::default_from_file(
        fixtures.join("demo-line-format1.scn.ron"),
    ));
    world.flush();
    // ANCHOR_END: plain_load
    let line = snapshot(world);
    println!(
        "no error reached the program; the line is now at {}, with {} parts \
         released",
        hms(line.clock.now_s),
        line.counters.released
    );
}

fn name(path: &Path) -> String {
    path.file_name().unwrap().display().to_string()
}

/// The current fixture as a newer program would have written it.
fn newer_program(current: &Path, scratch: &Path) -> PathBuf {
    let path = scratch.join("newer-program.scn.ron");
    let text = std::fs::read_to_string(current).unwrap();
    let header = format!("format: {FORMAT},");
    let newer = format!("format: {},", FORMAT + 1);
    std::fs::write(&path, text.replace(&header, &newer)).unwrap();
    path
}

/// A scenario of the same line with longer belts.
fn other_configuration(scratch: &Path) -> PathBuf {
    let path = scratch.join("longer-belts.scn.ron");
    let mut setup = demo_setup();
    setup.name = "demo line, 30 s belts".to_string();
    setup.conveyor_transit_s = 30.0;
    let mut app = build_app(setup);
    spawn_line(app.world_mut());
    run_until(&mut app, 1.0);
    save_scenario(app.world_mut(), &path, "longer belts", "");
    path
}

/// A world file saved with `moonshine-save` alone, without a header.
fn no_header(scratch: &Path) -> PathBuf {
    let path = scratch.join("no-header.scn.ron");
    let mut app = build_app(demo_setup());
    spawn_line(app.world_mut());
    run_until(&mut app, 1.0);
    let world = app.world_mut();
    world.trigger_save(SaveWorld::default_into_file(&path));
    world.flush();
    path
}

/// The current fixture with `line::Conveyor` renamed to `line::Belt`: what a
/// refactoring that renames a type writes if nobody raises the format.
fn renamed_type(current: &Path, scratch: &Path) -> PathBuf {
    let path = scratch.join("renamed-type.scn.ron");
    let text = std::fs::read_to_string(current).unwrap();
    std::fs::write(&path, text.replace("\"line::Conveyor\"", "\"line::Belt\""))
        .unwrap();
    path
}
