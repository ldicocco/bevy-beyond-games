//! The vehicles' pieces that need no world (Volume 2, Chapter 12).

use std::collections::BTreeMap;

use bevy::prelude::*;
use twin2_physics::vehicles::Vehicle;
use twin2_physics::vehicles::drive::{Drive, DriveLimits};
use twin2_physics::vehicles::fields::{FieldSet, FieldState, SLOW_M_S};
use twin2_physics::vehicles::follow::wrap;
use twin2_physics::vehicles::traffic::{Zone, deadlocked};

#[test]
fn the_drive_follows_a_command_within_its_limits() {
    let limits = DriveLimits::TOTE_CARRIER;
    let mut drive = Drive {
        command_speed: 2.0,
        ..default()
    };
    let dt = 1.0 / 64.0;
    for _ in 0..64 {
        drive.step(&limits, dt);
    }
    // Half a meter per second squared for a second.
    assert!((drive.speed - 0.5).abs() < 1e-5);
    for _ in 0..128 {
        drive.step(&limits, dt);
    }
    // Never above the top speed, whatever the command.
    assert_eq!(drive.speed, limits.speed);
    drive.emergency = true;
    for _ in 0..43 {
        drive.step(&limits, dt);
    }
    // 1.5 m/s² stops it from 1 m/s in two thirds of a second.
    assert_eq!(drive.speed, 0.0);
}

#[test]
fn stopping_distance_and_its_inverse() {
    let limits = DriveLimits::TOTE_CARRIER;
    assert_eq!(limits.stopping_distance(1.0), 1.0);
    assert_eq!(limits.speed_to_stop_within(1.0), 1.0);
    assert_eq!(limits.speed_to_stop_within(-0.5), 0.0);
}

#[test]
fn a_lane_is_one_zone_both_ways() {
    let (a, b) = (
        Entity::from_raw_u32(1).unwrap(),
        Entity::from_raw_u32(2).unwrap(),
    );
    assert_eq!(Zone::lane(a, b), Zone::lane(b, a));
}

#[test]
fn angles_wrap_into_a_half_turn_either_way() {
    let quarter = std::f32::consts::FRAC_PI_2;
    assert!((wrap(3.0 * quarter) + quarter).abs() < 1e-6);
    assert!((wrap(-3.0 * quarter) - quarter).abs() < 1e-6);
    assert_eq!(wrap(0.25), 0.25);
}

#[test]
fn a_cycle_of_waits_is_a_deadlock_and_a_chain_is_not() {
    let v: Vec<Entity> = (1..=4).map(|i| Entity::from_raw_u32(i).unwrap()).collect();
    let chain = BTreeMap::from([(v[0], v[1]), (v[1], v[2])]);
    assert_eq!(deadlocked(&chain), None);
    let cycle =
        BTreeMap::from([(v[0], v[1]), (v[1], v[2]), (v[2], v[1]), (v[3], v[0])]);
    assert_eq!(deadlocked(&cycle), Some(vec![v[1], v[2]]));
}

#[test]
fn fields_grow_with_speed_and_see_only_ahead() {
    let vehicle = Vehicle::TOTE_CARRIER;
    let slow = FieldSet::for_speed(&vehicle, 0.3);
    let fast = FieldSet::for_speed(&vehicle, 1.0);
    assert!(fast.protective_m > slow.protective_m && fast.warning_m > slow.warning_m);
    assert_eq!(fast.contains(Vec2::new(0.5, 0.0)), (true, true));
    assert_eq!(fast.contains(Vec2::new(1.5, 0.0)), (false, true));
    assert_eq!(fast.contains(Vec2::new(0.5, 0.6)), (false, false));
    assert_eq!(fast.contains(Vec2::new(-0.1, 0.0)), (false, false));

    // A stopped vehicle judges its fields at its creep speed, and drives on
    // a moment after the protective field clears.
    let mut state = FieldState::default();
    let at_creep = FieldSet::for_speed(&vehicle, SLOW_M_S).protective_m;
    assert!(state.update(&vehicle, 0.0, [Vec2::new(at_creep - 0.01, 0.0)], 0.1));
    assert!(state.update(&vehicle, 0.0, [], 0.5));
    assert!(!state.update(&vehicle, 0.0, [], 0.6));
}
