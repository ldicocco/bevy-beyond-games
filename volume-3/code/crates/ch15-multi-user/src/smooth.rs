//! Interpolation by hand, for Replicon clients.
//!
//! Replicon has no interpolation of its own; it lets a client decide how a
//! received value is written. Here a received `Transform` is not written
//! to the entity at all: it goes into a short buffer of snapshots, keyed by
//! the replication tick it belongs to. Every frame, the client plays the
//! buffers back a little behind the newest tick it has seen, blending the
//! two snapshots around that moment, the way Volume 1, Chapter 27 drew
//! parts between two simulation steps.

use std::collections::VecDeque;

use bevy::prelude::*;
use bevy_replicon::bytes::Bytes;
use bevy_replicon::prelude::*;
use bevy_replicon::shared::replication::deferred_entity::DeferredEntity;
use bevy_replicon::shared::replication::registry::ctx::WriteCtx;
use bevy_replicon::shared::replication::registry::receive_fns;
use bevy_replicon::shared::replication::registry::rule_fns::RuleFns;

// ANCHOR: snapshots
/// The transforms received for one entity, oldest first, by tick.
#[derive(Component, Default, Debug)]
pub struct Snapshots(VecDeque<(u32, Transform)>);

impl Snapshots {
    /// The newest transform received: where a client without interpolation
    /// would draw the entity.
    pub fn newest(&self) -> Option<&Transform> {
        self.0.back().map(|(_, transform)| transform)
    }
}

/// Writes a received transform into the entity's snapshots instead of its
/// `Transform`. The first one also becomes the `Transform`, so the entity
/// appears where it is.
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
            // A resent update can arrive after a newer one: keep the order.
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
// ANCHOR_END: snapshots

// ANCHOR: playback
/// The client's estimate of the server's replication clock, in ticks.
#[derive(Resource, Debug)]
pub struct Playback {
    /// Seconds between two replication ticks, as the server sends them.
    pub period: f64,
    /// How far behind the server's clock to play, in ticks.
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

pub struct SmoothPlugin {
    pub rate_hz: f64,
    /// Ticks of delay: one tick plus a margin for jitter.
    pub delay: f64,
}

impl Plugin for SmoothPlugin {
    fn build(&self, app: &mut App) {
        app.set_receive_fns::<Transform>(
            write_snapshot,
            receive_fns::default_remove::<Transform>,
        )
        .insert_resource(Playback::new(self.rate_hz, self.delay))
        .add_systems(PreUpdate, play_back.after(ClientSystems::Receive));
    }
}

fn play_back(
    time: Res<Time<Real>>,
    mut playback: ResMut<Playback>,
    mut parts: Query<(&mut Snapshots, &mut Transform)>,
) {
    // The newest tick any entity has received.
    let newest = parts
        .iter()
        .filter_map(|(snapshots, _)| snapshots.0.back().map(|(tick, _)| *tick))
        .max();
    // The clock runs on in real time between updates. A new update says
    // where the server was when it sent it; the clock moves a tenth of the
    // way there, so that one update arriving late or early does not jerk
    // the picture. Far off (the first update), it jumps.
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
        // Drop snapshots that playback has passed, keeping one before.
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
            // Nothing newer: hold the last value (a resting part sends no
            // updates).
            (Some((_, a)), _) => *a,
            _ => continue,
        };
        transform.set_if_neq(blended);
    }
}
// ANCHOR_END: playback

#[cfg(test)]
mod tests {
    use super::*;

    /// An app that only plays back, at a standstill: `Time<Real>` never
    /// advances, so only received ticks move the clock.
    fn playback_app(delay: f64) -> App {
        let mut app = App::new();
        app.insert_resource(Time::<Real>::default())
            .insert_resource(Playback::new(10.0, delay))
            .add_systems(Update, play_back);
        app
    }

    /// A part that moves one meter along x per tick.
    fn receive(app: &mut App, part: Entity, tick: u32) {
        let at = Transform::from_xyz(tick as f32, 0.0, 0.0);
        let mut snapshots = app.world_mut().get_mut::<Snapshots>(part).unwrap();
        snapshots.0.push_back((tick, at));
    }

    fn drawn_x(app: &App, part: Entity) -> f32 {
        app.world().get::<Transform>(part).unwrap().translation.x
    }

    fn kept(app: &App, part: Entity) -> Vec<u32> {
        let snapshots = app.world().get::<Snapshots>(part).unwrap();
        snapshots.0.iter().map(|(tick, _)| *tick).collect()
    }

    #[test]
    fn playback_runs_behind_the_newest_tick_and_follows_it() {
        let mut app = playback_app(0.5);
        let part = app
            .world_mut()
            .spawn((Snapshots::default(), Transform::default()))
            .id();
        for tick in 8..=11 {
            receive(&mut app, part, tick);
        }
        // The first update sets the clock to the newest tick, 11; the part is
        // drawn half a tick behind, and the snapshots playback has passed
        // are dropped but the one before it.
        app.update();
        assert!((drawn_x(&app, part) - 10.5).abs() < 1e-5);
        assert_eq!(kept(&app, part), [10, 11]);
        // A tick later than the clock moves it a tenth of the way.
        receive(&mut app, part, 12);
        app.update();
        let clock = app.world().resource::<Playback>().clock.unwrap();
        assert!((clock - 11.1).abs() < 1e-9, "{clock}");
        assert!((drawn_x(&app, part) - 10.6).abs() < 1e-5);
        // Far ahead, the clock jumps.
        receive(&mut app, part, 20);
        app.update();
        assert_eq!(app.world().resource::<Playback>().clock, Some(20.0));
        assert_eq!(kept(&app, part), [12, 20]);
        assert!((drawn_x(&app, part) - 19.5).abs() < 1e-5);
    }

    #[test]
    fn a_part_with_nothing_to_blend_holds_its_oldest_snapshot() {
        let mut app = playback_app(3.0);
        let part = app
            .world_mut()
            .spawn((Snapshots::default(), Transform::default()))
            .id();
        // Playback at tick 8 is before both snapshots.
        receive(&mut app, part, 10);
        receive(&mut app, part, 11);
        app.update();
        assert_eq!(drawn_x(&app, part), 10.0);
        // Without snapshots, a part keeps its transform.
        let still = app
            .world_mut()
            .spawn((Snapshots::default(), Transform::from_xyz(-1.0, 0.0, 0.0)))
            .id();
        app.update();
        assert_eq!(drawn_x(&app, still), -1.0);
        assert_eq!(
            app.world().get::<Snapshots>(part).unwrap().newest(),
            Some(&Transform::from_xyz(11.0, 0.0, 0.0))
        );
    }
}
