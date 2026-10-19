//! The clean room's model: the questions the particles cannot answer.

use bevy::math::Vec2;
use ch12_flow_particles::room::{RoomLayout, RoomModel};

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
