//! `--demo`: scripted touches, the gestures behind the chapter's
//! screenshots. A tap selects the housing; one finger on the shaft's end
//! orbits the point under it; two fingers pinch; then the demo presses Home
//! and switches to orbiting the bearing, and one finger on the table turns
//! the camera around the bearing.

use bevy::camera_controller::pan_orbit_camera::prelude::PanOrbitCamera;
use bevy::prelude::*;
use ch04_cameras::scene::{BenchCamera, HOME, PIVOT};
use ch04_cameras::scene_view::SceneView;
use ch04_cameras::script::{TouchScript, play_touch_script};
use ch04_cameras::views::set_view;

use crate::ui::CameraSettings;

pub struct DemoPlugin;

impl Plugin for DemoPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TouchScript>()
            .add_systems(First, play_touch_script)
            .add_systems(Update, direct);
    }
}

/// The frame at which the script starts; the egui pass has placed the view
/// by then.
const START: u32 = 10;
/// The frame at which the camera switches to orbiting the bearing.
const PIVOT_ON: u32 = 150;

fn direct(
    mut frame: Local<u32>,
    view: Res<SceneView>,
    mut camera: Single<
        (
            &Camera,
            &GlobalTransform,
            &mut Transform,
            &mut PanOrbitCamera,
        ),
        With<BenchCamera>,
    >,
    mut settings: ResMut<CameraSettings>,
    mut commands: Commands,
) {
    *frame += 1;
    if *frame == START
        && let Some(rect) = view.rect
    {
        let corner = Vec2::new(rect.min.x, rect.min.y);
        let center = Vec2::new(rect.center().x, rect.center().y);
        // Where the right end of the shaft is on the screen.
        let (camera, transform, ..) = &*camera;
        let shaft_end = Vec3::new(0.17, 0.09, 0.0);
        let on_screen =
            |point| corner + camera.world_to_viewport(transform, point).unwrap();
        let shaft = on_screen(shaft_end);
        let bearing = on_screen(PIVOT);
        let script = TouchScript::default()
            // A tap on the housing.
            .down(10, 1, bearing)
            .up(16, 1)
            // One finger on the shaft's end, dragged left and a little down.
            .drag(30, 90, 2, shaft, shaft + Vec2::new(-260.0, 30.0))
            // Two fingers spread apart around the bearing.
            .down(125, 3, center - Vec2::new(90.0, 0.0))
            .down(125, 4, center + Vec2::new(90.0, 0.0))
            .slide(125, 20, 3, center - Vec2::new(150.0, 0.0))
            .slide(125, 20, 4, center + Vec2::new(150.0, 0.0))
            .up(147, 3)
            .up(147, 4)
            // With the pivot on: one finger on the table, dragged right.
            .drag(
                160,
                100,
                5,
                center + Vec2::new(-380.0, 220.0),
                center + Vec2::new(-60.0, 250.0),
            );
        commands.insert_resource(script);
    }
    if *frame == START + PIVOT_ON {
        let (.., transform, controller) = &mut *camera;
        set_view(transform, controller, PIVOT, HOME);
        settings.pivot = true;
    }
}
