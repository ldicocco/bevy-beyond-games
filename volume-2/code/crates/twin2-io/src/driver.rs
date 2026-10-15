//! The driver side of a link: what runs on the tokio runtime.
//!
//! A [`Driver`] knows one protocol or device. It opens a connection
//! ([`Driver::connect`]) and runs one session on it ([`Driver::run`]). The
//! supervisor in this module calls the two in a loop, reconnects with a
//! backoff when a session ends, and reports the link's state to the ECS. The
//! driver never sees the `World`: values cross into it through the
//! [`Session`], whose channels are bounded.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use bevy::reflect::Reflect;
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::{SendTimeoutError, TrySendError};
use tokio::time::{Instant, sleep_until, timeout};
use tokio_util::sync::{CancellationToken, WaitForCancellationFutureOwned};

use crate::link::{LinkConfig, LinkState};

/// Any error a driver can return. The `?` operator converts I/O errors, parse
/// errors and strings into it.
pub type DriverError = Box<dyn std::error::Error + Send + Sync + 'static>;

// ANCHOR: driver_trait
/// A connection to one device, endpoint or server, run on the tokio runtime.
///
/// The link's supervisor calls `connect` until it succeeds, then `run` until
/// the session ends, and starts over after a backoff. Neither method sees the
/// ECS: values cross into the world through the [`Session`].
pub trait Driver: Send + 'static {
    /// What the device sends to the application: readings, events, replies.
    type In: Send + 'static;
    /// What the application sends to the device: commands, setpoints.
    type Out: Send + 'static;
    /// One open connection: a socket, a protocol client, a serial port.
    type Connection: Send;

    /// Opens a connection. An error means "try again later".
    fn connect(
        &mut self,
    ) -> impl Future<Output = Result<Self::Connection, DriverError>> + Send;

    /// Runs one session until the connection fails or ends. Returning, with or
    /// without an error, means the link dropped, and the supervisor reconnects.
    fn run(
        &mut self,
        connection: Self::Connection,
        session: &mut Session<Self::In, Self::Out>,
    ) -> impl Future<Output = Result<(), DriverError>> + Send;
}
// ANCHOR_END: driver_trait

// ANCHOR: when_full
/// What [`Session::send`] does when the inbound channel is full, that is,
/// when the application drains it more slowly than the device produces.
/// These are the three choices of Volume 1, Chapter 13.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Reflect)]
pub enum WhenFull {
    /// Wait until there is room. Lossless: the driver stops reading, and the
    /// backpressure reaches the device.
    #[default]
    Wait,
    /// Drop the new value and count it. For samples where only the freshest
    /// value matters.
    DropNewest,
    /// Wait up to the given time, then drop the value and count it. Lossless
    /// while the application keeps up; bounded delay when it stalls.
    WaitFor(Duration),
}
// ANCHOR_END: when_full

/// The application side of the link is gone (its entity was despawned, or
/// the app is shutting down). A driver returns this from `run` with `?`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkClosed;

impl std::fmt::Display for LinkClosed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the application side of the link is closed")
    }
}

impl std::error::Error for LinkClosed {}

/// Counters shared by a driver task and the ECS.
#[derive(Debug, Default)]
pub(crate) struct Counters {
    pub(crate) sessions: AtomicU64,
    pub(crate) received: AtomicU64,
    pub(crate) dropped: AtomicU64,
}

impl Counters {
    /// `(sessions, received, dropped)`
    pub(crate) fn snapshot(&self) -> (u64, u64, u64) {
        (
            self.sessions.load(Ordering::Relaxed),
            self.received.load(Ordering::Relaxed),
            self.dropped.load(Ordering::Relaxed),
        )
    }
}

// ANCHOR: session
/// The driver's end of a link: the two bounded channels, the policy for a
/// full inbound channel, and the stop signal.
pub struct Session<In, Out> {
    pub(crate) inbound: mpsc::Sender<In>,
    pub(crate) outbound: mpsc::Receiver<Out>,
    pub(crate) when_full: WhenFull,
    pub(crate) counters: Arc<Counters>,
    pub(crate) stop: CancellationToken,
}

impl<In: Send, Out: Send> Session<In, Out> {
    /// Hands a value to the application, applying the link's [`WhenFull`]
    /// policy. Fails only when the application side is gone.
    pub async fn send(&self, value: In) -> Result<(), LinkClosed> {
        let delivery = match self.when_full {
            WhenFull::Wait => match self.inbound.send(value).await {
                Ok(()) => Delivery::Sent,
                Err(_) => Delivery::Closed,
            },
            WhenFull::DropNewest => match self.inbound.try_send(value) {
                Ok(()) => Delivery::Sent,
                Err(TrySendError::Full(_)) => Delivery::Dropped,
                Err(TrySendError::Closed(_)) => Delivery::Closed,
            },
            WhenFull::WaitFor(limit) => {
                match self.inbound.send_timeout(value, limit).await {
                    Ok(()) => Delivery::Sent,
                    Err(SendTimeoutError::Timeout(_)) => Delivery::Dropped,
                    Err(SendTimeoutError::Closed(_)) => Delivery::Closed,
                }
            }
        };
        let counter = match delivery {
            Delivery::Sent => &self.counters.received,
            Delivery::Dropped => &self.counters.dropped,
            Delivery::Closed => return Err(LinkClosed),
        };
        counter.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// Waits for the next command from the application. Cancel safe, so it
    /// can be a branch of `tokio::select!`. `None` means the application side
    /// is gone.
    pub async fn next_command(&mut self) -> Option<Out> {
        self.outbound.recv().await
    }

    /// Completes when the application asks the driver to stop. A driver that
    /// must say goodbye to its device (close a protocol session, send a
    /// disconnect) selects on this and returns; any other driver is dropped
    /// after the link's `shutdown_grace`. The future does not borrow the
    /// session, so it can share a `select!` with `next_command`.
    pub fn stopping(&self) -> WaitForCancellationFutureOwned {
        self.stop.clone().cancelled_owned()
    }
}
// ANCHOR_END: session

/// What happened to a value handed to [`Session::send`].
enum Delivery {
    Sent,
    Dropped,
    Closed,
}

/// A change of link state, sent from the supervisor to the ECS.
#[derive(Debug, Clone)]
pub(crate) struct LinkEvent {
    pub(crate) state: LinkState,
    pub(crate) attempt: u32,
    pub(crate) reason: Option<String>,
    pub(crate) at: SystemTime,
}

/// Sends state changes to the ECS. Rare and never dropped: the send waits
/// for room, unless the link is stopping.
struct Reporter {
    events: mpsc::Sender<LinkEvent>,
    stop: CancellationToken,
    state: LinkState,
}

impl Reporter {
    async fn report(&mut self, state: LinkState, attempt: u32, reason: Option<String>) {
        self.state = state;
        let event = LinkEvent {
            state,
            attempt,
            reason,
            at: SystemTime::now(),
        };
        tokio::select! {
            _ = self.stop.cancelled() => {}
            _ = self.events.send(event) => {}
        }
    }
}

// ANCHOR: supervise
/// Connects, runs sessions, and reconnects with a backoff, until stopped.
async fn supervise<D: Driver>(
    mut driver: D,
    config: LinkConfig,
    mut session: Session<D::In, D::Out>,
    events: mpsc::Sender<LinkEvent>,
) {
    let stop = session.stop.clone();
    let mut reporter = Reporter {
        events,
        stop: stop.clone(),
        state: LinkState::Connecting,
    };
    let mut attempt = 0;
    let mut failures = 0; // failed attempts since the link was last up
    let mut down_since = Instant::now();
    loop {
        attempt += 1;
        let connected = tokio::select! {
            _ = stop.cancelled() => return,
            result = timeout(config.connect_timeout, driver.connect()) => result,
        };
        let reason = match connected {
            Ok(Ok(connection)) => {
                failures = 0;
                session.counters.sessions.fetch_add(1, Ordering::Relaxed);
                reporter.report(LinkState::Connected, attempt, None).await;
                let ended = driver.run(connection, &mut session).await;
                if stop.is_cancelled() || session.inbound.is_closed() {
                    return;
                }
                down_since = Instant::now();
                match ended {
                    Ok(()) => "session ended".to_string(),
                    Err(error) => error.to_string(),
                }
            }
            Ok(Err(error)) => error.to_string(),
            Err(_) => "connect timed out".to_string(),
        };
        failures += 1;
        if reporter.state == LinkState::Connected {
            let reason = Some(reason.clone());
            reporter
                .report(LinkState::Reconnecting, attempt, reason)
                .await;
        }
        // Wait before the next attempt. If the link will have been down for
        // longer than `lost_after` by then, report it lost on time.
        let next_attempt = Instant::now() + config.backoff.delay(failures);
        let lost_at = down_since + config.lost_after;
        if reporter.state != LinkState::Lost && lost_at <= next_attempt {
            tokio::select! {
                _ = stop.cancelled() => return,
                _ = sleep_until(lost_at) => {}
            }
            reporter
                .report(LinkState::Lost, attempt, Some(reason))
                .await;
        }
        tokio::select! {
            _ = stop.cancelled() => return,
            _ = sleep_until(next_attempt) => {}
        }
    }
}
// ANCHOR_END: supervise

// ANCHOR: run_link
/// The future that `spawn_link` puts on the tokio runtime.
pub(crate) async fn run_link<D: Driver>(
    driver: D,
    config: LinkConfig,
    session: Session<D::In, D::Out>,
    events: mpsc::Sender<LinkEvent>,
) {
    let stop = session.stop.clone();
    let grace = config.shutdown_grace;
    let link = supervise(driver, config, session, events);
    tokio::pin!(link);
    tokio::select! {
        _ = &mut link => {}
        _ = stop.cancelled() => {
            // A driver that watches `Session::stopping` returns on its own;
            // any other is dropped (and its connection closed) after `grace`.
            let _ = timeout(grace, &mut link).await;
        }
    }
}
// ANCHOR_END: run_link
