//! Cameras for inspection (Chapter 4): Bevy's built-in `PanOrbitCamera`,
//! which has no input mapping of its own, with mouse, touch and trackpad
//! input.
//!
//! `gesture` turns the contacts of each frame (fingers, or the mouse with a
//! button held) into taps, orbits and pinches; `input` drives the camera
//! with them; `limits` converts distances into the controller's pixel sizes
//! and adds a pitch limit; `views` places the camera by yaw, pitch and
//! distance. `scene` is the object on view and `scene_view` the egui area
//! it is shown in; `script` plays touches without a touch screen, and
//! `trace` runs scripted gestures in a headless app. `turntable` puts the
//! same bench under `bevy_panorbit_camera`, for the comparison.

pub mod gesture;
pub mod input;
pub mod limits;
pub mod scene;
pub mod scene_view;
pub mod script;
pub mod trace;
pub mod turntable;
pub mod views;
