//! Totes and the discrete mode's vehicles (Volume 2, Chapter 12).

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_core::prelude::*;

const STEPS_PER_UPDATE: u32 = 600;

fn vehicles(round_trip_s: f32) -> VehiclesConfig {
    VehiclesConfig {
        fleet: 1,
        tote_capacity: 4,
        dock_places: 2,
        distance_m: 20.0,
        transfer_s: 15.0,
        pickup_s: 60.0,
        round_trip_s,
    }
}

#[test]
fn a_dock_fills_totes_and_stops_when_every_place_is_full() {
    let params = vehicles(150.0);
    let mut dock = ToteDock::default();
    for _ in 0..4 {
        dock.pack(&params, 10.0);
    }
    // The full tote moved to the other place; a new one is being filled.
    assert_eq!((dock.filling, dock.full.len(), dock.ready()), (0, 1, 1));
    for _ in 0..4 {
        dock.pack(&params, 20.0);
    }
    // Both places hold full totes: no room.
    assert_eq!((dock.ready(), dock.has_room(&params)), (2, false));
    dock.take(&params, 30.0);
    // The oldest left after 20 s; the other moved over; room again.
    assert_eq!((dock.taken, dock.waited_s), (1, 20.0));
    assert_eq!(
        (dock.ready(), dock.filling, dock.has_room(&params)),
        (1, 0, true)
    );
}

/// With one place at the dock, the full tote stays where it was filled:
/// nothing can be packed until a vehicle takes it. A vehicle that finds no
/// full tote takes nothing.
#[test]
fn a_dock_with_one_place_waits_for_every_tote() {
    let params = VehiclesConfig {
        dock_places: 1,
        ..vehicles(150.0)
    };
    let mut dock = ToteDock::default();
    dock.take(&params, 5.0);
    assert_eq!((dock.taken, dock.waited_s), (0, 0.0));
    for _ in 0..4 {
        dock.pack(&params, 10.0);
    }
    assert_eq!(
        (dock.filling, dock.full.len(), dock.ready(), dock.totes),
        (4, 0, 1, 1)
    );
    assert!(!dock.has_room(&params));
    dock.take(&params, 25.0);
    assert_eq!((dock.taken, dock.waited_s, dock.filling), (1, 15.0, 0));
    assert_eq!((dock.ready(), dock.has_room(&params)), (0, true));
}

fn run_hour(vehicles: Option<VehiclesConfig>) -> (LineKpis, Option<ToteDock>) {
    let core = TwinCorePlugin {
        config: Some(LineConfig {
            seed: 42,
            vehicles,
            ..default()
        }),
        ..default()
    };
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, core))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(STEPS_PER_UPDATE));
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);
    app.finish();
    app.cleanup();
    while run_time_s(app.world()) < 3600.0 - 1e-6 {
        app.update();
    }
    let kpis = line_state::<LineKpis>(app.world()).clone();
    let world = app.world_mut();
    let dock = world.query::<&ToteDock>().iter(world).next().cloned();
    (kpis, dock)
}

#[test]
fn vehicles_that_keep_up_change_nothing_upstream() {
    let (without, _) = run_hour(None);
    let (with, dock) = run_hour(Some(vehicles(150.0)));
    let dock = dock.unwrap();
    assert_eq!(with.completed, without.completed);
    assert_eq!(u64::from(dock.totes), with.completed / 4);
    assert!(dock.delivered + 2 >= dock.totes, "{dock:?}");
}

#[test]
fn a_vehicle_that_cannot_keep_up_backs_up_the_line() {
    let (without, _) = run_hour(None);
    // Fifty minutes a trip: two totes in the hour.
    let (with, dock) = run_hour(Some(vehicles(3000.0)));
    let dock = dock.unwrap();
    assert!(dock.taken <= 2, "{dock:?}");
    assert!(with.completed < without.completed);
    // At most the parts of the totes taken and of the two full ones on the
    // dock: then the line stops.
    assert!(with.completed <= 4 * u64::from(dock.taken + 2));
}
