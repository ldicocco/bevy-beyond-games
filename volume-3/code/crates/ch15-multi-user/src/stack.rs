//! The three stacks of the trial, and the apps each needs: an authority
//! and its clients, built the same way for every stack.
//!
//! - `bevy_replicon` with renet2 (UDP, netcode),
//! - `bevy_replicon` with quinnet (QUIC),
//! - lightyear (UDP, netcode), which replicates through Replicon itself.

use std::net::SocketAddr;

use bevy::prelude::*;
use bevy_replicon::prelude::*;

use crate::commands::*;
use crate::desk::*;
use crate::model::*;
use crate::net_lightyear::{self, LightyearClientPlugin, LightyearServerPlugin};
use crate::net_replicon::{
    self, Backend, RepliconProtocolPlugin, RepliconServerPlugin, replication_rules,
};
use crate::sim::LineSimPlugin;
use crate::trial::Probe;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stack {
    Renet2,
    Quinnet,
    Lightyear,
}

impl Stack {
    pub const ALL: [Stack; 3] = [Stack::Renet2, Stack::Quinnet, Stack::Lightyear];

    pub fn label(self) -> &'static str {
        match self {
            Stack::Renet2 => "replicon+renet2",
            Stack::Quinnet => "replicon+quinnet",
            Stack::Lightyear => "lightyear",
        }
    }

    /// Whether connections carry an identity the server can trust.
    pub fn has_identity(self) -> bool {
        self != Stack::Quinnet
    }
}

// ANCHOR: apps
/// The authority for `stack`, with the line spawned. Not started yet.
pub fn server_app(stack: Stack, rate_hz: f64, seed: u64) -> App {
    let mut app = App::new();
    net_replicon::headless_plugins(&mut app);
    match stack {
        Stack::Renet2 | Stack::Quinnet => app.add_plugins((
            RepliconProtocolPlugin {
                backend: backend(stack),
                rate_hz,
                rules: replication_rules,
            },
            RepliconServerPlugin,
        )),
        Stack::Lightyear => app.add_plugins(LightyearServerPlugin {
            rate_hz,
            rules: replication_rules,
        }),
    };
    app.add_plugins(LineSimPlugin { seed }).add_systems(
        Startup,
        |mut commands: Commands| {
            spawn_line(&mut commands);
        },
    );
    app.finish();
    app.cleanup();
    app
}

/// A headless client for `stack`, with the desk.
pub fn client_app(stack: Stack, rate_hz: f64) -> App {
    let mut app = App::new();
    net_replicon::headless_plugins(&mut app);
    match stack {
        Stack::Renet2 | Stack::Quinnet => app.add_plugins(RepliconProtocolPlugin {
            backend: backend(stack),
            rate_hz,
            rules: replication_rules,
        }),
        Stack::Lightyear => app.add_plugins(LightyearClientPlugin {
            rules: replication_rules,
        }),
    };
    app.add_plugins(DeskPlugin)
        .init_resource::<Probe>()
        // Replicon counts what it receives only if this resource exists.
        .init_resource::<ClientReplicationStats>()
        .add_systems(Update, crate::trial::probe);
    app.finish();
    app.cleanup();
    app
}

pub fn start_server(stack: Stack, app: &mut App, port: u16) -> Result<()> {
    match stack {
        Stack::Renet2 | Stack::Quinnet => {
            net_replicon::start_server(app.world_mut(), backend(stack), port)
        }
        Stack::Lightyear => net_lightyear::start_server(app.world_mut(), port),
    }
}

/// Connects a client to the server at `server` through `via` (a relay, or
/// the server itself), as `who`.
pub fn connect(
    stack: Stack,
    app: &mut App,
    server: SocketAddr,
    via: SocketAddr,
    client_id: u64,
    who: &Operator,
) -> Result<()> {
    // The token lists the relay first, which the client tries first, and
    // the server's own address, which the server checks for.
    let addresses = [via, server];
    match stack {
        Stack::Renet2 => {
            let token = net_replicon::issue_token(&addresses, client_id, who);
            net_replicon::connect(app.world_mut(), Backend::Renet2, via, Some(token))
        }
        Stack::Quinnet => {
            net_replicon::connect(app.world_mut(), Backend::Quinnet, via, None)
        }
        Stack::Lightyear => {
            let token = net_lightyear::issue_token(&addresses, client_id, who);
            net_lightyear::connect(app.world_mut(), via, token)
        }
    }
}

fn backend(stack: Stack) -> Backend {
    match stack {
        Stack::Quinnet => Backend::Quinnet,
        _ => Backend::Renet2,
    }
}
// ANCHOR_END: apps
