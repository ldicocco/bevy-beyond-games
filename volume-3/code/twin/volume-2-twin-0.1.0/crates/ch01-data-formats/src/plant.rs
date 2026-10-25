//! From files that parse to a configuration that makes sense.
//!
//! Serde checked the shape of each file. The checks here are about meaning:
//! numbers in range, names that refer to something, conveyors that form one
//! line, a position for every station, no two signals on one address. Every
//! problem is reported, not only the first, and each names the element it is
//! about, because the reader of the message is the person who edits the file.

use std::collections::{HashMap, HashSet};
use std::fmt;

use bevy::prelude::*;

use crate::files::{
    ConveyorFile, FloorPosition, LayoutFile, LineFile, StationFile, TagRow,
};

/// Everything wrong with a configuration, one sentence per problem.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Problems(pub Vec<String>);

impl Problems {
    fn push(&mut self, problem: impl Into<String>) {
        self.0.push(problem.into());
    }

    /// Adds the problems of another file, each prefixed with the file's role.
    fn absorb(&mut self, role: &str, other: Problems) {
        self.0.extend(
            other
                .0
                .into_iter()
                .map(|problem| format!("{role}: {problem}")),
        );
    }

    fn into_result<T>(self, value: impl FnOnce() -> T) -> Result<T, Problems> {
        if self.0.is_empty() {
            Ok(value())
        } else {
            Err(self)
        }
    }
}

impl fmt::Display for Problems {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for problem in &self.0 {
            writeln!(f, "  {problem}")?;
        }
        Ok(())
    }
}

// ANCHOR: line_config
/// A line that passed every check. Unlike the file, it is ordered: the
/// stations in process order, and `conveyors[i]` runs from `stations[i]` to
/// `stations[i + 1]`.
#[derive(Debug, Clone, PartialEq)]
pub struct LineConfig {
    pub name: String,
    pub seed: u64,
    pub initial_parts_per_conveyor: usize,
    pub stations: Vec<StationFile>,
    pub conveyors: Vec<ConveyorFile>,
}

impl LineConfig {
    pub fn check(file: &LineFile) -> Result<LineConfig, Problems> {
        let mut problems = Problems::default();
        if file.stations.is_empty() {
            problems.push("a line needs at least one station");
        }
        let mut names = HashSet::new();
        for station in &file.stations {
            if !names.insert(station.name.as_str()) {
                problems.push(format!("station `{}` is defined twice", station.name));
            }
            check_station(station, &mut problems);
        }
        for (index, conveyor) in file.conveyors.iter().enumerate() {
            let at = format!(
                "conveyor {} ({} -> {})",
                index + 1,
                conveyor.from,
                conveyor.to
            );
            for end in [&conveyor.from, &conveyor.to] {
                if !names.contains(end.as_str()) {
                    problems.push(format!("{at}: unknown station `{end}`"));
                }
            }
            if conveyor.capacity == 0 {
                problems.push(format!("{at}: capacity must be at least 1"));
            }
            if !is_positive(conveyor.transit_s) {
                problems.push(format!("{at}: transit_s must be positive"));
            }
        }
        // Only look for one line through stations that all exist.
        let order = if problems.0.is_empty() {
            process_order(file, &mut problems)
        } else {
            Vec::new()
        };
        problems.into_result(|| LineConfig {
            name: file.name.clone(),
            seed: file.seed,
            initial_parts_per_conveyor: file.initial_parts_per_conveyor,
            stations: order
                .iter()
                .map(|&(s, _)| file.stations[s].clone())
                .collect(),
            conveyors: order
                .iter()
                .filter_map(|&(_, c)| c.map(|c| file.conveyors[c].clone()))
                .collect(),
        })
    }
}
// ANCHOR_END: line_config

fn check_station(station: &StationFile, problems: &mut Problems) {
    let at = format!("station `{}`", station.name);
    let positive = [
        ("mean_cycle_s", station.mean_cycle_s),
        ("mtbf_h", station.mtbf_h),
        ("mttr_min", station.mttr_min),
    ];
    for (key, value) in positive {
        if !is_positive(value) {
            problems.push(format!("{at}: {key} must be positive, found {value}"));
        }
    }
    if station.cycle_cv.is_nan() || station.cycle_cv < 0.0 {
        problems.push(format!("{at}: cycle_cv must not be negative"));
    }
    if !(0.0..1.0).contains(&station.scrap_rate) {
        problems.push(format!("{at}: scrap_rate must be in [0, 1)"));
    }
}

/// TOML even has a literal for NaN (`nan`), and NaN fails every comparison:
/// `value <= 0.0` alone would let it through.
fn is_positive(value: f32) -> bool {
    value > 0.0
}

/// Follows the conveyors from the one station that has no infeed. Returns
/// `(station index, index of its outfeed conveyor)` in process order.
fn process_order(
    file: &LineFile,
    problems: &mut Problems,
) -> Vec<(usize, Option<usize>)> {
    let index: HashMap<&str, usize> = file
        .stations
        .iter()
        .enumerate()
        .map(|(i, station)| (station.name.as_str(), i))
        .collect();
    let mut outfeed = vec![None; file.stations.len()];
    let mut has_infeed = vec![false; file.stations.len()];
    for (c, conveyor) in file.conveyors.iter().enumerate() {
        let (from, to) = (index[conveyor.from.as_str()], index[conveyor.to.as_str()]);
        if outfeed[from].replace(c).is_some() {
            problems.push(format!(
                "station `{}` has two outgoing conveyors",
                conveyor.from
            ));
        }
        if std::mem::replace(&mut has_infeed[to], true) {
            problems.push(format!(
                "station `{}` has two incoming conveyors",
                conveyor.to
            ));
        }
    }
    if !problems.0.is_empty() {
        return Vec::new();
    }
    let heads: Vec<usize> = (0..file.stations.len())
        .filter(|&s| !has_infeed[s])
        .collect();
    if heads.len() != 1 {
        let names: Vec<&str> = heads
            .iter()
            .map(|&s| file.stations[s].name.as_str())
            .collect();
        problems.push(format!(
            "the conveyors do not form one line (stations without an incoming conveyor: {})",
            if names.is_empty() { "none".to_string() } else { names.join(", ") }
        ));
        return Vec::new();
    }
    let mut order = Vec::new();
    let mut station = Some(heads[0]);
    while let Some(s) = station {
        order.push((s, outfeed[s]));
        station = outfeed[s].map(|c| index[file.conveyors[c].to.as_str()]);
    }
    if order.len() < file.stations.len() {
        let on_line: HashSet<usize> = order.iter().map(|&(s, _)| s).collect();
        let rest: Vec<&str> = (0..file.stations.len())
            .filter(|s| !on_line.contains(s))
            .map(|s| file.stations[s].name.as_str())
            .collect();
        problems.push(format!("not connected to the line: {}", rest.join(", ")));
    }
    order
}

// ANCHOR: plant_config
/// A plant whose three files passed their own checks and agree with each
/// other. This, not the files, is what the rest of the application reads.
#[derive(Debug, Clone, PartialEq)]
pub struct PlantConfig {
    pub line: LineConfig,
    pub station_size_m: Vec3,
    /// The floor position of `line.stations[i]`, in meters.
    pub positions: Vec<FloorPosition>,
    pub tags: Vec<TagRow>,
}

impl PlantConfig {
    pub fn check(
        line: &LineFile,
        layout: &LayoutFile,
        tags: &[TagRow],
    ) -> Result<PlantConfig, Problems> {
        let mut problems = Problems::default();
        let line = LineConfig::check(line).unwrap_or_else(|errors| {
            problems.absorb("line", errors);
            LineConfig::check_names_only(line)
        });
        problems.absorb("layout", check_layout(&line, layout));
        problems.absorb("tags", check_tags(&line, tags));
        problems.into_result(|| PlantConfig {
            positions: line
                .stations
                .iter()
                .map(|station| layout.stations[&station.name])
                .collect(),
            station_size_m: Vec3::from_array(layout.station_size_m),
            tags: tags.to_vec(),
            line,
        })
    }
}
// ANCHOR_END: plant_config

impl LineConfig {
    /// The stations of a line that failed its checks, in file order, so the
    /// other files can still be checked against its names.
    fn check_names_only(file: &LineFile) -> LineConfig {
        LineConfig {
            name: file.name.clone(),
            seed: file.seed,
            initial_parts_per_conveyor: file.initial_parts_per_conveyor,
            stations: file.stations.clone(),
            conveyors: Vec::new(),
        }
    }
}

// ANCHOR: cross_checks
fn check_layout(line: &LineConfig, layout: &LayoutFile) -> Problems {
    let mut problems = Problems::default();
    let [width, height, depth] = layout.station_size_m;
    if ![width, height, depth].into_iter().all(is_positive) {
        problems.push("station_size_m must be positive in all three directions");
    }
    for station in &line.stations {
        if !layout.stations.contains_key(&station.name) {
            problems.push(format!("station `{}` has no position", station.name));
        }
    }
    let names: HashSet<&str> = line.stations.iter().map(|s| s.name.as_str()).collect();
    let mut placed: Vec<(&String, FloorPosition)> = Vec::new();
    for (name, position) in &layout.stations {
        if !names.contains(name.as_str()) {
            problems.push(format!("position for unknown station `{name}`"));
        }
        // Two boxes of the same size overlap if they are closer than one
        // size in both directions.
        for (other, at) in &placed {
            let (dx, dz) = (position.x - at.x, position.z - at.z);
            if dx.abs() < width && dz.abs() < depth {
                problems.push(format!("stations `{other}` and `{name}` overlap"));
            }
        }
        placed.push((name, *position));
    }
    problems
}

fn check_tags(line: &LineConfig, tags: &[TagRow]) -> Problems {
    let mut problems = Problems::default();
    let stations: HashSet<&str> =
        line.stations.iter().map(|s| s.name.as_str()).collect();
    let mut tag_rows: HashMap<&str, usize> = HashMap::new();
    let mut addresses: HashMap<&str, &str> = HashMap::new();
    for (row, tag) in tags.iter().enumerate() {
        // Line 1 of the file is the header, so row 0 is on line 2.
        let at = format!("line {} (`{}`)", row + 2, tag.tag);
        if let Some(first) = tag_rows.insert(&tag.tag, row) {
            problems.push(format!("{at}: tag already defined on line {}", first + 2));
        }
        if !stations.contains(tag.station.as_str()) {
            problems.push(format!("{at}: unknown station `{}`", tag.station));
        }
        if let Some(owner) = addresses.insert(&tag.address, &tag.tag) {
            problems.push(format!(
                "{at}: address `{}` is already used by `{owner}`",
                tag.address
            ));
        }
    }
    problems
}
// ANCHOR_END: cross_checks

// ANCHOR: compare
/// How a new configuration differs from the one the line runs with.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Values the simulation reads every step: apply them to the running
    /// line, and the run continues.
    Parameters(Vec<String>),
    /// What the line is made of, or values read only when it is built: the
    /// line must be built again, and a new run starts.
    Structure(Vec<String>),
}

/// Compares two valid configurations element by element, matching
/// elements by the names they have in the files.
pub fn compare(old: &PlantConfig, new: &PlantConfig) -> Option<Change> {
    let names = |config: &PlantConfig| -> Vec<String> {
        config
            .line
            .stations
            .iter()
            .map(|s| s.name.clone())
            .collect()
    };
    let belts = |config: &PlantConfig| -> Vec<String> {
        let belt = |c: &ConveyorFile| format!("{} -> {}", c.from, c.to);
        config.line.conveyors.iter().map(belt).collect()
    };
    let mut structure = Vec::new();
    list_differences("station", &names(old), &names(new), &mut structure);
    list_differences("conveyor", &belts(old), &belts(new), &mut structure);
    if old.line.seed != new.line.seed {
        structure.push(format!("seed {} -> {}", old.line.seed, new.line.seed));
    }
    if old.line.initial_parts_per_conveyor != new.line.initial_parts_per_conveyor {
        structure.push("initial_parts_per_conveyor changed".to_string());
    }
    if !structure.is_empty() {
        return Some(Change::Structure(structure));
    }
    // Same stations and conveyors in the same order: compare them pairwise.
    let mut parameters = Vec::new();
    for (a, b) in old.line.stations.iter().zip(&new.line.stations) {
        let fields = [
            ("mean_cycle_s", a.mean_cycle_s, b.mean_cycle_s),
            ("cycle_cv", a.cycle_cv, b.cycle_cv),
            ("mtbf_h", a.mtbf_h, b.mtbf_h),
            ("mttr_min", a.mttr_min, b.mttr_min),
            ("scrap_rate", a.scrap_rate, b.scrap_rate),
        ];
        for (key, before, after) in fields {
            if before != after {
                parameters.push(format!("{}.{key} {before} -> {after}", b.name));
            }
        }
    }
    for (a, b) in old.line.conveyors.iter().zip(&new.line.conveyors) {
        if (a.capacity, a.transit_s) != (b.capacity, b.transit_s) {
            parameters.push(format!(
                "conveyor {} -> {}: capacity or transit_s",
                b.from, b.to
            ));
        }
    }
    let stations = new.line.stations.iter();
    for ((a, b), station) in old.positions.iter().zip(&new.positions).zip(stations) {
        if a != b {
            parameters.push(format!(
                "{} moved to x = {}, z = {}",
                station.name, b.x, b.z
            ));
        }
    }
    if old.station_size_m != new.station_size_m {
        parameters.push("station_size_m changed".to_string());
    }
    if old.tags != new.tags {
        parameters.push(format!(
            "tag map: {} -> {} tags",
            old.tags.len(),
            new.tags.len()
        ));
    }
    (!parameters.is_empty()).then_some(Change::Parameters(parameters))
}
// ANCHOR_END: compare

/// Lists the names that one list has and the other has not, or notes that
/// the same names come in a different order.
fn list_differences(kind: &str, old: &[String], new: &[String], out: &mut Vec<String>) {
    let removed = old.iter().filter(|name| !new.contains(name));
    let added = new.iter().filter(|name| !old.contains(name));
    let before = out.len();
    out.extend(removed.map(|name| format!("- {kind} {name}")));
    out.extend(added.map(|name| format!("+ {kind} {name}")));
    if out.len() == before && old != new {
        out.push(format!("{kind}s reordered"));
    }
}
