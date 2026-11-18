//! The line over `bevy_replicon`, with renet2 or quinnet as the transport.
//!
//! Replicon replicates; a messaging backend moves its bytes. This module
//! registers the protocol, marks model entities for replication, attaches
//! identities, routes commands and replies, and starts servers and
//! clients on either backend.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, SystemTime};

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::common_conditions::on_real_timer;
use bevy_quinnet::client::certificate::CertificateVerificationMode;
use bevy_quinnet::client::connection::ClientAddrConfiguration;
use bevy_quinnet::client::{
    ClientConnectionConfiguration, ClientConnectionConfigurationDefaultables,
    QuinnetClient,
};
use bevy_quinnet::server::certificate::CertificateRetrievalMode;
use bevy_quinnet::server::{
    EndpointAddrConfiguration, QuinnetServer, ServerEndpointConfiguration,
    ServerEndpointConfigurationDefaultables,
};
use bevy_replicon::prelude::*;
use bevy_replicon::server::increment_tick;
use bevy_replicon::shared::backend::connected_client::NetworkId;
// quinnet's own types, through the backend's re-export.
use bevy_replicon_quinnet::bevy_quinnet;
use bevy_replicon_quinnet::{ChannelsConfigurationExt, RepliconQuinnetPlugins};
use bevy_replicon_renet2::netcode::{
    ClientAuthentication, ConnectToken, NativeSocket, NetcodeClientTransport,
    NetcodeServerTransport, ServerAuthentication, ServerSetupConfig,
};
use bevy_replicon_renet2::renet2::{ConnectionConfig, RenetClient, RenetServer};
use bevy_replicon_renet2::{RenetChannelsExt, RepliconRenetPlugins};

use crate::commands::*;
use crate::identity::*;
use crate::model::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Renet2,
    Quinnet,
}

// ANCHOR: rules
/// The replication rules: which components travel. Called identically on
/// the server and on every client, since both sides must register the same
/// rules in the same order.
pub fn replication_rules(app: &mut App) {
    app.replicate::<Line>()
        .replicate::<RunState>()
        .replicate::<SimSpeed>()
        .replicate::<SimClock>()
        .replicate::<LineKpis>()
        .replicate::<LineControl>()
        .replicate::<Station>()
        .replicate::<StationOf>()
        .replicate::<StationStatus>()
        .replicate::<WorkSlot>()
        .replicate::<StationStats>()
        .replicate::<Conveyor>()
        .replicate::<Load>()
        .replicate::<Part>()
        .replicate::<Alarm>()
        .replicate::<Acknowledged>();
}
// ANCHOR_END: rules

// ANCHOR: protocol
/// Everything both sides must agree on: Replicon itself, the rules, and the
/// two command messages, on the backend's plugins.
pub struct RepliconProtocolPlugin {
    pub backend: Backend,
    /// Replication updates per second of wall time.
    pub rate_hz: f64,
    /// The scene's replication rules: `replication_rules` for the line.
    pub rules: fn(&mut App),
}

impl Plugin for RepliconProtocolPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(
            RepliconPlugins
                .set(RepliconSharedPlugin {
                    // The server authorizes a client itself, once it knows
                    // who connected (below).
                    auth_method: AuthMethod::Custom,
                })
                .set(ServerPlugin {
                    // No tick schedule: the timer below ticks instead.
                    tick_schedule: None,
                    ..default()
                }),
        );
        match self.backend {
            Backend::Renet2 => app.add_plugins(RepliconRenetPlugins),
            Backend::Quinnet => app.add_plugins(RepliconQuinnetPlugins),
        };
        (self.rules)(app);
        app.add_mapped_client_message::<CommandRequest>(Channel::Ordered)
            .add_server_message::<CommandReply>(Channel::Ordered);
        // Replicate at a fixed rate of wall time, whatever the line's speed
        // and whatever the fixed step: the server's tick decides when
        // Replicon sends, and nothing else increments it.
        let period = Duration::from_secs_f64(1.0 / self.rate_hz);
        app.add_systems(
            PostUpdate,
            increment_tick
                .run_if(on_real_timer(period))
                .before(ServerSystems::Send),
        );
    }
}
// ANCHOR_END: protocol

// ANCHOR: server_plugin
/// The authority's side: mark the model for replication, attach identities,
/// route commands.
pub struct RepliconServerPlugin;

impl Plugin for RepliconServerPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(AuthorityPlugin)
            .add_observer(mark_replicated)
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

/// Every model entity travels: the model knows nothing of Replicon, so the
/// server adds the marker when the model spawns an entity.
fn mark_replicated(add: On<Add<ModelEntity>>, mut commands: Commands) {
    commands.entity(add.entity).insert(Replicated);
}
// ANCHOR_END: server_plugin

// ANCHOR: identify
/// A client connected: find out who it is from the token's user data, and
/// only then let replication start. renet2 keeps the user data in its
/// netcode transport; a quinnet client has no token and may only watch.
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
        _ => Some(Operator {
            name: format!("viewer-{}", add.entity.index()),
            role: Role::Viewer,
        }),
    };
    match identity {
        Some(operator) => {
            commands
                .entity(add.entity)
                .insert((operator, AuthorizedClient));
        }
        // Not ours: disconnect at once.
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
        // `ClientId::Server` would be a command from the server's own user
        // (a listen server); this authority has none.
        if let ClientId::Client(client) = from.client_id {
            received.write(ReceivedCommand {
                client,
                request: from.message,
            });
        }
    }
}

fn send_replies(
    mut replies: MessageReader<ReplyTo>,
    mut to_clients: MessageWriter<ToClients<CommandReply>>,
) {
    for ReplyTo { client, reply } in replies.read() {
        to_clients.write(ToClients {
            targets: SendTargets::Single(ClientId::Client(*client)),
            message: reply.clone(),
        });
    }
}
// ANCHOR_END: route

/// The plugins of a headless app on either side: `MinimalPlugins` and
/// states, which Replicon's `ServerState` and `ClientState` need.
pub fn headless_plugins(app: &mut App) {
    app.add_plugins((MinimalPlugins, StatesPlugin));
}

// ANCHOR: start_server
/// Starts listening on `port`. Must run after the protocol is registered:
/// the channels come from it.
pub fn start_server(world: &mut World, backend: Backend, port: u16) -> Result<()> {
    let channels = world.resource::<RepliconChannels>();
    match backend {
        // ANCHOR: renet_server
        Backend::Renet2 => {
            let server = RenetServer::new(ConnectionConfig::from_channels(
                RenetChannelsExt::server_configs(channels),
                RenetChannelsExt::client_configs(channels),
            ));
            let addr = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port);
            let socket = NativeSocket::new(UdpSocket::bind(addr)?)?;
            let transport = NetcodeServerTransport::new(
                ServerSetupConfig {
                    current_time: SystemTime::now()
                        .duration_since(SystemTime::UNIX_EPOCH)?,
                    max_clients: 16,
                    protocol_id: PROTOCOL_ID,
                    socket_addresses: vec![vec![addr]],
                    // Only tokens encrypted with this key get in, and the
                    // connection is encrypted with keys from the token.
                    authentication: ServerAuthentication::Secure {
                        private_key: DEMO_KEY,
                    },
                    max_token_lifetime: 300,
                },
                socket,
            )?;
            world.insert_resource(server);
            world.insert_resource(transport);
        }
        // ANCHOR_END: renet_server
        // ANCHOR: quic_server
        Backend::Quinnet => {
            let configs = ChannelsConfigurationExt::server_configs(channels);
            let mut server = world.resource_mut::<QuinnetServer>();
            server.start_endpoint(ServerEndpointConfiguration {
                addr_config: EndpointAddrConfiguration::from_ip(
                    Ipv4Addr::LOCALHOST,
                    port,
                ),
                // QUIC always encrypts, with TLS; this certificate is made
                // up at start, so clients cannot verify it (below).
                cert_mode: CertificateRetrievalMode::GenerateSelfSigned {
                    server_hostname: "localhost".into(),
                },
                defaultables: ServerEndpointConfigurationDefaultables {
                    send_channels_cfg: configs,
                    ..Default::default()
                },
            })?;
        } // ANCHOR_END: quic_server
    }
    Ok(())
}
// ANCHOR_END: start_server

// ANCHOR: connect
// ANCHOR: token
/// What the token service hands a user who logged in: a token for these
/// server addresses, tried in order, with the user's identity sealed inside.
pub fn issue_token(
    servers: &[SocketAddr],
    client_id: u64,
    who: &Operator,
) -> ConnectToken {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("clock after 1970");
    ConnectToken::generate(
        now,
        PROTOCOL_ID,
        300, // seconds until the token expires
        client_id,
        15, // seconds of silence before the connection times out
        0,
        servers.to_vec(),
        Some(&encode_user_data(who)),
        &DEMO_KEY,
    )
    .expect("a valid token")
}
// ANCHOR_END: token

/// Connects a client app to the server at `server`.
pub fn connect(
    world: &mut World,
    backend: Backend,
    server: SocketAddr,
    token: Option<ConnectToken>,
) -> Result<()> {
    let channels = world.resource::<RepliconChannels>();
    match backend {
        // ANCHOR: renet_client
        Backend::Renet2 => {
            let client = RenetClient::new(
                ConnectionConfig::from_channels(
                    RenetChannelsExt::server_configs(channels),
                    RenetChannelsExt::client_configs(channels),
                ),
                false,
            );
            let token = token.ok_or("renet2 needs a connect token")?;
            let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
            let transport = NetcodeClientTransport::new(
                SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?,
                ClientAuthentication::Secure {
                    connect_token: token,
                },
                NativeSocket::new(socket)?,
            )?;
            world.insert_resource(client);
            world.insert_resource(transport);
        }
        // ANCHOR_END: renet_client
        Backend::Quinnet => {
            let configs = ChannelsConfigurationExt::client_configs(channels);
            let mut client = world.resource_mut::<QuinnetClient>();
            client.open_connection(ClientConnectionConfiguration {
                addr_config: ClientAddrConfiguration::from_ips(
                    server.ip(),
                    server.port(),
                    Ipv4Addr::LOCALHOST,
                    0,
                ),
                // A self-signed certificate cannot be verified; a plant
                // would install its own certificate authority instead.
                cert_mode: CertificateVerificationMode::SkipVerification,
                defaultables: ClientConnectionConfigurationDefaultables {
                    send_channels_cfg: configs,
                    ..Default::default()
                },
            })?;
        }
    }
    Ok(())
}
// ANCHOR_END: connect
