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

impl std::error::Error for Problems {}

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
    // Written as what must hold, so that NaN fails it, as in `check_line`.
    if let Some(cell) = cell
        && !(is_non_negative(cell.transit_s)
            && is_positive(cell.cycle_s)
            && is_non_negative(cell.cycle_cv)
            && cell.buffer > 0)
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
        && !((1..=3).contains(&v.fleet)
            && v.tote_capacity > 0
            && v.dock_places >= 2
            && v.distance_m >= 12.0
            && is_non_negative(v.transfer_s)
            && is_non_negative(v.pickup_s)
            && v.round_trip_s >= v.pickup_s)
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
    if !is_positive(file.step_s) {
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
        if !is_non_negative(station.cycle_cv) {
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
/// the check rejects it. Any float: the line's step is an `f64`, checked
/// without a lossy cast to `f32`.
fn is_positive(value: impl Into<f64>) -> bool {
    value.into() > 0.0
}

/// Zero or more; NaN fails this check too.
fn is_non_negative(value: impl Into<f64>) -> bool {
    value.into() >= 0.0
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
    let [head] = heads[..] else {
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
    };
    let mut order = Vec::new();
    let mut station = Some(head);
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
    let mut placed: Vec<(&str, FloorPosition)> = Vec::new();
    for (name, position) in &layout.stations {
        if !stations.contains(&name.as_str()) {
            problems.push(format!("layout: position for unknown station `{name}`"));
        }
        // TOML can write `nan` and `inf`.
        if !(position.x.is_finite() && position.z.is_finite()) {
            problems.push(format!(
                "layout: station `{name}` must have finite coordinates, found x = {}, \
                 z = {}",
                position.x, position.z
            ));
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
        placed.push((name.as_str(), *position));
    }
}

fn check_tags(stations: &[&str], tags: &[TagRow], problems: &mut Problems) {
    // The row that first used each tag name and each address.
    let mut tag_rows: HashMap<&str, usize> = HashMap::new();
    let mut address_rows: HashMap<&str, usize> = HashMap::new();
    for (row, tag) in tags.iter().enumerate() {
        // Line 1 of the file is the header, so row 0 is on line 2.
        let at = format!("tags: line {} (`{}`)", row + 2, tag.tag);
        let first = *tag_rows.entry(&tag.tag).or_insert(row);
        if first != row {
            problems.push(format!("{at}: tag already defined on line {}", first + 2));
        }
        if !stations.contains(&tag.station.as_str()) {
            problems.push(format!("{at}: unknown station `{}`", tag.station));
        }
        let owner = *address_rows.entry(&tag.address).or_insert(row);
        if owner != row {
            problems.push(format!(
                "{at}: address `{}` is already used by `{}`",
                tag.address, tags[owner].tag
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::files::{CellFile, ConveyorFile, SignalKind, VehiclesFile};
    use super::*;

    /// A line of three stations, written out of process order, with its
    /// conveyors also out of order.
    const LINE: &str = r#"
        name = "test line"
        seed = 7
        conveyors = [
            { from = "B", to = "C", capacity = 2, transit_s = 5.0 },
            { from = "A", to = "B", capacity = 3, transit_s = 10.0 },
        ]
        [[stations]]
        name = "C"
        mean_cycle_s = 30.0
        cycle_cv = 0.1
        mtbf_h = 2.0
        mttr_min = 5.0
        [[stations]]
        name = "A"
        mean_cycle_s = 20.0
        cycle_cv = 0.1
        mtbf_h = 2.0
        mttr_min = 5.0
        dispatch = "edd"
        [[stations]]
        name = "B"
        mean_cycle_s = 25.0
        cycle_cv = 0.1
        mtbf_h = 2.0
        mttr_min = 5.0
    "#;

    const LAYOUT: &str = r#"
        station_size_m = [2.0, 1.5, 2.0]
        [stations]
        A = { x = 0.0, z = 0.0 }
        B = { x = 4.0, z = 0.0 }
        C = { x = 8.0, z = 0.0 }
    "#;

    fn files() -> (LineFile, LayoutFile) {
        (
            toml::from_str(LINE).unwrap(),
            toml::from_str(LAYOUT).unwrap(),
        )
    }

    fn problems(line: &LineFile, layout: &LayoutFile, tags: &[TagRow]) -> Vec<String> {
        check_plant(line, layout, tags).unwrap_err().0
    }

    fn conveyor(from: &str, to: &str) -> ConveyorFile {
        ConveyorFile {
            from: from.to_string(),
            to: to.to_string(),
            capacity: 1,
            transit_s: 1.0,
        }
    }

    #[test]
    fn the_stations_come_in_process_order_with_their_conveyors() {
        let (line, layout) = files();
        let plant = check_plant(&line, &layout, &[]).unwrap();
        let names: Vec<&str> = plant
            .line
            .stations
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(names, ["A", "B", "C"]);
        // The conveyor into station i is conveyor i - 1.
        let capacities: Vec<usize> =
            plant.line.conveyors.iter().map(|c| c.capacity).collect();
        assert_eq!(capacities, [3, 2]);
        assert_eq!(plant.line.stations[1].position, Vec2::new(4.0, 0.0));
        assert_eq!(plant.line.stations[0].rules.dispatch, "edd");
        assert_eq!(plant.line.stations[1].rules.dispatch, "fifo");
        assert_eq!(plant.line.stations[1].rules.service, "run_to_failure");
        assert_eq!(plant.line.step_s, 0.5);
    }

    #[test]
    fn every_problem_of_the_line_is_reported_at_once() {
        let (mut line, layout) = files();
        line.step_s = f64::NAN;
        line.stations[0].cycle_cv = -0.1;
        line.stations[1].scrap_rate = 1.0;
        line.stations[1].dispatch = Some("lifo".to_string());
        line.stations[2].mtbf_h = 0.0;
        line.stations[2].wear_shape = Some(0.0);
        line.conveyors[0].capacity = 0;
        line.conveyors.push(conveyor("C", "D"));
        assert_eq!(
            problems(&line, &layout, &[]),
            [
                "line: step_s must be positive, found NaN",
                "line: station `C`: cycle_cv must not be negative",
                "line: station `A`: scrap_rate must be in [0, 1)",
                "line: station `A`: dispatch: unknown rule `lifo`: expected one of \
                 fifo, spt, edd, mdd, a rule file (`.rn` or `.lua`) or `external`",
                "line: station `B`: mtbf_h must be positive, found 0",
                "line: station `B`: wear_shape must be positive, found 0",
                "line: conveyor 1 (B -> C): capacity must be at least 1",
                "line: conveyor 3 (C -> D): unknown station `D`",
            ]
        );
    }

    #[test]
    fn conveyors_must_make_one_line() {
        let (mut line, layout) = files();
        line.conveyors.push(conveyor("A", "C"));
        assert_eq!(
            problems(&line, &layout, &[]),
            [
                "line: station `A` has two outgoing conveyors",
                "line: station `C` has two incoming conveyors",
            ]
        );
        // A circle has no first station.
        line.conveyors =
            vec![conveyor("A", "B"), conveyor("B", "C"), conveyor("C", "A")];
        assert_eq!(
            problems(&line, &layout, &[]),
            [
                "line: the conveyors do not form one line (stations without an \
                 incoming conveyor: none)"
            ]
        );
        // Two lines have two.
        line.conveyors = vec![conveyor("A", "B")];
        assert_eq!(
            problems(&line, &layout, &[]),
            [
                "line: the conveyors do not form one line (stations without an \
                 incoming conveyor: C, A)"
            ]
        );
        // A line and a circle beside it: the circle is not on the line.
        line.stations.push(StationFile {
            name: "D".to_string(),
            ..line.stations[0].clone()
        });
        line.conveyors =
            vec![conveyor("A", "B"), conveyor("C", "D"), conveyor("D", "C")];
        let mut layout = layout;
        layout
            .stations
            .insert("D".to_string(), FloorPosition { x: 12.0, z: 0.0 });
        assert_eq!(
            problems(&line, &layout, &[]),
            ["line: not connected to the line: C, D"]
        );
    }

    #[test]
    fn the_layout_places_every_station_once_without_overlaps() {
        let (line, mut layout) = files();
        layout.station_size_m[1] = 0.0;
        layout.stations.remove("C");
        layout
            .stations
            .insert("B".to_string(), FloorPosition { x: 1.0, z: 1.9 });
        layout
            .stations
            .insert("X".to_string(), FloorPosition { x: 20.0, z: 0.0 });
        assert_eq!(
            problems(&line, &layout, &[]),
            [
                "layout: station_size_m must be positive in all three directions",
                "layout: station `C` has no position",
                "layout: stations `A` and `B` overlap",
                "layout: position for unknown station `X`",
            ]
        );
    }

    #[test]
    fn tags_are_unique_by_name_and_address_and_name_known_stations() {
        let (line, layout) = files();
        let row = |tag: &str, station: &str, address: &str| TagRow {
            tag: tag.to_string(),
            station: station.to_string(),
            kind: SignalKind::Sensor,
            unit: "degC".to_string(),
            address: address.to_string(),
            scale: None,
            offset: None,
            period_s: None,
            timeout_s: None,
            deadband: None,
            low: None,
            high: None,
        };
        let tags = [
            row("a.temp", "A", "ir:100"),
            row("a.temp", "A", "ir:101"),
            row("z.temp", "Z", "ir:100"),
        ];
        assert_eq!(
            problems(&line, &layout, &tags),
            [
                "tags: line 3 (`a.temp`): tag already defined on line 2",
                "tags: line 4 (`z.temp`): unknown station `Z`",
                "tags: line 4 (`z.temp`): address `ir:100` is already used by `a.temp`",
            ]
        );
    }

    #[test]
    fn nan_fails_every_check_of_a_number() {
        let (mut line, mut layout) = files();
        line.cell = Some(CellFile {
            transit_s: f32::NAN,
            cycle_s: 12.0,
            cycle_cv: 0.1,
            buffer: 2,
        });
        line.vehicles = Some(VehiclesFile {
            fleet: 2,
            tote_capacity: 8,
            dock_places: 2,
            distance_m: f32::NAN,
            transfer_s: 15.0,
            pickup_s: 30.0,
            round_trip_s: 90.0,
        });
        layout.stations.insert(
            "C".to_string(),
            FloorPosition {
                x: f32::INFINITY,
                z: f32::NAN,
            },
        );
        assert_eq!(
            problems(&line, &layout, &[]),
            [
                "layout: station `C` must have finite coordinates, found x = inf, \
                 z = NaN",
                "cell: transit_s and cycle_cv must not be negative, cycle_s must be \
                 positive, buffer at least 1",
                "vehicles: fleet from 1 to 3, tote_capacity at least 1, dock_places at \
                 least 2, distance_m at least 12, no negative times, round_trip_s at \
                 least pickup_s",
            ]
        );
        // Each of the cell's and the vehicles' numbers on its own.
        let (mut line, layout) = files();
        for nan in 0..3 {
            let mut cell = [4.0, 12.0, 0.1];
            cell[nan] = f32::NAN;
            line.cell = Some(CellFile {
                transit_s: cell[0],
                cycle_s: cell[1],
                cycle_cv: cell[2],
                buffer: 2,
            });
            assert_eq!(problems(&line, &layout, &[]).len(), 1, "cell field {nan}");
        }
        line.cell = None;
        for nan in 0..4 {
            let mut times = [20.0, 15.0, 30.0, 90.0];
            times[nan] = f32::NAN;
            line.vehicles = Some(VehiclesFile {
                fleet: 2,
                tote_capacity: 8,
                dock_places: 2,
                distance_m: times[0],
                transfer_s: times[1],
                pickup_s: times[2],
                round_trip_s: times[3],
            });
            assert_eq!(
                problems(&line, &layout, &[]).len(),
                1,
                "vehicles field {nan}"
            );
        }
    }

    #[test]
    fn a_repeated_tag_or_address_names_its_first_use() {
        let (line, layout) = files();
        let row = |address: &str| TagRow {
            tag: "a.temp".to_string(),
            station: "A".to_string(),
            kind: SignalKind::Sensor,
            unit: "degC".to_string(),
            address: address.to_string(),
            scale: None,
            offset: None,
            period_s: None,
            timeout_s: None,
            deadband: None,
            low: None,
            high: None,
        };
        let tags = [row("ir:100"), row("ir:101"), row("ir:100")];
        assert_eq!(
            problems(&line, &layout, &tags),
            [
                "tags: line 3 (`a.temp`): tag already defined on line 2",
                "tags: line 4 (`a.temp`): tag already defined on line 2",
                "tags: line 4 (`a.temp`): address `ir:100` is already used by `a.temp`",
            ]
        );
    }

    #[test]
    fn problems_print_one_indented_line_each() {
        let problems = Problems(vec!["line: one".to_string(), "tags: two".to_string()]);
        assert_eq!(problems.to_string(), "  line: one\n  tags: two\n");
    }

    #[test]
    fn the_optional_tables_are_checked_too() {
        let (mut line, layout) = files();
        line.signal_program = Some("plc".to_string());
        line.cell_control = Some("remote".to_string());
        line.cell = Some(CellFile {
            transit_s: 4.0,
            cycle_s: 0.0,
            cycle_cv: 0.1,
            buffer: 2,
        });
        line.vehicles = Some(VehiclesFile {
            fleet: 4,
            tote_capacity: 8,
            dock_places: 2,
            distance_m: 20.0,
            transfer_s: 15.0,
            pickup_s: 30.0,
            round_trip_s: 90.0,
        });
        let found = problems(&line, &layout, &[]);
        assert_eq!(found.len(), 4, "{found:?}");
        assert!(found[0].starts_with("line: unknown signal_program `plc`"));
        assert!(found[1].starts_with("line: unknown cell_control `remote`"));
        assert!(found[2].starts_with("cell: "));
        assert!(found[3].starts_with("vehicles: fleet from 1 to 3"));
        // Within their bounds, they reach the configuration.
        line.signal_program = Some("builtin".to_string());
        line.cell_control = None;
        line.cell.as_mut().unwrap().cycle_s = 12.0;
        line.vehicles.as_mut().unwrap().fleet = 3;
        let plant = check_plant(&line, &layout, &[]).unwrap();
        assert_eq!(plant.line.signal_program, SignalProgram::Builtin);
        assert_eq!(plant.line.cell_control, CellControl::Twin);
        assert_eq!(plant.line.cell.map(|cell| cell.cycle_s), Some(12.0));
        assert_eq!(plant.line.vehicles.map(|v| v.fleet), Some(3));
    }
}
