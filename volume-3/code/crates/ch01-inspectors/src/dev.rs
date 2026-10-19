//! The development inspector: the crate's `quick` plugins, behind a key.

use bevy::prelude::*;
use bevy_egui::EguiPlugin;
use bevy_inspector_egui::quick::{
    ResourceInspectorPlugin, StateInspectorPlugin, WorldInspectorPlugin,
};

use crate::cell::{CellSpeed, RunState};
use crate::registration::CellInspectorPlugin;

// ANCHOR: dev_plugin
/// Windows for the whole world, the cell's speed and its run state, shown
/// while `ShowInspector` is true. F12 toggles it.
pub struct DevInspectorPlugin;

/// Whether the inspector windows are shown: a resource, so that a key, a
/// menu or a console command (Chapters 5 and 6) can switch it.
#[derive(Resource)]
pub struct ShowInspector(pub bool);

impl Plugin for DevInspectorPlugin {
    fn build(&self, app: &mut App) {
        // The quick plugins need EguiPlugin, and panic without it.
        if !app.is_plugin_added::<EguiPlugin>() {
            app.add_plugins(EguiPlugin::default());
        }
        app.insert_resource(ShowInspector(true))
            .add_plugins((
                CellInspectorPlugin,
                WorldInspectorPlugin::new().run_if(inspector_shown),
                ResourceInspectorPlugin::<CellSpeed>::new().run_if(inspector_shown),
                StateInspectorPlugin::<RunState>::new().run_if(inspector_shown),
            ))
            .add_systems(Update, toggle_inspector);
    }
}

fn inspector_shown(show: Res<ShowInspector>) -> bool {
    show.0
}

fn toggle_inspector(keys: Res<ButtonInput<KeyCode>>, mut show: ResMut<ShowInspector>) {
    if keys.just_pressed(KeyCode::F12) {
        show.0 = !show.0;
    }
}
// ANCHOR_END: dev_plugin
