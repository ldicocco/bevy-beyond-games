// harness: headless
//! Saving, loading, resuming and branching a scenario of the chapter's line.
//!
//! The line runs for two simulated hours, is paused and saved. A fresh app,
//! with a line of its own and twenty unrelated entities, loads the file: the
//! program prints what the load replaced, the entity map, and checks every
//! entity reference. The loaded line then runs for one more hour and is
//! compared with a run of three hours without a break. Last, twenty branches
//! start from the saved state, each with new random streams.
//!
//! Demonstrates: SaveWorld, LoadWorld, Save, Unload, Saved, Loaded, entity
//! mapping, saved random streams, resuming and branching.
//!
//! Run with: `cargo run -p ch03-scenarios --example ch03_scenarios`

use std::path::Path;

use bevy::ecs::entity::EntityHashMap;
use bevy::prelude::*;
use ch02_randomness::stats::Estimate;
use ch03_scenarios::line::*;
use ch03_scenarios::scenario::{load_scenario, save_scenario};
use ch03_scenarios::view::StackLight;
use moonshine_save::prelude::*;

/// Marks the entities a fresh app has before it loads anything.
#[derive(Component)]
struct Unrelated;

/// The entity map of the last load: file entity -> world entity.
#[derive(Resource, Default)]
struct LastEntityMap(EntityHashMap<Entity>);

/// How many entities the last save wrote.
#[derive(Resource, Default)]
struct LastSaveSize(usize);

fn main() {
    let path = std::env::temp_dir()
        .join("ch03_scenarios")
        .join("after-2h.scn.ron");

    println!("== the original run: 2 h, paused and saved ==");
    // ANCHOR: original
    let mut original = build_app(demo_setup());
    original.init_resource::<LastSaveSize>();
    original.add_observer(|saved: On<Saved>, mut size: ResMut<LastSaveSize>| {
        size.0 = saved.entities().count();
    });
    spawn_line(original.world_mut());
    run_until(&mut original, 2.0);
    // Between two updates the line is at a tick boundary. Pausing first
    // puts `Paused` into the file: the scenario comes back paused.
    set_run_state(original.world_mut(), RunState::Paused);
    save_scenario(
        original.world_mut(),
        &path,
        "after 2 h",
        "the demo line two hours into a shift",
    );
    // ANCHOR_END: original
    print_line(original.world_mut());
    println!(
        "saved {}: {} entities and the header, {} bytes",
        path.file_name().unwrap().display(),
        original.world().resource::<LastSaveSize>().0,
        std::fs::metadata(&path).unwrap().len()
    );

    println!("\n== a fresh app with a line of its own and 20 unrelated entities ==");
    // ANCHOR: fresh
    let mut fresh = build_app(demo_setup());
    fresh.init_resource::<LastEntityMap>();
    fresh.add_observer(|loaded: On<Loaded>, mut map: ResMut<LastEntityMap>| {
        map.0 = loaded.entity_map.clone();
    });
    fresh.world_mut().spawn_batch((0..20).map(|_| Unrelated));
    spawn_line(fresh.world_mut());
    run_until(&mut fresh, 1.0);
    println!("before the load: {}", census(fresh.world_mut()));
    let info = load_scenario(fresh.world_mut(), &path).expect("the scenario loads");
    // The next update lets the view build stack lights for the new stations.
    fresh.update();
    println!("after the load:  {}", census(fresh.world_mut()));
    // ANCHOR_END: fresh
    println!(
        "loaded \"{}\", saved at {}",
        info.name,
        hms(info.saved_at_s)
    );
    print_entity_map(fresh.world_mut());
    // ANCHOR: check
    let problems = check_references(fresh.world_mut());
    println!(
        "every entity reference points at an entity of the right kind: {}",
        if problems.is_empty() { "yes" } else { "NO" }
    );
    for problem in problems {
        println!("  {problem}");
    }
    // ANCHOR_END: check

    println!(
        "\n== resume: 2 h, saved, loaded, 1 h more, against 3 h without a break =="
    );
    // ANCHOR: resume
    set_run_state(fresh.world_mut(), RunState::Running);
    run_until(&mut fresh, 3.0);
    let mut straight = build_app(demo_setup());
    spawn_line(straight.world_mut());
    run_until(&mut straight, 3.0);
    let resumed = snapshot(fresh.world_mut());
    let uninterrupted = snapshot(straight.world_mut());
    // ANCHOR_END: resume
    println!(
        "{:<15} {:>9} {:>10} {:>9} {:>9}",
        "", "released", "completed", "scrapped", "mean WIP"
    );
    for (label, run) in [("3 h straight", &uninterrupted), ("2 h + 1 h", &resumed)] {
        let c = &run.counters;
        println!(
            "{label:<15} {:>9} {:>10} {:>9} {:>9.3}",
            c.released,
            c.completed,
            c.scrapped,
            c.wip_area / run.clock.now_s
        );
    }
    println!(
        "the whole state, every generator included, is identical: {}",
        if resumed == uninterrupted {
            "yes"
        } else {
            "no"
        }
    );

    println!("\n== twenty branches of one more hour from the saved state ==");
    let seeds: Vec<u64> = (101..=120).collect();
    let redrawn = run_branches(&path, &seeds, branch);
    let kept = run_branches(&path, &seeds, branch_streams_only);
    println!("parts completed in the third hour, branch seeds 101 to 120:");
    for (label, results) in [("futures drawn again", &redrawn), ("futures kept", &kept)]
    {
        let parts: Vec<f64> = results.iter().map(|r| r.completed as f64).collect();
        let estimate = Estimate::of(&parts);
        let mill_failed = results.iter().filter(|r| r.mill_failed).count();
        println!(
            "  {label:<20} mean {:.1} +/- {:.1}, sd {:.1}, range {:.0} to {:.0}; \
             mill failed in {mill_failed} of 20",
            estimate.mean,
            estimate.half_width(0.95),
            estimate.sd,
            parts.iter().copied().fold(f64::INFINITY, f64::min),
            parts.iter().copied().fold(0.0, f64::max),
        );
    }
}

/// What one branch did in its hour.
struct BranchResult {
    completed: u64,
    mill_failed: bool,
}

// ANCHOR: branches
/// Loads the scenario once per seed into an app of its own, starts a branch
/// with `start`, and runs it for one hour.
fn run_branches(
    path: &Path,
    seeds: &[u64],
    start: fn(&mut World, u64),
) -> Vec<BranchResult> {
    seeds
        .iter()
        .map(|&seed| {
            let mut app = build_app(demo_setup());
            let world = app.world_mut();
            load_scenario(world, path).expect("the scenario loads");
            let before = snapshot(world);
            start(world, seed);
            set_run_state(world, RunState::Running);
            run_until(&mut app, 3.0);
            let after = snapshot(app.world_mut());
            BranchResult {
                completed: after.counters.completed - before.counters.completed,
                mill_failed: after.stations[1].stats.failures
                    > before.stations[1].stats.failures,
            }
        })
        .collect()
}
// ANCHOR_END: branches

fn print_line(world: &mut World) {
    let line = snapshot(world);
    println!("station  status   holds      good scrapped failures");
    for station in &line.stations {
        let holds = station
            .holds
            .map_or("-".to_string(), |serial| format!("part {serial}"));
        println!(
            "{:<8} {:<8} {:<9} {:>5} {:>8} {:>8}",
            station.name,
            format!("{:?}", station.status),
            holds,
            station.stats.good,
            station.stats.scrapped,
            station.stats.failures
        );
    }
    for (index, load) in line.conveyors.iter().enumerate() {
        let parts: Vec<String> =
            load.iter().map(|(serial, _)| serial.to_string()).collect();
        println!(
            "{} -> {}: {}",
            line.stations[index].name,
            line.stations[index + 1].name,
            if parts.is_empty() {
                "empty".to_string()
            } else {
                format!("parts {}", parts.join(", "))
            }
        );
    }
}

/// Counts what a world holds, by kind.
fn census(world: &mut World) -> String {
    let count = |world: &mut World, filter: fn(&EntityRef) -> bool| {
        world
            .query::<EntityRef>()
            .iter(world)
            .filter(filter)
            .count()
    };
    let lines = count(world, |e| e.contains::<Line>());
    let stations = count(world, |e| e.contains::<Station>());
    let parts = count(world, |e| e.contains::<Part>());
    let lights = count(world, |e| e.contains::<StackLight>());
    let unrelated = count(world, |e| e.contains::<Unrelated>());
    let clock = now_s(world).map_or("-".to_string(), hms);
    format!(
        "{lines} line at {clock}, {stations} stations, {parts} parts, \
         {lights} stack lights, {unrelated} unrelated"
    )
}

/// The entity map of the load, for the named entities, and a count of parts.
fn print_entity_map(world: &mut World) {
    let map = &world.resource::<LastEntityMap>().0;
    let mut named: Vec<(String, Entity, Entity)> = Vec::new();
    let mut parts = 0;
    for (&file, &here) in map {
        match world.get::<Name>(here) {
            Some(name) => named.push((name.to_string(), file, here)),
            None => parts += 1,
        }
    }
    named.sort_by_key(|(_, file, _)| file.index_u32());
    println!("entity map, file -> this world ({} entities):", map.len());
    for (name, file, here) in named {
        println!("  {name:<14} {file:>6} -> {here}");
    }
    println!("  and {parts} parts");
}
