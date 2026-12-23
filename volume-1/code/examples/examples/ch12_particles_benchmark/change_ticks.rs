//! Summary ticks: skipping whole tables that did not change.

use bevy::prelude::*;

use crate::{PARTICLES, median_ms, median_system_ms, row, time};

// ANCHOR: summary_types
/// A sensor reading with a per-table "something changed" tick (new in 0.20).
#[derive(Component)]
#[component(summary_tick)]
struct Temperature(f32);

/// The same data without a summary tick, to measure the cost of keeping one.
#[derive(Component)]
struct PlainTemperature(f32);

/// Most sensors are idle...
#[derive(Component)]
struct Idle;

/// ...and a few are being heated, so their readings change every frame.
#[derive(Component)]
struct Heated;
// ANCHOR_END: summary_types

/// How many changed readings the last report found (to check the two
/// reporting strategies agree).
#[derive(Resource, Default)]
struct Found(usize);

fn heat(mut sensors: Query<&mut Temperature, With<Heated>>) {
    for mut t in &mut sensors {
        t.0 += 0.1;
    }
}

// ANCHOR: report_systems
/// Checks the change tick of every single entity.
fn report_with_filter(
    changed: Query<&Temperature, Changed<Temperature>>,
    mut found: ResMut<Found>,
) {
    found.0 = changed.iter().count();
}

/// Looks at one summary tick per table chunk and only scans chunks in which
/// something changed since this system last ran.
fn report_with_summary_tick(
    sensors: Query<Ref<Temperature>>,
    mut found: ResMut<Found>,
) {
    found.0 = 0;
    for chunk in sensors.contiguous_iter().expect("dense query") {
        let (values, ticks) = ContiguousRef::split(chunk);
        if ticks.summary_tick_is_changed() == Some(false) {
            continue; // nothing in this whole chunk changed: skip it
        }
        found.0 += values
            .iter()
            .zip(ticks.is_changed_iter())
            .filter(|(_, changed)| *changed)
            .count();
    }
}
// ANCHOR_END: report_systems

fn touch_all(mut sensors: Query<&mut Temperature>) {
    for mut t in &mut sensors {
        t.0 += 0.001;
    }
}

/// The same writes through contiguous iteration: the summary tick is
/// updated once per chunk instead of once per entity.
fn touch_all_contiguous(mut sensors: Query<&mut Temperature>) {
    for mut chunk in sensors.contiguous_iter_mut().expect("dense query") {
        for t in chunk.iter_mut() {
            t.0 += 0.001;
        }
    }
}

fn touch_all_plain(mut sensors: Query<&mut PlainTemperature>) {
    for mut t in &mut sensors {
        t.0 += 0.001;
    }
}

pub fn run() {
    let heated = PARTICLES / 100;
    println!();
    println!(
        "4. Change detection: find the {heated} changed sensors among {PARTICLES}"
    );

    let mut world = World::new();
    world.init_resource::<Found>();
    world.spawn_batch((0..PARTICLES - heated).map(|_| (Temperature(20.0), Idle)));
    world.spawn_batch((0..heated).map(|_| (Temperature(20.0), Heated)));

    let heat = world.register_system(heat);
    for (label, report) in [
        (
            "Changed<Temperature> filter",
            world.register_system(report_with_filter),
        ),
        (
            "contiguous_iter + summary tick",
            world.register_system(report_with_summary_tick),
        ),
    ] {
        let ms = median_ms(|| {
            world.run_system(heat).expect("heat runs");
            time(|| world.run_system(report).expect("report runs"))
        });
        row(
            &format!("{label} ({} found)", world.resource::<Found>().0),
            ms,
        );
    }

    let mut plain = World::new();
    plain.spawn_batch((0..PARTICLES).map(|_| PlainTemperature(20.0)));
    row(
        "write all, no summary tick",
        median_system_ms(&mut plain, touch_all_plain),
    );
    row(
        "write all, with summary tick",
        median_system_ms(&mut world, touch_all),
    );
    row(
        "write all, with summary tick, contiguous",
        median_system_ms(&mut world, touch_all_contiguous),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_reports_find_exactly_the_changed_sensors() {
        let mut world = World::new();
        world.init_resource::<Found>();
        world.spawn_batch((0..990).map(|_| (Temperature(20.0), Idle)));
        world.spawn_batch((0..10).map(|_| (Temperature(20.0), Heated)));
        let heat = world.register_system(heat);
        for report in [
            world.register_system(report_with_filter),
            world.register_system(report_with_summary_tick),
        ] {
            let found = |world: &mut World| {
                world.run_system(report).unwrap();
                world.resource::<Found>().0
            };
            // A system's first run sees every sensor as newly added.
            assert_eq!(found(&mut world), 1000);
            world.run_system(heat).unwrap();
            assert_eq!(found(&mut world), 10);
            assert_eq!(found(&mut world), 0, "nothing changed since the last run");
        }
    }
}
