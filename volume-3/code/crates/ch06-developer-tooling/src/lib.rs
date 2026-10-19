//! Developer tooling (Chapter 6).
//!
//! A small production cell (`cell`) with Chapter 5's command layer
//! (`command`), three operator keys (`shortcuts`) and a 3D view (`view`);
//! its outfeed runs on Avian (`physics`), the example schedule for the
//! schedule graphs. With the `dev-tools` feature (on by default) come the
//! developer tools: a console (`console`), the cell over the Bevy Remote
//! Protocol with `bevy_brp_extras` (`remote`), and `DevToolsPlugin`, which
//! adds both.

pub mod cell;
pub mod command;
pub mod physics;
pub mod shortcuts;
pub mod view;

#[cfg(feature = "dev-tools")]
pub mod console;
#[cfg(feature = "dev-tools")]
pub mod remote;

use bevy::log::LogPlugin;
use bevy::prelude::*;

// ANCHOR: cell_app
/// The windowed cell, as the chapter's programs run it: the model, its
/// commands and keys, the 3D view and, in a build with the `dev-tools`
/// feature, the developer tools.
pub fn cell_app(read_only: bool) -> App {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(log_plugin()).set(WindowPlugin {
        primary_window: Some(Window {
            title: "Production cell".into(),
            resolution: (1280, 720).into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins((CellCorePlugin, view::CellViewPlugin));

    #[cfg(feature = "dev-tools")]
    app.add_plugins(DevToolsPlugin { read_only });
    #[cfg(not(feature = "dev-tools"))]
    if read_only {
        warn!("without the dev-tools feature there is no BRP server");
    }
    app
}

/// With the developer tools, the console gets a copy of the log.
fn log_plugin() -> LogPlugin {
    LogPlugin {
        #[cfg(feature = "dev-tools")]
        custom_layer: console::console_log_layer,
        ..default()
    }
}
// ANCHOR_END: cell_app

/// The cell, its commands and its keys, without a window: what every
/// program of the chapter shares.
pub struct CellCorePlugin;

impl Plugin for CellCorePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            cell::CellPlugin,
            command::CommandPlugin,
            shortcuts::ShortcutPlugin,
        ));
    }
}

// ANCHOR: dev_tools
/// The developer tools of this chapter, in one plugin that exists only in
/// builds with the `dev-tools` feature.
#[cfg(feature = "dev-tools")]
pub struct DevToolsPlugin {
    /// Serve BRP read-only: for a twin that watches real equipment.
    pub read_only: bool,
}

#[cfg(feature = "dev-tools")]
impl Plugin for DevToolsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            console::CellConsolePlugin,
            remote::RemoteCellPlugin {
                read_only: self.read_only,
            },
        ));
    }
}
// ANCHOR_END: dev_tools
