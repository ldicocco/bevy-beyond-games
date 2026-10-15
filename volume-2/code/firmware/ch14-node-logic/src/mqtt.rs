//! The node's MQTT session (`minimq`, MQTT 5), independent of the network
//! stack: the firmware runs it on an `embassy-net` socket, the host
//! simulation on a tokio socket. Topics follow `twin2_messages::topics`.

use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::raw::RawMutex;
use embassy_sync::channel::Channel;
use minimq::{Buffers, ConfigBuilder, Io, Publication, Session, TopicFilter, Will};
use twin2_messages::topics::{self, Kind};
use twin2_messages::{HostMessage, NodeMessage};

use crate::POINTS;

/// The broker drops a silent client after 1.5 keepalives and publishes its
/// last will: 7.5 s after the node vanishes.
pub const KEEPALIVE_S: u16 = 5;

// ANCHOR: session
/// The node's MQTT session: its client id is its name, and its last will,
/// which the broker publishes when the node vanishes, is `offline` on its
/// status topic, retained so that later subscribers see it too. The session
/// lives across connections, in the two buffers it is given.
pub fn session<'a>(node: &str, rx: &'a mut [u8], tx: &'a mut [u8]) -> Session<'a> {
    let will = Will::new(&topics::status(node), topics::OFFLINE.as_bytes(), &[])
        .expect("the status topic is short")
        .retained();
    let config = ConfigBuilder::new(Buffers::new(rx, tx))
        .client_id(node)
        .and_then(|config| config.will(will))
        .expect("the node's name is short")
        .keepalive_interval(KEEPALIVE_S);
    Session::new(config)
}
// ANCHOR_END: session

/// Why a connection ended.
#[derive(Debug)]
pub enum Ended {
    /// The broker refused the session, or the connection failed.
    Connection,
}

// ANCHOR: serve
/// Runs one connection to the broker: subscribes to the node's commands and
/// its application's heartbeat, announces the node, and then moves messages
/// between the broker and the node's two channels until the connection
/// fails. Call it again with a new connection.
pub async fn serve<IO: Io, M: RawMutex, const I: usize, const O: usize>(
    session: &mut Session<'_>,
    io: IO,
    node: &str,
    app: &str,
    inbox: &Channel<M, HostMessage, I>,
    outbox: &Channel<M, NodeMessage, O>,
) -> Result<(), Ended> {
    let mut connection = session.connect(io).await.map_err(|_| Ended::Connection)?;
    let (sets, beat, describe) = (
        topics::all_sets(node),
        topics::heartbeat(app),
        topics::describe(node),
    );
    let filters = [
        TopicFilter::new(&sets),
        TopicFilter::new(&beat),
        TopicFilter::new(&describe),
    ];
    let status = topics::status(node);
    let online = Publication::text(&status, topics::ONLINE).retain();
    connection
        .subscribe(&filters, &[])
        .await
        .map_err(|_| Ended::Connection)?;
    connection
        .publish(online)
        .await
        .map_err(|_| Ended::Connection)?;
    // The Hello and every value, as after a Describe on the serial link.
    let _ = inbox.try_send(HostMessage::Describe);
    loop {
        // Whichever comes first: a message from the broker, or one to send.
        let event = match select(connection.recv(), outbox.receive()).await {
            Either::First(Ok(publish)) => {
                Event::Received(command(node, app, publish.topic(), publish.payload()))
            }
            Either::First(Err(_)) => return Err(Ended::Connection),
            Either::Second(message) => Event::Send(message),
        };
        match event {
            Event::Received(Some(message)) => {
                let _ = inbox.try_send(message);
            }
            Event::Received(None) => {} // not for this node, or malformed
            Event::Send(message) => {
                let (topic, retain) = topic_of(node, &message);
                let mut payload = [0u8; 192];
                let Ok(bytes) = postcard::to_slice(&message, &mut payload) else {
                    continue;
                };
                let mut publication = Publication::bytes(&topic, bytes);
                if retain {
                    publication = publication.retain();
                }
                connection
                    .publish(publication)
                    .await
                    .map_err(|_| Ended::Connection)?;
            }
        }
    }
}
// ANCHOR_END: serve

#[allow(clippy::large_enum_variant)] // short-lived, on the stack
enum Event {
    Received(Option<HostMessage>),
    Send(NodeMessage),
}

// ANCHOR: topics
/// Where a message from the node goes, and whether the broker keeps it for
/// subscribers that arrive later.
pub fn topic_of(node: &str, message: &NodeMessage) -> (topics::Topic, bool) {
    match message {
        NodeMessage::Hello(_) => (topics::hello(node), true),
        NodeMessage::Ack { .. } => (topics::ack(node), false),
        NodeMessage::Reading(reading) => {
            let (name, _) = POINTS[usize::from(reading.point.0)];
            (topics::point(node, name), false)
        }
    }
}

/// A message for this node, if the topic and the payload agree. The
/// heartbeat is the application's counter, as text: any payload will do.
pub fn command(
    node: &str,
    app: &str,
    topic: &str,
    payload: &[u8],
) -> Option<HostMessage> {
    let (name, kind) = topics::parse(topic)?;
    if kind == Kind::Heartbeat {
        let seq = core::str::from_utf8(payload)
            .ok()
            .and_then(|s| s.parse().ok());
        return (name == app).then_some(HostMessage::Heartbeat {
            seq: seq.unwrap_or(0),
        });
    }
    let message: HostMessage = postcard::from_bytes(payload).ok()?;
    let fits = match (kind, &message) {
        (Kind::Set(point_name), HostMessage::Write { point, .. }) => POINTS
            .get(usize::from(point.0))
            .is_some_and(|(n, _)| *n == point_name),
        (Kind::Describe, HostMessage::Describe) => true,
        _ => false,
    };
    (name == node && fits).then_some(message)
}
// ANCHOR_END: topics
