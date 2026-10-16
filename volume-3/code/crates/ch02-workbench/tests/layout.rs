//! Layouts survive a round trip, and files from other versions are read as
//! well as they can be.

use ch02_workbench::layout::{self, add_view};
use ch02_workbench::view::View;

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
