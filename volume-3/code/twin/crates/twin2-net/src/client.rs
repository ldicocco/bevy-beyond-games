//! A client's side: a window, or a test, that mirrors the server's twin.
//! It has the model's types, never its simulation: its line changes only
//! through replication. Its user's commands leave through the desk; its
//! clock runs on smoothly between the server's updates; in the physical
//! mode, parts glide between the transforms the server sends.

use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::SystemTime;

use bevy::prelude::*;
use bevy_replicon::bytes::Bytes;
use bevy_replicon::prelude::*;
use bevy_replicon::shared::replication::deferred_entity::DeferredEntity;
use bevy_replicon::shared::replication::registry::ctx::WriteCtx;
use bevy_replicon::shared::replication::registry::receive_fns;
use bevy_replicon::shared::replication::registry::rule_fns::RuleFns;
use bevy_replicon_renet2::RenetChannelsExt;
use bevy_replicon_renet2::netcode::{
    ClientAuthentication, NativeSocket, NetcodeClientTransport,
};
use bevy_replicon_renet2::renet2::{ConnectionConfig, RenetClient};
use twin2_commands::prelude::*;
use twin2_core::prelude::*;

use crate::identity::issue_token;
use crate::protocol::RATE_HZ;

// ANCHOR: plugin
/// The client's side, for one user. Needs `TwinProtocolPlugin`; add
/// `TwinModelPlugin` for the model's types and messages, never the core's
/// simulation.
pub struct TwinClientPlugin {
    pub who: Operator,
}

impl Plugin for TwinClientPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<TwinModelPlugin>() {
            app.add_plugins(TwinModelPlugin);
        }
        // The views wait for `Ready`, as they do while a plant loads.
        app.insert_state(AppState::Loading)
            .add_plugins(DeskPlugin)
            .add_observer(line_arrived)
            .set_receive_fns::<SimClock>(
                write_clock,
                receive_fns::default_remove::<SimClock>,
            )
            .set_receive_fns::<Transform>(
                write_snapshot,
                receive_fns::default_remove::<Transform>,
            )
            .insert_resource(Playback::new(RATE_HZ, 1.5))
            .add_systems(
                PreUpdate,
                (follow_clock, play_back).after(ClientSystems::Receive),
            );
        // The user of this window, for the workbench's role and the desk.
        app.world_mut().spawn((LocalUser, self.who.clone()));
    }
}

fn line_arrived(_add: On<Add<ProductionLine>>, mut next: ResMut<NextState<AppState>>) {
    next.set(AppState::Ready);
}
// ANCHOR_END: plugin

// ANCHOR: connect
/// Connects to the server at `server`, as `who`, with a token this program
/// issues for itself (see `identity`).
pub fn connect(
    world: &mut World,
    server: SocketAddr,
    client_id: u64,
    who: &Operator,
) -> Result<()> {
    let channels = world.resource::<RepliconChannels>();
    let client = RenetClient::new(
        ConnectionConfig::from_channels(
            RenetChannelsExt::server_configs(channels),
            RenetChannelsExt::client_configs(channels),
        ),
        false,
    );
    let token = issue_token(&[server], client_id, who);
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    let transport = NetcodeClientTransport::new(
        SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?,
        ClientAuthentication::Secure {
            connect_token: token,
        },
        NativeSocket::new(socket)?,
    )?;
    world.insert_resource(client);
    world.insert_resource(transport);
    Ok(())
}
// ANCHOR_END: connect

// ANCHOR: clock
/// The line's clock as the server last sent it. The view's `SimClock` runs
/// on from it at the line's speed between updates (Chapter 15's view clock),
/// so that parts glide along the belts instead of jumping ten times a
/// second.
#[derive(Component, Clone, Copy, Debug)]
pub struct ReceivedClock(pub f64);

fn write_clock(
    ctx: &mut WriteCtx,
    rule_fns: &RuleFns<SimClock>,
    entity: &mut DeferredEntity,
    message: &mut Bytes,
) -> Result<()> {
    let clock = rule_fns.deserialize(ctx, message)?;
    if entity.get::<SimClock>().is_none() {
        entity.insert(clock);
    }
    entity.insert(ReceivedClock(clock.now_s));
    Ok(())
}

/// Runs the clock on at the line's speed, and follows the received value:
/// far off (the first update, a pause, a new run), it takes it; close, it
/// closes a fifth of the gap, never going backwards.
fn follow_clock(
    time: Res<Time<Real>>,
    mut lines: Query<(&mut SimClock, Ref<ReceivedClock>, &RunState, &SimSpeed)>,
) {
    for (mut clock, received, run, speed) in &mut lines {
        if *run == RunState::Running {
            clock.now_s += time.delta_secs_f64() * speed.0;
        }
        if received.is_changed() {
            let gap = received.0 - clock.now_s;
            let far = (3.0 * speed.0 / RATE_HZ).max(2.0);
            clock.now_s = if gap.abs() > far {
                received.0
            } else {
                clock.now_s + (gap * 0.2).max(0.0)
            };
        }
    }
}
// ANCHOR_END: clock

// ANCHOR: snapshots
/// The transforms received for one part, oldest first, by tick (Chapter
/// 15's `smooth`): in the physical mode, the server sends where Avian put
/// each part, and the client plays them back a little late.
#[derive(Component, Default, Debug)]
pub struct Snapshots(VecDeque<(u32, Transform)>);

fn write_snapshot(
    ctx: &mut WriteCtx,
    rule_fns: &RuleFns<Transform>,
    entity: &mut DeferredEntity,
    message: &mut Bytes,
) -> Result<()> {
    let transform: Transform = rule_fns.deserialize(ctx, message)?;
    let tick = ctx.message_tick.get();
    match entity.get_mut::<Snapshots>() {
        Some(mut snapshots) => {
            if snapshots.0.back().is_none_or(|(last, _)| *last < tick) {
                snapshots.0.push_back((tick, transform));
            }
        }
        None => {
            entity
                .insert(transform)
                .insert(Snapshots([(tick, transform)].into()));
        }
    }
    Ok(())
}

/// The client's estimate of the server's replication clock, in ticks.
#[derive(Resource, Debug)]
pub struct Playback {
    pub period: f64,
    /// How far behind the newest tick to play, in ticks.
    pub delay: f64,
    clock: Option<f64>,
    newest: u32,
}

impl Playback {
    pub fn new(rate_hz: f64, delay: f64) -> Self {
        Self {
            period: 1.0 / rate_hz,
            delay,
            clock: None,
            newest: 0,
        }
    }
}

fn play_back(
    time: Res<Time<Real>>,
    mut playback: ResMut<Playback>,
    mut parts: Query<(&mut Snapshots, &mut Transform)>,
) {
    let newest = parts
        .iter()
        .filter_map(|(snapshots, _)| snapshots.0.back().map(|(tick, _)| *tick))
        .max();
    let mut clock = match playback.clock {
        Some(clock) => clock + time.delta_secs_f64() / playback.period,
        None => match newest {
            Some(tick) => f64::from(tick),
            None => return,
        },
    };
    if let Some(tick) = newest
        && tick > playback.newest
    {
        let error = f64::from(tick) - clock;
        clock += if error.abs() > 2.0 {
            error
        } else {
            error * 0.1
        };
        playback.newest = tick;
    }
    playback.clock = Some(clock);
    let render = clock - playback.delay;
    for (mut snapshots, mut transform) in &mut parts {
        while snapshots.0.len() > 2 && f64::from(snapshots.0[1].0) <= render {
            snapshots.0.pop_front();
        }
        let blended = match (snapshots.0.front(), snapshots.0.get(1)) {
            (Some((t0, a)), Some((t1, b))) if f64::from(*t0) <= render => {
                let s =
                    ((render - f64::from(*t0)) / f64::from(*t1 - *t0)).clamp(0.0, 1.0);
                Transform {
                    translation: a.translation.lerp(b.translation, s as f32),
                    rotation: a.rotation.slerp(b.rotation, s as f32),
                    scale: a.scale,
                }
            }
            (Some((_, a)), _) => *a,
            _ => continue,
        };
        transform.set_if_neq(blended);
    }
}
// ANCHOR_END: snapshots

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;

    use super::*;

    /// An app whose real clock moves 100 ms a frame; the first frame moves
    /// it by nothing.
    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).insert_resource(
            TimeUpdateStrategy::ManualDuration(Duration::from_millis(100)),
        );
        app
    }

    #[test]
    fn the_clock_runs_on_and_follows_what_the_server_sends() {
        let mut app = app();
        app.add_systems(Update, follow_clock);
        let line = app
            .world_mut()
            .spawn((
                SimClock { now_s: 0.0 },
                ReceivedClock(100.0),
                RunState::Running,
                SimSpeed(60.0),
            ))
            .id();
        let now_s = |app: &App| app.world().get::<SimClock>(line).unwrap().now_s;
        let receive = |app: &mut App, now_s: f64| {
            app.world_mut().get_mut::<ReceivedClock>(line).unwrap().0 = now_s;
            app.update();
        };
        // The first value is far off: taken as it is.
        app.update();
        assert_eq!(now_s(&app), 100.0);
        // Between updates, 60 simulated seconds per real second.
        app.update();
        assert!((now_s(&app) - 106.0).abs() < 1e-9);
        // A value just behind the clock: it never goes backwards.
        receive(&mut app, 110.0);
        assert!((now_s(&app) - 112.0).abs() < 1e-9);
        // Just ahead: a fifth of the gap closes.
        receive(&mut app, 122.0);
        assert!((now_s(&app) - 118.8).abs() < 1e-9);
        // Paused, the clock stands; a new run is far off, and taken.
        *app.world_mut().get_mut::<RunState>(line).unwrap() = RunState::Paused;
        app.update();
        assert!((now_s(&app) - 118.8).abs() < 1e-9);
        receive(&mut app, 0.0);
        assert_eq!(now_s(&app), 0.0);
    }

    fn at_x(x: f32) -> Transform {
        Transform::from_xyz(x, 0.0, 0.0)
    }

    #[test]
    fn parts_play_back_their_snapshots_a_little_late() {
        // Ten ticks a second, one per frame, played 1.5 ticks late.
        let mut app = app();
        app.insert_resource(Playback::new(10.0, 1.5))
            .add_systems(Update, play_back);
        let snapshots = [(10, at_x(0.0)), (11, at_x(1.0)), (12, at_x(2.0))];
        let part = app
            .world_mut()
            .spawn((Snapshots(snapshots.into()), at_x(5.0)))
            .id();
        let x = |app: &App| app.world().get::<Transform>(part).unwrap().translation.x;
        let kept = |app: &App| app.world().get::<Snapshots>(part).unwrap().0.len();
        // At tick 10.5: halfway from the first snapshot to the second.
        app.update();
        assert!((x(&app) - 0.5).abs() < 1e-5);
        // At 11.5 the first is used up, and goes.
        app.update();
        assert!((x(&app) - 1.5).abs() < 1e-5);
        assert_eq!(kept(&app), 2);
        // Past the newest, the part waits there, with the last two kept.
        app.update();
        app.update();
        assert_eq!(x(&app), 2.0);
        assert_eq!(kept(&app), 2);
        // A newest tick far ahead of the estimate resets it.
        app.world_mut()
            .get_mut::<Snapshots>(part)
            .unwrap()
            .0
            .push_back((40, at_x(30.0)));
        app.update();
        let playback = app.world().resource::<Playback>();
        assert_eq!((playback.clock, playback.newest), (Some(40.0), 40));
    }
}
