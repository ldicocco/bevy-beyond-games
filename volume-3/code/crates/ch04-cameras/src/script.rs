//! Scripted touches for the demo, the trace and the tests: the messages a
//! touch screen would produce, written one frame at a time.

use bevy::input::touch::{TouchInput, TouchPhase};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowEvent};

/// One touch message, due at a frame of the script.
#[derive(Clone, Copy, Debug)]
struct ScriptedTouch {
    frame: u32,
    phase: TouchPhase,
    id: u64,
    position: Vec2,
}

// ANCHOR: script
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
// ANCHOR_END: script

// ANCHOR: play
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
// ANCHOR_END: play

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_goes_down_slides_in_equal_steps_and_lifts_the_frame_after() {
        let (from, to) = (Vec2::new(0.0, 0.0), Vec2::new(40.0, 20.0));
        let script = TouchScript::default().drag(2, 4, 7, from, to);
        let messages: Vec<(u32, TouchPhase, Vec2)> = script
            .touches
            .iter()
            .map(|t| (t.frame, t.phase, t.position))
            .collect();
        assert_eq!(
            messages,
            [
                (2, TouchPhase::Started, from),
                (3, TouchPhase::Moved, Vec2::new(10.0, 5.0)),
                (4, TouchPhase::Moved, Vec2::new(20.0, 10.0)),
                (5, TouchPhase::Moved, Vec2::new(30.0, 15.0)),
                (6, TouchPhase::Moved, to),
                (7, TouchPhase::Ended, to),
            ]
        );
        assert!(script.touches.iter().all(|t| t.id == 7));
        assert_eq!(script.len(), 8);
        assert!(!script.is_empty() && !script.is_finished());
    }

    #[test]
    fn an_empty_script_is_finished_from_the_start() {
        let script = TouchScript::default();
        assert_eq!(script.len(), 0);
        assert!(script.is_empty() && script.is_finished());
    }
}
