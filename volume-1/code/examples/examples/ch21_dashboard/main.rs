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
