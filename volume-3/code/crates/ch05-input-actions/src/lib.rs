//! Operator shortcuts as input actions (Chapter 5).
//!
//! The tool's commands (`command`) know nothing about keys. Its shortcuts
//! are data (`shortcuts`): which chords run which command in which context,
//! with the user's changes saved in the settings. Who has the keyboard
//! decides which contexts are active (`focus`). Two adapters turn keys into
//! command requests, one with bevy_enhanced_input (`enhanced`), one with
//! leafwing-input-manager (`leafwing`); `trial` runs the same key presses
//! through both, and `ui` is the window around Chapter 2's workbench.

use bevy::input::InputSystems;
use bevy::prelude::*;
use ch02_workbench::scene::Orbit;

pub mod command;
pub mod enhanced;
pub mod focus;
pub mod leafwing;
pub mod rebind;
pub mod shortcuts;
pub mod trial;
pub mod ui;

use command::CommandPlugin;
use focus::{FocusSystems, KeyFocus};
use shortcuts::{KeyLabels, RequireKeyPress, Shortcuts, learn_key_labels};

/// What both adapters need: the commands, the shortcuts and the focus.
pub struct ShortcutCorePlugin;

impl Plugin for ShortcutCorePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(CommandPlugin)
            .init_resource::<Shortcuts>()
            .init_resource::<KeyFocus>()
            .init_resource::<KeyLabels>()
            .init_resource::<RequireKeyPress>()
            // The scene's camera, if no window added the scene.
            .init_resource::<Orbit>()
            .configure_sets(PreUpdate, FocusSystems.after(InputSystems))
            .add_systems(PreUpdate, learn_key_labels.after(InputSystems));
    }
}
