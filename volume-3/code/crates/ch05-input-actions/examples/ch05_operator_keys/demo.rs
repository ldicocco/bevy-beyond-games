//! A short script of key presses, as a user would type them, so that a run
//! without a keyboard shows the shortcuts at work.

use bevy::input::ButtonState;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use ch05_input_actions::rebind::{Capture, Rebind};
use ch05_input_actions::shortcuts::SHORTCUTS;
use ch05_input_actions::trial::send_key_to;
use ch05_input_actions::ui::FILTER_ID;

pub struct DemoPlugin;

impl Plugin for DemoPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FilterFocus>()
            .add_systems(First, play)
            .add_systems(EguiPrimaryContextPass, focus_filter);
    }
}

enum Act {
    Press(KeyCode),
    Release(KeyCode),
    /// As if the user clicked into the alarm filter, or elsewhere.
    Filter(bool),
    /// As if the user clicked Change... next to a shortcut.
    Change(&'static str),
}

use Act::*;
use KeyCode as K;

/// Seconds of real time, and what happens then.
const SCRIPT: &[(f32, Act)] = &[
    (1.0, Press(K::KeyF)),
    (1.1, Release(K::KeyF)),
    // Typed into the filter: neither the T nor the Space reaches the cell.
    (2.3, Filter(true)),
    (2.4, Press(K::KeyV)),
    (2.45, Release(K::KeyV)),
    (2.5, Press(K::KeyT)),
    (2.55, Release(K::KeyT)),
    (2.7, Press(K::Space)),
    (2.75, Release(K::Space)),
    (2.85, Press(K::Backspace)),
    (2.9, Release(K::Backspace)),
    (3.1, Filter(false)),
    (3.4, Press(K::Space)),
    (3.5, Release(K::Space)),
    (3.8, Press(K::Period)),
    (4.45, Release(K::Period)),
    (4.7, Press(K::KeyA)),
    (4.8, Release(K::KeyA)),
    (5.0, Press(K::F1)),
    (5.1, Release(K::F1)),
    (5.5, Change("step")),
    (5.9, Press(K::KeyS)),
    (6.0, Release(K::KeyS)),
];

/// Whether the script wants the filter field focused; `None` once done.
#[derive(Resource, Default)]
struct FilterFocus(Option<bool>);

fn play(world: &mut World, mut next: Local<usize>) {
    let now = world.resource::<Time<Real>>().elapsed_secs();
    let Ok(window) = world
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(world)
    else {
        return;
    };
    while let Some((at, act)) = SCRIPT.get(*next) {
        if now < *at {
            break;
        }
        *next += 1;
        match act {
            Press(key) => send_key_to(world, window, *key, ButtonState::Pressed),
            Release(key) => send_key_to(world, window, *key, ButtonState::Released),
            Filter(focused) => world.resource_mut::<FilterFocus>().0 = Some(*focused),
            Change(id) => {
                let index = SHORTCUTS.iter().position(|s| s.id == *id).unwrap();
                world.resource_mut::<Rebind>().capture = Some(Capture {
                    index,
                    conflict: None,
                });
            }
        }
    }
}

fn focus_filter(mut contexts: EguiContexts, mut focus: ResMut<FilterFocus>) -> Result {
    if let Some(focused) = focus.0.take() {
        let id = egui::Id::new(FILTER_ID);
        contexts.ctx_mut()?.memory_mut(|memory| {
            if focused {
                memory.request_focus(id);
            } else {
                memory.surrender_focus(id);
            }
        });
    }
    Ok(())
}
