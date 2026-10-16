//! Who has the keyboard, and therefore which contexts are active.
//!
//! The user interface writes `KeyFocus` (the focused tab, an open modal
//! dialog) and egui reports whether a text field or a menu takes the keys.
//! The input crates only read the result, so a test can set `KeyFocus`
//! directly and needs no egui at all.

use bevy::prelude::*;
use bevy_egui::input::EguiWantsInput;
use ch02_workbench::view::View;

use crate::shortcuts::Context;

// ANCHOR: key_focus
/// Who has the keyboard, decided once per frame before any action is read.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyFocus {
    /// The workbench tab the user last clicked into.
    pub tab: Option<View>,
    /// egui wants the keyboard: a widget has its keyboard focus (a text field,
    /// or a button reached with Tab), or a menu is open.
    pub typing: bool,
    /// A modal dialog is open.
    pub modal: bool,
}

impl KeyFocus {
    pub fn is_active(&self, context: Context) -> bool {
        if self.modal {
            return context == Context::Dialog;
        }
        match context {
            Context::Dialog => false,
            Context::Workbench => true,
            Context::Operator => !self.typing,
            Context::Scene => !self.typing && self.tab == Some(View::Scene),
            Context::Table => !self.typing && self.tab == Some(View::Stations),
        }
    }
}
// ANCHOR_END: key_focus

/// The systems that decide `KeyFocus`, in `PreUpdate`. Each input crate's
/// adapter runs after them and before the crate reads its input.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct FocusSystems;

// ANCHOR: follow_egui
/// egui decided in the last frame's pass whether it wants the keyboard;
/// bevy_egui stores the answer in `EguiWantsInput` at the end of the frame,
/// so it is ready before this frame's input is read.
pub fn follow_egui(wants: Res<EguiWantsInput>, mut focus: ResMut<KeyFocus>) {
    let typing = wants.wants_any_keyboard_input();
    if focus.typing != typing {
        focus.typing = typing;
    }
}
// ANCHOR_END: follow_egui
