//! The ECS side of a link: its configuration, its state, the components on
//! the link entity, and the command that spawns a link with its driver.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bevy::prelude::*;
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TrySendError;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::driver::{Counters, Driver, LinkEvent, Session, WhenFull, run_link};

// ANCHOR: link_state
/// The state of a link, as the application sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Reflect)]
pub enum LinkState {
    /// The driver is trying to open its first connection.
    #[default]
    Connecting,
    /// A session is running: values flow in both directions.
    Connected,
    /// The connection dropped; the driver is trying again, with a backoff.
    Reconnecting,
    /// The link has been down for longer than [`LinkConfig::lost_after`].
    /// The driver keeps trying, but values from this link can no longer be
    /// trusted to be current.
    Lost,
}
// ANCHOR_END: link_state

impl std::fmt::Display for LinkState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self, f)
    }
}

// ANCHOR: backoff
/// How long the driver waits between failed connection attempts: `initial`
/// after the first failure, multiplied by `factor` after each further one,
/// and never more than `max`.
#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
pub struct Backoff {
    pub initial: Duration,
    pub max: Duration,
    pub factor: f32,
}

impl Backoff {
    /// The wait after `failures` consecutive failed attempts (1, 2, ...).
    pub fn delay(&self, failures: u32) -> Duration {
        let exponent = failures.saturating_sub(1).min(32) as i32;
        let delay = self.initial.as_secs_f64() * f64::from(self.factor).powi(exponent);
        Duration::from_secs_f64(delay.min(self.max.as_secs_f64()))
    }
}

impl Default for Backoff {
    fn default() -> Self {
        Self {
            initial: Duration::from_millis(100),
            max: Duration::from_secs(5),
            factor: 2.0,
        }
    }
}
// ANCHOR_END: backoff

// ANCHOR: link_config
/// The configuration of one link.
#[derive(Debug, Clone, PartialEq, Reflect)]
pub struct LinkConfig {
    /// Capacity of the channel from the driver to the ECS.
    pub inbound_capacity: usize,
    /// Capacity of the channel from the ECS to the driver.
    pub outbound_capacity: usize,
    /// What the driver does when the inbound channel is full.
    pub when_full: WhenFull,
    /// How long one connection attempt may take.
    pub connect_timeout: Duration,
    /// The wait between failed attempts.
    pub backoff: Backoff,
    /// How long the link may be down before it counts as lost.
    pub lost_after: Duration,
    /// How long a stopping driver may take to close its session.
    pub shutdown_grace: Duration,
}

impl Default for LinkConfig {
    fn default() -> Self {
        Self {
            inbound_capacity: 256,
            outbound_capacity: 32,
            when_full: WhenFull::Wait,
            connect_timeout: Duration::from_secs(3),
            backoff: Backoff::default(),
            lost_after: Duration::from_secs(2),
            shutdown_grace: Duration::from_millis(250),
        }
    }
}
// ANCHOR_END: link_config

// ANCHOR: link_components
/// What the application knows about a link. [`TwinIoPlugin`](crate::TwinIoPlugin)
/// keeps it up to date in [`IoSystems::LinkState`](crate::IoSystems).
#[derive(Component, Debug, Clone, PartialEq, Default, Reflect)]
#[reflect(Component, Default)]
pub struct LinkStatus {
    pub state: LinkState,
    /// The connection attempt (1, 2, ...) that led to `state`.
    pub attempt: u32,
    /// While `Reconnecting` or `Lost`: how the last session ended or the
    /// last attempt failed. `None` in the other states.
    pub reason: Option<String>,
    /// Sessions opened so far.
    pub sessions: u64,
    /// Values the driver handed to the inbound channel.
    pub received: u64,
    /// Values the driver dropped because the inbound channel was full.
    pub dropped: u64,
    /// Whether the driver task is still running.
    pub running: bool,
}

/// Values from the driver, waiting for a system in
/// [`IoSystems::Receive`](crate::IoSystems) to take them.
#[derive(Component)]
pub struct Inbox<T: Send + 'static>(mpsc::Receiver<T>);

impl<T: Send + 'static> Inbox<T> {
    /// Takes up to `max` values without waiting: the per-frame budget.
    pub fn drain(&mut self, max: usize) -> impl Iterator<Item = T> + '_ {
        (0..max).map_while(|_| self.0.try_recv().ok())
    }

    /// The number of values waiting.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether no values are waiting.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Commands for the driver, sent by a system in
/// [`IoSystems::Send`](crate::IoSystems).
#[derive(Component)]
pub struct Outbox<T: Send + 'static>(mpsc::Sender<T>);

impl<T: Send + 'static> Outbox<T> {
    /// Hands a command to the driver without waiting. Fails with `Full` when
    /// the driver is behind (keep the command and try again next frame) and
    /// with `Closed` when the driver has stopped.
    pub fn try_send(&self, command: T) -> Result<(), TrySendError<T>> {
        self.0.try_send(command)
    }
}

/// The driver task behind a link. Despawning the link drops this component,
/// which stops the driver.
#[derive(Component)]
pub struct DriverTask {
    pub(crate) stop: CancellationToken,
    pub(crate) handle: Option<JoinHandle<()>>,
    pub(crate) events: mpsc::Receiver<LinkEvent>,
    pub(crate) counters: Arc<Counters>,
}

impl Drop for DriverTask {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}
// ANCHOR_END: link_components

// ANCHOR: link_state_changed
/// Triggered on the link entity whenever its state changes.
#[derive(EntityEvent, Debug, Clone)]
pub struct LinkStateChanged {
    pub entity: Entity,
    pub from: LinkState,
    pub to: LinkState,
    /// The connection attempt that led to the change.
    pub attempt: u32,
    /// Why the link went down, for `Reconnecting` and `Lost`.
    pub reason: Option<String>,
    /// When the driver saw the change (host clock).
    pub at: SystemTime,
}
// ANCHOR_END: link_state_changed

// ANCHOR: io_runtime
/// A handle to the tokio runtime of `bevy_tokio_tasks`, inserted by
/// [`TwinIoPlugin`](crate::TwinIoPlugin). Unlike `TokioTasksRuntime`, it is
/// also in the world while `run_on_main_thread` closures run (the crate
/// takes its own resource out of the world for that time).
#[derive(Resource, Clone)]
pub struct IoRuntime(pub Handle);
// ANCHOR_END: io_runtime

/// Capacity of the channel that carries state changes. They are rare, and the
/// driver waits rather than drop one.
const EVENT_CAPACITY: usize = 16;

// ANCHOR: spawn_link
/// Spawns links from `Commands`.
pub trait SpawnLinkExt {
    /// Spawns a link entity with `Name`, [`LinkStatus`], [`Inbox`] and
    /// [`Outbox`], and starts `driver` on the tokio runtime. Returns the
    /// entity's commands, so you can insert your own components.
    fn spawn_link<D: Driver>(
        &mut self,
        name: impl Into<String>,
        driver: D,
        config: LinkConfig,
    ) -> EntityCommands<'_>;
}

impl SpawnLinkExt for Commands<'_, '_> {
    fn spawn_link<D: Driver>(
        &mut self,
        name: impl Into<String>,
        driver: D,
        config: LinkConfig,
    ) -> EntityCommands<'_> {
        let (inbound_tx, inbound_rx) = mpsc::channel(config.inbound_capacity);
        let (outbound_tx, outbound_rx) = mpsc::channel(config.outbound_capacity);
        let (events_tx, events_rx) = mpsc::channel(EVENT_CAPACITY);
        let stop = CancellationToken::new();
        let counters = Arc::new(Counters::default());
        let session = Session {
            inbound: inbound_tx,
            outbound: outbound_rx,
            when_full: config.when_full,
            counters: counters.clone(),
            stop: stop.clone(),
        };
        let status = LinkStatus {
            running: true,
            ..default()
        };
        let mut link = self.spawn((
            Name::new(name.into()),
            status,
            Inbox(inbound_rx),
            Outbox(outbound_tx),
        ));
        // The runtime's handle lives in the World, so the task starts when
        // the commands are applied.
        link.queue(move |mut entity: EntityWorldMut| {
            let runtime = entity
                .world()
                .get_resource::<IoRuntime>()
                .expect("add TwinIoPlugin before spawning links");
            let future = run_link(driver, config, session, events_tx);
            let handle = runtime.0.spawn(future);
            entity.insert(DriverTask {
                stop,
                handle: Some(handle),
                events: events_rx,
                counters,
            });
        });
        link
    }
}
// ANCHOR_END: spawn_link
