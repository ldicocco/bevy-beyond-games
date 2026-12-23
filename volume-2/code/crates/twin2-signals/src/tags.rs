//! The tag map: one row per signal, connecting it to its equipment and to
//! its external address, with scaling, timing and limits.
//!
//! The columns extend Chapter 1's `tag,station,kind,unit,address` with
//! optional ones; a file with only the first five still parses.

use std::collections::HashSet;
use std::fmt;

use bevy::prelude::*;
use bevy_common_assets::csv::CsvAssetPlugin;
use serde::{Deserialize, Serialize};

use crate::model::*;

// ANCHOR: tag_row
/// One row of a tag map. The first five columns are Chapter 1's; the
/// others are optional, and an empty cell means "not set".
#[derive(Asset, TypePath, Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TagRow {
    pub tag: String,
    /// The equipment the signal is mounted on (a station, a cell).
    pub station: String,
    pub kind: SignalKind,
    /// `bool` for a binary signal; any other unit makes a number.
    pub unit: String,
    pub address: String,
    /// Engineering value = raw * scale + offset (default 1 and 0).
    #[serde(default)]
    pub scale: Option<f64>,
    #[serde(default)]
    pub offset: Option<f64>,
    /// Expected time between updates; empty: reports only on change.
    #[serde(default)]
    pub period_s: Option<f64>,
    /// Actuators: time the feedback may take to confirm a command.
    #[serde(default)]
    pub timeout_s: Option<f64>,
    /// Noise band for command feedback and limits (default 0).
    #[serde(default)]
    pub deadband: Option<f64>,
    /// Alarm limits of a number.
    #[serde(default)]
    pub low: Option<f64>,
    #[serde(default)]
    pub high: Option<f64>,
}
// ANCHOR_END: tag_row

/// Every problem found in a tag map, in words a person can act on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Problems(pub Vec<String>);

impl fmt::Display for Problems {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for problem in &self.0 {
            writeln!(f, "{problem}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Problems {}

/// A tag map whose rows passed every check, as [`Signal`] values.
#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct TagMap {
    pub signals: Vec<Signal>,
    /// The equipment named in each row, in the same order.
    pub stations: Vec<String>,
}

// ANCHOR: check
impl TagMap {
    /// Checks the rows and turns them into signals. Reports every problem,
    /// with the line of the file as a spreadsheet shows it (header = 1).
    pub fn new(rows: &[TagRow]) -> Result<Self, Problems> {
        let mut problems = Vec::new();
        let mut tags = HashSet::new();
        let mut addresses = HashSet::new();
        for (i, row) in rows.iter().enumerate() {
            let mut report = |text: String| {
                problems.push(format!("line {} (`{}`): {text}", i + 2, row.tag));
            };
            if !tags.insert(&row.tag) {
                report("tag defined twice".into());
            }
            if !addresses.insert(&row.address) {
                report(format!("address `{}` used twice", row.address));
            }
            let binary = row.unit == "bool";
            let numeric = [row.scale, row.offset, row.deadband, row.low, row.high];
            if binary && numeric.iter().any(Option::is_some) {
                report("scale, offset, deadband and limits need a number".into());
            }
            if row.scale == Some(0.0) {
                report("scale must not be 0".into());
            }
            for (name, value) in
                [("period_s", row.period_s), ("timeout_s", row.timeout_s)]
            {
                if value.is_some_and(|v| v.is_nan() || v <= 0.0) {
                    report(format!("{name} must be positive"));
                }
            }
            if row.deadband.is_some_and(|d| d.is_nan() || d < 0.0) {
                report("deadband must not be negative".into());
            }
            if let (Some(low), Some(high)) = (row.low, row.high)
                && low >= high
            {
                report(format!("low ({low}) must be below high ({high})"));
            }
            if row.kind == SignalKind::Actuator && row.timeout_s.is_none() {
                report("an actuator needs timeout_s".into());
            }
        }
        if !problems.is_empty() {
            return Err(Problems(problems));
        }
        let signals = rows.iter().map(Signal::from).collect();
        let stations = rows.iter().map(|row| row.station.clone()).collect();
        Ok(Self { signals, stations })
    }
}
// ANCHOR_END: check

impl From<&TagRow> for Signal {
    fn from(row: &TagRow) -> Self {
        Signal {
            tag: row.tag.clone(),
            kind: row.kind,
            value: if row.unit == "bool" {
                ValueKind::Bool
            } else {
                ValueKind::Number
            },
            unit: row.unit.clone(),
            address: row.address.clone(),
            scale: row.scale.unwrap_or(1.0),
            offset: row.offset.unwrap_or(0.0),
            period_s: row.period_s,
            timeout_s: row.timeout_s,
            deadband: row.deadband.unwrap_or(0.0),
            low: row.low,
            high: row.high,
        }
    }
}

/// Parses a tag map from CSV text, with the parser `bevy_common_assets`
/// uses, for tests and tools that do not go through the asset server.
pub fn parse_tag_rows(csv_text: &str) -> Result<Vec<TagRow>, csv::Error> {
    csv::Reader::from_reader(csv_text.as_bytes())
        .deserialize()
        .collect()
}

// ANCHOR: spawn_signals
/// Spawns one entity per signal of `map`, mounted on the equipment its row
/// names (`equipment` finds it by name) and fed by `source`. Fails, and
/// spawns nothing, if a row names equipment that does not exist.
pub fn spawn_signals(
    commands: &mut Commands,
    map: &TagMap,
    equipment: impl Fn(&str) -> Option<Entity>,
    source: Entity,
) -> Result<Vec<Entity>, Problems> {
    let mut problems = Vec::new();
    let mut mounts = Vec::new();
    for (signal, station) in map.signals.iter().zip(&map.stations) {
        match equipment(station) {
            Some(entity) => mounts.push(entity),
            None => {
                problems.push(format!("`{}`: unknown station `{station}`", signal.tag))
            }
        }
    }
    if !problems.is_empty() {
        return Err(Problems(problems));
    }
    let entities = map
        .signals
        .iter()
        .zip(mounts)
        .map(|(signal, mount)| spawn_signal(commands, signal, mount, source))
        .collect();
    Ok(entities)
}

/// Spawns one signal entity: its description, a reading that has no value
/// yet, an `ActuatorCommand` if it is an actuator, mounted on `mount` and fed
/// by `source`.
pub fn spawn_signal(
    commands: &mut Commands,
    signal: &Signal,
    mount: Entity,
    source: Entity,
) -> Entity {
    let mut entity = commands.spawn((
        Name::new(signal.tag.clone()),
        signal.clone(),
        Reading::none(signal.value),
        MountedOn(mount),
        FedBy(source),
    ));
    if signal.is_actuator() {
        entity.insert(ActuatorCommand::default());
    }
    entity.id()
}
// ANCHOR_END: spawn_signals

/// Registers the tag map's file format: `*.tags.csv` files load as
/// `LoadedCsv<TagRow>` (Chapter 1's `CsvAssetPlugin`).
pub struct TagMapPlugin;

impl Plugin for TagMapPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(CsvAssetPlugin::<TagRow>::new(&["tags.csv"]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter_1_files_still_parse() {
        let text = "tag,station,kind,unit,address\n\
                    saw.part_present,Saw,sensor,bool,di:0\n\
                    mill.spindle_temp,Mill,sensor,degC,ir:100\n";
        let rows = parse_tag_rows(text).unwrap();
        assert_eq!(rows[1].scale, None);
        let map = TagMap::new(&rows).unwrap();
        assert_eq!(map.signals[0].value, ValueKind::Bool);
        assert_eq!(map.signals[1].scale, 1.0);
    }

    #[test]
    fn every_problem_is_reported() {
        let text = "tag,station,kind,unit,address,scale,offset,period_s,timeout_s,deadband,low,high\n\
                    a,S,sensor,bool,di:0,2,,,,,,\n\
                    b,S,actuator,degC,di:0,,,0,,,90,80\n";
        let problems = TagMap::new(&parse_tag_rows(text).unwrap()).unwrap_err();
        assert_eq!(
            problems.0,
            [
                "line 2 (`a`): scale, offset, deadband and limits need a number",
                "line 3 (`b`): address `di:0` used twice",
                "line 3 (`b`): period_s must be positive",
                "line 3 (`b`): low (90) must be below high (80)",
                "line 3 (`b`): an actuator needs timeout_s",
            ]
        );
    }

    #[test]
    fn a_row_on_unknown_equipment_spawns_nothing() {
        let text = "tag,station,kind,unit,address\n\
                    saw.part_present,Saw,sensor,bool,di:0\n\
                    mill.spindle_temp,Mill,sensor,degC,ir:100\n";
        let map = TagMap::new(&parse_tag_rows(text).unwrap()).unwrap();
        let mut world = World::new();
        let saw = world.spawn(Name::new("Saw")).id();
        let source = world.spawn_empty().id();
        let equipment = |name: &str| (name == "Saw").then_some(saw);

        let problems =
            spawn_signals(&mut world.commands(), &map, equipment, source).unwrap_err();
        assert_eq!(problems.0, ["`mill.spindle_temp`: unknown station `Mill`"]);
        world.flush();
        assert_eq!(world.query::<&Signal>().iter(&world).count(), 0);

        let every = |_: &str| Some(saw);
        let spawned =
            spawn_signals(&mut world.commands(), &map, every, source).unwrap();
        world.flush();
        let signals: Vec<_> = spawned.iter().map(|&e| world.get::<FedBy>(e)).collect();
        assert_eq!(signals, [Some(&FedBy(source)), Some(&FedBy(source))]);
    }
}
