//! Tests of the checks and of the comparison of configurations.
//!
//! The checks are plain functions of the parsed files, so the tests need no
//! `App`: they parse the files with the `toml` and `csv` crates, which are
//! the parsers `bevy_common_assets` uses for these formats, and call the
//! checks directly.

use std::path::Path;

use ch01_data_formats::files::{LayoutFile, LineFile, TagRow};
use ch01_data_formats::plant::{Change, LineConfig, PlantConfig, compare};

fn read(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"))
}

fn line(path: &str) -> LineFile {
    toml::from_str(&read(path)).unwrap()
}

fn layout(path: &str) -> LayoutFile {
    toml::from_str(&read(path)).unwrap()
}

fn tags(path: &str) -> Vec<TagRow> {
    let text = read(path);
    let mut reader = csv::Reader::from_reader(text.as_bytes());
    reader.deserialize().map(Result::unwrap).collect()
}

fn plant(line_path: &str, layout_path: &str) -> PlantConfig {
    let tags = tags("plant/line1.tags.csv");
    PlantConfig::check(&line(line_path), &layout(layout_path), &tags).unwrap()
}

fn names(config: &LineConfig) -> Vec<&str> {
    config.stations.iter().map(|s| s.name.as_str()).collect()
}

#[test]
fn both_plants_pass_every_check() {
    let one_mill = plant("plant/line1.line.toml", "plant/line1.layout.toml");
    assert_eq!(
        names(&one_mill.line),
        ["Saw", "Mill", "Drill", "Wash", "Inspect"]
    );
    assert_eq!(one_mill.tags.len(), 9);
    let two_mills = plant(
        "plant/line1-mill2.line.toml",
        "plant/line1-mill2.layout.toml",
    );
    assert_eq!(
        names(&two_mills.line),
        ["Saw", "Mill", "Mill 2", "Drill", "Wash", "Inspect"]
    );
    // Positions follow the process order, not the order of the layout file.
    assert_eq!(two_mills.positions[2].x, -3.5);
}

#[test]
fn the_formats_example_files_are_the_plant_files() {
    // The line in `formats/` and in `plant/` must not drift apart.
    assert_eq!(
        line("formats/line1.line.toml"),
        line("plant/line1.line.toml")
    );
}

#[test]
fn stations_are_put_in_process_order() {
    let mut file = line("plant/line1.line.toml");
    file.stations.reverse();
    file.conveyors.rotate_left(2);
    let config = LineConfig::check(&file).unwrap();
    assert_eq!(names(&config), ["Saw", "Mill", "Drill", "Wash", "Inspect"]);
    for (i, conveyor) in config.conveyors.iter().enumerate() {
        assert_eq!(conveyor.from, config.stations[i].name);
        assert_eq!(conveyor.to, config.stations[i + 1].name);
    }
}

#[test]
fn every_problem_of_a_file_is_reported() {
    let problems = LineConfig::check(&line("broken/dangling.line.toml")).unwrap_err();
    assert_eq!(
        problems.0,
        [
            "station `Drill`: mttr_min must be positive, found -5",
            "conveyor 3 (Drill -> Wash2): unknown station `Wash2`",
        ]
    );
}

#[test]
fn conveyors_must_form_one_line() {
    // A branch: Mill feeds two stations.
    let mut branch = line("plant/line1.line.toml");
    branch.conveyors[2].from = "Mill".to_string();
    let problems = LineConfig::check(&branch).unwrap_err();
    assert_eq!(problems.0, ["station `Mill` has two outgoing conveyors"]);

    // A loop: Inspect feeds Saw again, so no station starts the line.
    let mut ring = line("plant/line1.line.toml");
    let mut back = ring.conveyors[0].clone();
    (back.from, back.to) = ("Inspect".to_string(), "Saw".to_string());
    ring.conveyors.push(back);
    let problems = LineConfig::check(&ring).unwrap_err();
    assert_eq!(
        problems.0,
        [
            "the conveyors do not form one line (stations without an incoming \
          conveyor: none)"
        ]
    );

    // The same file without the conveyor into Saw is a valid line again,
    // one that starts at Mill and ends at Saw.
    ring.conveyors.remove(0);
    let config = LineConfig::check(&ring).unwrap();
    assert_eq!(names(&config), ["Mill", "Drill", "Wash", "Inspect", "Saw"]);
}

#[test]
fn the_three_files_must_agree() {
    let line = line("plant/line1-mill2.line.toml");
    let layout = layout("plant/line1.layout.toml");
    let mut tags = tags("plant/line1.tags.csv");
    tags[3].address = tags[2].address.clone();
    tags[8].station = "Inspection".to_string();
    let problems = PlantConfig::check(&line, &layout, &tags).unwrap_err();
    assert_eq!(
        problems.0,
        [
            "layout: station `Mill 2` has no position",
            "tags: line 5 (`mill.spindle_speed`): address `ir:100` is already used \
             by `mill.spindle_temp`",
            "tags: line 10 (`inspect.reject_gate`): unknown station `Inspection`",
        ]
    );
}

#[test]
fn overlapping_stations_are_rejected() {
    let line = line("plant/line1.line.toml");
    let mut layout = layout("plant/line1.layout.toml");
    layout.stations.get_mut("Drill").unwrap().x = -6.0;
    let problems = PlantConfig::check(&line, &layout, &[]).unwrap_err();
    assert_eq!(problems.0, ["layout: stations `Drill` and `Mill` overlap"]);
}

#[test]
fn a_cycle_time_is_a_parameter_a_new_station_is_structure() {
    let old = plant("plant/line1.line.toml", "plant/line1.layout.toml");
    assert_eq!(compare(&old, &old), None);

    let mut faster = old.clone();
    faster.line.stations[1].mean_cycle_s = 50.0;
    assert_eq!(
        compare(&old, &faster),
        Some(Change::Parameters(vec![
            "Mill.mean_cycle_s 55 -> 50".to_string()
        ]))
    );

    let mut reseeded = old.clone();
    reseeded.line.seed = 7;
    assert_eq!(
        compare(&old, &reseeded),
        Some(Change::Structure(vec!["seed 42 -> 7".to_string()]))
    );

    let two_mills = plant(
        "plant/line1-mill2.line.toml",
        "plant/line1-mill2.layout.toml",
    );
    let Some(Change::Structure(details)) = compare(&old, &two_mills) else {
        panic!("a new station is a structural change");
    };
    assert_eq!(
        details,
        [
            "+ station Mill 2",
            "- conveyor Mill -> Drill",
            "+ conveyor Mill -> Mill 2",
            "+ conveyor Mill 2 -> Drill",
        ]
    );
}

#[test]
fn a_misspelled_kind_fails_to_parse() {
    let text = "tag,station,kind,unit,address\nsaw.part_present,Saw,sensr,bool,di:0\n";
    let mut reader = csv::Reader::from_reader(text.as_bytes());
    let error = reader.deserialize::<TagRow>().next().unwrap().unwrap_err();
    // The message the chapter shows.
    assert_eq!(
        error.to_string(),
        "CSV deserialize error: record 1 (line: 2, byte: 30): unknown variant \
         `sensr`, expected `sensor` or `actuator`"
    );
}
