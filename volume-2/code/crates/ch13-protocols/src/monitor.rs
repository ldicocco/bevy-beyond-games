//! The monitor: a headless app that follows the machine through one
//! protocol, with Chapter 6's signal layer and device source, and prints
//! what happens to its link and signals.

use std::collections::BTreeMap;
use std::time::Duration;

use bevy::prelude::*;

use crate::headless_plugins;
use twin2_io::prelude::*;
use twin2_signals::prelude::*;
use twin2_signals::tags::parse_tag_rows;

/// The cell's tag map, the same file the machine loads.
pub const CELL_TAGS: &str = include_str!("../assets/cell.tags.csv");

/// The cell's signals, from `CELL_TAGS`.
pub fn cell_tag_map() -> TagMap {
    let rows = parse_tag_rows(CELL_TAGS).expect("cell.tags.csv parses");
    TagMap::new(&rows).expect("cell.tags.csv passes the checks")
}

/// An app that only follows devices: the signal sets run once per frame,
/// every 5 ms, in `Update`.
pub fn monitor_app() -> App {
    let mut app = App::new();
    app.add_plugins(headless_plugins())
        .add_plugins(TwinIoPlugin::default())
        .add_plugins((
            SignalsPlugin::in_schedule(Update),
            DeviceSourcePlugin::default(),
        ))
        .init_resource::<QualityLog>()
        .add_observer(print_link_state)
        .add_observer(log_quality)
        .add_observer(print_command)
        .add_systems(Last, print_qualities);
    app
}

/// A link that is quick to notice an outage, for the examples.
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

/// Spawns the cell's signals, mounted on a `Cell` entity and fed by `link`.
pub fn spawn_cell_signals(commands: &mut Commands, link: Entity) -> Vec<Entity> {
    let cell = commands.spawn(Name::new("Cell")).id();
    spawn_signals(commands, &cell_tag_map(), |_| Some(cell), link)
        .expect("the cell's equipment exists")
}

fn print_link_state(changed: On<LinkStateChanged>, names: Query<&Name>) {
    let name = names.get(changed.entity).map_or("?", |n| n.as_str());
    let reason = changed.reason.as_deref().map(|r| format!(": {r}"));
    println!(
        "link {name}: {} -> {}{}",
        changed.from,
        changed.to,
        reason.unwrap_or_default()
    );
}

fn print_command(changed: On<CommandStateChanged>, signals: Query<&Signal>) {
    let tag = signals.get(changed.entity).map_or("?", |s| s.tag.as_str());
    println!(
        "  {tag} command {}: {} -> {}",
        changed.seq, changed.from, changed.to
    );
}

/// Quality changes of this frame, grouped, so that seven signals going
/// bad at once make one line.
#[derive(Resource, Default)]
struct QualityLog(BTreeMap<(String, String), usize>);

fn log_quality(changed: On<QualityChanged>, mut log: ResMut<QualityLog>) {
    let key = (changed.from.to_string(), changed.to.to_string());
    *log.0.entry(key).or_default() += 1;
}

fn print_qualities(mut log: ResMut<QualityLog>) {
    for ((from, to), count) in std::mem::take(&mut log.0) {
        let signals = if count == 1 { "signal" } else { "signals" };
        println!("  {count} {signals}: {from} -> {to}");
    }
}
