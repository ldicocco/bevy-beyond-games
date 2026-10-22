//! From files that parse to a configuration that makes sense: the checks of
//! Volume 2, Chapter 1, ending in the core's `LineConfig`.
//!
//! Every problem is reported, not only the first, and each names the element
//! it is about, because the reader of the message is the person who edits
//! the files.

use std::collections::{HashMap, HashSet};
use std::fmt;

use bevy::prelude::*;
use twin2_core::prelude::{
    CellConfig, CellControl, ConveyorConfig, LineConfig, RuleRef, SignalProgram,
    StationConfig, VehiclesConfig, twin_tag_map,
};
/// The plant's tag map, as the signal layer checks and uses it: the twin's
/// standard signals with the plant's rows merged in (Volume 2, Chapter 6).
pub use twin2_signals::tags::TagMap;

use super::files::{FloorPosition, LayoutFile, LineFile, StationFile, TagRow};

/// Everything wrong with a plant's configuration, one sentence per problem.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Problems(pub Vec<String>);

impl Problems {
    fn push(&mut self, problem: impl Into<String>) {
        self.0.push(problem.into());
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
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

/// A plant whose files passed every check.
#[derive(Debug, Clone, PartialEq)]
pub struct Plant {
    pub line: LineConfig,
    pub tags: TagMap,
}

// ANCHOR: check_plant
/// Checks a plant's three files, alone and against each other, and builds
/// the core's `LineConfig`: stations in process order, placed where the
/// layout says, with the conveyors between them.
pub fn check_plant(
    line: &LineFile,
    layout: &LayoutFile,
    tags: &[TagRow],
) -> Result<Plant, Problems> {
    let mut problems = Problems::default();
    let order = check_line(line, &mut problems);
    let names: Vec<&str> = line.stations.iter().map(|s| s.name.as_str()).collect();
    check_layout(&names, layout, &mut problems);
    check_tags(&names, tags, &mut problems);
    let signal_program = match line.signal_program.as_deref() {
        None => SignalProgram::None,
        Some("builtin") => SignalProgram::Builtin,
        Some(other) => {
            problems.push(format!(
                "line: unknown signal_program `{other}`, expected `builtin`"
            ));
            SignalProgram::None
        }
    };
    let cell_control = match line.cell_control.as_deref() {
        None | Some("twin") => CellControl::Twin,
        Some("external") => CellControl::External,
        Some(other) => {
            problems.push(format!(
                "line: unknown cell_control `{other}`, expected `twin` or `external`"
            ));
            CellControl::Twin
        }
    };
    let cell = line.cell.map(|cell| CellConfig {
        transit_s: cell.transit_s,
        cycle_s: cell.cycle_s,
        cycle_cv: cell.cycle_cv,
        buffer: cell.buffer,
    });
    if let Some(cell) = cell
        && (cell.transit_s < 0.0
            || cell.cycle_s <= 0.0
            || cell.cycle_cv < 0.0
            || cell.buffer == 0)
    {
        problems.push(
            "cell: transit_s and cycle_cv must not be negative, cycle_s must be \
             positive, buffer at least 1",
        );
    }
    let vehicles = line.vehicles.map(|v| VehiclesConfig {
        fleet: v.fleet,
        tote_capacity: v.tote_capacity,
        dock_places: v.dock_places,
        distance_m: v.distance_m,
        transfer_s: v.transfer_s,
        pickup_s: v.pickup_s,
        round_trip_s: v.round_trip_s,
    });
    if let Some(v) = vehicles
        && (!(1..=3).contains(&v.fleet)
            || v.tote_capacity == 0
            || v.dock_places < 2
            || v.distance_m < 12.0
            || v.transfer_s < 0.0
            || v.pickup_s < 0.0
            || v.round_trip_s < v.pickup_s)
    {
        problems.push(
            "vehicles: fleet from 1 to 3, tote_capacity at least 1, dock_places at \
             least 2, distance_m at least 12, no negative times, round_trip_s at \
             least pickup_s",
        );
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    let stations = order
        .iter()
        .map(|&(s, _)| {
            let station = &line.stations[s];
            let at = layout.stations[&station.name];
            station_config(station).at(at.x, at.z)
        })
        .collect();
    let conveyors = order
        .iter()
        .filter_map(|&(_, outfeed)| outfeed)
        .map(|c| ConveyorConfig {
            capacity: line.conveyors[c].capacity,
            transit_s: line.conveyors[c].transit_s,
        })
        .collect();
    let line = LineConfig {
        name: line.name.clone(),
        seed: line.seed,
        step_s: line.step_s,
        stations,
        conveyors,
        initial_parts_per_conveyor: line.initial_parts_per_conveyor,
        station_size_m: Vec3::from_array(layout.station_size_m),
        due_window_min: line.due_window_min,
        signal_program,
        cell,
        cell_control,
        vehicles,
    };
    // The twin's standard signals, with the plant's rows merged in.
    let tags = twin_tag_map(&line, tags).map_err(|signals| {
        Problems(
            signals
                .0
                .into_iter()
                .map(|p| format!("tags: {p}"))
                .collect(),
        )
    })?;
    Ok(Plant { line, tags })
}

/// The file's units are the ones people write; `StationConfig::new` turns
/// hours and minutes into the seconds the simulation uses.
fn station_config(station: &StationFile) -> StationConfig {
    StationConfig::new(
        &station.name,
        station.mean_cycle_s,
        station.cycle_cv,
        station.mtbf_h,
        station.mttr_min,
        station.scrap_rate,
    )
    .wearing(
        station.wear_shape.unwrap_or(1.0),
        station.service_min.unwrap_or(30.0),
    )
    .ruled_by(
        station.dispatch.as_deref().unwrap_or("fifo"),
        station.service.as_deref().unwrap_or("run_to_failure"),
    )
}
// ANCHOR_END: check_plant

/// Checks the line alone, and returns its process order as
/// `(station index, index of its outfeed conveyor)` pairs.
fn check_line(file: &LineFile, problems: &mut Problems) -> Vec<(usize, Option<usize>)> {
    let before = problems.0.len();
    let mut report = |problem: String| problems.push(format!("line: {problem}"));
    if file.stations.is_empty() {
        report("a line needs at least one station".to_string());
    }
    if !is_positive(file.step_s as f32) {
        report(format!("step_s must be positive, found {}", file.step_s));
    }
    let mut names = HashSet::new();
    for station in &file.stations {
        if !names.insert(station.name.as_str()) {
            report(format!("station `{}` is defined twice", station.name));
        }
        let at = format!("station `{}`", station.name);
        for (key, value) in [
            ("mean_cycle_s", station.mean_cycle_s),
            ("mtbf_h", station.mtbf_h),
            ("mttr_min", station.mttr_min),
        ] {
            if !is_positive(value) {
                report(format!("{at}: {key} must be positive, found {value}"));
            }
        }
        if station.cycle_cv.is_nan() || station.cycle_cv < 0.0 {
            report(format!("{at}: cycle_cv must not be negative"));
        }
        if !(0.0..1.0).contains(&station.scrap_rate) {
            report(format!("{at}: scrap_rate must be in [0, 1)"));
        }
        // The rules and wear of Volume 2, Chapter 4.
        if let Some(name) = &station.dispatch
            && let Err(problem) = RuleRef::dispatch(name)
        {
            report(format!("{at}: dispatch: {problem}"));
        }
        if let Some(name) = &station.service
            && let Err(problem) = RuleRef::service(name)
        {
            report(format!("{at}: service: {problem}"));
        }
        for (key, value) in [
            ("wear_shape", station.wear_shape),
            ("service_min", station.service_min),
        ] {
            if let Some(value) = value
                && !is_positive(value)
            {
                report(format!("{at}: {key} must be positive, found {value}"));
            }
        }
    }
    if let Some([from, to]) = file.due_window_min
        && !(from >= 0.0 && to >= from)
    {
        report(format!(
            "due_window_min must be [from, to] with 0 <= from <= to, found [{from}, {to}]"
        ));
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
                report(format!("{at}: unknown station `{end}`"));
            }
        }
        if conveyor.capacity == 0 {
            report(format!("{at}: capacity must be at least 1"));
        }
        if !is_positive(conveyor.transit_s) {
            report(format!("{at}: transit_s must be positive"));
        }
    }
    // Only look for one line through stations that all exist.
    if problems.0.len() > before {
        return Vec::new();
    }
    process_order(file, problems)
}

/// TOML can write `nan`, which fails every comparison: written this way,
/// the check rejects it.
fn is_positive(value: f32) -> bool {
    value > 0.0
}

/// Follows the conveyors from the one station that has no infeed.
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
    let before = problems.0.len();
    for (c, conveyor) in file.conveyors.iter().enumerate() {
        let (from, to) = (index[conveyor.from.as_str()], index[conveyor.to.as_str()]);
        if outfeed[from].replace(c).is_some() {
            problems.push(format!(
                "line: station `{}` has two outgoing conveyors",
                conveyor.from
            ));
        }
        if std::mem::replace(&mut has_infeed[to], true) {
            problems.push(format!(
                "line: station `{}` has two incoming conveyors",
                conveyor.to
            ));
        }
    }
    if problems.0.len() > before {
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
            "line: the conveyors do not form one line (stations without an incoming \
             conveyor: {})",
            if names.is_empty() {
                "none".to_string()
            } else {
                names.join(", ")
            }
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
        problems.push(format!(
            "line: not connected to the line: {}",
            rest.join(", ")
        ));
    }
    order
}

fn check_layout(stations: &[&str], layout: &LayoutFile, problems: &mut Problems) {
    let [width, height, depth] = layout.station_size_m;
    if ![width, height, depth].into_iter().all(is_positive) {
        problems
            .push("layout: station_size_m must be positive in all three directions");
    }
    for station in stations {
        if !layout.stations.contains_key(*station) {
            problems.push(format!("layout: station `{station}` has no position"));
        }
    }
    let mut placed: Vec<(&String, FloorPosition)> = Vec::new();
    for (name, position) in &layout.stations {
        if !stations.contains(&name.as_str()) {
            problems.push(format!("layout: position for unknown station `{name}`"));
        }
        // Two boxes of the same size overlap if they are closer than one
        // size in both directions.
        for (other, at) in &placed {
            let (dx, dz) = (position.x - at.x, position.z - at.z);
            if dx.abs() < width && dz.abs() < depth {
                problems
                    .push(format!("layout: stations `{other}` and `{name}` overlap"));
            }
        }
        placed.push((name, *position));
    }
}

fn check_tags(stations: &[&str], tags: &[TagRow], problems: &mut Problems) {
    let mut tag_lines: HashMap<&str, usize> = HashMap::new();
    let mut addresses: HashMap<&str, &str> = HashMap::new();
    for (row, tag) in tags.iter().enumerate() {
        // Line 1 of the file is the header, so row 0 is on line 2.
        let at = format!("tags: line {} (`{}`)", row + 2, tag.tag);
        if let Some(first) = tag_lines.insert(&tag.tag, row) {
            problems.push(format!("{at}: tag already defined on line {}", first + 2));
        }
        if !stations.contains(&tag.station.as_str()) {
            problems.push(format!("{at}: unknown station `{}`", tag.station));
        }
        if let Some(owner) = addresses.insert(&tag.address, &tag.tag) {
            problems.push(format!(
                "{at}: address `{}` is already used by `{owner}`",
                tag.address
            ));
        }
    }
}
