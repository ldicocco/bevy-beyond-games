//! Signals fed from a robot over Zenoh: a `twin2-io` driver for Chapter 6's
//! device source.
//!
//! A signal's address in the tag map is a key expression and a field of the
//! message published there, separated by `#` (a character key expressions
//! may not contain): `lab/arm1/state#shoulder`. One message carries every
//! joint at one instant, and the source turns it into one sample per
//! signal, all with the robot's own timestamp.

use std::time::Duration;

use tokio::sync::mpsc;
use twin2_io::{Driver, DriverError, Session};
use twin2_signals::prelude::*;
use zenoh::sample::SampleKind;

use crate::arm::{ArmCommand, ArmState, CommandReply, JOINTS};
use crate::robot::RobotKeys;

// ANCHOR: fields
/// The values of one state message, by field name: the names after `#` in
/// the tag map's addresses.
pub fn fields(state: &ArmState) -> [(&'static str, Value); 6] {
    let joint = |i: usize| (JOINTS[i], Value::Number(f64::from(state.positions[i])));
    [
        joint(0),
        joint(1),
        joint(2),
        (
            "speed_percent",
            Value::Number(f64::from(state.speed_percent)),
        ),
        ("running", Value::Bool(state.running)),
        ("gripping", Value::Bool(state.gripping)),
    ]
}

/// The command that writes a field, for the actuators: `None` if the field
/// cannot be written.
pub fn command_for(field: &str, raw: Value) -> Option<ArmCommand> {
    match (field, raw) {
        ("speed_percent", Value::Number(x)) => {
            Some(ArmCommand::SetSpeed(x.round() as u8))
        }
        ("running", Value::Bool(run)) => Some(ArmCommand::Run(run)),
        _ => None,
    }
}
// ANCHOR_END: fields

// ANCHOR: zenoh_source
/// Feeds signals from one robot's state messages, and sends their
/// commands as queries the robot answers.
///
/// The link is up while the robot's liveliness token exists: when the
/// robot leaves the network, Zenoh withdraws the token, the session ends,
/// and the device source marks the signals uncertain, then bad.
pub struct ZenohSource {
    config: zenoh::Config,
    keys: RobotKeys,
    /// How long the robot may take to answer a command.
    pub reply_timeout: Duration,
}

impl ZenohSource {
    /// A source for the robot under `keys`, reached with `config`.
    pub fn new(config: zenoh::Config, keys: RobotKeys) -> Self {
        Self {
            config,
            keys,
            reply_timeout: Duration::from_millis(500),
        }
    }

    /// The address of a field of the robot's state: `lab/arm1/state#elbow`.
    pub fn address(&self, field: &str) -> String {
        format!("{}#{field}", self.keys.state())
    }
}
// ANCHOR_END: zenoh_source

/// What one session holds: the session itself and its two subscribers.
pub struct Connection {
    session: zenoh::Session,
    states: zenoh::pubsub::Subscriber<
        zenoh::handlers::FifoChannelHandler<zenoh::sample::Sample>,
    >,
    alive: zenoh::pubsub::Subscriber<
        zenoh::handlers::FifoChannelHandler<zenoh::sample::Sample>,
    >,
}

// ANCHOR: source_driver
impl Driver for ZenohSource {
    type In = DeviceUpdate;
    type Out = DeviceCommand;
    type Connection = Connection;

    /// Opens a session and asks whether the robot is alive: a robot that
    /// is not is a failed attempt, as an unreachable one is.
    async fn connect(&mut self) -> Result<Connection, DriverError> {
        let session = zenoh::open(self.config.clone()).await?;
        // Subscribe first, so that a robot that leaves between the question
        // and the subscription is still noticed.
        let alive = session
            .liveliness()
            .declare_subscriber(self.keys.alive())
            .await?;
        let tokens = session.liveliness().get(self.keys.alive()).await?;
        if tokens.recv_async().await.is_err() {
            let _ = session.close().await;
            return Err(format!("no robot alive at `{}`", self.keys.alive()).into());
        }
        let states = session.declare_subscriber(self.keys.state()).await?;
        Ok(Connection {
            session,
            states,
            alive,
        })
    }

    async fn run(
        &mut self,
        connection: Connection,
        session: &mut Session<DeviceUpdate, DeviceCommand>,
    ) -> Result<(), DriverError> {
        let Connection {
            session: zenoh,
            states,
            alive,
        } = connection;
        // Replies arrive on tasks of their own, so that a slow answer never
        // holds up the state messages; they come back through this channel.
        let (acks, mut acked) = mpsc::channel::<(u64, bool)>(16);
        let stopping = session.stopping();
        tokio::pin!(stopping);
        let ended = loop {
            tokio::select! {
                sample = states.recv_async() => {
                    let sample = sample?;
                    let state: ArmState = postcard::from_bytes(&sample.payload().to_bytes())?;
                    for (field, raw) in fields(&state) {
                        let update = DeviceUpdate::Value {
                            address: self.address(field),
                            raw,
                            device_time_s: Some(state.time_s),
                            quality: Quality::Good,
                        };
                        session.send(update).await?;
                    }
                }
                token = alive.recv_async() => {
                    if token?.kind() == SampleKind::Delete {
                        break Err("the robot left the network".into());
                    }
                }
                command = session.next_command() => match command {
                    Some(DeviceCommand::Write { seq, address, raw }) => {
                        self.send_command(&zenoh, seq, &address, raw, acks.clone()).await?;
                    }
                    // The robot does not watch the application's heartbeat.
                    Some(DeviceCommand::Heartbeat { .. }) => {}
                    None => break Ok(()),
                },
                Some((seq, ok)) = acked.recv() => {
                    session.send(DeviceUpdate::Ack { seq, ok }).await?;
                }
                _ = &mut stopping => break Ok(()),
            }
        };
        let _ = zenoh.close().await;
        ended
    }
}
// ANCHOR_END: source_driver

impl ZenohSource {
    // ANCHOR: send_command
    /// Sends a write as a query to the robot's command key. The robot's
    /// reply, or its absence, becomes the write's acknowledgment.
    async fn send_command(
        &self,
        zenoh: &zenoh::Session,
        seq: u64,
        address: &str,
        raw: Value,
        acks: mpsc::Sender<(u64, bool)>,
    ) -> Result<(), DriverError> {
        let field = address.rsplit_once('#').map_or("", |(_, field)| field);
        let Some(command) = command_for(field, raw) else {
            let _ = acks.send((seq, false)).await;
            return Ok(());
        };
        let replies = zenoh
            .get(self.keys.command())
            .payload(postcard::to_allocvec(&command)?)
            .timeout(self.reply_timeout)
            .await?;
        tokio::spawn(async move {
            let accepted = match replies.recv_async().await {
                Ok(reply) => match reply.result() {
                    Ok(sample) => matches!(
                        postcard::from_bytes(&sample.payload().to_bytes()),
                        Ok(CommandReply::Accepted)
                    ),
                    Err(_) => false,
                },
                // No reply before the timeout.
                Err(_) => false,
            };
            let _ = acks.send((seq, accepted)).await;
        });
        Ok(())
    }
    // ANCHOR_END: send_command
}
