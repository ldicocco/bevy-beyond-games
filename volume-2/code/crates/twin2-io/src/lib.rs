//! # twin2-io: the I/O layer of the twin, version 2
//!
//! Every connection between the application and the outside world (a device
//! on TCP, an MQTT broker, an OPC UA server, a Modbus slave, a serial port)
//! has the same shape, fixed in Chapter 5:
//!
//! - a **driver task** on the tokio runtime owns the connection and nothing
//!   else, and reconnects with a backoff when the link drops ([`Driver`]);
//! - an **inbound channel**, bounded, carries values from the driver to the
//!   ECS, with a policy for a full channel ([`WhenFull`]); a system in
//!   [`IoSystems::Receive`] drains it ([`Inbox`]);
//! - an **outbound channel**, bounded, carries commands from a system in
//!   [`IoSystems::Send`] to the driver ([`Outbox`]);
//! - a **link state** (connecting, connected, reconnecting, lost) reaches the
//!   world as a rare event ([`LinkStatus`], [`LinkStateChanged`]).
//!
//! The crate is generic: it knows nothing about signals, tags or protocols.
//! Chapter 6 builds sources on it, and Chapters 13, 14 and 16 add drivers.
//!
//! ```ignore
//! app.add_plugins((MinimalPlugins, TwinIoPlugin::default()));
//! // in a system:
//! commands.spawn_link("oven-probe", MyDriver::new(addr), LinkConfig::default());
//! ```

use std::time::Duration;

use bevy::ecs::intern::Interned;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use bevy_tokio_tasks::{TokioTasksPlugin, TokioTasksRuntime};

pub mod driver;
pub mod link;

pub use driver::{Driver, DriverError, LinkClosed, Session, WhenFull};
pub use link::{
    Backoff, DriverTask, Inbox, IoRuntime, LinkConfig, LinkState, LinkStateChanged,
    LinkStatus, Outbox, SpawnLinkExt,
};

/// The tokio integration this crate builds on, re-exported so that users
/// of `twin2-io` reach the same runtime without a dependency of their own.
pub use bevy_tokio_tasks;
/// The error of [`Outbox::try_send`]: `Full` (try again next frame) or
/// `Closed` (the driver has stopped).
pub use tokio::sync::mpsc::error::TrySendError;

/// Everything a user of the I/O layer usually needs.
pub mod prelude {
    pub use crate::driver::{Driver, DriverError, LinkClosed, Session, WhenFull};
    pub use crate::link::{
        Backoff, Inbox, IoRuntime, LinkConfig, LinkState, LinkStateChanged, LinkStatus,
        Outbox, SpawnLinkExt,
    };
    pub use crate::{IoSystems, TwinIoPlugin};
}

// ANCHOR: io_systems
/// Where the I/O boundary sits in the schedule.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IoSystems {
    /// Your systems that drain [`Inbox`]es. Runs in the receive schedule
    /// (`PreUpdate` by default), before the simulation.
    Receive,
    /// The plugin applies link-state changes, after `Receive`: values that
    /// arrived before a link dropped are written first, and the newest fact
    /// about the link wins.
    LinkState,
    /// Your systems that send commands through [`Outbox`]es. Runs in the send
    /// schedule (`PostUpdate` by default), after the simulation.
    Send,
    /// The plugin stops every driver when the app exits (in `Last`).
    Shutdown,
}
// ANCHOR_END: io_systems

// ANCHOR: plugin
/// The I/O layer: a tokio runtime, link bookkeeping and an orderly shutdown.
pub struct TwinIoPlugin {
    /// The schedule of [`IoSystems::Receive`] and [`IoSystems::LinkState`].
    pub receive_schedule: Interned<dyn ScheduleLabel>,
    /// The schedule of [`IoSystems::Send`].
    pub send_schedule: Interned<dyn ScheduleLabel>,
    /// How long the app waits at exit for its drivers to stop.
    pub shutdown_timeout: Duration,
}

impl Default for TwinIoPlugin {
    fn default() -> Self {
        Self {
            receive_schedule: PreUpdate.intern(),
            send_schedule: PostUpdate.intern(),
            shutdown_timeout: Duration::from_secs(2),
        }
    }
}

impl Plugin for TwinIoPlugin {
    fn build(&self, app: &mut App) {
        // One runtime per app. An app that needs a custom runtime adds
        // `TokioTasksPlugin` itself, before this plugin.
        if !app.is_plugin_added::<TokioTasksPlugin>() {
            app.add_plugins(TokioTasksPlugin::default());
        }
        let runtime = app.world().resource::<TokioTasksRuntime>().runtime();
        let handle = runtime.handle().clone();
        app.insert_resource(IoRuntime(handle))
            .register_type::<LinkStatus>()
            .insert_resource(ShutdownTimeout(self.shutdown_timeout))
            .configure_sets(
                self.receive_schedule,
                (IoSystems::Receive, IoSystems::LinkState).chain(),
            )
            .configure_sets(self.send_schedule, IoSystems::Send)
            .add_systems(
                self.receive_schedule,
                update_links.in_set(IoSystems::LinkState),
            )
            .add_systems(
                Last,
                stop_drivers
                    .in_set(IoSystems::Shutdown)
                    .run_if(on_message::<AppExit>),
            );
        if self.receive_schedule == self.send_schedule {
            app.configure_sets(
                self.send_schedule,
                IoSystems::Send.after(IoSystems::LinkState),
            );
        }
    }
}
// ANCHOR_END: plugin

#[derive(Resource)]
struct ShutdownTimeout(Duration);

// ANCHOR: update_links
/// Applies the state changes the drivers reported, triggers
/// [`LinkStateChanged`] for each, and copies the drivers' counters.
fn update_links(
    mut commands: Commands,
    mut links: Query<(Entity, &mut DriverTask, &mut LinkStatus)>,
) {
    for (entity, mut task, mut status) in &mut links {
        while let Ok(event) = task.events.try_recv() {
            let from = status.state;
            status.state = event.state;
            status.attempt = event.attempt;
            status.reason = event.reason.clone();
            commands.trigger(LinkStateChanged {
                entity,
                from,
                to: event.state,
                attempt: event.attempt,
                reason: event.reason,
                at: event.at,
            });
        }
        copy_counters(&task, &mut status);
        // A driver task never ends by itself unless it panicked. Do not
        // leave such a link looking healthy.
        let finished = task.handle.as_ref().is_some_and(|h| h.is_finished());
        if finished && let Some(handle) = task.handle.take() {
            let reason = match bevy::tasks::block_on(handle) {
                Err(error) if error.is_panic() => "driver panicked",
                _ => "driver stopped",
            };
            let from = status.state;
            status.state = LinkState::Lost;
            status.reason = Some(reason.to_string());
            status.running = false;
            commands.trigger(LinkStateChanged {
                entity,
                from,
                to: LinkState::Lost,
                attempt: status.attempt,
                reason: Some(reason.to_string()),
                at: std::time::SystemTime::now(),
            });
        }
    }
}
// ANCHOR_END: update_links

fn copy_counters(task: &DriverTask, status: &mut Mut<LinkStatus>) {
    let (sessions, received, dropped) = task.counters.snapshot();
    if (status.sessions, status.received, status.dropped)
        != (sessions, received, dropped)
    {
        status.sessions = sessions;
        status.received = received;
        status.dropped = dropped;
    }
}

// ANCHOR: stop_drivers
/// Runs in `Last` in the frame the app exits: asks every driver to stop, then
/// waits for them, up to the shutdown timeout in total.
fn stop_drivers(
    mut links: Query<(&mut DriverTask, &mut LinkStatus)>,
    runtime: Res<IoRuntime>,
    timeout: Res<ShutdownTimeout>,
) {
    for (task, _) in &links {
        task.stop.cancel();
    }
    let deadline = tokio::time::Instant::now() + timeout.0;
    for (mut task, mut status) in &mut links {
        let Some(handle) = task.handle.take() else {
            continue;
        };
        let stopped = runtime.0.block_on(async move {
            tokio::time::timeout_at(deadline, handle).await.is_ok()
        });
        copy_counters(&task, &mut status);
        status.running = !stopped;
    }
}
// ANCHOR_END: stop_drivers
