# Chapter 4 · Cameras for Inspection

Volume 1, Chapter 20 introduced the camera controller that is new in Bevy 0.20,
`PanOrbitCamera`, and found that it moves only when told to: it ships with no input
mapping at all. The same chapter wrote a short plugin that maps the mouse, with the
right button orbiting, the left panning and the wheel zooming. That is enough at a desk.
It is not enough on a tablet next to a production line or a phone in a laboratory, where
there is no mouse and two fingers have to do what two buttons and a wheel did. Bevy's
own example input plugin, which Volume 1's is condensed from, says so in a comment where
the pinch should be: `TODO: add pinch zoom support`.

There is a second complication. The ecosystem has had a crate called
`bevy_panorbit_camera` for years, and its main type is also called `PanOrbitCamera`. The
two share a name and little else. Bevy's controller is an upstreamed version of
`bevy_editor_cam`: a CAD camera that orbits, pans and zooms around whatever is under the
pointer. The crate is a *turntable*: it orbits a fixed focus, keeps yaw, pitch and
radius as its state, and comes with mouse, trackpad and touch input built in. Neither is
a better version of the other. They answer different questions.

This chapter gives the built-in camera the touch input it lacks. It turns raw touches
into gestures, shares the pointer with egui, adds what a turntable has and the built-in
camera does not (a fixed pivot, zoom limits in meters, a pitch limit, views set by
angle), and tests all of it without a touch screen. Then it puts the same object under
`bevy_panorbit_camera`, released for Bevy 0.20 on 20 October 2026, plays the same
scripted gestures through it, and ends with how to choose.

**In this chapter you will learn:**

- how a CAD camera and a turntable camera differ, and why the difference is not cosmetic
- how to turn touches into taps, orbits and pinches, and what Bevy's touch input reports
- how to drive the built-in controller from gestures: anchors, motions, and the rule of
  one input per frame
- how a 3D view inside egui gets the pointer only when egui lets it through
- how to give the built-in camera a fixed pivot, zoom limits in meters and a pitch limit
- how to set views from code, and how to test gestures in a headless app
- how the turntable crate handles the same gestures, how to choose between the two
  cameras, and what moving a viewer from one to the other takes

## Two cameras behind one name

A turntable camera has a model of its own. It stores a focus point, two angles and a
distance; every gesture changes those four numbers, and the camera's `Transform` is
computed from them. That makes some things trivial: limiting the pitch is clamping a
number, and "show the front view" is setting the yaw.

A CAD camera has no such model. Its only state is its `Transform`. Every motion starts
with an *anchor*, the point under the pointer converted to the camera's view space, and
moves the camera relative to it: panning keeps the grabbed point under your finger,
zooming moves toward what you point at, orbiting turns around the point you touched.
There is no focus to return to and no pitch to clamp. In exchange, the camera behaves
well in scenes where interesting things sit at very different depths, such as a
production hall, a point cloud or a long conveyor, and its view-space mathematics in
`f64` work with orthographic views and with floating origins (Chapter 11).

![Two models. Above, Bevy's camera: a gesture starts at an anchor under the pointer, the camera moves relative to it, and its Transform is all the state there is; over empty space it falls back to the last anchor's depth. Below, the turntable: gestures change four numbers, which are clamped, and the Transform is computed from them.](../images/ch04-two-models.svg)

| Aspect | Built-in (Bevy 0.20) | `bevy_panorbit_camera` 0.36 |
|---|---|---|
| Model | anchor per motion; state is the `Transform` | `focus`, `yaw`, `pitch`, `radius` |
| Input | none; you call its methods | mouse, trackpad, touch |
| Zoom limits | world size of one pixel at the anchor | radius |
| Angle limits | no flipping over the poles | yaw and pitch ranges |
| Views from code | set the `Transform`; `LookToTrigger` | set `target_yaw` and the others |

Only the built-in camera zooms toward the pointer, keeps a grabbed point exactly under
the pointer while panning, glides on with momentum, switches smoothly between
perspective and orthographic (`DollyZoomTrigger`, Volume 1, Chapter 20), and takes its
anchors from any picking backend. Only the crate has angle and focus limits and input of
its own.

## The controller's protocol

Volume 1's plugin followed the controller's protocol in four steps, and this chapter
needs a closer look at it. The controller lives in
`bevy::camera_controller::pan_orbit_camera`; its component's methods are the whole
protocol:

- `start_orbit(anchor)`, `start_pan(anchor)` and `start_zoom(anchor)` begin a motion.
  The anchor is an `Option<DVec3>` in the camera's view space.
- `send_screenspace_input(delta)` feeds pointer movement in logical pixels, which orbits
  or pans; `send_zoom_input(amount)` feeds zoom.
- `end_move()` ends the motion; the camera may glide on with momentum.

The motions are exclusive kinds, held in `current_motion` as
`CurrentMotion::UserControlled` with `MotionInputs::OrbitZoom`, `PanZoom` or `Zoom`.
Orbit and pan exclude each other, but both take zoom inputs too. That is exactly what a
pinch needs: two fingers that move together pan, and the change in their distance
zooms, in one `PanZoom` motion.

Three details of the source matter for an input plugin.

**The inputs are smoothed over wall-clock time.** Each call puts the value into a queue
stamped with `Instant::now()`, and the camera moves by a smoothed value averaged over
the last few milliseconds (`Smoothing`: 10 ms for pan, 30 for orbit, 60 for zoom). The
queue is motion-conserving: the smoothed values add up to the raw ones, so a drag of 100
pixels still moves the camera by 100 pixels' worth. But the camera moves by the *latest*
smoothed value only, so a second call of the same kind in one frame replaces the first.
The first version of this chapter's plugin fed a pinch's zoom and then, a few lines
later, the wheel's zoom of zero; the trace below showed pinches doing nothing at all.
One call of each kind per frame, zeros included, is the rule.

**The anchor has a fallback.** With `None`, or an invalid point, the controller anchors
at the middle of the view, at the depth of the last anchor (`last_anchor_depth`). That
keeps a gesture over empty space from flinging the camera away, but it also means a
zoom over empty space goes toward the middle of the view, not toward the fingers.

**A motion ends with momentum.** `end_move` turns the last velocity into glide, which
decays over time. `is_actively_controlled` is true while a motion is under way and for
the first 80 ms of the glide (`input_debounce`), a hint not to start another motion
right away; a zoom-only motion never counts.

The controller runs in `PreUpdate`, after picking, in the system set
`SyncCameraPosition`. An input plugin runs before it, so that the camera moves in the
same frame as the finger.

## From touches to gestures

### What Bevy reports

A touch screen delivers `TouchInput` messages, one per finger and change: a `phase`
(`Started`, `Moved`, `Ended`, `Canceled`), a `position` in logical window pixels, the
`window` and an `id` that stays the same while the finger is down. Bevy's input plugin
collects them into the `Touches` resource, which, like `ButtonInput`, answers which
fingers are down, where, and which went down or up this frame. The window backend sends
every touch twice: as a `TouchInput`, which `Touches` and bevy_egui read, and as a
`WindowEvent::TouchInput`, which picking reads and turns into one pointer per finger,
`PointerId::Touch(id)` (Volume 1, Chapter 22).

Bevy also has gesture messages, `PinchGesture`, `RotationGesture` and
`DoubleTapGesture`, but their documentation says they are only available on macOS and
iOS, and on iOS only once enabled. On a Mac they come from the trackpad. A tablet on a
production line runs Windows, Android or a browser, so the plugin builds its gestures
from touches everywhere and takes `PinchGesture` as a bonus for Mac trackpads.

`Touches` has one trap. Each `Touch` reports its `delta()`, the movement since the last
frame, but its previous position is updated only in frames that bring touch messages,
and most platforms send nothing for a finger that rests. A test written for this
chapter puts a finger down, moves it 10 pixels, and runs a frame without messages:

```rust
#[test]
fn a_resting_finger_keeps_its_last_delta() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, InputPlugin));
    touch(&mut app, TouchPhase::Started, 100.0);
    app.update();
    touch(&mut app, TouchPhase::Moved, 110.0);
    app.update();
    let delta = |app: &App| {
        app.world()
            .resource::<Touches>()
            .get_pressed(7)
            .unwrap()
            .delta()
    };
    assert_eq!(delta(&app), Vec2::new(10.0, 0.0));
    // A frame without touch messages: the finger rests, and still reports
    // the movement of the frame before.
    app.update();
    assert_eq!(delta(&app), Vec2::new(10.0, 0.0));
}
```

A camera fed from `delta()` would keep turning while the finger rests. The recognizer
below remembers where each finger was itself.

### A recognizer

The chapter's crate is `code/crates/ch04-cameras/`. Its recognizer, in
`src/gesture.rs`, turns the contacts of each frame into gestures, and knows nothing else
about Bevy. A contact is a finger, or the mouse while a button is held:

```rust
/// One finger, or the mouse with a button held, in logical window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    pub id: u64,
    pub position: Vec2,
}

/// The two motions a gesture drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GestureKind {
    /// One finger, or the primary mouse button.
    Orbit,
    /// Two fingers, or the secondary mouse button: the midpoint pans, the
    /// change in the fingers' distance zooms.
    PanZoom,
}

#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub enum GestureEvent {
    /// A press became a gesture, at a contact or the midpoint of two.
    Begin {
        kind: GestureKind,
        at: Vec2,
    },
    /// The movement since the last frame, of the contact or the midpoint,
    /// and the ratio of the fingers' distance now to the last frame's.
    Move {
        delta: Vec2,
        spread: f32,
    },
    End,
    /// A press that ended without moving: one contact, never beyond the slop.
    Tap {
        at: Vec2,
    },
}
```

The gestures follow the turntable's convention, which is also what phones and tablets
teach: one finger orbits, two fingers pan, and spreading or closing them zooms. The
mouse is mapped to match, with the primary button orbiting and the secondary panning.
Volume 1's plugin had it the other way round, following Bevy's example; with one mapping
for mouse, pen and finger, the primary pointer orbits everywhere.

The recognizer is a small state machine:

```rust
enum State {
    /// Nothing is down.
    Idle,
    /// Contacts are down, and none has moved beyond the slop yet.
    Pending(Press),
    Orbit {
        id: u64,
        last: Vec2,
    },
    /// One id for a mouse pan, two for a pinch.
    PanZoom {
        ids: Vec<u64>,
        last_mid: Vec2,
        last_spread: f32,
    },
    /// The gesture ended or was refused: wait until every contact is up.
    Done,
}

/// A press that is not a gesture yet.
struct Press {
    /// Where each contact landed, in the order they arrived.
    start: Vec<Contact>,
    last: Vec<Contact>,
    /// The most contacts that were down at once.
    most: usize,
}
```

![The recognizer's states. A contact going down starts a press. Released within the slop, it is a tap; moved beyond it and accepted, it becomes an orbit or a pan with a pinch; refused, it waits until every contact is up. A second finger turns an orbit into a pinch; one finger lifting ends a pinch, and the remaining finger waits. Red labels are the events the recognizer reports.](../images/ch04-gestures.svg)

Four rules decide the transitions, and each answers a problem that shows up as soon as
real fingers touch a real screen.

**A press is not a gesture until it moves.** Fingers are not points; a tap moves a few
pixels while the finger rolls. The recognizer waits until a contact has moved more than
the *slop*, 6 logical pixels, from where it landed, or two fingers have changed their
distance by as much. A press released within the slop is a `Tap`. egui uses the same
threshold for its own clicks (`max_click_dist`, 6 points). The movement within the
slop is dropped, so the camera does not jump when the gesture begins.

**A press is judged no earlier than its second frame.** The question whether the
gesture belongs to the camera at all is asked once, when the press becomes a gesture,
and its answer comes from the UI, which has to have seen the press first. The section on
egui below explains why one frame is enough.

**A second finger joins; a lifted finger ends.** A second finger during an orbit ends
the orbit and begins a pan with a pinch at the midpoint. When one of two fingers lifts,
the gesture ends, and the finger left on the screen does nothing until it is lifted too.
That is deliberate: people never lift two fingers in the same frame, and if the
remaining finger took over as an orbit, every pinch would end with a small, unintended
turn.

**More fingers, or a canceled touch, change nothing.** Only the first two fingers to
arrive count. A canceled touch (the system took it, for a call or a system gesture) ends
the gesture without a tap.

The update is one `match` over the state:

```rust
/// Feeds one frame of contacts. `pan` makes a single contact pan instead
/// of orbit (the secondary mouse button). `accept` is asked once per
/// press, when it is about to become a gesture: whether a gesture at
/// this position belongs to the camera, or to someone else, such as the
/// UI.
pub fn update(
    &mut self,
    contacts: &[Contact],
    pan: bool,
    accept: impl FnOnce(Vec2) -> bool,
    events: &mut Vec<GestureEvent>,
) {
    let state = std::mem::replace(&mut self.state, State::Idle);
    self.state = match state {
        State::Idle if contacts.is_empty() => State::Idle,
        // A press is judged from its second frame on, when the UI has
        // seen it once.
        State::Idle => State::Pending(Press {
            start: contacts.to_vec(),
            last: contacts.to_vec(),
            most: contacts.len(),
        }),
        State::Pending(press) => self.pending(press, contacts, pan, accept, events),
        State::Orbit { id, last } => {
            let other = contacts.iter().find(|c| c.id != id);
            match (find(contacts, id), other) {
                (None, _) => end(contacts, events),
                // A second finger turns the orbit into a pan with a pinch.
                (Some(position), Some(other)) => {
                    events.push(GestureEvent::End);
                    let ids = vec![id, other.id];
                    let positions = [position, other.position];
                    begin(GestureKind::PanZoom, ids, &positions, events)
                }
                (Some(position), None) => {
                    events.push(GestureEvent::Move {
                        delta: position - last,
                        spread: 1.0,
                    });
                    State::Orbit { id, last: position }
                }
            }
        }
        State::PanZoom {
            ids,
            last_mid,
            last_spread,
        } => match positions(contacts, &ids) {
            // A finger lifted: the gesture is over, and the other
            // fingers do nothing until they are lifted too.
            None => end(contacts, events),
            Some(positions) => {
                let (mid, spread) = mid_and_spread(&positions);
                events.push(GestureEvent::Move {
                    delta: mid - last_mid,
                    spread: if ids.len() == 2 {
                        spread / last_spread
                    } else {
                        1.0
                    },
                });
                State::PanZoom {
                    ids,
                    last_mid: mid,
                    last_spread: spread,
                }
            }
        },
        State::Done if contacts.is_empty() => State::Idle,
        State::Done => State::Done,
    };
}
```

`std::mem::replace` takes the state out of `self`, so that each arm can move its data
into the next state instead of cloning it. The pending press has a function of its own:

```rust
fn pending(
    &self,
    mut press: Press,
    contacts: &[Contact],
    pan: bool,
    accept: impl FnOnce(Vec2) -> bool,
    events: &mut Vec<GestureEvent>,
) -> State {
    if contacts.is_empty() {
        // Released without moving: a tap, if it was one finger.
        if press.most == 1 {
            events.push(GestureEvent::Tap {
                at: press.last[0].position,
            });
        }
        return State::Idle;
    }
    // A finger that arrives later starts where it lands.
    for contact in contacts {
        if find(&press.start, contact.id).is_none() {
            press.start.push(*contact);
        }
    }
    // The first two contacts still down, in the order they arrived.
    let ids: Vec<u64> = press
        .start
        .iter()
        .map(|s| s.id)
        .filter(|id| find(contacts, *id).is_some())
        .take(2)
        .collect();
    let now = positions(contacts, &ids).unwrap();
    let then = positions(&press.start, &ids).unwrap();
    let moved = now
        .iter()
        .zip(&then)
        .any(|(n, t)| n.distance(*t) > self.slop);
    let pinched =
        (mid_and_spread(&now).1 - mid_and_spread(&then).1).abs() > self.slop;
    if !(moved || pinched) {
        press.last = contacts.to_vec();
        press.most = press.most.max(contacts.len());
        return State::Pending(press);
    }
    let kind = if ids.len() == 2 || pan {
        GestureKind::PanZoom
    } else {
        GestureKind::Orbit
    };
    if accept(mid_and_spread(&now).0) {
        begin(kind, ids, &now, events)
    } else {
        State::Done
    }
}
```

`accept` is a closure, and the recognizer calls it only when a press is about to become
a gesture. The caller decides what "belongs to the camera" means; the recognizer only
decides when to ask. Because the recognizer works on plain lists, its tests are plain
too:

```rust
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
```

### Pinch to zoom

A pinch reports the ratio of the fingers' distance now to the last frame's, the
`spread`. When the fingers spread from 200 to 220 pixels, what is between them should
grow by a factor of 1.1: the camera should come 1.1 times closer to the anchor. The
controller does not take a factor. It moves the camera toward the anchor by
`zoom * size / fov`, where `size` is the world length of one pixel at the anchor and
`fov` the vertical field of view, and for a perspective camera a pixel at distance $d$
in the middle of a view $h$ logical pixels high covers

$$\text{size} = \frac{2\,d\,\tan(\text{fov}/2)}{h}.$$

To move from $d$ to $d / r$ for a spread ratio $r$, the camera must travel
$d\,(1 - 1/r)$, and solving for the zoom input gives a value in which $d$ cancels:

```rust
/// The zoom input that brings the camera `ratio` times closer to an anchor
/// in the middle of the view: the fingers spread from `d` to `ratio * d`
/// pixels, and what is between them grows by the same factor.
pub fn pinch_zoom(ratio: f32, camera: &Camera, projection: &Projection) -> f32 {
    if !ratio.is_finite() || ratio <= 0.0 {
        return 0.0;
    }
    // The fraction of the distance to remove.
    let shrink = 1.0 - 1.0 / ratio;
    match projection {
        // The controller moves the camera toward the anchor by
        // zoom * (size of a pixel at the anchor) / fov, and a pixel at
        // distance d is 2 d tan(fov / 2) / height long.
        Projection::Perspective(p) => {
            let height = camera.logical_viewport_size().map_or(0.0, |size| size.y);
            shrink * height * p.fov / (2.0 * (p.fov / 2.0).tan())
        }
        // The controller scales an orthographic view by 1 - zoom * 0.0015.
        Projection::Orthographic(_) => shrink / 0.0015,
        Projection::Custom(_) => 0.0,
    }
}
```

The same function serves the Mac trackpad: each `PinchGesture` carries a relative change
of scale, so `1.0 + delta` is a spread ratio too. The formula is exact for an anchor in
the middle of the view. Off to the side, the anchor's depth is smaller than its
distance, and the zoom falls slightly behind the fingers: by about 8 percent at the top
or bottom edge of a 45-degree view, more toward the corners.

## Driving the controller

The input plugin, in `src/input.rs`, consists of three types and one system, which runs
after Bevy has updated `Touches` and the mouse buttons, and before the controller. The
types:

```rust
/// Whether the UI lets the pointer through to the 3D view. The UI writes it
/// after each of its passes; without a UI it stays open.
#[derive(Resource)]
pub struct PointerGate {
    pub open: bool,
}

impl Default for PointerGate {
    fn default() -> Self {
        Self { open: true }
    }
}

/// With this component, every motion of the camera turns around a fixed
/// point in the world, such as the center of the object on view, instead
/// of the point under the pointer.
#[derive(Component, Clone, Copy, Debug)]
pub struct OrbitPivot(pub Vec3);

/// A tap on a camera's view, with the nearest mesh under it.
#[derive(Message, Clone, Copy, Debug)]
pub struct CameraTap {
    pub camera: Entity,
    pub position: Vec2,
    pub hit: Option<(Entity, Vec3)>,
}
```

`PointerGate` is how a UI says whether the pointer is the 3D view's; without a UI it
stays open. `OrbitPivot` and `CameraTap` come up below. The system takes the raw input
and the gate, bundled in a `SystemParam` struct like Chapter 2's `ViewData`, the cameras
and a ray caster:

```rust
/// The frame's input for the cameras: the fingers, the mouse buttons, the
/// wheel, trackpad pinches and the window the cursor is in, with the gate.
#[derive(SystemParam)]
struct CameraInput<'w, 's> {
    touches: Res<'w, Touches>,
    buttons: Res<'w, ButtonInput<MouseButton>>,
    wheel: MessageReader<'w, 's, MouseWheel>,
    pinches: MessageReader<'w, 's, PinchGesture>,
    window: Single<'w, 's, &'static Window, With<PrimaryWindow>>,
    gate: Res<'w, PointerGate>,
}

fn drive_cameras(
    input: CameraInput,
    views: Query<(Entity, &Camera), With<PanOrbitCamera>>,
    mut controllers: Query<(
        &Camera,
        &GlobalTransform,
        &Projection,
        &mut PanOrbitCamera,
        Option<&OrbitPivot>,
    )>,
    mut ray_cast: MeshRayCast,
    mut taps: MessageWriter<CameraTap>,
    mut log: MessageWriter<GestureEvent>,
    mut state: Local<DriveState>,
) {
    let CameraInput {
        touches,
        buttons,
        mut wheel,
        mut pinches,
        window,
        gate,
    } = input;
```

It works in five steps. The first collects the contacts:

```rust
// 1. This frame's contacts: every finger, or else the mouse while a
//    button is held. The secondary buttons pan.
let mut contacts: Vec<Contact> = touches
    .iter()
    .map(|touch| Contact {
        id: touch.id(),
        position: touch.position(),
    })
    .collect();
let cursor = window.cursor_position();
let pan = buttons.any_pressed([MouseButton::Right, MouseButton::Middle]);
if contacts.is_empty()
    && let Some(position) = cursor
    && (pan || buttons.pressed(MouseButton::Left))
{
    contacts.push(Contact {
        id: MOUSE,
        position,
    });
}
```

The mouse joins only while no finger is down, so that a mouse and a finger never drive
one gesture together. The second step runs the recognizer:

```rust
// 2. The gestures they make. A gesture belongs to the camera whose
//    viewport it starts in, if the UI lets the pointer through.
let camera_at = |at: Vec2| {
    views
        .iter()
        .filter(|(_, camera)| {
            camera.is_active
                && camera
                    .logical_viewport_rect()
                    .is_some_and(|r| r.contains(at))
        })
        .max_by_key(|(_, camera)| camera.order)
        .map(|(entity, _)| entity)
};
let mut events = Vec::new();
if touches.any_just_canceled() {
    state.gestures.cancel(&mut events);
}
let accept = |at| gate.open && camera_at(at).is_some();
state.gestures.update(&contacts, pan, accept, &mut events);
log.write_batch(events.iter().copied());
```

A gesture belongs to the camera whose viewport contains the point where it begins, the
position at which the press passed the slop, not the one where it went down:
`logical_viewport_rect` is the viewport in the window's logical pixels, the unit of
touch and cursor positions. With several cameras, the one drawn last wins. The events
are also written as messages, which the example's gesture log reads. The third step
starts and ends motions:

```rust
// 3. Gestures start and end the controller's motions; their movement
//    is collected for step 5.
let mut moved = Vec2::ZERO;
let mut spread = 1.0;
for event in events {
    match event {
        GestureEvent::Begin { kind, at } => {
            let Some(entity) = camera_at(at) else {
                continue;
            };
            let Ok((camera, transform, _, mut controller, pivot)) =
                controllers.get_mut(entity)
            else {
                continue;
            };
            let anchor =
                anchor_at(at, camera, transform, &controller, pivot, &mut ray_cast);
            match kind {
                GestureKind::Orbit => controller.start_orbit(anchor),
                GestureKind::PanZoom => controller.start_pan(anchor),
            }
            state.active = Some(entity);
            state.zooming = None;
        }
        GestureEvent::Move {
            delta,
            spread: change,
        } => {
            moved += delta;
            spread *= change;
        }
        GestureEvent::End => {
            if let Some(entity) = state.active.take()
                && let Ok((.., mut controller, _)) = controllers.get_mut(entity)
            {
                controller.end_move();
            }
        }
        GestureEvent::Tap { at } => {
            if gate.open
                && let Some(entity) = camera_at(at)
                && let Ok((camera, transform, ..)) = controllers.get(entity)
            {
                let hit = ray_under(at, camera, transform)
                    .and_then(|ray| first_hit(ray, &mut ray_cast));
                taps.write(CameraTap {
                    camera: entity,
                    position: at,
                    hit,
                });
            }
        }
    }
}
```

Movement is only collected here and fed in step five. A tap casts a ray and reports what
it hit as a `CameraTap` message. Picking would offer `PointerClick` instead, but
picking clicks whenever press and release land on the same entity, after a drag too
(Volume 1, Chapter 22), so an orbit that ends on a part would select it. A tap is, by
construction, a press that never became a gesture.

### Anchors

The anchor is the most interesting part of starting a motion:

```rust
/// Where a motion starting at `at` is anchored, in the camera's view space:
/// at the pivot, if the camera has one; else at the nearest mesh under `at`;
/// else on the ray under `at`, at the depth of the last anchor.
fn anchor_at(
    at: Vec2,
    camera: &Camera,
    transform: &GlobalTransform,
    controller: &PanOrbitCamera,
    pivot: Option<&OrbitPivot>,
    ray_cast: &mut MeshRayCast,
) -> Option<DVec3> {
    let view_from_world = transform.affine().inverse();
    let to_view = |world: Vec3| view_from_world.transform_point3(world).as_dvec3();
    if let Some(OrbitPivot(point)) = pivot {
        return Some(to_view(*point));
    }
    let ray = ray_under(at, camera, transform)?;
    if let Some((_, point)) = first_hit(ray, ray_cast) {
        return Some(to_view(point));
    }
    // Over empty space: the controller would fall back to the middle of the
    // view, so a zoom would not go toward the fingers.
    let origin = to_view(ray.origin);
    let direction = view_from_world.transform_vector3(*ray.direction).as_dvec3();
    let depth = controller.last_anchor_depth();
    Some(origin + direction * ((depth - origin.z) / direction.z))
}

/// The ray through a point of the window, for a camera that may render into
/// part of it: `viewport_to_world` subtracts the viewport's corner itself.
fn ray_under(at: Vec2, camera: &Camera, transform: &GlobalTransform) -> Option<Ray3d> {
    camera.viewport_to_world(transform, at).ok()
}

fn first_hit(ray: Ray3d, ray_cast: &mut MeshRayCast) -> Option<(Entity, Vec3)> {
    let hits = ray_cast.cast_ray(ray, &MeshRayCastSettings::default());
    hits.first().map(|(entity, hit)| (*entity, hit.point))
}
```

Volume 1's plugin took the anchor from picking: the nearest hit of the pointer that
pressed. Two fingers have no pointer at their midpoint, so this plugin casts its own ray
there with `MeshRayCast`, the ray caster behind the mesh picking backend (Volume 1,
Chapter 22), and does the same for one finger, so that both cases take one path.
`viewport_to_world` takes a position in the window, like touches and the cursor, and
subtracts the viewport's corner itself (Volume 1, Chapter 23), so the position goes in
unchanged. Over empty space, the anchor is the point on the ray under the
fingers at the last anchor's depth, rather than the controller's fallback in the middle
of the view; Bevy's example input plugin makes the same choice. The pivot case comes up
in the section on a fixed pivot.

### The wheel, and one input per frame

The wheel and a trackpad pinch zoom too. Outside a gesture, they start a zoom of the
camera under the cursor:

```rust
// 4. The wheel and a trackpad pinch zoom too. Outside a gesture, they
//    start a zoom of the camera under the cursor.
let wheel: f32 = wheel
    .read()
    .map(|w| match w.unit {
        MouseScrollUnit::Line => w.y * 150.0,
        MouseScrollUnit::Pixel => w.y,
    })
    .sum();
// Each pinch message is a relative change of scale.
let pinch: f32 = pinches.read().map(|p| 1.0 + p.0).product();
if state.active.is_none()
    && state.zooming.is_none()
    && (wheel != 0.0 || pinch != 1.0)
    && gate.open
    && let Some(cursor) = cursor
    && let Some(entity) = camera_at(cursor)
    && let Ok((camera, transform, _, mut controller, pivot)) =
        controllers.get_mut(entity)
    && !controller.is_actively_controlled()
{
    let anchor =
        anchor_at(cursor, camera, transform, &controller, pivot, &mut ray_cast);
    controller.start_zoom(anchor);
    state.zooming = Some(entity);
}
```

The last step feeds the camera in motion, once per kind:

```rust
// 5. The camera in motion gets one input of each kind per frame, zeros
//    included. The controller moves by the latest smoothed input, so a
//    second call in the same frame would replace the first.
let Some(entity) = state.active.or(state.zooming) else {
    return;
};
let Ok((camera, _, projection, mut controller, _)) = controllers.get_mut(entity)
else {
    // The camera is gone. Forget it, or the wheel would never zoom again.
    state.active = None;
    state.zooming = None;
    return;
};
let zoom = wheel
    + pinch_zoom(spread * pinch, camera, projection) / controller.sensitivity.zoom;
controller.send_screenspace_input(moved);
controller.send_zoom_input(zoom);
// A wheel has no release: its zoom ends once the smoothed zoom velocity
// is zero (Volume 1, Chapter 20).
if state.zooming.is_some() {
    let window = controller.smoothing.zoom * 2;
    let idle = controller
        .current_motion
        .inputs()
        .is_none_or(|inputs| inputs.zoom_velocity_abs(window) <= 0.0);
    if !controller.current_motion.is_zooming_only() || idle {
        if controller.current_motion.is_zooming_only() {
            controller.end_move();
        }
        state.zooming = None;
    }
}
```

The gesture's spread and the trackpad's pinch multiply into one ratio, and one zoom
input carries both, plus the wheel. A wheel-only zoom has no release, so it ends when
its smoothed velocity has dropped to zero, Volume 1's rule.

## Sharing the pointer with egui

Chapter 2 rendered a 3D view into an egui tab and promised that the built-in camera's
input would come from the tab's response. The camera of this chapter needs more from
egui than Chapter 2's orbit did, so it is worth seeing why the global answers will not
do.

`EguiWantsInput` reports egui's opinion about *its* pointer after each pass: whether
the pointer is over an egui area, and whether egui is using it, dragging a slider or a
window. For a mouse that hovers before it presses, last frame's opinion is right. A
finger does not hover. It lands where egui has never seen a pointer, and in that frame
the last pass's opinion is about another place, or about no pointer at all. And egui
"uses" the pointer while a widget is dragged, which includes the 3D view itself if it
is a widget that senses drags, as Chapter 2's was. A camera gated by
`EguiWantsInput` would refuse its own drags.

The view's own response knows. The 3D view, in `src/scene_view.rs`, claims what the
panels leave, and records egui's verdict:

```rust
impl SceneView {
    /// Claims the rest of `ui` for the 3D view. The rectangle senses clicks
    /// and drags, so egui treats a press on it as a press on a widget of its
    /// own: other widgets do not react, and its response knows whether the
    /// pointer is the view's.
    pub fn show(&mut self, ui: &mut egui::Ui, gate: &mut PointerGate) {
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        self.rect = Some(rect);
        self.pixels_per_point = ui.ctx().pixels_per_point();
        // `hovered` is false under a window, a popup or a menu, and while
        // another widget is being dragged; it stays true during a press
        // that began on the view, wherever the pointer goes.
        gate.open = response.hovered();
    }
}
```

`hovered` has the semantics a camera wants. It is false where a window, a popup or a
menu covers the view, false while another widget is being dragged, and it stays true
during a press that began on the view, wherever the pointer goes. Chapter 2's scene tab
turned the response's drag and scroll into its own orbit. This view records only the
verdict, in `PointerGate`, and leaves the gestures to the input plugin, which reads the
raw input. The rest of the module is Chapter 2's: egui gets its own camera, drawn over
the 3D camera without clearing it, and after each pass the view's rectangle becomes the
3D camera's viewport.

The timing works out because of the second rule of the recognizer. When a finger lands,
bevy_egui moves egui's pointer there and presses it in the same frame, so the egui pass
of that frame computes the verdict for the finger's position. The recognizer judges the
press in the next frame at the earliest, and by then `PointerGate` holds that verdict.
bevy_egui emulates the pointer with the first finger only; a second finger joins a
gesture the first one owns.

![One frame. The window backend's messages update Touches and reach bevy_egui. In PreUpdate, drive_cameras turns them into gestures and controller input, and the controller and the pitch limit move the camera. In the egui pass, the 3D view writes egui's verdict into PointerGate, which the next frame's drive_cameras reads.](../images/ch04-frame.svg)

The example's window has a panel on the right and a small Views window floating over the
3D view. A finger on a Views button presses the button and leaves the camera alone; a
finger next to it orbits. The gate is a resource for one view; Exercise 4 makes it a
component for several.

## A fixed pivot

The built-in camera orbits the point you touch. For a production hall that is right:
touch a station and turn around it. For one object on a table it is often not: touch the
shaft's end, turn, and the bearing swings off to the side. A turntable turns around the
object's center whatever you touch.

The built-in camera can do that with one change in the anchor. `OrbitPivot` is a
component; with it, `anchor_at` returns the pivot, converted to view space, for every
motion. An orbit then turns around the pivot, a zoom goes toward it, and a pan moves the
pivot on the screen exactly as fast as the fingers. The trace below shows the
difference: the same 120-pixel drag turns the camera by 30.9 degrees either way, but
with the pivot the bearing stays where it was on the screen, and without it, started on
the table, the bearing moves 98 pixels left and 52 up, and the camera ends 5 centimeters
farther from it.

In the example, the panel's radio buttons choose, and a system turns the choice into
components:

```rust
/// What the panel's controls choose; applied to the camera as components.
#[derive(Resource)]
pub struct CameraSettings {
    /// Orbit the bearing, instead of the point under the pointer.
    pub pivot: bool,
    pub keep_above_table: bool,
}

fn apply_settings(
    settings: Res<CameraSettings>,
    camera: Single<Entity, With<BenchCamera>>,
    mut commands: Commands,
) {
    if !settings.is_changed() {
        return;
    }
    let mut camera = commands.entity(*camera);
    if settings.pivot {
        camera.insert(OrbitPivot(PIVOT));
    } else {
        camera.remove::<OrbitPivot>();
    }
    if settings.keep_above_table {
        camera.insert(PitchLimits {
            min: 5f32.to_radians(),
            max: 90f32.to_radians(),
        });
    } else {
        camera.remove::<PitchLimits>();
    }
}
```

The anchor indicator, a small crosshair that the controller's `AnchorIndicatorPlugin`
draws while it orbits (Bevy's `pan_orbit_gizmo` feature, in the crate's manifest), shows
which point the camera turns around. It is a gizmo, and the bearing's middle is inside
the housing, so the example draws gizmos on top with a negative `depth_bias`.

## Limits in two units

The two cameras limit zoom in different units. A turntable limits its radius, say to
between 0.12 m and 2 m, the limits of this chapter's bench. The built-in camera limits
the size, in
world units, of one pixel at the anchor: `ZoomLimits { min_size_per_pixel,
max_size_per_pixel, zoom_through_objects }`. The formula from the pinch converts one
into the other:

```rust
/// The world length one logical pixel covers in the middle of a perspective
/// view `height` logical pixels high, at `distance` from the camera.
pub fn size_per_pixel(distance: f32, fov: f32, height: f32) -> f32 {
    2.0 * distance * (fov / 2.0).tan() / height
}

/// The distance at which one logical pixel covers `size`.
pub fn distance_for_size(size: f32, fov: f32, height: f32) -> f32 {
    size * height / (2.0 * (fov / 2.0).tan())
}

/// Zoom limits that keep the camera between two distances from the anchor,
/// for a view of this height. Valid only for that height.
pub fn zoom_limits(near: f32, far: f32, fov: f32, height: f32) -> ZoomLimits {
    ZoomLimits {
        min_size_per_pixel: f64::from(size_per_pixel(near, fov, height)),
        max_size_per_pixel: f64::from(size_per_pixel(far, fov, height)),
        zoom_through_objects: false,
    }
}
```

The program `ch04_view_math` prints the conversion for a 45-degree view of several
heights:

```sh
cargo run -p ch04-cameras --example ch04_view_math
```

```text
Size of one pixel in the middle of a 45-degree view, in mm
distance     600 px   800 px  1080 px  1600 px
0.12 m        0.166    0.124    0.092    0.062
0.60 m        0.828    0.621    0.460    0.311
2.00 m        2.761    2.071    1.534    1.036
```

The same pixel-size limit is a different distance in a different view, and on the web,
where the canvas follows the browser window, it changes while the user resizes. Which
unit is right depends on the tool. A CAD view should stop where a pixel covers a
micrometer, whatever the screen; a kiosk that turns one part should stop at a distance.
The program also asks the controller's own function,
`zoom::length_per_pixel_at_view_space_pos`, which the limits are checked against:

```rust
println!();
println!("The controller's measurement at 0.6 m, in mm");
println!(
    "{:<16}{:>10}{:>10}{:>11}",
    "view", "logical", "formula", "measured"
);
for (name, entity) in &cameras {
    let camera = app.world().get::<Camera>(*entity).unwrap();
    let logical = camera.logical_viewport_size().unwrap();
    let formula = size_per_pixel(0.6, FRAC_PI_4, logical.y);
    let anchor = DVec3::new(0.0, 0.0, -0.6);
    let measured = length_per_pixel_at_view_space_pos(camera, anchor).unwrap();
    println!(
        "{name:<16}{:>10}{:>10.3}{:>11.3}",
        format!("{} px", logical.y),
        formula * 1000.0,
        measured * 1000.0
    );
}
```

```text
The controller's measurement at 0.6 m, in mm
view               logical   formula   measured
600 px              600 px     0.828      0.828
800 px              800 px     0.621      0.621
1080 px            1080 px     0.460      0.460
1600 px            1600 px     0.311      0.311
1600 px at 2x       800 px     0.621      0.621
```

The cameras render nowhere (`RenderTarget::None` with a size), and the last one renders
into a window of 2560 by 1600 physical pixels at a scale factor of 2, like a laptop with
a high-density screen. The last row is the finding: the controller counts *logical*
pixels. On that laptop, a 1600-pixel-high window is 800 pixels to the camera, and its
limits are those of an 800-pixel view.

To keep the turntable's unit, the crate stores the limits as distances and converts
them whenever the view's height changes:

```rust
/// Zoom limits as distances from the anchor, the turntable's unit. The
/// controller's limits are pixel sizes, so they are computed again whenever
/// the height of the view changes.
#[derive(Component, Clone, Copy, Debug)]
pub struct DistanceLimits {
    pub near: f32,
    pub far: f32,
}

pub fn apply_distance_limits(
    mut cameras: Query<(&Camera, &Projection, &DistanceLimits, &mut PanOrbitCamera)>,
) {
    for (camera, projection, limits, mut controller) in &mut cameras {
        let (Projection::Perspective(perspective), Some(size)) =
            (projection, camera.logical_viewport_size())
        else {
            continue;
        };
        let wanted = zoom_limits(limits.near, limits.far, perspective.fov, size.y);
        let current = &controller.zoom_limits;
        if current.min_size_per_pixel != wanted.min_size_per_pixel
            || current.max_size_per_pixel != wanted.max_size_per_pixel
        {
            controller.zoom_limits = wanted;
        }
    }
}
```

Two differences remain. The controller checks the limit before each step and does not
shorten the step that crosses it, so a fast pinch ends up to one frame's step past the
limit: 0.115 m for a limit of 0.12 m in the trace. And the limit applies at the anchor.
With a fixed pivot that is the distance to the bearing's middle, as on a turntable;
without one, it is the distance to whatever surface is under the fingers.

### A pitch limit

The built-in camera has one angle limit: `OrbitConstraint::Fixed`, the default, keeps
the camera upright and stops it at the top, so it cannot flip over. Nothing keeps it
from orbiting below the table and looking up at the part from underneath, which a
turntable prevents with `pitch_lower_limit`. A clamp that runs after the controller can
do the same without fighting it, if it turns the camera around the right point:

```rust
/// Keeps the view between two angles below the horizon, in radians: a
/// minimum above zero keeps the camera from looking up from under the table.
#[derive(Component, Clone, Copy, Debug)]
pub struct PitchLimits {
    pub min: f32,
    pub max: f32,
}

/// The angle of a view below the horizon, in radians, positive when the
/// camera looks down. Straight down, the forward vector's y can come out a
/// rounding error below -1, whose `asin` would be NaN: hence the clamp.
pub fn view_pitch(transform: &Transform) -> f32 {
    (-transform.forward().y).clamp(-1.0, 1.0).asin()
}

/// Runs after the controller has moved the cameras. A view that left the
/// limits is turned back about the point the camera turns around, which
/// keeps that point where it is on the screen, so the controller's motion
/// goes on undisturbed.
pub fn clamp_pitch(
    mut cameras: Query<(
        &mut Transform,
        &PanOrbitCamera,
        &PitchLimits,
        Option<&OrbitPivot>,
    )>,
) {
    for (mut transform, controller, limits, pivot) in &mut cameras {
        let pitch = view_pitch(&transform);
        let excess = pitch - pitch.clamp(limits.min, limits.max);
        if excess.abs() < 1e-5 {
            continue;
        }
        let center = match pivot {
            Some(OrbitPivot(point)) => *point,
            None => transform.transform_point(motion_anchor(controller).as_vec3()),
        };
        // A positive turn about the camera's right axis raises the view.
        let rotation = Quat::from_axis_angle(*transform.right(), excess);
        transform.rotate_around(center, rotation);
    }
}

/// The point the camera turns around, in view space: the anchor of the
/// user's motion or of its momentum, else the point ahead at the last depth.
fn motion_anchor(controller: &PanOrbitCamera) -> DVec3 {
    match &controller.current_motion {
        CurrentMotion::UserControlled { anchor, .. }
        | CurrentMotion::Momentum {
            velocity: Velocity::Orbit { anchor, .. } | Velocity::Pan { anchor, .. },
            ..
        } => *anchor,
        _ => DVec3::new(0.0, 0.0, controller.last_anchor_depth()),
    }
}
```

The controller keeps its anchor in view space, so anything that moves the camera behind
its back must leave the anchor where it is in view space. A rotation of the camera about
a point $p$ does exactly that: the point's view coordinates are $q'^{-1}(p - c')$ after
the rotation $R$, with $c' = p + R(c - p)$ and $q' = Rq$, which is $q^{-1}(p - c)$, the
same as before. So the clamp turns the camera back about the anchor of the motion, or of
its momentum, and the controller carries on as if nothing had happened. In the trace, a
300-pixel drag upward ends at the limit of 5 degrees; without the limit, it ends at
-55.9 degrees, looking up at the part from under the table.

## Views from code

A turntable sets a view with three numbers. The built-in camera has no numbers to set,
but nothing stops a program from computing the transform the numbers would give:

```rust
/// A view of a point: the yaw about the vertical axis (zero looks along
/// -Z), the pitch below the horizon, and the distance, in radians and
/// meters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewAngles {
    pub yaw: f32,
    pub pitch: f32,
    pub radius: f32,
}

/// The camera's transform for a view of `focus`.
pub fn transform_around(focus: Vec3, view: ViewAngles) -> Transform {
    let rotation = Quat::from_euler(EulerRot::YXZ, view.yaw, -view.pitch, 0.0);
    let position = focus + rotation * Vec3::Z * view.radius;
    Transform::from_translation(position).looking_at(focus, Vec3::Y)
}

/// The view of `focus` that a transform shows, if it looks at `focus`.
pub fn angles_around(focus: Vec3, transform: &Transform) -> ViewAngles {
    let offset = transform.translation - focus;
    let radius = offset.length();
    ViewAngles {
        yaw: offset.x.atan2(offset.z),
        pitch: (offset.y / radius).asin(),
        radius,
    }
}
```

`transform_around` is the same formula Chapter 2's orbit used, and `angles_around` reads
it back; `ch04_view_math` checks the round trip:

```text
Views set from yaw, pitch and distance, read back from the transform
set                       read back
0.600, 0.450, 0.600       0.600, 0.450, 0.600
-2.500, 1.200, 1.500      -2.500, 1.200, 1.500
3.000, -0.300, 0.200      3.000, -0.300, 0.200
```

Straight up or down there is no yaw to read back, and `looking_at` has no unique answer
either; a top view is better left to `LookToTrigger`, which picks an up direction
itself. Setting the transform is not quite enough, because the controller has state of
its own:

```rust
/// Moves a camera to a view of `focus`, as if the user had moved it there.
/// Whatever motion was running, momentum included, stops, and the depth the
/// controller falls back to over empty space becomes the distance to
/// `focus`: a gesture that starts over empty space is anchored as deep as
/// the focus, not wherever the last gesture was.
pub fn set_view(
    transform: &mut Transform,
    controller: &mut PanOrbitCamera,
    focus: Vec3,
    view: ViewAngles,
) {
    *transform = transform_around(focus, view);
    controller.current_motion = CurrentMotion::Stationary;
    controller.last_anchor_depth = -f64::from(view.radius);
}
```

A gliding camera would otherwise carry on from the new view, and the next gesture over
empty space would be anchored at a depth that belongs to the old view. The view changes
without an animation, which is what a screenshot of a given view needs (Volume 1,
Chapter 24).

For animated views there is `LookToTrigger` (Volume 1, Chapter 20). It stops any motion
and turns the camera in 400 ms to face a direction, about the point straight ahead at
the last anchor's depth. That point is the bearing only if the bearing is in the middle
of the view at that depth, which `set_view` guarantees. The example's Views window has
both:

```rust
let Some(rect) = view.rect else {
    return Ok(());
};
egui::Window::new("Views")
    .fixed_pos(rect.min + egui::vec2(12.0, 12.0))
    .resizable(false)
    .collapsible(false)
    .show(&ctx, |ui| {
        ui.horizontal(|ui| {
            for (label, facing) in [
                ("Front", DVec3::NEG_Z),
                ("Right", DVec3::NEG_X),
                ("Top", DVec3::NEG_Y),
            ] {
                if ui.button(label).clicked() {
                    let rotation = transform.rotation.as_dquat();
                    look_to.write(LookToTrigger::auto_snap_up_direction(
                        facing, *entity, &rotation, controller,
                    ));
                }
            }
            if ui.button("Home").clicked() {
                set_view(transform, controller, PIVOT, HOME);
            }
        });
    });
Ok(())
```

Front, Right and Top turn the camera; Home puts it back at the start, exactly.

## Testing gestures without a touch screen

None of this was written on a touch screen. The development machine was a Mac whose
trackpad produces gesture messages, not touches, so the gestures were scripted from the
start, and the same scripts run the chapter's trace, its tests and the example's demo.

A script is a list of touch messages, built from fingers going down, moving and lifting:

```rust
/// Touch messages to play back, built from fingers going down, moving in
/// straight lines and lifting. Frame 0 is the first frame played.
#[derive(Resource, Default, Clone)]
pub struct TouchScript {
    touches: Vec<ScriptedTouch>,
    /// Where each finger was last put.
    at: HashMap<u64, Vec2>,
    /// The next frame to play.
    frame: u32,
}

impl TouchScript {
    pub fn down(mut self, frame: u32, id: u64, position: Vec2) -> Self {
        self.push(frame, TouchPhase::Started, id, position);
        self
    }

    /// Moves a finger to `to` in equal steps, one per frame, over the
    /// `frames` frames after `start`.
    pub fn slide(mut self, start: u32, frames: u32, id: u64, to: Vec2) -> Self {
        let from = self.at[&id];
        for step in 1..=frames {
            let position = from.lerp(to, step as f32 / frames as f32);
            self.push(start + step, TouchPhase::Moved, id, position);
        }
        self
    }

    pub fn up(mut self, frame: u32, id: u64) -> Self {
        let position = self.at[&id];
        self.push(frame, TouchPhase::Ended, id, position);
        self
    }

    /// One finger down at `from`, moved to `to`, lifted the frame after.
    pub fn drag(self, start: u32, frames: u32, id: u64, from: Vec2, to: Vec2) -> Self {
        self.down(start, id, from)
            .slide(start, frames, id, to)
            .up(start + frames + 1, id)
    }

    fn push(&mut self, frame: u32, phase: TouchPhase, id: u64, position: Vec2) {
        self.at.insert(id, position);
        self.touches.push(ScriptedTouch {
            frame,
            phase,
            id,
            position,
        });
    }

    /// The frame after the last message.
    pub fn len(&self) -> u32 {
        self.touches.iter().map(|t| t.frame + 1).max().unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.touches.is_empty()
    }

    pub fn is_finished(&self) -> bool {
        self.frame >= self.len()
    }
}
```

It plays in `First`, where the window backend's messages arrive, and writes both
messages a real touch produces:

```rust
/// Writes this frame's messages, in `First`, where the window backend's
/// messages arrive.
pub fn play_touch_script(
    mut script: ResMut<TouchScript>,
    window: Single<Entity, With<PrimaryWindow>>,
    mut touches: MessageWriter<TouchInput>,
    mut window_events: MessageWriter<WindowEvent>,
) {
    let frame = script.frame;
    script.frame += 1;
    for touch in script.touches.iter().filter(|t| t.frame == frame) {
        let input = TouchInput {
            phase: touch.phase,
            position: touch.position,
            window: *window,
            force: None,
            id: touch.id,
        };
        // The window backend sends every touch twice: as a `TouchInput`,
        // which `Touches` and bevy_egui read, and as a `WindowEvent`, which
        // picking reads.
        touches.write(input);
        window_events.write(WindowEvent::TouchInput(input));
    }
}
```

Everything after that is the real path: `Touches`, the recognizer, the controller,
bevy_egui in the windowed example. The headless app around it is Bevy's default plugins
without a window backend or a renderer:

```rust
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
```

Without `WinitPlugin`, the primary window is an entity with a `Window` component and no
operating-system window behind it, and cameras still take their size from it. With no
graphics backend, `RenderPlugin` creates no renderer, but Bevy's camera system still
computes each camera's viewport and projection, which is all the controller needs. Two
of the controller's habits would make the results depend on the machine: its smoothing
runs on wall-clock time, and its momentum continues after a gesture. The trace switches
both off, and steps time by exactly 1/60 s per frame (Volume 1, Chapter 14).

The scenarios are a script each, with the pivot, the pitch limit and the gate set or
not:

```rust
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
```

The program `ch04_gesture_trace` plays them in fresh apps and prints what the camera
did: how far it turned, the pitch of the view in degrees, the distance to the bearing
in meters, and how far the bearing moved on the screen, in pixels:

```sh
cargo run -p ch04-cameras --example ch04_gesture_trace
```

```text
script                    gestures     turned  pitch         distance        pivot
tap on the housing        Tap Housing       -  25.8          0.400           -
5 px wiggle, then lift    Tap Housing       -  25.8          0.400           -
1 finger 120 px right     Orbit x18      30.9  25.8          0.400           -
on the table, no pivot    Orbit x18      30.9  25.8          0.400 -> 0.453  -98, -52
2 fingers 100 px right    PanZoom x18       -  25.8          0.400 -> 0.402  +90, +0
pinch 200 -> 400 px       PanZoom x19       -  25.8          0.400 -> 0.210  -
pinch 200 -> 2000 px      PanZoom x19       -  25.8          0.400 -> 0.115  -
pinch, lift 1, move other PanZoom x20       -  25.8          0.400 -> 0.210  -
1 finger 300 px up        Orbit x19      20.8  25.8 -> 5.0   0.400           -
same, no pitch limit      Orbit x19      81.6  25.8 -> -55.9 0.400           -
1 finger, UI has it       -                 -  25.8          0.400           -
```

Every row checks something. A wiggle within the slop is still a tap. A finger dragged
120 pixels at 6 pixels per frame passes the slop at 12 pixels, and the remaining 108
pixels at the controller's 0.005 radians per pixel give 0.54 radians, the 30.9 degrees
of the third row. Two fingers moved 100 pixels move the bearing 90 pixels on the screen,
the first 10 having been the slop; the camera slides in its own plane, so its distance
to the bearing grows a little. The pinch began when the fingers were 210 pixels apart,
the first frame beyond the slop, and ended at 400, so the camera came 400 / 210 times
closer: 0.4 × 210 / 400 = 0.210 m, exactly. The finger left after a pinch moved
another 140 pixels and did nothing, and a gesture the UI owns moves nothing either.

The tests in `tests/gestures.rs` assert the same results, such as the pinch:

```rust
#[test]
fn a_pinch_brings_the_camera_closer_by_the_ratio_of_the_spreads() {
    let outcome = outcome("pinch 200 -> 400 px");
    // The pinch began at 210 px, when the spread had changed beyond the slop.
    let (before, after) = outcome.distance();
    assert!((after - before * 210.0 / 400.0).abs() < 1e-4);
    assert!(outcome.turned() < 0.01);
}
```

`tests/mouse.rs` drives the mouse through the same path, with `MouseButtonInput` and
`MouseWheel` messages and the cursor position set on the window: the left button orbits
exactly like one finger, the right button pans, and the wheel zooms toward the pivot.

> [!NOTE]
> **What was verified here.** Scripted touches, through Bevy's input path, in headless
> tests and in the windowed examples, for this chapter's input and for the turntable
> crate's (below); the mouse in this chapter's tests. Real touch hardware was not
> available: neither a Windows touch screen nor a phone or tablet running a web build.
> Touch on the web depends on the browser delivering pointer events to the canvas, and
> on Android and iOS on the platform's own gestures leaving the canvas alone; check both
> on the devices your users have.

## Putting it together: the touch orbit

The full program is `code/crates/ch04-cameras/examples/ch04_touch_orbit/`:

```sh
cargo run -p ch04-cameras --example ch04_touch_orbit
cargo run -p ch04-cameras --example ch04_touch_orbit -- --demo
```

It is the bearing on its table, the built-in camera with its default plugins, and this
chapter's input:

```rust
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| args.iter().any(|a| a == name);

    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Inspection camera".into(),
            resolution: (1600, 900).into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins((
        EguiPlugin::default(),
        // The controller, its anchor indicator, LookTo and DollyZoom...
        DefaultPanOrbitCameraPlugins,
        // ...and the input it does not have.
        CameraInputPlugin,
        BenchPlugin,
        ui::CameraUiPlugin {
            pivot: option("--pivot"),
        },
    ));
    if option("--demo") {
        app.add_plugins(demo::DemoPlugin);
    }
    app.run();
}
```

The bench camera, in `src/scene.rs`, gathers the turntable's settings on the built-in
controller:

```rust
/// The bench camera: the built-in controller with limits for a small part.
pub fn bench_camera() -> impl Bundle {
    let controller = PanOrbitCamera {
        // Over empty space, anchor gestures at the bearing's depth.
        last_anchor_depth: -f64::from(HOME.radius),
        ..default()
    };
    (
        BenchCamera,
        Camera3d::default(),
        transform_around(PIVOT, HOME),
        controller,
        // The turntable's limits, as distances (the controller's are pixel
        // sizes) and as a lowest view, just above the table.
        DistanceLimits {
            near: 0.12,
            far: 2.0,
        },
        PitchLimits {
            min: 5f32.to_radians(),
            max: 90f32.to_radians(),
        },
    )
}
```

The window's UI is one system with a root `Ui`, as in Chapter 2: a hint at the bottom,
the camera's panel on the right, and the 3D view in what is left. `PanelData` is a
`SystemParam` struct with the selection, the parts and the gesture log:

```rust
/// The panels, the 3D view in what they leave, and a small window floating
/// over the view with the view buttons.
fn window_ui(
    mut contexts: EguiContexts,
    mut view: ResMut<SceneView>,
    mut gate: ResMut<PointerGate>,
    mut settings: ResMut<CameraSettings>,
    mut camera: Single<
        (
            Entity,
            &Camera,
            &mut Transform,
            &mut PanOrbitCamera,
            &DistanceLimits,
        ),
        With<BenchCamera>,
    >,
    mut look_to: MessageWriter<LookToTrigger>,
    panel: PanelData,
) -> Result {
    let PanelData {
        selected,
        parts,
        log,
    } = panel;
    let ctx = contexts.ctx_mut()?.clone();
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    let (entity, camera, transform, controller, limits) = &mut *camera;
    egui::Panel::bottom("hint").show(&mut root, |ui| {
        ui.label(
            "One finger or left drag: orbit.  Two fingers: pan and pinch.  \
             Right drag: pan.  Wheel or trackpad pinch: zoom.  Tap: select.",
        );
    });
    egui::Panel::right("camera")
        .exact_size(330.0)
        .show(&mut root, |ui| {
            let part = selected.0.and_then(|e| parts.get(e).ok());
            camera_panel(ui, &mut settings, camera, transform, controller, limits);
            ui.label(format!("Selected: {}", part.map_or("nothing", |p| p.0)));
            ui.separator();
            ui.label("Gestures, newest first");
            for (text, count) in &log.0 {
                match count {
                    1 => ui.monospace(text),
                    n => ui.monospace(format!("{text} x{n}")),
                };
            }
        });
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(&mut root, |ui| view.show(ui, &mut gate));
```

The panel shows what the camera does: its motion, read from `current_motion`; the
distance to the bearing; the size of a pixel at the bearing, from the controller's own
function; the pitch; the zoom limits as distances and as the pixel sizes the
controller gets; the selected part; and the gestures, newest first. A tap selects the
part under it:

```rust
/// A tap selects the part under it; a tap on nothing clears the selection.
fn select_on_tap(
    mut taps: MessageReader<CameraTap>,
    parts: Query<(), With<Part>>,
    mut selected: ResMut<Selected>,
) {
    for tap in taps.read() {
        selected.0 = tap
            .hit
            .map(|(entity, _)| entity)
            .filter(|e| parts.contains(*e));
    }
}
```

`--demo` plays a script whose positions come from the view's rectangle and from where
the shaft's end is on the screen: a tap on the housing, one finger on the shaft's end,
a pinch, then Home and the pivot, and one finger on the table. The example draws a
circle where each finger touches.

![One finger orbits the point it touched. The finger landed on the end of the shaft, where the anchor indicator stays, and has moved left since; the camera turns around the shaft's end, and the bearing moves on the screen. The panel shows the motion, the distance to the bearing, the zoom limits as distances and as the pixel sizes the controller gets, the selected housing, and the gestures so far.](../images/screens/ch04_touch_orbit.png)

![With the pivot, one finger on the base plate turns the camera around the bearing's middle, where the anchor indicator is drawn over the housing; the distance to the bearing stays 0.400 m. The log shows the pinch before it and the orbit on the shaft's end.](../images/screens/ch04_touch_orbit_pivot.png)

## The turntable crate

`bevy_panorbit_camera` is the crate most tutorials mean by "pan-orbit camera", and the
usual choice for a viewer that turns one object, such as a device shown on a web page.
Its release for Bevy 0.20, 0.36.0, came out on 20 October 2026, twelve days after
Bevy's, from a contributor's pull request that the maintainer merged that morning. The
release changes the versions it depends on, Bevy 0.20 and `bevy_egui` 0.43, and its calls
into egui, nothing else: the API is that of 0.35. The chapter's crate depends on it, with
its `bevy_egui` feature, on the same `bevy_egui` as the rest of a workbench (Chapter 2):

```toml
# The built-in camera needs no crate: it is Bevy's `pan_orbit_camera` feature,
# enabled for the whole workspace. `pan_orbit_gizmo` adds its anchor
# indicator, a small cross drawn at the point the camera orbits around.
bevy = { workspace = true, features = ["pan_orbit_gizmo"] }
bevy_egui = { workspace = true }
# The turntable, for the comparison: 0.36 is its release for Bevy 0.20 and
# bevy_egui 0.43. Its `bevy_egui` feature keeps a gesture from starting while
# egui wants the pointer.
bevy_panorbit_camera = { version = "0.36.0", features = ["bevy_egui"] }
```

Its component keeps the turntable's numbers twice: `focus`, `yaw`, `pitch` and `radius`
are where the camera is, and `target_focus`, `target_yaw`, `target_pitch` and
`target_radius` are where it is going. Input changes the targets; each frame the camera
moves toward them, smoothed by `orbit_smoothness`, `pan_smoothness` and
`zoom_smoothness`. Limits are clamps on the numbers: `zoom_lower_limit` and
`zoom_upper_limit` on the radius, `pitch_lower_limit`, `pitch_upper_limit`,
`yaw_lower_limit` and `yaw_upper_limit`, `allow_upside_down`, and `focus_bounds_shape`,
a sphere or a cuboid around `focus_bounds_origin` that the focus cannot leave. Input is
configured on the component: `button_orbit`, `button_pan`, `modifier_orbit` and
`modifier_pan` for the mouse; `touch_controls`, either `OneFingerOrbit` (the default) or
`TwoFingerOrbit`; `trackpad_behavior`, either `Default` (scrolling zooms) or
`BlenderLike` (scrolling orbits, with modifiers to pan or zoom), and
`trackpad_pinch_to_zoom_enabled`.

The program `ch04_turntable` puts the bench under the crate. Its camera, in
`src/turntable.rs`:

```rust
/// The bench camera as a turntable: it orbits the bearing, whatever the
/// finger touches, within the limits of the built-in camera's bench.
pub fn turntable_camera() -> impl Bundle {
    (
        BenchCamera,
        PanOrbitCamera {
            focus: PIVOT,
            yaw: Some(HOME.yaw),
            pitch: Some(HOME.pitch),
            radius: Some(HOME.radius),
            zoom_lower_limit: 0.12,
            zoom_upper_limit: Some(2.0),
            pitch_lower_limit: Some(5f32.to_radians()),
            pitch_upper_limit: Some(90f32.to_radians()),
            // A trackpad pinch on macOS zooms, as with the input plugin.
            trackpad_pinch_to_zoom_enabled: true,
            ..default()
        },
    )
}
```

What the built-in camera needed a component of this chapter for is a field here: the
pivot is the focus, the zoom limits are distances, and the pitch limit is a clamp. The
numbers are the same, too. The crate's yaw, pitch and radius are those of `ViewAngles`,
so `HOME` starts both cameras, and a test in `tests/turntable.rs` checks that one view
puts both in the same place. Both types are called `PanOrbitCamera`, and Bevy's prelude
exports neither, so the module imports the crate's by name; a file that needs both
imports one of them under another name:

```rust
use bevy_panorbit_camera::PanOrbitCamera as Turntable;
```

### Views by numbers

A view is a set of numbers:

```rust
/// Turns the camera to a view of its focus. Only the targets change, and
/// the camera follows them as it follows a gesture, smoothed. The yaw goes
/// the shorter way around, however many turns the user has made.
pub fn animate_to(camera: &mut PanOrbitCamera, view: ViewAngles) {
    let turn = (view.yaw - camera.target_yaw + PI).rem_euclid(TAU) - PI;
    camera.target_yaw += turn;
    camera.target_pitch = view.pitch;
    camera.target_radius = view.radius;
}

/// Puts the camera at a view of `focus` at once, as a screenshot needs: the
/// current values and the targets, with `force_update` so that the crate
/// applies them in its next update even though nothing moves.
pub fn jump_to(camera: &mut PanOrbitCamera, focus: Vec3, view: ViewAngles) {
    camera.focus = focus;
    camera.target_focus = focus;
    camera.yaw = Some(view.yaw);
    camera.target_yaw = view.yaw;
    camera.pitch = Some(view.pitch);
    camera.target_pitch = view.pitch;
    camera.radius = Some(view.radius);
    camera.target_radius = view.radius;
    camera.force_update = true;
}
```

`animate_to` changes the targets only, and the camera follows them as it follows a
gesture. `jump_to` sets both, and `force_update`, because the crate recomputes the
transform only while something moves. The crate never wraps the yaw: two turns of the
finger leave `target_yaw` 4π further on, and a front view at a yaw of zero would spin the
camera back twice, so `animate_to` takes the shorter way. The example's Views window:

```rust
let Some(rect) = view.rect else {
    return Ok(());
};
egui::Window::new("Views")
    .fixed_pos(rect.min + egui::vec2(12.0, 12.0))
    .resizable(false)
    .collapsible(false)
    .show(&ctx, |ui| {
        ui.horizontal(|ui| {
            // Front and Right look level, so the pitch limit stops them
            // just above the table; Top keeps the yaw.
            let radius = camera.target_radius;
            for (label, yaw, pitch) in [
                ("Front", 0.0, 0.0),
                ("Right", FRAC_PI_2, 0.0),
                ("Top", camera.target_yaw, FRAC_PI_2),
            ] {
                if ui.button(label).clicked() {
                    animate_to(&mut camera, ViewAngles { yaw, pitch, radius });
                }
            }
            if ui.button("Home").clicked() {
                jump_to(&mut camera, PIVOT, HOME);
            }
        });
    });
Ok(())
```

Front and Right ask for a level view, and the pitch limit stops them 5 degrees above the
table, as it stops a finger.

### The same gestures

`ch04_turntable_trace` plays the trace's scripts through the crate's touch input, in the
same headless app, with the crate's plugin instead of this chapter's (`run_turntable`,
in `src/turntable.rs`). The crate smooths over virtual time, which the app steps by
exactly 1/60 s, so its smoothing stays on, and each run waits a second for it to settle:

```sh
cargo run -p ch04-cameras --example ch04_turntable_trace
```

```text
script                    turned  pitch         distance        pivot
tap on the housing             -  25.8          0.400           -
5 px wiggle, then lift         -  25.8          0.400           -
1 finger 120 px right       33.8  25.8          0.400           -
on the table, no pivot      33.8  25.8          0.400           -
2 fingers 100 px right         -  25.8          0.400 -> 0.402  +95, +0
pinch 200 -> 400 px            -  25.8          0.400 -> 0.218  -
pinch 200 -> 2000 px           -  25.8          0.400 -> 0.120  -
pinch, lift 1, move other   35.9  25.8 -> 48.3  0.400 -> 0.218  -
1 finger 300 px up          20.8  25.8 -> 5.0   0.400           -
same, no pitch limit        67.5  25.8 -> -41.7 0.400           -
```

The script in which the UI holds the pointer is left out, since the crate asks egui
itself (below). Row by row, against the built-in camera's trace:

- **No slop, and no taps.** The crate compares each frame's touches with the last
  frame's, so the delta trap above does not affect it, and moves by the difference from
  a touch's second frame on. The wiggle turned the camera by 5 pixels' worth and back.
  Nothing is a tap, so nothing is selected.
- **The orbit scales with the window.** A drag across the window's width turns the
  camera once around, and one down its height by 180 degrees: 120 of 1280 pixels are
  33.8 degrees. The built-in camera turns by 0.005 radians a pixel in any window, 30.9
  degrees for the 108 pixels after the slop.
- **Always the focus.** On the table or on the bearing, a finger turns the camera
  around the focus, and the bearing stays where it was on the screen.
- **The pan slips.** The crate converts pixels into meters with the field of view in
  radians, $\text{fov}/h$ per pixel at the focus distance $d$, where a pixel covers
  $2d\tan(\text{fov}/2)/h$. At 45 degrees that is 95 percent: fingers that move by 100
  pixels move the bearing by 95.
- **The pinch counts pixels.** It feeds the change of the fingers' distance, in pixels,
  as scrolling, and each pixel shrinks the radius by 0.3 percent. From 200 to 400
  pixels apart the camera ends at 0.218 m, where the ratio of the fingers asks for
  0.200; from 400 to 600 pixels it ends at 0.218 m too, where the ratio asks for 0.267
  (a test checks both). What was between the fingers does not stay between them.
- **The limits hold exactly.** They are clamps on the numbers: the fast pinch stops at
  0.120 m and the drag upward at 5.0 degrees. The built-in camera ended one step past
  its zoom limit.
- **The finger left after a pinch orbits.** In the frame in which the number of fingers
  changes, the crate sees no gesture; then the remaining finger orbits, here by 35.9
  degrees and up to a pitch of 48.3.

Some of these are choices: a swipe across the screen turns the object once around on a
phone and on a monitor alike. The slipping pan and the pinch that counts pixels are
what this chapter's formulas avoid.

### The crate and egui

The crate's `bevy_egui` feature asks every egui context whether egui wants the pointer
or the keyboard, keeps the answers of this frame and the last (the resource
`EguiWantsFocus`), and lets an input start only when both are no. It asks when an input
starts, not while it runs: once the camera has a gesture, it keeps it. The second answer
is the crate's response to the timing problem of the egui section, which its source
documents: in the frame of a click, egui does not want the pointer yet. For a mouse,
that works. A mouse hovers before it presses, and egui wants a pointer that hovers over
one of its windows, so last frame's answer keeps the camera still.

A finger does not hover. In the demo of `ch04_turntable`, a finger lands on the title of
the Views window and drags over the view. In its first frame both answers were no; egui
wanted the pointer in the second, when the camera already had the gesture, and the
camera turned. Three runs gave the same frames:

![Under the turntable crate, a finger that landed on the title of the Views window, and has moved just below it, turns the camera: in the finger's first frame, egui did not want the pointer yet. The panel shows the camera's numbers and where they are going, and egui's answers for this frame and the last.](../images/screens/ch04_turntable.png)

This chapter's rule, to judge a press from its second frame and by the view's response,
is what the check lacks. The crate leaves a way to add it: an application can choose
the active camera itself, in the resource `ActiveCameraData` with `manual` set, and the
view's verdict could decide there (not tried here).

The 3D view of `ch04_turntable` claims its area without sensing the pointer:

```rust
impl SceneView {
    /// Claims the rest of `ui` for the 3D view without sensing the pointer,
    /// for a camera that asks egui whether egui wants it: a press on the view
    /// is no press on a widget, and egui leaves it to the camera.
    pub fn show_passive(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, egui::Sense::hover());
        self.rect = Some(rect);
        self.pixels_per_point = ui.ctx().pixels_per_point();
    }
}
```

A view that senses drags, as the touch orbit's does, works under the crate too, but only
because of the same delay: egui then wants the pointer from the second frame of every
press on the view, through the whole gesture, and the camera moves because the crate
decided in the first. The passive view leaves egui's answer to egui's own widgets.

## Choosing, and moving between them

**A scene to explore** (the twin, a hall, a point cloud, a large world with floating
origins): the built-in camera. Orbiting what you touch is what makes a scene of many
objects navigable, and pixel-perfect panning matters when the content spans meters and
millimeters.

**One object to turn** (a part, a sample, a device on a web page): a turntable.
`bevy_panorbit_camera` has the numbers, exact limits, yaw limits and focus bounds, and
touch input of its own; check its pinch and its egui gate with real fingers if the tool
has egui windows over the view. The built-in camera with this chapter's pivot, distance
limits and pitch limit comes close, as the screenshot with the pivot shows; what it lacks
is yaw limits and focus bounds, each another clamp in the style of `clamp_pitch`. It is
the way out whenever the crate falls behind a Bevy release, as it did by twelve days for
0.20.

Moving a turntable viewer to the built-in camera, for example because the crate falls
behind a Bevy release, takes five steps, and this chapter supplies each:

1. **An input plugin with touch**, the largest part: `CameraInputPlugin`.
2. **A fixed pivot**, or the camera orbits the surface under the finger: `OrbitPivot`.
3. **Zoom limits as pixel sizes**, which depend on the window's logical height:
   `DistanceLimits`.
4. **No pitch limits** in the controller: `PitchLimits`.
5. **Views from code** by yaw, pitch and radius: `set_view`, with `last_anchor_depth`
   set to the radius.

## The twin, version 2

Volume 2's twin keeps the mouse-only mapping it inherited from Volume 1. Volume 3's
twin replaces it with this chapter's input, in `twin2-viz-extras`, the crate of
additions to the 3D view: the twin is a scene, not one object, so it keeps the built-in
camera, orbiting what the operator touches, and gains touch, so that it runs on a tablet
beside the line. The gesture recognizer is this chapter's, unchanged, and the camera's
system is `drive_cameras` for the twin's one camera, which Volume 2's views of the
physical mode still find and move.

The camera listens only when the workbench's scene tab lets the pointer through, which
the tab's response decides, as for this chapter's 3D view. In the twin, the gate decides
picking too: a picking backend of the crate's own reports a hit on an invisible blocker,
in front of every other backend's hits, wherever the gate is closed.

```rust
/// What the pointer hits where the user interface keeps it: nothing that
/// reacts, in front of everything.
#[derive(Component, Debug)]
pub struct InterfaceBlocker;

pub struct GatePickingPlugin;

impl Plugin for GatePickingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_blocker)
            .add_systems(PreUpdate, block_where_gated.in_set(PickingSystems::Backend));
    }
}

fn spawn_blocker(mut commands: Commands) {
    commands.spawn((Name::new("interface blocker"), InterfaceBlocker));
}

/// A picking backend of its own: while the gate is closed, every pointer
/// hits the blocker, in front of every other backend's hits.
fn block_where_gated(
    gate: Res<PointerGate>,
    pointers: Query<(&PointerId, &PointerLocation)>,
    blocker: Single<Entity, With<InterfaceBlocker>>,
    camera: Single<Entity, With<TwinSceneCamera>>,
    mut hits: MessageWriter<PointerHits>,
) {
    if gate.open {
        return;
    }
    for (pointer, location) in &pointers {
        if location.location.is_some() {
            hits.write(PointerHits::new(
                *pointer,
                vec![(*blocker, HitData::new(*camera, 0.0, None, None))],
                f32::MAX,
            ));
        }
    }
}
```

The Views buttons became `SetView` messages (the whole line, the top and the side view,
the selection), which Chapter 5's actions and the workbench's View menu send.

## When not to use a pan-orbit camera

**Walking through a plant hall.** `FreeCamera` (Volume 1, Chapter 20) moves like a
person; orbiting a hall from the outside shows the roof.

**2D schematics.** `PanCamera` (Volume 1, Chapter 20) pans and zooms a plane; the
schematics of Chapters 8 and 9 need nothing else.

**An operator screen with three fixed viewpoints.** No controller: switch between three
transforms, with `set_view` or by hand. A camera that operators can move is a camera
that operators can lose.

**A desktop-only tool.** Volume 1's mouse plugin is enough, and this chapter's adds
nothing a mouse needs.

## Common pitfalls

- **The camera does not move.** The built-in controller has no input mapping; add one,
  and check its order: after `InputSystems`, before `update_camera_positions`.
- **Two inputs of one kind in a frame.** The controller moves by the latest smoothed
  value, so the second call replaces the first. Add up everything and call once.
- **A resting finger keeps turning the camera.** `Touch::delta()` repeats the last
  movement in frames without touch messages. Remember positions yourself.
- **Every pinch ends with a small turn.** The finger left on the screen became an
  orbit. End the gesture when a finger lifts, and wait until all are up.
- **A tap on a button also orbits the camera.** The camera decided before egui did.
  Judge a press from its second frame on, and ask the view's response, not
  `EguiWantsInput`.
- **An orbit selects the part it ends on.** Picking clicks after drags. Select on taps,
  presses that never moved beyond the slop.
- **Zoom limits that differ between screens.** The controller's limits are pixel sizes
  in logical pixels; convert from distances whenever the view's height changes.
- **A clamp that fights the controller.** Rotate the camera about its anchor, which
  leaves the anchor where it is in view space.
- **A set view that drifts.** Momentum carried on from the old view. Set the motion to
  `Stationary`, and `last_anchor_depth` to the new distance.
- **A finger on an egui window turns the turntable.** `bevy_panorbit_camera` asks egui
  in a touch's first frame, before egui wants the pointer. A mouse is covered by its
  hover; a finger is not.
- **A front view that spins the turntable around.** The crate never wraps its yaw. Set
  `target_yaw` the shorter way around.

## Summary

- Bevy's `PanOrbitCamera` is a CAD camera: each motion starts at an anchor under the
  pointer, and its only state is the `Transform`. `bevy_panorbit_camera` is a turntable
  with focus, yaw, pitch and radius, limits and input of its own.
- The controller's protocol is start, send, end. Pan and orbit both combine with zoom,
  which is what a pinch needs. Inputs are smoothed over wall-clock time, and only the
  latest call of each kind in a frame counts.
- A recognizer turns contacts into gestures: a slop separates taps from drags, a press
  is judged from its second frame, a second finger turns an orbit into a pinch, and a
  lifted finger ends it.
- A pinch's spread ratio becomes a zoom input through the size of a pixel at the anchor,
  $2d\tan(\text{fov}/2)/h$, in which the distance cancels.
- Inside egui, the 3D view's response decides who gets the pointer: `hovered` is false
  under windows and popups and true during the view's own press.
- A fixed pivot is an anchor that never changes. Zoom limits are pixel sizes in logical
  pixels, convertible from distances; a pitch limit is a rotation about the anchor after
  the controller.
- Views from code set the transform, stop the motion and set the fallback depth;
  `LookToTrigger` animates toward a direction.
- Scripted `TouchInput` messages in a headless app with Bevy's default plugins test the
  whole path, deterministically once smoothing and momentum are off.
- Under the same scripts, `bevy_panorbit_camera` 0.36 needs no code for a pivot, limits
  in meters or views by numbers, and its limits hold exactly; it has no slop, turns by
  the window's size, pans at 95 percent of the fingers, zooms by pixels rather than by
  their ratio, and asks egui a frame too early for a finger.

## Exercises

1. **Twist to turn.** Let two fingers that rotate around each other turn the camera
   about the vertical axis through the anchor, while they pan and pinch.
   *Hint:* the recognizer can report the change of the angle of the line between the
   fingers; the controller has no motion that pans and orbits at once, so apply the
   turn after it, about the anchor, as `clamp_pitch` does.

2. **Double tap to frame.** A double tap on a part makes it the pivot and moves the
   camera so that the part fills half the view.
   *Hint:* two `CameraTap`s within 0.3 s and 20 pixels; the part's `Aabb` gives its
   center and size, and `distance_for_size` the distance at which it fits.

3. **Fly to a view.** Make Home animate over half a second instead of jumping.
   *Hint:* interpolate `ViewAngles` from `angles_around` to `HOME` (take the shorter way
   around for the yaw, as `animate_to` does) and call `set_view` each frame until the
   time is up.

4. **Two views.** Show a top view and a perspective view of the bearing side by side,
   each with its own camera and gestures.
   *Hint:* make `PointerGate` a component on each camera, written by its own
   `SceneView`; `camera_at` already picks the camera by viewport.

5. **On the phone.** Build the example for the web (Volume 1, Chapter 28) and try it on
   a phone and a tablet.
   *Hint:* the workspace's Bevy features include `dev`, whose file watcher does not
   build for wasm, so a web build needs a feature set of its own. Check that the browser
   does not scroll or zoom the page instead (the canvas's `touch-action` style).
