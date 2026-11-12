//! The workbench's parts that need no window: layouts per role and across
//! versions, both languages, and the scenarios' names.

use std::collections::BTreeSet;
use std::path::Path;

use twin2_commands::prelude::Role;
use twin2_workbench::files::scenario_name;
use twin2_workbench::i18n::Localization;
use twin2_workbench::layout::{default_layout, describe, from_ron, to_ron};
use twin2_workbench::view::View;

fn views(role: Role) -> BTreeSet<String> {
    let dock = default_layout(role);
    View::ALL
        .into_iter()
        .filter(|v| dock.find_tab(v).is_some())
        .map(|v| format!("{v:?}"))
        .collect()
}

#[test]
fn each_role_starts_with_its_own_layout() {
    let set = |names: &[&str]| names.iter().map(|n| n.to_string()).collect();
    assert_eq!(
        views(Role::Viewer),
        set(&["Alarms", "Scene", "Stations", "Trends"])
    );
    assert_eq!(
        views(Role::Operator),
        set(&["Alarms", "Desk", "Scene", "Stations", "Trends"])
    );
    assert_eq!(
        views(Role::Engineer),
        set(&[
            "Alarms",
            "Desk",
            "Inspector",
            "Scene",
            "Signals",
            "Stations",
            "Trends"
        ])
    );
}

#[test]
fn a_layout_survives_a_round_trip_and_unknown_views() {
    let dock = default_layout(Role::Engineer);
    let text = to_ron(&dock).unwrap();
    let restored = from_ron(&text).unwrap();
    assert_eq!(describe(&restored.dock), describe(&dock));
    assert!(restored.dropped.is_empty());

    // A layout from a later version, with a view this one does not know.
    let later = text.replace("Signals", "SiteMap");
    let restored = from_ron(&later).unwrap();
    assert_eq!(restored.dropped, ["SiteMap"]);
    assert!(restored.dock.find_tab(&View::Signals).is_none());
    assert!(restored.dock.find_tab(&View::Scene).is_some());

    let newer = text.replace("version: 1", "version: 9");
    assert!(from_ron(&newer).is_err());
}

/// The message ids of a translation file.
fn ids(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter_map(|line| line.split_once(" = "))
        .map(|(id, _)| id.trim().to_string())
        .filter(|id| !id.starts_with('#'))
        .collect()
}

#[test]
fn german_has_every_english_message() {
    let english = ids(include_str!("../assets/i18n/en/workbench.ftl"));
    let german = ids(include_str!("../assets/i18n/de/workbench.ftl"));
    let missing: Vec<_> = english.difference(&german).collect();
    assert!(missing.is_empty(), "missing in German: {missing:?}");
    let extra: Vec<_> = german.difference(&english).collect();
    assert!(extra.is_empty(), "only in German: {extra:?}");
}

#[test]
fn every_message_the_code_asks_for_exists() {
    let english = ids(include_str!("../assets/i18n/en/workbench.ftl"));
    let sources = [
        include_str!("../src/views.rs"),
        include_str!("../src/menu.rs"),
        include_str!("../src/inspector.rs"),
        include_str!("../src/files.rs"),
        include_str!("../src/view.rs"),
        include_str!("../src/timeline.rs"),
    ];
    // Ids are written as string literals: "view-scene", "menu-save", ...
    let mut asked = BTreeSet::new();
    for source in sources {
        for literal in source.split('"').skip(1).step_by(2) {
            let prefixes = [
                "view-",
                "status-",
                "col-",
                "trend-",
                "alarm",
                "inspector-",
                "desk-",
                "dialog-",
                "filter-",
                "menu-",
                "look-",
                "quality-",
                "run-",
                "recording-",
            ];
            if prefixes.iter().any(|p| literal.starts_with(p))
                && literal.chars().all(|c| c.is_ascii_lowercase() || c == '-')
            {
                asked.insert(literal.to_string());
            }
        }
    }
    let missing: Vec<_> = asked.difference(&english).collect();
    assert!(missing.is_empty(), "no message for {missing:?}");
}

#[test]
fn languages_are_negotiated_and_numbers_follow_them() {
    let swiss = Localization::new("de-CH");
    assert_eq!(swiss.language().to_string(), "de");
    assert_eq!(swiss.text("menu-file"), "Datei");
    assert_eq!(swiss.number(81.04, 1), "81,0");
    let french = Localization::new("fr");
    assert_eq!(french.language().to_string(), "en");
    assert_eq!(french.number(81.04, 1), "81.0");
    assert_eq!(french.text("no-such-message"), "<no-such-message>");
}

#[test]
fn scenarios_are_named_by_their_file_in_the_folder() {
    let folder = Path::new("scenarios");
    assert_eq!(
        scenario_name(Path::new("scenarios/shift-2.scn.ron"), folder),
        Ok("shift-2".to_string())
    );
    assert!(scenario_name(Path::new("elsewhere/shift-2.scn.ron"), folder).is_err());
    assert!(scenario_name(Path::new("scenarios/.scn.ron"), folder).is_err());
}

/// In builds with the schematic, it starts in front of the trends, below
/// the scene; the role's default layout itself does not change.
#[cfg(feature = "schematic")]
#[test]
fn the_schematic_starts_beside_the_trends() {
    use twin2_workbench::layout::starting_layout;
    for role in [Role::Viewer, Role::Operator, Role::Engineer] {
        let dock = starting_layout(role);
        let schematic = dock.find_tab(&View::Schematic).expect("no schematic");
        let trends = dock.find_tab(&View::Trends).expect("no trends");
        assert_eq!(schematic.node_path(), trends.node_path());
        assert!(default_layout(role).find_tab(&View::Schematic).is_none());
    }
}

/// A view this build leaves out, such as the schematic without its feature,
/// is dropped from a layout like an unknown one.
#[cfg(not(feature = "schematic"))]
#[test]
fn a_view_this_build_leaves_out_is_dropped() {
    let text = to_ron(&default_layout(Role::Engineer)).unwrap();
    let restored = from_ron(&text.replace("Signals", "Schematic")).unwrap();
    assert_eq!(restored.dropped, ["Schematic"]);
}
