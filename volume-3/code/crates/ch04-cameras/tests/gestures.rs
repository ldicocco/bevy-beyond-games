//! The gesture recognizer on plain lists of contacts, and scripted touches
//! through the input plugin and the controller.

use bevy::camera::Viewport;
use bevy::prelude::*;
use ch04_cameras::gesture::{Contact, GestureEvent, GestureKind, GestureRecognizer};
use ch04_cameras::input::pinch_zoom;
use ch04_cameras::scene::{BenchCamera, HOME, PIVOT, Part, Selected};
use ch04_cameras::script::TouchScript;
use ch04_cameras::trace::{CENTER, Outcome, run, scenarios, trace_app};
use ch04_cameras::views::{ViewAngles, transform_around};

fn at(id: u64, x: f32, y: f32) -> Contact {
    Contact {
        id,
        position: Vec2::new(x, y),
    }
}

/// Feeds frames of contacts and returns every event.
fn feed(frames: &[Vec<Contact>], accept: bool) -> Vec<GestureEvent> {
    let mut recognizer = GestureRecognizer::default();
    let mut events = Vec::new();
    for contacts in frames {
        recognizer.update(contacts, false, |_| accept, &mut events);
    }
    events
}

// ANCHOR: tap_test
#[test]
fn a_press_that_stays_within_the_slop_is_a_tap() {
    let frames = [
        vec![at(1, 100.0, 100.0)],
        vec![at(1, 104.0, 102.0)],
        vec![at(1, 101.0, 100.0)],
        vec![],
    ];
    let events = feed(&frames, true);
    assert_eq!(
        events,
        [GestureEvent::Tap {
            at: Vec2::new(101.0, 100.0)
        }]
    );
}
// ANCHOR_END: tap_test

#[test]
fn a_press_becomes_an_orbit_beyond_the_slop_and_drops_the_slop() {
    let frames = [
        vec![at(1, 100.0, 100.0)],
        vec![at(1, 110.0, 100.0)],
        vec![at(1, 115.0, 100.0)],
        vec![],
    ];
    let events = feed(&frames, true);
    assert_eq!(
        events,
        [
            GestureEvent::Begin {
                kind: GestureKind::Orbit,
                at: Vec2::new(110.0, 100.0)
            },
            GestureEvent::Move {
                delta: Vec2::new(5.0, 0.0),
                spread: 1.0
            },
            GestureEvent::End,
        ]
    );
}

#[test]
fn a_press_is_judged_no_earlier_than_its_second_frame() {
    // Far beyond the slop in the first frame: still pending.
    let mut recognizer = GestureRecognizer::default();
    let mut events = Vec::new();
    recognizer.update(&[at(1, 0.0, 0.0)], false, |_| true, &mut events);
    assert!(events.is_empty());
    recognizer.update(&[at(1, 50.0, 0.0)], false, |_| true, &mut events);
    assert!(matches!(events[..], [GestureEvent::Begin { .. }]));
}

#[test]
fn a_refused_press_does_nothing_until_every_contact_is_up() {
    let frames = [
        vec![at(1, 0.0, 0.0)],
        vec![at(1, 20.0, 0.0)],
        vec![at(1, 40.0, 0.0), at(2, 80.0, 0.0)],
        vec![at(2, 90.0, 0.0)],
        vec![],
    ];
    assert_eq!(feed(&frames, false), []);
}

#[test]
fn two_fingers_pan_and_report_their_spread() {
    let frames = [
        vec![at(1, 100.0, 100.0), at(2, 200.0, 100.0)],
        vec![at(1, 90.0, 100.0), at(2, 210.0, 100.0)],
        vec![at(1, 80.0, 110.0), at(2, 220.0, 110.0)],
    ];
    let events = feed(&frames, true);
    assert_eq!(
        events,
        [
            GestureEvent::Begin {
                kind: GestureKind::PanZoom,
                at: Vec2::new(150.0, 100.0)
            },
            GestureEvent::Move {
                delta: Vec2::new(0.0, 10.0),
                spread: 140.0 / 120.0
            },
        ]
    );
}

// ANCHOR: transition_test
#[test]
fn a_second_finger_turns_an_orbit_into_a_pinch_and_lifting_one_ends_it() {
    let frames = [
        vec![at(1, 100.0, 100.0)],
        vec![at(1, 120.0, 100.0)],
        vec![at(1, 120.0, 100.0), at(2, 220.0, 100.0)],
        vec![at(1, 110.0, 100.0), at(2, 230.0, 100.0)],
        // One finger lifts; the other keeps moving and does nothing.
        vec![at(2, 260.0, 100.0)],
        vec![at(2, 300.0, 100.0)],
        vec![],
    ];
    let events = feed(&frames, true);
    let begin = |kind, x| GestureEvent::Begin {
        kind,
        at: Vec2::new(x, 100.0),
    };
    assert_eq!(
        events,
        [
            begin(GestureKind::Orbit, 120.0),
            GestureEvent::End,
            begin(GestureKind::PanZoom, 170.0),
            GestureEvent::Move {
                delta: Vec2::ZERO,
                spread: 1.2
            },
            GestureEvent::End,
        ]
    );
}
// ANCHOR_END: transition_test

#[test]
fn a_canceled_press_is_no_tap() {
    let mut recognizer = GestureRecognizer::default();
    let mut events = Vec::new();
    recognizer.update(&[at(1, 0.0, 0.0)], false, |_| true, &mut events);
    recognizer.cancel(&mut events);
    recognizer.update(&[], false, |_| true, &mut events);
    assert_eq!(events, []);
}

fn outcome(name: &str) -> Outcome {
    let scenario = scenarios().into_iter().find(|s| s.name == name).unwrap();
    run(&scenario)
}

// ANCHOR: orbit_test
#[test]
fn one_finger_orbits_around_the_pivot() {
    let outcome = outcome("1 finger 120 px right");
    // 120 px minus the 12 px it took to pass the slop, at 0.005 rad per px.
    assert!((outcome.turned() - (108.0 * 0.005f32).to_degrees()).abs() < 0.01);
    let (before, after) = outcome.distance();
    assert!((before - after).abs() < 1e-4);
    assert!(outcome.pivot_before.distance(outcome.pivot_after) < 0.01);
}
// ANCHOR_END: orbit_test

// ANCHOR: pinch_test
#[test]
fn a_pinch_brings_the_camera_closer_by_the_ratio_of_the_spreads() {
    let outcome = outcome("pinch 200 -> 400 px");
    // The pinch began at 210 px, when the spread had changed beyond the slop.
    let (before, after) = outcome.distance();
    assert!((after - before * 210.0 / 400.0).abs() < 1e-4);
    assert!(outcome.turned() < 0.01);
}
// ANCHOR_END: pinch_test

#[test]
fn a_pinch_zooms_an_orthographic_view_by_its_ratio_and_ignores_broken_ones() {
    let camera = Camera::default();
    let orthographic = Projection::Orthographic(OrthographicProjection::default_3d());
    // The controller scales an orthographic view by 1 - zoom * 0.0015:
    // fingers twice as far apart halve it.
    let zoom = pinch_zoom(2.0, &camera, &orthographic);
    assert!((1.0 - zoom * 0.0015 - 0.5).abs() < 1e-6);
    // No change, or the ratio of fingers that met: no zoom.
    for ratio in [1.0, 0.0, -1.0, f32::INFINITY, f32::NAN] {
        assert_eq!(pinch_zoom(ratio, &camera, &orthographic), 0.0, "{ratio}");
    }
}

#[test]
fn two_fingers_move_the_pivot_with_them() {
    let outcome = outcome("2 fingers 100 px right");
    let moved = outcome.pivot_after - outcome.pivot_before;
    assert!((moved - Vec2::new(90.0, 0.0)).length() < 0.05);
}

#[test]
fn the_zoom_stops_near_the_near_limit() {
    // Without the limit, the camera would end at 0.4 * 210 / 2000 = 0.042 m.
    // The controller checks the limit before each step and does not clamp
    // the step, so a fast pinch ends up to one frame's step past 0.12 m.
    let (_, after) = outcome("pinch 200 -> 2000 px").distance();
    assert!((0.10..0.12).contains(&after));
}

#[test]
fn the_finger_left_after_a_pinch_does_nothing() {
    let outcome = outcome("pinch, lift 1, move other");
    assert_eq!(outcome.drift_after_end, 0.0);
    assert!(outcome.turned() < 0.01);
}

#[test]
fn the_pitch_limit_keeps_the_camera_above_the_table() {
    let (_, limited) = outcome("1 finger 300 px up").pitch();
    assert!((limited - 5.0).abs() < 0.01);
    let (_, free) = outcome("same, no pitch limit").pitch();
    assert!(free < 0.0);
}

#[test]
fn a_tap_selects_and_the_ui_keeps_its_gestures() {
    assert_eq!(outcome("tap on the housing").selected, Some("Housing"));
    let outcome = outcome("1 finger, UI has it");
    assert!(outcome.gestures.is_empty());
    assert_eq!(outcome.before, outcome.after);
}

#[test]
fn a_tap_finds_the_part_under_it_in_a_viewport_off_the_corner() {
    // The 3D view of a workbench starts where the panels end, not at the
    // window's corner. Touch positions and `world_to_viewport` are both in
    // window coordinates.
    let mut app = trace_app(true);
    let mut cameras = app
        .world_mut()
        .query_filtered::<&mut Camera, With<BenchCamera>>();
    cameras.single_mut(app.world_mut()).unwrap().viewport = Some(Viewport {
        physical_position: UVec2::new(480, 200),
        physical_size: UVec2::new(800, 600),
        ..default()
    });
    app.update();

    let mut cameras = app
        .world_mut()
        .query_filtered::<(&Camera, &GlobalTransform), With<BenchCamera>>();
    let (camera, transform) = cameras.single(app.world()).unwrap();
    let housing = camera.world_to_viewport(transform, PIVOT).unwrap();
    assert!((housing - Vec2::new(880.0, 500.0)).length() < 1.0);

    tap_at(&mut app, housing);
    let selected = app.world().resource::<Selected>().0;
    let part = selected.map(|e| app.world().get::<Part>(e).unwrap().0);
    assert_eq!(part, Some("Housing"));
}

/// Plays a tap at `at` and the frames after it.
fn tap_at(app: &mut App, at: Vec2) {
    let script = TouchScript::default().down(0, 1, at).up(6, 1);
    let frames = script.len() + 3;
    app.insert_resource(script);
    for _ in 0..frames {
        app.update();
    }
}

/// The material each part wears, by name.
fn materials(app: &mut App) -> Vec<(&'static str, Handle<StandardMaterial>)> {
    let mut parts = app
        .world_mut()
        .query::<(&Part, &MeshMaterial3d<StandardMaterial>)>();
    let mut materials: Vec<_> = parts
        .iter(app.world())
        .map(|(part, material)| (part.0, material.0.clone()))
        .collect();
    materials.sort_by_key(|(name, _)| *name);
    materials
}

#[test]
fn the_selected_part_wears_the_highlight_until_a_tap_on_nothing() {
    let mut app = trace_app(true);
    let own = materials(&mut app);
    tap_at(&mut app, CENTER);
    for ((name, before), (_, now)) in own.iter().zip(materials(&mut app)) {
        assert_eq!(*before != now, *name == "Housing", "{name}");
    }
    // Just below the top edge, the view looks over the table at nothing.
    tap_at(&mut app, Vec2::new(640.0, 10.0));
    assert_eq!(app.world().resource::<Selected>().0, None);
    assert_eq!(materials(&mut app), own);
}

#[test]
fn the_secondary_button_pans_with_one_contact_and_never_pinches() {
    let mut recognizer = GestureRecognizer::default();
    let mut events = Vec::new();
    for x in [100.0, 110.0, 130.0] {
        recognizer.update(&[at(9, x, 100.0)], true, |_| true, &mut events);
    }
    assert_eq!(
        events,
        [
            GestureEvent::Begin {
                kind: GestureKind::PanZoom,
                at: Vec2::new(110.0, 100.0)
            },
            GestureEvent::Move {
                delta: Vec2::new(20.0, 0.0),
                spread: 1.0
            },
        ]
    );
}

#[test]
fn the_ui_is_asked_once_about_the_midpoint_of_the_press() {
    let mut recognizer = GestureRecognizer::default();
    let mut events = Vec::new();
    let mut asked = Vec::new();
    let frames = [
        vec![at(1, 100.0, 100.0), at(2, 200.0, 100.0)],
        vec![at(1, 90.0, 100.0), at(2, 210.0, 100.0)],
        vec![at(1, 80.0, 100.0), at(2, 220.0, 100.0)],
    ];
    for contacts in &frames {
        recognizer.update(
            contacts,
            false,
            |position| {
                asked.push(position);
                true
            },
            &mut events,
        );
    }
    assert_eq!(asked, [Vec2::new(150.0, 100.0)]);
}

#[test]
fn a_finger_that_lands_later_starts_where_it_lands() {
    let frames = [
        vec![at(1, 100.0, 100.0)],
        // Far from the first finger, but it has not moved: still pending.
        vec![at(1, 100.0, 100.0), at(2, 300.0, 100.0)],
        vec![at(1, 100.0, 100.0), at(2, 304.0, 100.0)],
        vec![at(1, 100.0, 100.0), at(2, 310.0, 100.0)],
    ];
    let events = feed(&frames, true);
    assert_eq!(
        events,
        [GestureEvent::Begin {
            kind: GestureKind::PanZoom,
            at: Vec2::new(205.0, 100.0)
        }]
    );
}

#[test]
fn a_press_of_two_fingers_that_never_moved_is_no_tap() {
    let frames = [
        vec![at(1, 100.0, 100.0)],
        vec![at(1, 100.0, 100.0), at(2, 200.0, 100.0)],
        vec![at(1, 100.0, 100.0)],
        vec![],
    ];
    assert_eq!(feed(&frames, true), []);
}

#[test]
fn a_cancel_ends_a_running_gesture_and_waits_for_every_contact_to_lift() {
    let mut recognizer = GestureRecognizer::default();
    let mut events = Vec::new();
    recognizer.update(&[at(1, 0.0, 0.0)], false, |_| true, &mut events);
    recognizer.update(&[at(1, 20.0, 0.0)], false, |_| true, &mut events);
    assert!(recognizer.is_active());
    recognizer.cancel(&mut events);
    assert!(!recognizer.is_active());
    // The contact is still reported for a while: it moves nothing.
    recognizer.update(&[at(1, 40.0, 0.0)], false, |_| true, &mut events);
    recognizer.update(&[], false, |_| true, &mut events);
    assert_eq!(events.len(), 2);
    assert_eq!(events[1], GestureEvent::End);
    // After every contact is up, a new press starts from scratch.
    recognizer.update(&[at(2, 0.0, 0.0)], false, |_| true, &mut events);
    recognizer.update(&[], false, |_| true, &mut events);
    assert_eq!(events[2], GestureEvent::Tap { at: Vec2::ZERO });
}

/// An outcome with these gestures and views, for the trace's columns.
fn summary_of(gestures: Vec<GestureEvent>, after: ViewAngles) -> Outcome {
    Outcome {
        gestures,
        before: transform_around(PIVOT, HOME),
        after: transform_around(PIVOT, after),
        pivot_before: Vec2::new(640.0, 400.0),
        pivot_after: Vec2::new(640.0, 400.0),
        drift_after_end: 0.0,
        selected: None,
    }
}

#[test]
fn the_trace_counts_moves_and_names_what_a_tap_selected() {
    let begin = |kind| GestureEvent::Begin {
        kind,
        at: Vec2::ZERO,
    };
    let step = GestureEvent::Move {
        delta: Vec2::X,
        spread: 1.0,
    };
    let text = |gestures, selected| {
        let mut outcome = summary_of(gestures, HOME);
        outcome.selected = selected;
        outcome.gestures_text()
    };
    assert_eq!(text(vec![], None), "-");
    let orbit = vec![begin(GestureKind::Orbit), step, step, GestureEvent::End];
    assert_eq!(text(orbit, None), "Orbit x2");
    let handover = vec![
        begin(GestureKind::Orbit),
        GestureEvent::End,
        begin(GestureKind::PanZoom),
        step,
        GestureEvent::End,
    ];
    assert_eq!(text(handover, None), "Orbit PanZoom x1");
    let tap = GestureEvent::Tap { at: Vec2::ZERO };
    assert_eq!(text(vec![tap], Some("Housing")), "Tap Housing");
    assert_eq!(text(vec![tap], None), "Tap nothing");
}

#[test]
fn the_trace_shows_only_what_changed() {
    let still = summary_of(Vec::new(), HOME);
    assert_eq!(still.result_columns(), ["-", "25.8", "0.400", "-"]);

    let mut turned = summary_of(
        Vec::new(),
        ViewAngles {
            yaw: HOME.yaw + 0.5,
            ..HOME
        },
    );
    turned.pivot_after += Vec2::new(10.0, -5.0);
    assert_eq!(
        turned.result_columns(),
        ["28.6", "25.8", "0.400", "+10, -5"]
    );

    let closer = summary_of(
        Vec::new(),
        ViewAngles {
            pitch: 0.6,
            radius: 0.2,
            ..HOME
        },
    );
    assert_eq!(
        closer.result_columns(),
        ["8.6", "25.8 -> 34.4", "0.400 -> 0.200", "-"]
    );
}
