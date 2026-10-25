//! The authority's side: the twin's simulation runs here, and only here.
//! The server marks the model for replication, learns who each client is,
//! hands their commands to the authority of `twin2-commands`, and answers
//! them.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::SystemTime;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use bevy_replicon::shared::backend::connected_client::NetworkId;
use bevy_replicon_renet2::RenetChannelsExt;
use bevy_replicon_renet2::netcode::{
    NativeSocket, NetcodeServerTransport, ServerAuthentication, ServerSetupConfig,
};
use bevy_replicon_renet2::renet2::{ConnectionConfig, RenetServer};
use twin2_commands::prelude::*;
use twin2_core::prelude::*;

use crate::identity::{DEMO_KEY, PROTOCOL_ID, decode_user_data};

// ANCHOR: plugin
/// The server's side. Needs `TwinProtocolPlugin`, the twin's core, and the
/// command layer with its authority (`LocalCommandsPlugin`, whose local
/// user serves the console and BRP).
pub struct TwinServerPlugin;

impl Plugin for TwinServerPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(mark::<ProductionLine>)
            .add_observer(mark::<Station>)
            .add_observer(mark::<Conveyor>)
            .add_observer(mark::<Part>)
            .add_observer(identify_client)
            .add_systems(
                PreUpdate,
                receive_commands
                    .after(ServerSystems::Receive)
                    .run_if(in_state(ServerState::Running)),
            )
            .add_systems(PostUpdate, send_replies.before(ServerSystems::Send));
    }
}

/// The model knows nothing of Replicon: the server marks its entities as
/// they appear, whatever spawned them (a new run, a loaded scenario).
fn mark<C: Component>(add: On<Add<C>>, mut commands: Commands) {
    commands.entity(add.entity).insert(Replicated);
}
// ANCHOR_END: plugin

// ANCHOR: identify
/// A client connected: its identity comes from the token's user data, and
/// only then does replication start. A client without one is dropped.
fn identify_client(
    add: On<Add<ConnectedClient>>,
    mut commands: Commands,
    ids: Query<&NetworkId>,
    netcode: Option<Res<NetcodeServerTransport>>,
) {
    let identity = match (netcode, ids.get(add.entity)) {
        (Some(netcode), Ok(id)) => netcode
            .user_data(id.get())
            .and_then(|data| decode_user_data(&data)),
        _ => None,
    };
    match identity {
        Some(who) => {
            info!("{} connected as {:?}", who.name, who.role);
            commands.entity(add.entity).insert((who, AuthorizedClient));
        }
        None => {
            commands.entity(add.entity).despawn();
        }
    }
}
// ANCHOR_END: identify

// ANCHOR: route
fn receive_commands(
    mut from_clients: MessageReader<FromClient<CommandRequest>>,
    mut received: MessageWriter<ReceivedCommand>,
) {
    for from in from_clients.read() {
        if let ClientId::Client(client) = from.client_id {
            received.write(ReceivedCommand {
                user: client,
                request: from.message.clone(),
            });
        }
    }
}

/// The authority's answers to clients; the local user's go to its desk.
fn send_replies(
    mut replies: MessageReader<ReplyTo>,
    clients: Query<(), With<ConnectedClient>>,
    mut to_clients: MessageWriter<ToClients<CommandReply>>,
) {
    for ReplyTo { user, reply } in replies.read() {
        if clients.contains(*user) {
            to_clients.write(ToClients {
                targets: SendTargets::Single(ClientId::Client(*user)),
                message: reply.clone(),
            });
        }
    }
}
// ANCHOR_END: route

// ANCHOR: start
/// Listens on `port` of every interface, for clients with tokens issued for
/// `public`, the address they connect to. Call it after the plugins are
/// built: the channels come from the protocol.
pub fn start_server(world: &mut World, port: u16, public: SocketAddr) -> Result<()> {
    let channels = world.resource::<RepliconChannels>();
    let server = RenetServer::new(ConnectionConfig::from_channels(
        RenetChannelsExt::server_configs(channels),
        RenetChannelsExt::client_configs(channels),
    ));
    let bind = SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), port);
    let socket = NativeSocket::new(UdpSocket::bind(bind)?)?;
    let transport = NetcodeServerTransport::new(
        ServerSetupConfig {
            current_time: SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?,
            max_clients: 32,
            protocol_id: PROTOCOL_ID,
            socket_addresses: vec![vec![public]],
            authentication: ServerAuthentication::Secure {
                private_key: DEMO_KEY,
            },
            max_token_lifetime: 3600,
        },
        socket,
    )?;
    world.insert_resource(server);
    world.insert_resource(transport);
    Ok(())
}
// ANCHOR_END: start
