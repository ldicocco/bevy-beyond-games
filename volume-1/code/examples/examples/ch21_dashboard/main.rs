// harness: window frame=150
//! A production-line dashboard: KPI cards, line controls and tabbed detail views, built
//! with bevy_ui, BSN and the headless widgets of `bevy_ui_widgets`.
//!
//! Demonstrates: UI nodes as entities, flexbox and CSS grid layout, px/percent/rem units,
//! text with a bundled font, borders, rounded corners, shadows, scrolling (`ScrollArea`),
//! `FixedNode`, `Button`/`Slider`/`Checkbox`/`TabList` with `Hovered`, `Pressed`,
//! `Checked` and `Selected`, `ValueChange`/`Activate` observers, and binding resources
//! to the UI with change detection.
//!
//! Controls: Start/Stop buttons, the speed slider, the heater checkbox, the tabs (mouse,
//! or Tab + arrow keys); `+`/`-` change the root font size (`RemSize`).
//! Start on another tab with `-- --tab throughput` or `-- --tab alarms`.
//!
//! Run with: `cargo run --example ch21_dashboard`

mod bindings;
mod ui;

use std::collections::VecDeque;

use bevy::{input_focus::tab_navigation::TabNavigationPlugin, prelude::*};

/// Simulated seconds per fixed step. The fixed step runs at 20 Hz, so the simulation
/// runs 20 times faster than real time.
const SIM_DT: f32 = 1.0;
/// Number of throughput samples kept for the trend chart (one every 10 simulated s).
pub const HISTORY_LEN: usize = 60;

// ANCHOR: model
/// A machine on the line. This is the *model*: it knows nothing about the UI.
#[derive(Component)]
pub struct Station {
    pub ideal_pph: f32,
    pub actual_pph: f32,
    pub temperature_c: f32,
    pub down_for_s: f32,
}

/// Marks the one station that has a heater.
#[derive(Component)]
pub struct Oven;

/// What the operator controls. Widgets *write* this; the simulation *reads* it.
#[derive(Resource)]
pub struct LineControl {
    pub running: bool,
    pub speed: f32,
    pub heater_on: bool,
}

/// Derived numbers the dashboard displays. The simulation writes this.
#[derive(Resource, Default)]
pub struct Kpis {
    pub throughput_pph: f32,
    /// Share of time the line was producing, smoothed over ~10 minutes.
    pub availability: f32,
    pub oee: f32,
    pub produced: f32,
    pub oven_c: f32,
    pub history: VecDeque<f32>,
}

/// Timestamped alarm messages, oldest first.
#[derive(Resource, Default)]
pub struct AlarmLog(pub Vec<(f32, String)>);

#[derive(Resource, Default)]
pub struct SimClock(pub f32);

/// The batch being produced, typed by the operator.
#[derive(Resource)]
pub struct BatchId(pub String);
// ANCHOR_END: model

/// Which tab is selected at startup (from the command line).
#[derive(Resource, Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Page {
    #[default]
    Stations,
    Throughput,
    Alarms,
}

// ANCHOR: main
fn main() {
    let start_page = match std::env::args()
        .skip_while(|a| a != "--tab")
        .nth(1)
        .as_deref()
    {
        Some("throughput") => Page::Throughput,
        Some("alarms") => Page::Alarms,
        _ => Page::Stations,
    };
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Line A - dashboard".into(),
                    resolution: (1280, 760).into(),
                    ..default()
                }),
                ..default()
            }),
            // Tab / Shift+Tab move keyboard focus between widgets.
            TabNavigationPlugin,
        ))
        .insert_resource(Time::<Fixed>::from_hz(20.0))
        .insert_resource(LineControl {
            running: true,
            speed: 1.0,
            heater_on: true,
        })
        .insert_resource(start_page)
        .insert_resource(Kpis {
            availability: 1.0,
            ..default()
        })
        .init_resource::<AlarmLog>()
        .init_resource::<SimClock>()
        .insert_resource(BatchId("B-1042".into()))
        .add_systems(Startup, (spawn_line, warm_up, ui::spawn_dashboard).chain())
        .add_systems(
            FixedUpdate,
            (simulate_stations, compute_kpis, detect_alarms).chain(),
        )
        .add_plugins(bindings::BindingsPlugin)
        .run();
}
// ANCHOR_END: main

fn spawn_line(mut commands: Commands) {
    let stations = [
        ("Press", 520.0, false),
        ("Oven", 480.0, true),
        ("Packer", 540.0, false),
        ("Labeler", 600.0, false),
    ];
    for (name, ideal_pph, is_oven) in stations {
        let mut station = commands.spawn((
            Name::new(name),
            Station {
                ideal_pph,
                actual_pph: 0.0,
                temperature_c: 25.0,
                down_for_s: 0.0,
            },
        ));
        if is_oven {
            station.insert(Oven);
        }
    }
}

/// Run ten simulated minutes before the window opens, so the charts have history.
fn warm_up(world: &mut World) {
    for _ in 0..600 {
        world.run_schedule(FixedUpdate);
    }
}

// ANCHOR: simulate
/// Physics of each station: temperature, faults and production rate.
fn simulate_stations(
    control: Res<LineControl>,
    mut clock: ResMut<SimClock>,
    mut stations: Query<(&Name, &mut Station, Has<Oven>)>,
    mut log: ResMut<AlarmLog>,
) {
    clock.0 += SIM_DT;
    let t = clock.0;
    for (name, mut station, is_oven) in &mut stations {
        // First-order thermal models: the oven follows its heater, the others
        // warm up a little with speed.
        let (target_c, tau_s) = if is_oven {
            (if control.heater_on { 190.0 } else { 25.0 }, 60.0)
        } else {
            let machine_heat = if control.running {
                12.0 * control.speed
            } else {
                0.0
            };
            (25.0 + machine_heat, 180.0)
        };
        station.temperature_c += (target_c - station.temperature_c) * SIM_DT / tau_s;

        // A scripted fault: the packer jams for 25 s every 5 minutes.
        if name.as_str() == "Packer" && t % 300.0 == 150.0 {
            station.down_for_s = 25.0;
            log.0.push((t, "Packer: jam detected, line blocked".into()));
        }
        // Real machines never run perfectly steadily: a slow, deterministic wobble.
        let wobble = 1.0 - 0.04 * (0.5 + 0.5 * (t / 37.0 + station.ideal_pph).sin());
        let mut rate = if control.running {
            station.ideal_pph * control.speed * wobble
        } else {
            0.0
        };
        if is_oven {
            // A cold oven has to slow the line down to cure the parts.
            rate *= ((station.temperature_c - 25.0) / 135.0).clamp(0.0, 1.0);
        }
        if station.down_for_s > 0.0 {
            station.down_for_s -= SIM_DT;
            rate = 0.0;
            if station.down_for_s <= 0.0 {
                log.0.push((t, format!("{name}: jam cleared")));
            }
        }
        station.actual_pph = rate;
    }
}
// ANCHOR_END: simulate

// ANCHOR: kpis
/// Aggregates the stations into line KPIs and a trend history.
fn compute_kpis(
    stations: Query<(&Station, Has<Oven>)>,
    mut kpis: ResMut<Kpis>,
    mut window: Local<(f32, u32)>,
) {
    // A line is as fast as its slowest station (its bottleneck).
    let line_rate = stations
        .iter()
        .map(|(s, _)| s.actual_pph)
        .fold(f32::INFINITY, f32::min);
    let ideal_rate = stations
        .iter()
        .map(|(s, _)| s.ideal_pph)
        .fold(f32::INFINITY, f32::min);
    let oven_c = stations
        .iter()
        .find(|(_, is_oven)| *is_oven)
        .map_or(0.0, |(s, _)| s.temperature_c);

    // OEE = availability x performance x quality (simplified).
    let producing = if line_rate > 0.0 { 1.0 } else { 0.0 };
    kpis.availability += (producing - kpis.availability) * SIM_DT / 600.0;
    let performance = (line_rate / ideal_rate).min(1.0);
    let quality = if oven_c >= 160.0 { 0.985 } else { 0.90 };
    kpis.throughput_pph = line_rate;
    kpis.oee = kpis.availability * performance * quality;
    kpis.produced += line_rate * SIM_DT / 3600.0;
    kpis.oven_c = oven_c;

    // One trend sample every 10 simulated seconds (the average over that window).
    let (sum, count) = &mut *window;
    *sum += line_rate;
    *count += 1;
    if *count == 10 {
        kpis.history.push_back(*sum / 10.0);
        if kpis.history.len() > HISTORY_LEN {
            kpis.history.pop_front();
        }
        (*sum, *count) = (0.0, 0);
    }
}

/// Logs alarms on the rising and falling edge of each condition.
fn detect_alarms(
    control: Res<LineControl>,
    kpis: Res<Kpis>,
    clock: Res<SimClock>,
    mut log: ResMut<AlarmLog>,
    mut previous: Local<(bool, bool)>,
) {
    let (t, oven_c) = (clock.0, kpis.oven_c);
    let (was_cold, was_overspeed) = &mut *previous;
    let oven_cold = control.running && oven_c < 160.0;
    if oven_cold != *was_cold {
        *was_cold = oven_cold;
        log.0.push(if oven_cold {
            (
                t,
                format!("Oven below 160 C ({oven_c:.0} C): line slowed down"),
            )
        } else {
            (t, "Oven back at process temperature".into())
        });
    }
    let overspeed = control.speed > 1.2;
    if overspeed != *was_overspeed {
        *was_overspeed = overspeed;
        log.0.push(if overspeed {
            (t, "Speed above 120 %: increased wear".into())
        } else {
            (t, "Speed back to 120 % or less".into())
        });
    }
}
// ANCHOR_END: kpis

/// Formats simulated seconds as `hh:mm:ss`.
pub fn clock_text(t: f32) -> String {
    let t = t as u32;
    format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    /// The model part of the app: resources, stations and the fixed-step systems.
    fn line() -> World {
        let mut world = World::new();
        world.insert_resource(LineControl {
            running: true,
            speed: 1.0,
            heater_on: true,
        });
        world.insert_resource(Kpis {
            availability: 1.0,
            ..default()
        });
        world.init_resource::<AlarmLog>();
        world.init_resource::<SimClock>();
        let mut schedule = Schedule::new(FixedUpdate);
        schedule.add_systems((simulate_stations, compute_kpis, detect_alarms).chain());
        world.add_schedule(schedule);
        world.run_system_once(spawn_line).unwrap();
        world
    }

    fn step(world: &mut World, steps: u32) {
        for _ in 0..steps {
            world.run_schedule(FixedUpdate);
        }
    }

    fn alarms_since(world: &World, t: f32) -> Vec<String> {
        let log = &world.resource::<AlarmLog>().0;
        log.iter()
            .filter(|(at, _)| *at > t)
            .map(|(_, message)| message.clone())
            .collect()
    }

    #[test]
    fn clock_text_formats_hours_minutes_seconds() {
        assert_eq!(clock_text(0.0), "00:00:00");
        assert_eq!(clock_text(59.9), "00:00:59");
        assert_eq!(clock_text(3725.0), "01:02:05");
    }

    #[test]
    fn the_packer_jams_for_25_seconds_every_5_minutes() {
        let mut world = line();
        step(&mut world, 149);
        let mut stopped = Vec::new();
        for _ in 0..40 {
            step(&mut world, 1);
            if world.resource::<Kpis>().throughput_pph == 0.0 {
                stopped.push(world.resource::<SimClock>().0);
            }
        }
        // The bottleneck station stops the whole line.
        assert_eq!(stopped.len(), 25);
        assert_eq!(stopped[0], 150.0);
        let log = &world.resource::<AlarmLog>().0;
        let jam: Vec<_> = log
            .iter()
            .filter(|(_, m)| m.starts_with("Packer"))
            .collect();
        assert_eq!(jam.len(), 2);
        assert_eq!(
            *jam[0],
            (150.0, "Packer: jam detected, line blocked".into())
        );
        assert_eq!(jam[1].1, "Packer: jam cleared");
        assert_eq!(jam[1].0, stopped[24]);
    }

    #[test]
    fn a_cold_oven_slows_the_line_and_raises_an_alarm() {
        let mut world = line();
        step(&mut world, 1);
        // The oven starts at room temperature and heats up.
        let first = &world.resource::<AlarmLog>().0[0];
        assert_eq!(first.0, 1.0);
        assert!(
            first.1.starts_with("Oven below 160 C (28 C)"),
            "{}",
            first.1
        );
        assert!(world.resource::<Kpis>().throughput_pph < 20.0);
        step(&mut world, 120);
        let kpis = world.resource::<Kpis>();
        assert!(kpis.oven_c >= 160.0);
        assert!(kpis.throughput_pph > 400.0);
        assert_eq!(
            alarms_since(&world, 1.0),
            ["Oven back at process temperature"]
        );

        // Heater off: the oven cools down and the alarm comes back.
        world.resource_mut::<LineControl>().heater_on = false;
        step(&mut world, 20);
        let alarms = alarms_since(&world, 121.0);
        assert_eq!(alarms.len(), 1);
        assert!(alarms[0].starts_with("Oven below 160 C"), "{}", alarms[0]);
    }

    #[test]
    fn overspeed_alarms_fire_on_both_edges() {
        let mut world = line();
        step(&mut world, 120);
        world.resource_mut::<LineControl>().speed = 1.3;
        step(&mut world, 5);
        world.resource_mut::<LineControl>().speed = 1.0;
        step(&mut world, 5);
        assert_eq!(
            alarms_since(&world, 120.0),
            [
                "Speed above 120 %: increased wear",
                "Speed back to 120 % or less"
            ]
        );
    }

    #[test]
    fn kpis_follow_the_bottleneck() {
        let mut world = line();
        step(&mut world, 600);
        let kpis = world.resource::<Kpis>();
        // One sample per 10 s, but never more than the chart shows.
        assert_eq!(kpis.history.len(), HISTORY_LEN);
        // The oven (ideal 480 parts/h) is the slowest station.
        assert!(kpis.throughput_pph > 0.0 && kpis.throughput_pph <= 480.0);
        assert!(kpis.oee > 0.0 && kpis.oee < kpis.availability);

        // A stopped line produces nothing, and availability starts to drop.
        let (produced, availability) = (kpis.produced, kpis.availability);
        world.resource_mut::<LineControl>().running = false;
        step(&mut world, 10);
        let kpis = world.resource::<Kpis>();
        assert_eq!(kpis.throughput_pph, 0.0);
        assert_eq!(kpis.produced, produced);
        assert!(kpis.availability < availability);
    }
}
