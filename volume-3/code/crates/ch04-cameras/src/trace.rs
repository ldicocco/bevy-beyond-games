//! Scripted gestures in a headless app: the bench, its camera and the input
//! plugin, with touches from a script instead of a touch screen. The example
//! `ch04_gesture_trace` prints what each script does; the tests check it.

use std::time::Duration;

use bevy::app::{Plugins, PluginsState};
use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::ecs::message::MessageCursor;
use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::WgpuSettings;
use bevy::time::TimeUpdateStrategy;
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;

use crate::gesture::GestureEvent;
use crate::input::{CameraInputPlugin, OrbitPivot, PointerGate};
use crate::limits::{PitchLimits, view_pitch};
use crate::scene::{BenchCamera, BenchPlugin, PIVOT, Part, Selected, bench_camera};
use crate::script::{TouchScript, play_touch_script};

/// The size of the window the headless app pretends to have.
pub const WINDOW: Vec2 = Vec2::new(1280.0, 800.0);
/// Where the pivot is on the screen in the home view.
pub const CENTER: Vec2 = Vec2::new(640.0, 400.0);

// ANCHOR: trace_app
/// Bevy's default plugins without a window backend or a renderer, stepped by
/// hand at 60 frames per second, with the built-in camera and `plugins`.
/// The primary window is an entity without an operating-system window;
/// cameras still get their sizes from it.
pub fn headless_app<M>(plugins: impl Plugins<M>) -> App {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .build()
            .disable::<WinitPlugin>()
            .disable::<LogPlugin>()
            .set(WindowPlugin {
                primary_window: Some(Window {
                    resolution: (WINDOW.x as u32, WINDOW.y as u32).into(),
                    ..default()
                }),
                exit_condition: ExitCondition::DontExit,
                close_when_requested: false,
                ..default()
            })
            .set(RenderPlugin {
                render_creation: WgpuSettings {
                    backends: None,
                    ..default()
                }
                .into(),
                ..default()
            }),
    )
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        1.0 / 60.0,
    )))
    .add_plugins((DefaultPanOrbitCameraPlugins, plugins));
    while app.plugins_state() == PluginsState::Adding {
        bevy::tasks::tick_global_task_pools_on_main_thread();
    }
    app.finish();
    app.cleanup();
    app
}

/// The bench and its camera in a headless app, with touches from a script.
pub fn trace_app(pivot: bool) -> App {
    let mut app = headless_app((CameraInputPlugin, BenchPlugin));
    app.init_resource::<TouchScript>()
        .add_systems(First, play_touch_script);

    let mut camera = app.world_mut().spawn(bench_camera());
    if pivot {
        camera.insert(OrbitPivot(PIVOT));
    }
    // The controller smooths its inputs over milliseconds of wall-clock time
    // and glides on after a gesture; both would make the results depend on
    // how fast this machine runs the frames.
    let mut controller = camera.get_mut::<PanOrbitCamera>().unwrap();
    controller.smoothing = smoothing::Smoothing {
        pan: Duration::ZERO,
        orbit: Duration::ZERO,
        zoom: Duration::ZERO,
    };
    controller.momentum.init_pan = Duration::ZERO;
    controller.momentum.init_orbit = Duration::ZERO;
    app.update();
    app
}
// ANCHOR_END: trace_app

// ANCHOR: scenario
/// A script and the conditions it runs in.
pub struct Scenario {
    pub name: &'static str,
    pub pivot: bool,
    pub pitch_limit: bool,
    /// Whether the UI lets the pointer through.
    pub gate_open: bool,
    pub script: TouchScript,
}

fn scenario(name: &'static str, script: TouchScript) -> Scenario {
    Scenario {
        name,
        pivot: true,
        pitch_limit: true,
        gate_open: true,
        script,
    }
}

/// What a script did.
pub struct Outcome {
    pub gestures: Vec<GestureEvent>,
    pub before: Transform,
    pub after: Transform,
    /// Where the pivot was on the screen before and after.
    pub pivot_before: Vec2,
    pub pivot_after: Vec2,
    /// How far the camera moved after the last gesture ended.
    pub drift_after_end: f32,
    pub selected: Option<&'static str>,
}
// ANCHOR_END: scenario

// ANCHOR: scenarios
pub fn scenarios() -> Vec<Scenario> {
    let right = Vec2::new(120.0, 0.0);
    let table = Vec2::new(320.0, 640.0);
    vec![
        scenario("tap on the housing", tap(CENTER)),
        scenario(
            "5 px wiggle, then lift",
            TouchScript::default()
                .down(0, 1, CENTER)
                .slide(0, 5, 1, CENTER + Vec2::new(5.0, 0.0))
                .slide(5, 5, 1, CENTER)
                .up(11, 1),
        ),
        scenario("1 finger 120 px right", drag(CENTER, CENTER + right)),
        Scenario {
            pivot: false,
            ..scenario("on the table, no pivot", drag(table, table + right))
        },
        scenario("2 fingers 100 px right", two_fingers(Vec2::new(100.0, 0.0))),
        scenario("pinch 200 -> 400 px", pinch(200.0, 400.0)),
        scenario("pinch 200 -> 2000 px", pinch(200.0, 2000.0)),
        scenario(
            "pinch, lift 1, move other",
            pinch_script(200.0, 400.0)
                .up(22, 1)
                .slide(24, 20, 2, CENTER + Vec2::new(300.0, 100.0))
                .up(46, 2),
        ),
        scenario("1 finger 300 px up", drag(CENTER, CENTER - Vec2::Y * 300.0)),
        Scenario {
            pitch_limit: false,
            ..scenario(
                "same, no pitch limit",
                drag(CENTER, CENTER - Vec2::Y * 300.0),
            )
        },
        Scenario {
            gate_open: false,
            ..scenario("1 finger, UI has it", drag(CENTER, CENTER + right))
        },
    ]
}

fn tap(at: Vec2) -> TouchScript {
    TouchScript::default().down(0, 1, at).up(6, 1)
}

fn drag(from: Vec2, to: Vec2) -> TouchScript {
    TouchScript::default().drag(0, 20, 1, from, to)
}

/// Two fingers 200 px apart, moved together.
fn two_fingers(by: Vec2) -> TouchScript {
    let (a, b) = (CENTER - Vec2::X * 100.0, CENTER + Vec2::X * 100.0);
    TouchScript::default()
        .down(0, 1, a)
        .down(0, 2, b)
        .slide(0, 20, 1, a + by)
        .slide(0, 20, 2, b + by)
        .up(21, 1)
        .up(21, 2)
}

/// Two fingers spread symmetrically about the middle of the view.
fn pinch_script(from: f32, to: f32) -> TouchScript {
    TouchScript::default()
        .down(0, 1, CENTER - Vec2::X * from / 2.0)
        .down(0, 2, CENTER + Vec2::X * from / 2.0)
        .slide(0, 20, 1, CENTER - Vec2::X * to / 2.0)
        .slide(0, 20, 2, CENTER + Vec2::X * to / 2.0)
}

fn pinch(from: f32, to: f32) -> TouchScript {
    pinch_script(from, to).up(21, 1).up(21, 2)
}
// ANCHOR_END: scenarios

// ANCHOR: run
/// Plays a scenario in a fresh app.
pub fn run(scenario: &Scenario) -> Outcome {
    let mut app = trace_app(scenario.pivot);
    app.world_mut().resource_mut::<PointerGate>().open = scenario.gate_open;
    if !scenario.pitch_limit {
        let camera = camera_entity(&mut app);
        app.world_mut().entity_mut(camera).remove::<PitchLimits>();
    }
    let before = camera_transform(&mut app);
    let pivot_before = pivot_on_screen(&mut app);
    app.insert_resource(scenario.script.clone());

    let mut cursor = MessageCursor::<GestureEvent>::default();
    let mut gestures = Vec::new();
    let mut at_end = before;
    for _ in 0..scenario.script.len() + 3 {
        app.update();
        let messages = app.world().resource::<Messages<GestureEvent>>();
        let new: Vec<GestureEvent> = cursor.read(messages).copied().collect();
        for event in new {
            gestures.push(event);
            if event == GestureEvent::End {
                at_end = camera_transform(&mut app);
            }
        }
    }
    let after = camera_transform(&mut app);
    let selected = app.world().resource::<Selected>().0;
    Outcome {
        drift_after_end: if gestures.contains(&GestureEvent::End) {
            at_end.translation.distance(after.translation)
        } else {
            0.0
        },
        gestures,
        before,
        after,
        pivot_before,
        pivot_after: pivot_on_screen(&mut app),
        selected: selected.map(|e| app.world().get::<Part>(e).unwrap().0),
    }
}
// ANCHOR_END: run

fn camera_entity(app: &mut App) -> Entity {
    let mut cameras = app
        .world_mut()
        .query_filtered::<Entity, With<BenchCamera>>();
    cameras.single(app.world()).unwrap()
}

/// The bench camera's transform.
pub fn camera_transform(app: &mut App) -> Transform {
    let mut cameras = app
        .world_mut()
        .query_filtered::<&Transform, With<BenchCamera>>();
    *cameras.single(app.world()).unwrap()
}

/// Where the pivot is on the bench camera's screen.
pub fn pivot_on_screen(app: &mut App) -> Vec2 {
    let mut cameras = app
        .world_mut()
        .query_filtered::<(&Camera, &GlobalTransform), With<BenchCamera>>();
    let (camera, transform) = cameras.single(app.world()).unwrap();
    camera.world_to_viewport(transform, PIVOT).unwrap()
}

// ANCHOR: summary
impl Outcome {
    /// The gestures, with moves counted, or the part a tap selected.
    pub fn gestures_text(&self) -> String {
        let mut parts: Vec<String> = self
            .gestures
            .iter()
            .filter_map(|event| match event {
                GestureEvent::Begin { kind, .. } => Some(format!("{kind:?}")),
                GestureEvent::Tap { .. } => {
                    Some(format!("Tap {}", self.selected.unwrap_or("nothing")))
                }
                GestureEvent::Move { .. } | GestureEvent::End => None,
            })
            .collect();
        let moves = self
            .gestures
            .iter()
            .filter(|event| matches!(event, GestureEvent::Move { .. }))
            .count();
        if moves > 0 {
            parts.push(format!("x{moves}"));
        }
        if parts.is_empty() {
            "-".to_string()
        } else {
            parts.join(" ")
        }
    }

    /// How far the camera turned, in degrees.
    pub fn turned(&self) -> f32 {
        self.before
            .rotation
            .angle_between(self.after.rotation)
            .to_degrees()
    }

    /// The pitch of the view below the horizon, in degrees, before and
    /// after.
    pub fn pitch(&self) -> (f32, f32) {
        let pitch = |t: &Transform| view_pitch(t).to_degrees();
        (pitch(&self.before), pitch(&self.after))
    }

    /// The distance from the camera to the pivot, before and after.
    pub fn distance(&self) -> (f32, f32) {
        (
            self.before.translation.distance(PIVOT),
            self.after.translation.distance(PIVOT),
        )
    }

    /// The columns after the gestures: turned, pitch, distance, and how far
    /// the pivot moved on the screen.
    pub fn result_columns(&self) -> [String; 4] {
        let change = |a: f32, b: f32, digits: usize, tolerance: f32| {
            if (a - b).abs() > tolerance {
                format!("{a:.digits$} -> {b:.digits$}")
            } else {
                format!("{a:.digits$}")
            }
        };
        let turned = self.turned();
        let (pitch_a, pitch_b) = self.pitch();
        let (radius_a, radius_b) = self.distance();
        let moved = self.pivot_after - self.pivot_before;
        [
            if turned > 0.05 {
                format!("{turned:.1}")
            } else {
                "-".to_string()
            },
            change(pitch_a, pitch_b, 1, 0.05),
            change(radius_a, radius_b, 3, 5e-4),
            if moved.length() > 0.5 {
                format!("{:+.0}, {:+.0}", moved.x, moved.y)
            } else {
                "-".to_string()
            },
        ]
    }
}
// ANCHOR_END: summary
