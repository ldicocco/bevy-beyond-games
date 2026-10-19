//! # twin2-signals: sensors and actuators in the ECS
//!
//! The signal layer of the twin, version 2 (Volume 2, Chapter 6). Every
//! sensor and actuator is an entity with a [`Signal`] (what the tag map says
//! about it) and a [`Reading`] (the latest value, the time it was true, its
//! quality); an actuator also has an [`ActuatorCommand`]. Where values come from is a
//! *source*, an entity the signal is [`FedBy`]:
//!
//! - the simulation ([`sim`]): the application's model writes true values,
//!   and the source adds a real sensor's imperfections;
//! - a recording ([`replay`]): samples played back at their original pace;
//! - a device ([`device`]): a `twin2-io` link to real hardware.
//!
//! The layer runs as five system sets in one schedule ([`SignalSystems`]):
//! sources deliver samples (`Acquire`), the layer applies and judges them
//! (`Evaluate`), control logic reads sensors and writes commands
//! (`Control`), sources send the commands (`Dispatch`), and a consistent
//! picture of the step is available to recorders and servers (`Publish`).
//!
//! The crate is generic: it knows nothing about stations or lines, and does
//! not depend on `twin2-core`, `twin2-viz` or `twin2-app`.
//!
//! ```ignore
//! app.add_plugins((SignalsPlugin::default(), SimulationSourcePlugin));
//! // in a startup system:
//! let source = commands.spawn((Name::new("simulation"), SimulationSource)).id();
//! spawn_signals(&mut commands, &tag_map, |name| equipment.get(name), source)?;
//! ```

use bevy::ecs::intern::Interned;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;

pub mod device;
pub mod layer;
pub mod model;
pub mod replay;
pub mod seeds;
pub mod sim;
pub mod tags;

pub use layer::{
    CommandStateChanged, Edge, Limit, LimitCrossed, QualityChanged, Sample,
    SignalClock, SignalSettings,
};
pub use model::*;

/// Everything a user of the signal layer usually needs.
pub mod prelude {
    pub use crate::device::{
        DeviceClock, DeviceCommand, DeviceSource, DeviceSourcePlugin, DeviceUpdate,
    };
    pub use crate::layer::{
        CommandStateChanged, Edge, Limit, LimitCrossed, QualityChanged, Sample,
        SignalClock, SignalSettings,
    };
    pub use crate::model::*;
    pub use crate::replay::{
        RecordedSample, Recorder, RecorderPlugin, Recording, ReplayReader,
        ReplaySource, ReplaySourcePlugin,
    };
    pub use crate::sim::{
        Actuation, Imperfections, NoiseRng, SimulatedSignal, SimulationSource,
        SimulationSourcePlugin, StuckAt, TrueValue, simulated,
    };
    pub use crate::tags::{TagMap, TagMapPlugin, TagRow, spawn_signal, spawn_signals};
    pub use crate::{SignalSystems, SignalsPlugin};
}

// ANCHOR: signal_systems
/// The I/O boundary, as five system sets that run in this order in the
/// signal schedule (`FixedUpdate` by default), once per step.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SignalSystems {
    /// Sources deliver samples: the simulation measures its model, a replay
    /// reads its recording, a device link hands over what it received.
    Acquire,
    /// The layer applies the samples and judges them: quality, staleness,
    /// edges, limits, command feedback and timeouts.
    Evaluate,
    /// Control logic reads readings and writes commands.
    Control,
    /// Sources take the new commands: to the model, a log, or a driver.
    Dispatch,
    /// The step is complete: readings and commands are consistent. Recorders
    /// and servers (process images) read them here.
    Publish,
}
// ANCHOR_END: signal_systems

/// The schedule the signal sets run in, for the source plugins.
#[derive(Resource, Clone, Copy)]
pub struct SignalSchedule(pub Interned<dyn ScheduleLabel>);

// ANCHOR: plugin
/// The signal layer: the model's types, the index, the system sets, and the
/// layer's own systems. Add source plugins after it.
pub struct SignalsPlugin {
    /// Where the signal sets run: `FixedUpdate` (the default) for a
    /// simulation that steps in fixed time, `PreUpdate` or `Update` for an
    /// application that only displays devices.
    pub schedule: Interned<dyn ScheduleLabel>,
    pub settings: SignalSettings,
}

impl Default for SignalsPlugin {
    fn default() -> Self {
        Self::in_schedule(FixedUpdate)
    }
}

impl SignalsPlugin {
    /// The layer with its sets in `schedule`, and default settings.
    pub fn in_schedule(schedule: impl ScheduleLabel) -> Self {
        Self {
            schedule: schedule.intern(),
            settings: SignalSettings::default(),
        }
    }
}

impl Plugin for SignalsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SignalIndex>()
            .init_resource::<SignalClock>()
            .insert_resource(self.settings)
            .insert_resource(SignalSchedule(self.schedule))
            .add_message::<Sample>()
            .register_type::<(Signal, Reading, History, ActuatorCommand, LimitState)>()
            .register_type::<(MountedOn, MountedSignals, FedBy, Feeds)>()
            .register_type::<(SignalSettings, SignalClock)>()
            .configure_sets(
                self.schedule,
                (
                    SignalSystems::Acquire,
                    SignalSystems::Evaluate,
                    SignalSystems::Control,
                    SignalSystems::Dispatch,
                    SignalSystems::Publish,
                )
                    .chain(),
            )
            .add_systems(
                self.schedule,
                layer::follow_time.before(SignalSystems::Acquire),
            )
            .add_systems(
                self.schedule,
                (
                    layer::apply_samples,
                    layer::judge_quality,
                    layer::check_commands,
                )
                    .chain()
                    .in_set(SignalSystems::Evaluate),
            );
    }
}
// ANCHOR_END: plugin

/// The signal schedule, for plugins that add systems to it.
pub(crate) fn signal_schedule(app: &App, plugin: &str) -> Interned<dyn ScheduleLabel> {
    app.world()
        .get_resource::<SignalSchedule>()
        .unwrap_or_else(|| panic!("add SignalsPlugin before {plugin}"))
        .0
}
