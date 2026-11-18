//! # twin2-control: who decides on the line
//!
//! Refactoring 8 of the twin's version 2 (Volume 2, Chapter 4) separates the
//! plant from its control. `twin2-core` keeps the plant and asks questions at
//! its decision points (`twin2_core::decisions`); this crate answers them.
//!
//! - [`TwinControlPlugin`] registers two controllers in the core's
//!   `Controllers`: one for `Dispatch`, one for `Service`. Each reads the
//!   asking station's `StationRules` (from the line configuration) and asks
//!   that rule: a built-in rule ([`builtin`]), a rule file in Rune or Lua
//!   ([`host`]), or an external controller ([`ExternalControllers`], filled
//!   in by the signal layer of Volume 2, Chapter 6).
//! - With every station on `fifo` and `run_to_failure`, the line behaves
//!   exactly as without this crate, which is Volume 1's twin.
//! - A rule file that fails is answered by the built-in rule (`fifo`,
//!   `run_to_failure`), counted in the [`RuleLog`], and raises one alarm per
//!   version of the file. The line's `RuleVersions` records which version of
//!   each file was active when; saved scenarios keep it.
//!
//! Requires `TwinCorePlugin` (added before this plugin) and an `AssetPlugin`;
//! with `twin2-scenarios`, add it after `TwinScenariosPlugin`, so that the
//! loading state waits for the rule files. Do not add `BMSPlugin` to the
//! same app: this plugin adds the scripting plugins, configured for rules.

pub mod builtin;
pub mod host;
mod router;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_mod_scripting::core::BMSScriptingInfrastructurePlugin;
use bevy_mod_scripting::core::pipeline::PipelineSet;
use iyes_progress::prelude::*;
use twin2_core::prelude::*;

pub use host::{RuleFile, RuleLanguage, RuleLog, rules_settled};
pub use router::ExternalControllers;

/// Everything a consumer of this crate usually needs.
pub mod prelude {
    pub use crate::host::{RuleFile, RuleLog};
    pub use crate::{ExternalControllers, TwinControlPlugin, settle_rules};
}

// ANCHOR: plugin
/// The controllers of the twin's decisions, and the host of its rule files.
pub struct TwinControlPlugin;

impl Plugin for TwinControlPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            BMSScriptingInfrastructurePlugin::default(),
            host::lua_for_rules(),
            host::rune_for_rules(),
        ))
        .init_resource::<RuleLog>()
        .init_resource::<ExternalControllers>()
        .init_resource::<router::ParsedRules>()
        .init_resource::<router::Alarmed>()
        // Before the scripting pipeline reloads a changed file, so that a
        // refusal is noted against the version that was refused.
        .add_systems(
            PreUpdate,
            host::track_rule_versions.before(PipelineSet::ListeningPhase),
        )
        .add_observer(host::note_refusal)
        .add_systems(
            Update,
            (
                router::load_configured_rules
                    .run_if(resource_exists_and_changed::<LineConfig>),
                router::record_rule_versions.run_if(in_state(AppState::Ready)),
            )
                .chain(),
        );

        // The plant asks these two controllers; they ask the stations' rules.
        let world = app.world_mut();
        let dispatch = world.register_system(router::route_dispatch);
        let service = world.register_system(router::route_service);
        let mut controllers = world.get_resource_or_init::<Controllers>();
        controllers.dispatch = Some(dispatch);
        controllers.service = Some(service);
        // `external` stations decide over their signals (Volume 2, Chapter
        // 6): from the commands that reached their `load` and `service`
        // actuators, whoever wrote them.
        if let Some(signals) = world.get_resource::<SignalControllers>().copied() {
            let mut external = world.resource_mut::<ExternalControllers>();
            external.dispatch = Some(signals.dispatch);
            external.service = Some(signals.service);
        }
    }

    fn finish(&self, app: &mut App) {
        // With `twin2-scenarios`' loading state: `Ready` only once every rule
        // file is loaded or refused, so that no decision of a run is taken
        // by a fallback while a rule is still on its way from the disk.
        if app.is_plugin_added::<ProgressPlugin<AppState>>() {
            app.add_systems(
                Update,
                router::rules_ready
                    .track_progress::<AppState>()
                    .after(router::load_configured_rules)
                    .run_if(in_state(AppState::Loading)),
            );
        }
    }
}
// ANCHOR_END: plugin

/// For apps that drive `app.update()` themselves and build the line in code
/// (tests, tools): updates the app, with the fixed clock held still, until
/// every rule file the configuration names is loaded or refused.
pub fn settle_rules(app: &mut App) {
    if !app.world().contains_resource::<RuleLog>() {
        return;
    }
    let world = app.world_mut();
    let strategy = world.remove_resource::<TimeUpdateStrategy>();
    world.insert_resource(TimeUpdateStrategy::FixedTimesteps(0));
    for _ in 0..10_000 {
        app.update();
        let world = app.world();
        let named = world
            .get_resource::<LineConfig>()
            .map(router::rule_files)
            .unwrap_or_default();
        let log = world.resource::<RuleLog>();
        if named.iter().all(|path| log.get(path).is_some()) && rules_settled(world) {
            break;
        }
    }
    if let Some(strategy) = strategy {
        app.world_mut().insert_resource(strategy);
    }
}
