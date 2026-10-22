//! The configuration files of a plant, as Rust types: what a file says,
//! checked only for its shape. `check.rs` checks what it means.
//!
//! These are the file types of Volume 2, Chapter 1 (`ch01-data-formats`),
//! with one addition: the line may set the simulation step, `step_s`.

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
    /// Length of one simulation step, in simulated seconds (default 0.5).
    #[serde(default = "default_step_s")]
    pub step_s: f64,
    /// Parts already waiting on each conveyor when a run starts.
    #[serde(default)]
    pub initial_parts_per_conveyor: usize,
    /// Parts are due between this many minutes after their release: `[from,
    /// to]`. Optional: no due dates if absent (Volume 2, Chapter 4).
    #[serde(default)]
    pub due_window_min: Option<[f32; 2]>,
    /// Who drives the signals of the stations whose rules are `external`:
    /// `builtin`, the twin's own program, or nobody inside the twin if absent
    /// (a controller outside writes them; Volume 2, Chapter 6).
    #[serde(default)]
    pub signal_program: Option<String>,
    pub stations: Vec<StationFile>,
    pub conveyors: Vec<ConveyorFile>,
    /// The cell after the line, for the discrete mode (Volume 2, Chapter
    /// 11). Optional: finished parts leave the line if absent.
    #[serde(default)]
    pub cell: Option<CellFile>,
    /// Who runs the physical mode's robot cell: `twin` (the default) or
    /// `external`, a controller outside the twin (Volume 2, Chapter 19).
    #[serde(default)]
    pub cell_control: Option<String>,
    /// Totes and the vehicles that carry them to a warehouse (Volume 2,
    /// Chapter 12). Optional: packed parts leave the line if absent.
    #[serde(default)]
    pub vehicles: Option<VehiclesFile>,
}

fn default_step_s() -> f64 {
    0.5
}
// ANCHOR_END: line_file

/// One station, with the parameters of `StationConfig::new`.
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
    // ANCHOR: station_rules
    /// The rule that picks the next part from the infeed: `fifo` (the
    /// default), `spt`, `edd`, `mdd`, a rule file such as `rules/edd.rhai`,
    /// or `external` (Volume 2, Chapter 4).
    #[serde(default)]
    pub dispatch: Option<String>,
    /// The rule that decides when to stop for preventive maintenance:
    /// `run_to_failure` (the default), `every_hours(N)`, a rule file, or
    /// `external`.
    #[serde(default)]
    pub service: Option<String>,
    /// 1 (the default): failures at a constant rate, as in Volume 1. Above
    /// 1: failures that come with age, the Weibull shape.
    #[serde(default)]
    pub wear_shape: Option<f32>,
    /// How long a preventive service takes, in minutes (default 30).
    #[serde(default)]
    pub service_min: Option<f32>,
    // ANCHOR_END: station_rules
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

/// The cell after the line: `twin2-calibrate` measures it in the physical
/// mode and writes this table.
#[derive(Reflect, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CellFile {
    /// How long a finished part rides the exit belt, in seconds.
    pub transit_s: f32,
    /// Mean time the cell needs per part, in seconds.
    pub cycle_s: f32,
    /// Coefficient of variation of that time.
    pub cycle_cv: f32,
    /// Finished parts that may wait for the cell.
    pub buffer: u32,
}

// ANCHOR: vehicles_file
/// The vehicles after the line. The discrete mode's trip times come from
/// the physical mode, which reports them (`twin2-headless --physical`).
#[derive(Reflect, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct VehiclesFile {
    /// Vehicles in the fleet.
    pub fleet: u32,
    /// Parts a tote holds.
    pub tote_capacity: u32,
    /// Places for totes at the dock, the one being filled included.
    pub dock_places: u32,
    /// From the dock to the warehouse, in meters.
    pub distance_m: f32,
    /// Seconds to move a tote onto or off a vehicle.
    pub transfer_s: f32,
    /// The discrete mode's trip: seconds from sending a vehicle until it
    /// takes the tote, and until it is free again.
    pub pickup_s: f32,
    pub round_trip_s: f32,
}
// ANCHOR_END: vehicles_file

/// Where the stations of a line stand in the hall, in meters: `x` runs
/// along the hall, `z` across it.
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

pub use twin2_signals::SignalKind;
/// One row of the tag map is the signal layer's (Volume 2, Chapter 6):
/// Chapter 1's five columns, and the optional ones that the signal layer
/// added (scaling, period, timeout, deadband, limits).
pub use twin2_signals::tags::TagRow;

/// The twin's file formats: TOML for the line and its layout, CSV for the
/// tag map. The double extensions keep the two TOML types apart, also for
/// the untyped loads of `bevy_asset_loader`.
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
