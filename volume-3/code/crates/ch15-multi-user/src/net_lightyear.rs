//! The same line over lightyear: UDP and netcode, with lightyear's links,
//! messages and replication targets on top of Replicon.
//!
//! In lightyear a server, a client and each connection are entities: the
//! server entity listens, and every client that connects gets an entity of
//! its own on the server (`LinkOf`, `ClientOf`), which carries its message
//! senders and receivers. Messages go through lightyear's own channels;
//! components replicate through Replicon underneath.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use bevy::prelude::*;
use lightyear::netcode::{ConnectToken, NetcodeClient, NetcodeServer, TokenUserData};
use lightyear::prelude::client::{ClientPlugins, NetcodeConfig as ClientNetcode};
use lightyear::prelude::server::{
    ClientOf, NetcodeConfig as ServerNetcode, ServerPlugins, ServerUdpIo, Start,
};
use lightyear::prelude::{
    AppChannelExt, AppMessageExt, Authentication, ChannelMode, ChannelSettings, Client,
    Connect, Connected, Link, LinkOf, LocalAddr, MessageReceiver, MessageSender,
    MessageSystems, NetworkDirection, NetworkTarget, PeerAddr, ReliableSettings,
    Replicate, ReplicationMetadata, ReplicationReceiver, ReplicationSender, UdpIo,
};

use crate::commands::*;
use crate::identity::*;
use crate::model::*;

/// Lightyear's tick, which also becomes `Time<Fixed>`'s step: the line's
/// fixed step, 64 Hz as in Volume 2.
pub const TICK: Duration = Duration::from_micros(15_625);

/// The channel for operator commands and replies.
pub struct CommandChannel;

// ANCHOR: protocol
/// The shared protocol. It must be added after lightyear's client or
/// server plugins and before any client or server entity is spawned.
pub struct LightyearProtocolPlugin {
    pub rules: fn(&mut App),
}

impl Plugin for LightyearProtocolPlugin {
    fn build(&self, app: &mut App) {
        // The same replication rules as with Replicon alone: lightyear
        // replicates through Replicon, so its rules are Replicon's.
        (self.rules)(app);
        app.add_channel::<CommandChannel>(ChannelSettings {
            mode: ChannelMode::OrderedReliable(ReliableSettings::default()),
            ..default()
        })
        .add_direction(NetworkDirection::Bidirectional);
        app.register_message::<CommandRequest>()
            .add_map_entities()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<CommandReply>()
            .add_direction(NetworkDirection::ServerToClient);
        // The desk and the authority speak in Bevy messages; the systems
        // below move them in and out of lightyear's senders and receivers.
        app.add_message::<CommandRequest>()
            .add_message::<CommandReply>();
    }
}
// ANCHOR_END: protocol

// ANCHOR: server_plugin
pub struct LightyearServerPlugin {
    /// Replication updates per second.
    pub rate_hz: f64,
    pub rules: fn(&mut App),
}

impl Plugin for LightyearServerPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            ServerPlugins {
                tick_duration: TICK,
            },
            LightyearProtocolPlugin { rules: self.rules },
            AuthorityPlugin,
        ))
        // The send interval: lightyear replicates when this timer runs
        // out and a fixed tick ran in the frame.
        .insert_resource(ReplicationMetadata::new(Duration::from_secs_f64(
            1.0 / self.rate_hz,
        )))
        .add_observer(mark_replicated)
        .add_observer(accept_link)
        .add_observer(identify_client)
        // Read after lightyear has filled the receivers, and send before
        // it packs the senders: a receiver is cleared every frame.
        .add_systems(PreUpdate, receive_commands.after(MessageSystems::Receive))
        .add_systems(PostUpdate, send_replies.before(MessageSystems::Send));
    }
}

fn mark_replicated(add: On<Add<ModelEntity>>, mut commands: Commands) {
    commands
        .entity(add.entity)
        .insert(Replicate::to_clients(NetworkTarget::All));
}

/// Every new link may receive replication.
fn accept_link(add: On<Add<LinkOf>>, mut commands: Commands) {
    commands.entity(add.entity).insert(ReplicationSender);
}
// ANCHOR_END: server_plugin

// ANCHOR: identify
/// netcode puts the token's user data on the client's entity when it
/// connects.
fn identify_client(
    add: On<Add<Connected>>,
    mut commands: Commands,
    clients: Query<&TokenUserData, With<ClientOf>>,
) {
    let Ok(user_data) = clients.get(add.entity) else {
        return;
    };
    match decode_user_data(&user_data.0) {
        Some(operator) => {
            commands.entity(add.entity).insert(operator);
        }
        None => {
            commands.entity(add.entity).despawn();
        }
    }
}
// ANCHOR_END: identify

// ANCHOR: route
fn receive_commands(
    mut clients: Query<(Entity, &mut MessageReceiver<CommandRequest>), With<ClientOf>>,
    mut received: MessageWriter<ReceivedCommand>,
) {
    for (client, mut receiver) in &mut clients {
        for request in receiver.receive() {
            received.write(ReceivedCommand { client, request });
        }
    }
}

fn send_replies(
    mut replies: MessageReader<ReplyTo>,
    mut senders: Query<&mut MessageSender<CommandReply>, With<ClientOf>>,
) {
    for ReplyTo { client, reply } in replies.read() {
        if let Ok(mut sender) = senders.get_mut(*client) {
            sender.send::<CommandChannel>(reply.clone());
        }
    }
}
// ANCHOR_END: route

// ANCHOR: client_plugin
pub struct LightyearClientPlugin {
    pub rules: fn(&mut App),
}

impl Plugin for LightyearClientPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            ClientPlugins {
                tick_duration: TICK,
            },
            LightyearProtocolPlugin { rules: self.rules },
        ))
        .add_systems(PostUpdate, send_requests.before(MessageSystems::Send))
        .add_systems(PreUpdate, receive_replies.after(MessageSystems::Receive));
    }
}

fn send_requests(
    mut requests: MessageReader<CommandRequest>,
    mut sender: Single<&mut MessageSender<CommandRequest>, With<Client>>,
) {
    for request in requests.read() {
        sender.send::<CommandChannel>(*request);
    }
}

fn receive_replies(
    mut receiver: Single<&mut MessageReceiver<CommandReply>, With<Client>>,
    mut replies: MessageWriter<CommandReply>,
) {
    for reply in receiver.receive() {
        replies.write(reply);
    }
}
// ANCHOR_END: client_plugin

// ANCHOR: start
/// Spawns the server entity and starts listening on `port`.
pub fn start_server(world: &mut World, port: u16) -> Result<()> {
    let addr = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port);
    let server = world
        .spawn((
            NetcodeServer::new(ServerNetcode {
                protocol_id: PROTOCOL_ID,
                private_key: DEMO_KEY,
                ..default()
            }),
            LocalAddr(addr),
            ServerUdpIo,
        ))
        .id();
    world.trigger(Start { entity: server });
    world.flush();
    Ok(())
}

/// The token service, as lightyear builds tokens.
pub fn issue_token(
    servers: &[SocketAddr],
    client_id: u64,
    who: &Operator,
) -> ConnectToken {
    ConnectToken::build(servers, PROTOCOL_ID, client_id, DEMO_KEY)
        .user_data(encode_user_data(who))
        .expire_seconds(300)
        .timeout_seconds(15)
        .generate()
        .expect("a valid token")
}

/// Spawns the client entity and connects it to `server`.
pub fn connect(
    world: &mut World,
    server: SocketAddr,
    token: ConnectToken,
) -> Result<()> {
    let netcode =
        NetcodeClient::new(Authentication::Token(token), ClientNetcode::default())?;
    let client = world
        .spawn((
            Client,
            ReplicationReceiver,
            Link::default(),
            LocalAddr(SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 0)),
            PeerAddr(server),
            netcode,
            UdpIo::default(),
        ))
        .id();
    world.trigger(Connect { entity: client });
    world.flush();
    Ok(())
}
// ANCHOR_END: start
