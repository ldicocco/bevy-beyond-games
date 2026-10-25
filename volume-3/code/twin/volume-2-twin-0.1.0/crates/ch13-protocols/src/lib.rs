//! Chapter 13, Industrial Protocols: the pieces the chapter's programs
//! share.
//!
//! - [`machine`]: Chapter 6's cell as a machine on the network, serving its
//!   signals with `twin2-protocols`;
//! - [`monitor`]: a headless app that follows the machine through one
//!   protocol;
//! - [`broker`]: an MQTT broker in the program's own process;
//! - [`cable`]: a TCP proxy that can be cut and stalled, to show what
//!   failures look like.

pub mod broker;
pub mod cable;
pub mod machine;
pub mod monitor;

use std::time::Duration;

use bevy::app::{PluginGroup, PluginGroupBuilder, ScheduleRunnerPlugin};
use bevy::prelude::MinimalPlugins;

/// `MinimalPlugins`, updating every 5 ms. With the `screenshots` feature,
/// without the CI testing plugin: it would make a headless app in the same
/// process as a window follow the screenshot tool's script (its frame time,
/// its screenshot, its exit).
pub fn headless_plugins() -> PluginGroupBuilder {
    let plugins = MinimalPlugins
        .build()
        .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(5)));
    #[cfg(feature = "screenshots")]
    let plugins = plugins.disable::<bevy::dev_tools::ci_testing::CiTestingPlugin>();
    plugins
}
