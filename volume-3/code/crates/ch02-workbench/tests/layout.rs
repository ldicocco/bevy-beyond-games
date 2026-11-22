//! Layouts survive a round trip, and files from other versions are read as
//! well as they can be.

use ch02_workbench::layout::{self, add_view};
use ch02_workbench::view::View;
use egui_dock::DockState;

const V1: &str = include_str!("../assets/layouts/layout_v1.ron");

#[test]
fn the_default_layout_survives_a_round_trip() {
    let default = layout::default_layout();
    let restored = layout::from_ron(&layout::to_ron(&default).unwrap()).unwrap();
    assert_eq!(layout::describe(&restored.dock), layout::describe(&default));
    assert!(restored.dropped.is_empty());
    assert!(restored.added.is_empty());
}

#[test]
fn an_older_layout_keeps_renamed_views_and_gains_new_ones() {
    let restored = layout::from_ron(V1).unwrap();
    assert_eq!(restored.dropped, vec!["Oee".to_owned()]);
    assert_eq!(restored.added, vec![View::Log]);
    // `Events` was read as `Alarms`, through the serde alias.
    assert!(restored.dock.find_tab(&View::Alarms).is_some());
    // The new log opens next to the trends, its usual neighbor.
    let log = restored.dock.find_tab(&View::Log).unwrap();
    let trends = restored.dock.find_tab(&View::Trends).unwrap();
    assert_eq!(log.node_path(), trends.node_path());
}

#[test]
fn a_newer_layout_is_refused() {
    let newer = V1.replace("version: 1", "version: 3");
    assert!(layout::from_ron(&newer).is_err());
}

#[test]
fn a_view_named_twice_is_kept_once() {
    let twice = V1.replace("tabs: [Events]", "tabs: [Events, Scene]");
    let restored = layout::from_ron(&twice).unwrap();
    assert_eq!(
        restored.dropped,
        vec!["Oee".to_owned(), "Scene (twice)".to_owned()]
    );
    let scenes = restored
        .dock
        .iter_all_tabs()
        .filter(|(_, view)| **view == View::Scene)
        .count();
    assert_eq!(scenes, 1);
}

#[test]
fn a_layout_of_unknown_views_falls_back_to_every_view() {
    let unknown = V1
        .replace("[Scene, Trends]", "[Kpis]")
        .replace("[Stations, Oee]", "[Oee]")
        .replace("[Events]", "[Andon]");
    let restored = layout::from_ron(&unknown).unwrap();
    assert_eq!(restored.added, View::ALL.to_vec());
    for view in View::ALL {
        assert!(
            restored.dock.find_tab(&view).is_some(),
            "{view:?} is missing"
        );
    }
    // Every view at its usual place, as if added to an empty dock.
    let mut expected = DockState::new(Vec::new());
    for view in View::ALL {
        add_view(&mut expected, view);
    }
    assert_eq!(
        layout::to_ron(&restored.dock).unwrap(),
        layout::to_ron(&expected).unwrap()
    );
}

#[test]
fn closing_and_reopening_a_view_puts_it_back_next_to_its_neighbor() {
    let mut dock = layout::default_layout();
    let alarms = dock.find_tab(&View::Alarms).unwrap();
    dock.remove_tab(alarms);
    add_view(&mut dock, View::Alarms);
    let alarms = dock.find_tab(&View::Alarms).unwrap();
    let stations = dock.find_tab(&View::Stations).unwrap();
    assert_eq!(alarms.node_path(), stations.node_path());
}

#[test]
fn a_rearranged_layout_survives_a_round_trip_through_a_file() {
    // The user floats the log in a window of its own and closes the alarms.
    let mut dock = layout::default_layout();
    let log = dock.find_tab(&View::Log).unwrap();
    dock.remove_tab(log);
    let window = dock.add_window(vec![View::Log]);
    let alarms = dock.find_tab(&View::Alarms).unwrap();
    dock.remove_tab(alarms);

    // `save` creates the directories it needs.
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("ch02-layout-{}", std::process::id()))
        .join("prefs/layout.ron");
    layout::save(&dock, &path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();

    let restored = layout::from_ron(&text).unwrap();
    assert!(restored.dropped.is_empty());
    // A closed view comes back: this version shows every view.
    assert_eq!(restored.added, vec![View::Alarms]);
    assert_eq!(restored.dock.find_tab(&View::Log).unwrap().surface, window);
    let mut expected = dock.clone();
    add_view(&mut expected, View::Alarms);
    assert_eq!(
        layout::describe(&restored.dock),
        layout::describe(&expected)
    );
}

#[test]
fn reopening_a_view_after_closing_all_of_them_starts_a_new_layout() {
    let mut dock = layout::default_layout();
    for view in View::ALL {
        let path = dock.find_tab(&view).unwrap();
        dock.remove_tab(path);
    }
    assert!(layout::describe(&dock).is_empty());
    add_view(&mut dock, View::Log);
    add_view(&mut dock, View::Log); // already open: nothing happens
    add_view(&mut dock, View::Trends);
    assert_eq!(layout::describe(&dock), ["[Log, Trends]"]);
}
