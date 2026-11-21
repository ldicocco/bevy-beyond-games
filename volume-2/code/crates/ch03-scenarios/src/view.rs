//! A view of the line, for a program without a window: one stack light per
//! station, the colored lamp column that sits on top of real machines.
//!
//! The lights are derived from the model and never saved. They carry
//! `Unload`, so a load despawns them, and a system rebuilds them for every
//! station that appears, whether it was spawned or loaded.

use bevy::prelude::*;
use moonshine_save::prelude::*;

use crate::line::{Station, StationStatus};

// ANCHOR: stack_light
/// A stack light on top of a station. Not reflected, so it could not be
/// saved even by mistake; `Unload` makes a load despawn it.
#[derive(Component, Debug)]
#[require(Unload)]
pub struct StackLight {
    pub station: Entity,
    pub lamp: Lamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lamp {
    Green,
    Yellow,
    Red,
}

impl Lamp {
    pub fn for_status(status: StationStatus) -> Self {
        match status {
            StationStatus::Working => Self::Green,
            StationStatus::Starved | StationStatus::Blocked => Self::Yellow,
            StationStatus::Down => Self::Red,
        }
    }
}

/// Builds a light for every new station. A system with `Added` runs after
/// a load has finished, when the station has all its components.
fn build_stack_lights(
    stations: Query<(Entity, &StationStatus), Added<Station>>,
    mut commands: Commands,
) {
    for (station, status) in &stations {
        commands.spawn(StackLight {
            station,
            lamp: Lamp::for_status(*status),
        });
    }
}
// ANCHOR_END: stack_light

fn update_stack_lights(
    stations: Query<&StationStatus>,
    mut lights: Query<&mut StackLight>,
) {
    for mut light in &mut lights {
        if let Ok(status) = stations.get(light.station) {
            let lamp = Lamp::for_status(*status);
            if light.lamp != lamp {
                light.lamp = lamp;
            }
        }
    }
}

/// The view: stack lights that follow the stations.
pub struct LineViewPlugin;

impl Plugin for LineViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (build_stack_lights, update_stack_lights).chain());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::line::{build_app, demo_setup, run_until, spawn_line};

    #[test]
    fn every_station_has_one_light_that_follows_its_status() {
        let mut app = build_app(demo_setup());
        spawn_line(app.world_mut());
        for hour in 1..=3 {
            run_until(&mut app, f64::from(hour));
            let world = app.world_mut();
            let mut lights = world.query::<&StackLight>();
            let mut lit: Vec<(Entity, Lamp)> = lights
                .iter(world)
                .map(|light| (light.station, light.lamp))
                .collect();
            lit.sort_by_key(|(station, _)| *station);
            let mut stations = world.query::<(Entity, &StationStatus)>();
            let mut expected: Vec<(Entity, Lamp)> = stations
                .iter(world)
                .map(|(station, status)| (station, Lamp::for_status(*status)))
                .collect();
            expected.sort_by_key(|(station, _)| *station);
            assert_eq!(lit, expected, "after {hour} h");
        }
    }
}
