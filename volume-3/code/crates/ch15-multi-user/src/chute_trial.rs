//! The second half of the trial: a physical scene on a client.
//!
//! The authority runs the chute with Avian at 64 Hz and replicates 10 times
//! a second. A client shows the parts in one of three ways, and each frame
//! records where it draws them; the server records where they really are.
//! Comparing the two tells how far behind the client draws, how far off it
//! is, and how often a part stands still on screen while it really moves.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use bevy_replicon::shared::server_entity_map::ServerEntityMap;
use lightyear::prelude::{
    AppInterpolationExt, InterpolationFns, InterpolationTarget, NetworkTarget,
};

use crate::chute::*;
use crate::commands::{Operator, Role};
use crate::local::*;
use crate::net_lightyear::{self, LightyearClientPlugin, LightyearServerPlugin};
use crate::net_replicon::{
    self, Backend, RepliconProtocolPlugin, RepliconServerPlugin,
};
use crate::smooth::SmoothPlugin;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Replicon, each update written as it arrives.
    Snap,
    /// Replicon, with the snapshot buffer of `smooth.rs`.
    Buffer,
    /// Lightyear's interpolation.
    Lightyear,
}

impl Method {
    pub const ALL: [Method; 3] = [Method::Snap, Method::Buffer, Method::Lightyear];

    pub fn label(self) -> &'static str {
        match self {
            Method::Snap => "snap",
            Method::Buffer => "buffer (replicon)",
            Method::Lightyear => "lightyear",
        }
    }
}

pub const RATE_HZ: f64 = 10.0;

// ANCHOR: rules
/// The chute's replication rules.
pub fn chute_rules(app: &mut App) {
    app.replicate::<ChutePart>().replicate::<Transform>();
}

/// The same rules, and lightyear's interpolation of `Transform`. Bevy has no
/// `Ease` for `Transform`, so the blend is spelled out.
pub fn chute_rules_lightyear(app: &mut App) {
    chute_rules(app);
    app.interpolate_with::<Transform>(InterpolationFns::interpolate(blend));
}

pub fn blend(a: Transform, b: Transform, t: f32) -> Transform {
    Transform {
        translation: a.translation.lerp(b.translation, t),
        rotation: a.rotation.slerp(b.rotation, t),
        scale: a.scale,
    }
}

/// On a lightyear server: every part is interpolated on every client.
fn interpolate_parts(add: On<Add<ChutePart>>, mut commands: Commands) {
    commands
        .entity(add.entity)
        .insert(InterpolationTarget::to_clients(NetworkTarget::All));
}
// ANCHOR_END: rules

/// Where parts were, by wall time since the session started.
#[derive(Resource)]
pub struct Track {
    start: Instant,
    /// (seconds, server entity, position)
    pub samples: Vec<(f64, Entity, Vec3)>,
}

fn record_server(
    mut track: ResMut<Track>,
    parts: Query<(Entity, &Transform), With<ChutePart>>,
) {
    let t = track.start.elapsed().as_secs_f64();
    for (entity, transform) in &parts {
        track.samples.push((t, entity, transform.translation));
    }
}

/// A chute part that a client mirrors from the server.
type MirroredPart = (With<ChutePart>, With<Remote>);

fn record_client(
    mut track: ResMut<Track>,
    map: Res<ServerEntityMap>,
    parts: Query<(Entity, &Transform), MirroredPart>,
) {
    let t = track.start.elapsed().as_secs_f64();
    for (entity, transform) in &parts {
        if let Some(server) = map.to_server().get(&entity) {
            track.samples.push((t, *server, transform.translation));
        }
    }
}

pub fn server_app(method: Method, start: Instant) -> App {
    let mut app = App::new();
    net_replicon::headless_plugins(&mut app);
    // Avian needs transforms propagated and a mesh-free scene. Mesh assets
    // exist all the same: built together with a crate that turns on Avian's
    // colliders from meshes, Avian reads their events.
    app.add_plugins((TransformPlugin, AssetPlugin::default()))
        .init_asset::<Mesh>();
    match method {
        Method::Snap | Method::Buffer => app.add_plugins((
            RepliconProtocolPlugin {
                backend: Backend::Renet2,
                rate_hz: RATE_HZ,
                rules: chute_rules,
            },
            RepliconServerPlugin,
        )),
        Method::Lightyear => app
            .add_plugins(LightyearServerPlugin {
                rate_hz: RATE_HZ,
                rules: chute_rules_lightyear,
            })
            .add_observer(interpolate_parts),
    };
    app.add_plugins(ChutePhysicsPlugin)
        .insert_resource(Track {
            start,
            samples: Vec::new(),
        })
        .add_systems(Last, record_server);
    app.finish();
    app.cleanup();
    app
}

pub fn client_app(method: Method, start: Instant) -> App {
    let mut app = App::new();
    net_replicon::headless_plugins(&mut app);
    match method {
        Method::Snap => app.add_plugins(RepliconProtocolPlugin {
            backend: Backend::Renet2,
            rate_hz: RATE_HZ,
            rules: chute_rules,
        }),
        Method::Buffer => app.add_plugins((
            RepliconProtocolPlugin {
                backend: Backend::Renet2,
                rate_hz: RATE_HZ,
                rules: chute_rules,
            },
            SmoothPlugin {
                rate_hz: RATE_HZ,
                delay: 1.2,
            },
        )),
        Method::Lightyear => app.add_plugins(LightyearClientPlugin {
            rules: chute_rules_lightyear,
        }),
    };
    app.insert_resource(Track {
        start,
        samples: Vec::new(),
    })
    .add_systems(Last, record_client);
    app.finish();
    app.cleanup();
    app
}

/// Starts a session for `method` on `port`: the server and one viewer.
pub fn session(method: Method, port: u16, start: Instant) -> Result<(App, App)> {
    let server_addr = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port);
    let viewer = Operator {
        name: "Vera".into(),
        role: Role::Viewer,
    };
    let mut server = server_app(method, start);
    let mut client = client_app(method, start);
    match method {
        Method::Snap | Method::Buffer => {
            net_replicon::start_server(server.world_mut(), Backend::Renet2, port)?;
            let token = net_replicon::issue_token(&[server_addr], 1, &viewer);
            net_replicon::connect(
                client.world_mut(),
                Backend::Renet2,
                server_addr,
                Some(token),
            )?;
        }
        Method::Lightyear => {
            net_lightyear::start_server(server.world_mut(), port)?;
            let token = net_lightyear::issue_token(&[server_addr], 1, &viewer);
            net_lightyear::connect(client.world_mut(), server_addr, token)?;
        }
    }
    Ok((server, client))
}

/// How a client's picture compares with the server's truth.
#[derive(Debug, Clone, Copy, Default)]
pub struct Fidelity {
    /// The delay that fits the client's picture best.
    pub delay: Duration,
    /// Mean distance from the truth at that delay, and the distance that
    /// 95 % of the samples stay below, in meters.
    pub mean_error: f32,
    pub p95_error: f32,
    /// The share of frames in which a part stood still on screen although
    /// it moved by more than a millimeter.
    pub frozen: f32,
}

// ANCHOR: fidelity
/// Compares the client's track with the server's, for parts in motion.
pub fn fidelity(server: &Track, client: &Track) -> Fidelity {
    let mut truth: HashMap<Entity, Vec<(f64, Vec3)>> = HashMap::default();
    for (t, entity, position) in &server.samples {
        truth.entry(*entity).or_default().push((*t, *position));
    }
    let at = |entity: Entity, t: f64| -> Option<Vec3> {
        let track = truth.get(&entity)?;
        let i = track.partition_point(|(ts, _)| *ts <= t);
        if i == 0 || i >= track.len() {
            return None;
        }
        let ((t0, p0), (t1, p1)) = (track[i - 1], track[i]);
        let s = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
        Some(p0.lerp(p1, s as f32))
    };
    let mut drawn: HashMap<Entity, Vec<(f64, Vec3)>> = HashMap::default();
    for (t, entity, position) in &client.samples {
        drawn.entry(*entity).or_default().push((*t, *position));
    }
    // Errors at a given delay, over every sample whose truth is known.
    let errors = |delay: f64| -> Vec<f32> {
        drawn
            .iter()
            .flat_map(|(entity, track)| {
                track.iter().filter_map(move |(t, p)| {
                    at(*entity, t - delay).map(|q| p.distance(q))
                })
            })
            .collect()
    };
    let mean = |values: &[f32]| values.iter().sum::<f32>() / values.len().max(1) as f32;
    let best = (0..=60)
        .map(|step| f64::from(step) * 0.005)
        .min_by(|a, b| mean(&errors(*a)).total_cmp(&mean(&errors(*b))))
        .unwrap_or(0.0);
    let mut at_best = errors(best);
    at_best.sort_by(f32::total_cmp);
    let mut result = Fidelity {
        delay: Duration::from_secs_f64(best),
        mean_error: mean(&at_best),
        p95_error: at_best
            .get(at_best.len() * 95 / 100)
            .copied()
            .unwrap_or_default(),
        ..default()
    };
    let (mut moving, mut frozen) = (0u32, 0u32);
    for (entity, track) in &drawn {
        for pair in track.windows(2) {
            let ((t0, p0), (t1, p1)) = (pair[0], pair[1]);
            let (Some(q0), Some(q1)) = (at(*entity, t0 - best), at(*entity, t1 - best))
            else {
                continue;
            };
            if q0.distance(q1) > 0.001 {
                moving += 1;
                if p0.distance(p1) < 1e-5 {
                    frozen += 1;
                }
            }
        }
    }
    result.frozen = frozen as f32 / moving.max(1) as f32;
    result
}
// ANCHOR_END: fidelity

/// Runs one method for `seconds` after the client has its first part.
pub fn run(method: Method, port: u16, seconds: f64) -> Result<Fidelity> {
    let start = Instant::now();
    let (mut server, mut client) = session(method, port, start)?;
    run_together(
        &mut [&mut server, &mut client],
        60.0,
        Duration::from_secs(10),
        |apps| {
            let world = apps[1].world_mut();
            let mut parts = world.query_filtered::<(), With<ChutePart>>();
            parts.iter(world).count() > 0
        },
    );
    // Measure only from here on: forget what came before.
    server.world_mut().resource_mut::<Track>().samples.clear();
    client.world_mut().resource_mut::<Track>().samples.clear();
    run_for(
        &mut [&mut server, &mut client],
        60.0,
        Duration::from_secs_f64(seconds),
    );
    Ok(fidelity(
        server.world().resource::<Track>(),
        client.world().resource::<Track>(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part sliding along x at 1 m/s, sampled 60 times a second for 2 s.
    fn track(position: impl Fn(f64) -> f32) -> Track {
        let entity = Entity::PLACEHOLDER;
        Track {
            start: Instant::now(),
            samples: (0..120)
                .map(|frame| {
                    let t = f64::from(frame) / 60.0;
                    (t, entity, Vec3::new(position(t), 1.0, 0.0))
                })
                .collect(),
        }
    }

    #[test]
    fn a_client_drawing_late_is_found_late_and_exact() {
        let server = track(|t| t as f32);
        let client = track(|t| (t - 0.1).max(0.0) as f32);
        let f = fidelity(&server, &client);
        assert_eq!(f.delay.as_millis(), 100);
        assert!(f.mean_error < 1e-3 && f.p95_error < 1e-3, "{f:?}");
        assert_eq!(f.frozen, 0.0);
    }

    #[test]
    fn a_client_that_snaps_stands_still_between_updates() {
        let server = track(|t| t as f32);
        // Ten updates a second, each held for six frames.
        let client = track(|t| ((t * 10.0).floor() / 10.0) as f32);
        let f = fidelity(&server, &client);
        // Five frames in six show no movement.
        assert!((f.frozen - 5.0 / 6.0).abs() < 0.05, "{f:?}");
        assert!(f.mean_error > 0.01, "{f:?}");
    }
}
