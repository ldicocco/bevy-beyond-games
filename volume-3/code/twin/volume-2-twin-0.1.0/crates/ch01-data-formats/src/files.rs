//! The configuration files of a plant, as Rust types.
//!
//! These types describe what a file *says*: names and numbers, in the units
//! the people who edit the files use. Deserializing one checks its shape (the
//! keys, their types, nothing missing, nothing unknown) and nothing else.
//! Whether the values make sense is checked in `plant.rs`.

use std::collections::BTreeMap;

use bevy::asset::ReflectAsset;
use bevy::prelude::*;
use bevy_common_assets::csv::CsvAssetPlugin;
use bevy_common_assets::toml::TomlAssetPlugin;
use serde::Deserialize;

// ANCHOR: line_file
/// A production line as its file describes it.
#[derive(Asset, Reflect, Deserialize, Debug, Clone, PartialEq)]
#[reflect(Asset)]
#[serde(deny_unknown_fields)]
pub struct LineFile {
    pub name: String,
    /// Master seed of the stations' random streams.
    pub seed: u64,
    /// Parts already waiting on each conveyor when a run starts.
    #[serde(default)]
    pub initial_parts_per_conveyor: usize,
    pub stations: Vec<StationFile>,
    pub conveyors: Vec<ConveyorFile>,
}

/// One station, with the parameters of Volume 1's `StationConfig::new`.
#[derive(Reflect, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct StationFile {
    pub name: String,
    /// Mean processing time per part, in seconds.
    pub mean_cycle_s: f32,
    /// Coefficient of variation of the processing time.
    pub cycle_cv: f32,
    /// Mean operating time between failures, in hours.
    pub mtbf_h: f32,
    /// Mean time to repair, in minutes.
    pub mttr_min: f32,
    /// Share of the parts that fail the quality check. Optional: 0 if absent.
    #[serde(default)]
    pub scrap_rate: f32,
}

/// A conveyor from one station to another, both named as in `stations`.
#[derive(Reflect, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ConveyorFile {
    pub from: String,
    pub to: String,
    /// How many parts fit on the belt.
    pub capacity: usize,
    /// Time a part needs from one end to the other, in seconds.
    pub transit_s: f32,
}
// ANCHOR_END: line_file

// ANCHOR: layout_file
/// Where the stations of a line stand in the hall, in meters: `x` runs
/// along the hall, `z` across it. The 3D view, physics and other views all
/// place the line from this one file.
#[derive(Asset, Reflect, Deserialize, Debug, Clone, PartialEq)]
#[reflect(Asset)]
#[serde(deny_unknown_fields)]
pub struct LayoutFile {
    /// Width (along `x`), height and depth (along `z`) of a station.
    pub station_size_m: [f32; 3],
    /// The center of each station on the floor, by station name.
    pub stations: BTreeMap<String, FloorPosition>,
}

#[derive(Reflect, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FloorPosition {
    pub x: f32,
    pub z: f32,
}
// ANCHOR_END: layout_file

// ANCHOR: tag_row
/// One row of a tag map: a signal of a station and its external address.
/// `CsvAssetPlugin` requires the row type to be an `Asset`, although only
/// the whole file, a `LoadedCsv<TagRow>`, is ever stored as one.
#[derive(Asset, TypePath, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TagRow {
    /// The signal's name, unique in the plant: `mill.spindle_temp`.
    pub tag: String,
    /// The station the sensor or actuator belongs to.
    pub station: String,
    pub kind: SignalKind,
    /// Engineering unit of the value: `degC`, `rpm`, `bool`.
    pub unit: String,
    /// Where a device publishes or expects the value (Chapters 6 and 13).
    pub address: String,
}

#[derive(Reflect, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum SignalKind {
    /// Reports a value: a temperature, a light barrier, a speed.
    Sensor,
    /// Accepts a command: a motor, a heater, a gate.
    Actuator,
}
// ANCHOR_END: tag_row

// ANCHOR: plugin
/// The twin's file formats: TOML for the line and its layout, CSV for the
/// tag map. The double extensions keep the two TOML types apart.
pub struct PlantFilesPlugin;

impl Plugin for PlantFilesPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            TomlAssetPlugin::<LineFile>::new(&["line.toml"]),
            TomlAssetPlugin::<LayoutFile>::new(&["layout.toml"]),
            CsvAssetPlugin::<TagRow>::new(&["tags.csv"]),
        ));
    }
}
// ANCHOR_END: plugin
