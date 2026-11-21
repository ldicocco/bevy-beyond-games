//! Chapter 18, Robots: the pieces the chapter's programs share.
//!
//! - [`arm`]: the controller of Chapter 9's SCARA arm, as the robot runs it;
//! - [`robot`]: that controller on the network, behind a Zenoh session;
//! - [`source`]: a Zenoh driver for Chapter 6's device source;
//! - [`server`]: the application answering queries about the robot;
//! - [`view`]: the robot as an entity hierarchy;
//! - [`ros`]: ROS 2 messages, and the wire format of `rmw_zenoh`;
//! - [`vehicle`]: a vehicle that ROS 2 drives with velocity commands;
//! - [`twin`]: the robots the ROS 2 programs simulate.

pub mod arm;
pub mod robot;
pub mod ros;
pub mod server;
pub mod source;
pub mod twin;
pub mod vehicle;
pub mod view;

use std::collections::BTreeMap;
use std::time::Duration;

use bevy::app::{PluginGroup, PluginGroupBuilder, ScheduleRunnerPlugin};
use bevy::prelude::*;
use twin2_io::prelude::*;
use twin2_signals::prelude::*;
use twin2_signals::tags::parse_tag_rows;

/// The arm's tag map: its addresses are key expressions.
pub const ARM_TAGS: &str = include_str!("../assets/arm.tags.csv");

/// The arm's tag map, parsed and checked.
pub fn arm_tag_map() -> TagMap {
    let rows = parse_tag_rows(ARM_TAGS).expect("arm.tags.csv parses");
    TagMap::new(&rows).expect("arm.tags.csv passes the checks")
}

/// Spawns the arm's signals, mounted on an `Arm1` entity and fed by `link`.
pub fn spawn_arm_signals(commands: &mut Commands, link: Entity) -> Vec<Entity> {
    let arm = commands.spawn(Name::new("Arm1")).id();
    spawn_signals(commands, &arm_tag_map(), |_| Some(arm), link)
        .expect("the arm's equipment exists")
}

/// `MinimalPlugins`, updating every 5 ms. With the `screenshots` feature,
/// without the CI testing plugin, as in Chapter 13.
pub fn headless_plugins() -> PluginGroupBuilder {
    let plugins = MinimalPlugins
        .build()
        .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(5)));
    #[cfg(feature = "screenshots")]
    let plugins = plugins.disable::<bevy::dev_tools::ci_testing::CiTestingPlugin>();
    plugins
}

/// A link that is quick to notice an outage and to come back, for the
/// examples.
pub fn quick_link() -> LinkConfig {
    LinkConfig {
        backoff: Backoff {
            initial: Duration::from_millis(100),
            max: Duration::from_millis(400),
            factor: 2.0,
        },
        lost_after: Duration::from_millis(500),
        ..default()
    }
}

/// Prints link states, command states and quality changes as they happen,
/// with the signal clock's time.
pub struct PrintChangesPlugin;

impl Plugin for PrintChangesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<QualityLog>()
            .add_observer(print_link_state)
            .add_observer(print_command)
            .add_observer(log_quality)
            .add_systems(Last, print_qualities);
    }
}

fn print_link_state(
    changed: On<LinkStateChanged>,
    names: Query<&Name>,
    clock: Res<SignalClock>,
) {
    let name = names.get(changed.entity).map_or("?", |n| n.as_str());
    let reason = changed.reason.as_deref().map(|r| format!(": {r}"));
    println!(
        "{:5.2} s  link {name}: {} -> {}{}",
        clock.now_s,
        changed.from,
        changed.to,
        reason.unwrap_or_default()
    );
}

fn print_command(
    changed: On<CommandStateChanged>,
    signals: Query<&Signal>,
    clock: Res<SignalClock>,
) {
    let tag = signals.get(changed.entity).map_or("?", |s| s.tag.as_str());
    println!(
        "{:5.2} s  {tag} command {}: {} -> {}",
        clock.now_s, changed.seq, changed.from, changed.to
    );
}

/// Quality changes of this frame, grouped, so that six signals going bad at
/// once make one line.
#[derive(Resource, Default)]
struct QualityLog(BTreeMap<(String, String), usize>);

fn log_quality(changed: On<QualityChanged>, mut log: ResMut<QualityLog>) {
    let key = (changed.from.to_string(), changed.to.to_string());
    *log.0.entry(key).or_default() += 1;
}

fn print_qualities(mut log: ResMut<QualityLog>, clock: Res<SignalClock>) {
    for ((from, to), count) in std::mem::take(&mut log.0) {
        let signals = if count == 1 { "signal" } else { "signals" };
        println!("{:5.2} s  {count} {signals}: {from} -> {to}", clock.now_s);
    }
}
