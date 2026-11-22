//! The clean room's model: the questions the particles cannot answer.

use bevy::math::Vec2;
use ch12_flow_particles::room::{RoomLayout, RoomModel, Transit};

// ANCHOR: balance_test
#[test]
fn what_the_ffus_supply_leaves_through_the_returns() {
    let mut model = RoomModel::new(RoomLayout::default());
    for off in [None, Some(3), Some(1)] {
        if let Some(i) = off {
            model.set_ffu(i, false);
        }
        let flows = model.flows();
        let imbalance = (flows.exhaust() - flows.supply()) / flows.supply();
        assert!(imbalance.abs() < 1e-4, "FFU {off:?} off: {imbalance:e}");
    }
    // FFUs 2 and 4 off: what FFUs 1 and 3 supply.
    let supply = model.flows().supply();
    assert!(
        (supply - 2.0 * 0.45 * 1.2 * 0.6 * 3600.0).abs() < 1.0,
        "{supply}"
    );
}
// ANCHOR_END: balance_test

#[test]
fn the_split_between_the_returns_comes_out_of_the_model() {
    let mut model = RoomModel::new(RoomLayout::default());
    let left = model.flows().left_return / model.flows().supply();
    // The machine stands right of center, so more air goes left.
    assert!(left > 0.5 && left < 0.6, "{left}");
    model.set_ffu(3, false);
    let left_without_ffu4 = model.flows().left_return / model.flows().supply();
    assert!(left_without_ffu4 > left, "{left_without_ffu4} vs {left}");
}

#[test]
fn the_particles_lookup_reproduces_the_cell_velocities() {
    let model = RoomModel::new(RoomLayout::default());
    let grid = model.grid();
    for (i, j) in [(0, 0), (10, 30), (59, 59), (119, 5), (40, 21)] {
        let at = grid.center(i, j);
        let looked_up = model.velocity_at(at);
        assert!((looked_up - model.cell_velocity(i, j)).length() < 1e-6);
    }
    // Outside the grid, the edge cells' values: air keeps leaving.
    let outside = model.velocity_at(Vec2::new(-0.1, 0.3));
    assert!(outside.x < -0.5, "{outside}");
}

#[test]
fn no_air_enters_the_machine() {
    let model = RoomModel::new(RoomLayout::default());
    let grid = model.grid();
    let machine = model.machine();
    for j in 0..grid.ny {
        for i in 0..grid.nx {
            let c = grid.center(i, j);
            if machine.contains(c) {
                assert_eq!(model.cell_velocity(i, j), Vec2::ZERO);
            }
        }
    }
    // Every pathline from FFU 1 leaves, all through the left return.
    let transit = model.transit(0, 40, 60.0);
    assert_eq!((transit.stalled, transit.on_machine), (0, 0));
    assert_eq!(transit.left_share, 1.0);
}

// ANCHOR: little_test
#[test]
fn the_effects_capacity_holds_the_particles_alive() {
    // The numbers of ch12_cleanroom: 1,200 particles per m^2, 16,384 each.
    let model = RoomModel::new(RoomLayout::default());
    let transits: Vec<_> = (0..4).map(|i| model.transit(i, 40, 60.0)).collect();
    let lifetime = 1.1 * transits.iter().map(|t| t.max_s).fold(0.0, f32::max);
    for (i, transit) in transits.iter().enumerate() {
        let rate = 1200.0 * model.ffu_section_flow(i);
        // Little's law: alive = arrival rate x mean time in the system.
        let alive = rate * transit.mean_residence(lifetime);
        assert!(alive < 16_384.0 * 0.9, "FFU {}: {alive}", i + 1);
    }
}
// ANCHOR_END: little_test

/// The numbers `ch12_cleanroom_report` prints, and the chapter with it. They
/// change only if the solver's arithmetic does.
#[test]
fn the_solver_gives_the_numbers_the_chapter_prints() {
    let mut model = RoomModel::new(RoomLayout::default());
    assert_eq!(model.stats().iterations, 2185);
    assert!(model.stats().last_change <= 1e-7);
    assert_eq!(model.flows().supply().round(), 4666.0);
    assert_eq!(model.flows().left_return.round(), 2528.0);
    assert_eq!(model.air_changes_per_hour().round(), 472.0);
    assert_eq!(model.transit(2, 40, 60.0).on_machine, 2);
    model.set_ffu(3, false);
    assert_eq!(model.stats().iterations, 1929);
    assert_eq!(model.flows().supply().round(), 3499.0);
    assert_eq!(model.flows().left_return.round(), 2103.0);
    // Switching it off again changes nothing, and solves nothing.
    model.set_ffu(3, false);
    assert_eq!(model.stats().iterations, 1929);
}

#[test]
fn the_flows_scale_with_the_face_velocity() {
    let mut model = RoomModel::new(RoomLayout::default());
    let supply = model.flows().supply();
    let cold = model.stats().iterations;
    model.set_face_velocity(0.3);
    // The potential is linear in the inflow: the scaled warm start is
    // nearly the solution.
    assert!(model.stats().iterations < cold / 10, "{:?}", model.stats());
    let scaled = model.flows().supply();
    assert!((scaled - supply * 0.3 / 0.45).abs() < 1.0, "{scaled}");
    assert!((model.color_scale_max() - 0.6).abs() < 1e-6);
    // The same field as a model solved from scratch at 0.3 m/s.
    let mut layout = RoomLayout::default();
    for ffu in &mut layout.ffus {
        ffu.face_velocity = 0.3;
    }
    let fresh = RoomModel::new(layout);
    for (i, j) in [(10, 30), (59, 59), (119, 5), (40, 21)] {
        let (a, b) = (model.cell_velocity(i, j), fresh.cell_velocity(i, j));
        assert!((a - b).length() < 1e-4, "({i}, {j}): {a} vs {b}");
    }
}

#[test]
fn the_mean_residence_counts_what_the_view_shows() {
    let transit = Transit {
        mean_s: 5.0,
        on_machine: 2,
        stalled: 1,
        seeds: 10,
        ..Transit::default()
    };
    // Seven leave after 5 s on average, one stays for the whole lifetime,
    // and the two that hit the machine are killed at once.
    assert!((transit.mean_residence(20.0) - (7.0 * 5.0 + 20.0) / 10.0).abs() < 1e-6);
    // A lifetime shorter than the mean cuts every particle's time short.
    assert!((transit.mean_residence(4.0) - (7.0 * 4.0 + 4.0) / 10.0).abs() < 1e-6);
}

#[test]
fn the_machine_takes_its_volume_from_the_room() {
    let model = RoomModel::new(RoomLayout::default());
    // 6 m x 3 m less the machine's 1.4 m x 1.1 m, 0.6 m deep.
    assert!((model.volume() - (18.0 - 1.54) * 0.6).abs() < 1e-4);
    let grid = model.grid();
    assert_eq!((grid.nx, grid.ny), (120, 60));
    assert_eq!(grid.center(0, 0), Vec2::splat(0.025));
}
