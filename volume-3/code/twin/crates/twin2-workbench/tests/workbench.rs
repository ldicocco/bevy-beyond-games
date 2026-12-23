//! The workbench's parts that need no window: layouts per role and across
//! versions, both languages, the scenarios' names, and the run bar's
//! controls per role, drawn by `egui_kittest`.

use std::collections::BTreeSet;
use std::path::Path;

use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyCode;
use egui_dock::DockState;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use twin2_commands::prelude::Role;
use twin2_core::prelude::{LineKpis, RunState};
use twin2_workbench::actions::WorkbenchAction;
use twin2_workbench::enhanced::KeyFocus;
use twin2_workbench::files::scenario_name;
use twin2_workbench::i18n::Localization;
use twin2_workbench::layout::{
    add_view, default_layout, default_layout_path, describe, from_ron, save, to_ron,
};
use twin2_workbench::menu::{LineSummary, MenuChoice, run_bar};
use twin2_workbench::shortcuts::{Chord, Context, SHORTCUTS, Shortcuts};
use twin2_workbench::trend::Trend;
use twin2_workbench::view::View;
use twin2_workbench::views::clock_text;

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
    let set = |names: &[&str]| names.iter().map(ToString::to_string).collect();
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
    // A plain RON file is a scenario too; a name with a dot is not.
    assert_eq!(
        scenario_name(Path::new("scenarios/night.ron"), folder),
        Ok("night".to_string())
    );
    assert!(scenario_name(Path::new("scenarios/a.b.scn.ron"), folder).is_err());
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

#[test]
fn a_view_opens_beside_the_view_it_belongs_with() {
    // An operator's layout has no inspector: it opens with the stations.
    let mut dock = default_layout(Role::Operator);
    add_view(&mut dock, View::Inspector);
    let path = |dock: &DockState<View>, view| dock.find_tab(&view).unwrap().node_path();
    assert_eq!(path(&dock, View::Inspector), path(&dock, View::Stations));
    add_view(&mut dock, View::Recording);
    assert_eq!(path(&dock, View::Recording), path(&dock, View::Trends));
    // A view that is open stays where it is.
    let before = describe(&dock);
    add_view(&mut dock, View::Scene);
    assert_eq!(describe(&dock), before);

    // Into an empty layout, the view is the whole layout.
    let mut empty = default_layout(Role::Viewer);
    for view in View::ALL {
        if let Some(path) = empty.find_tab(&view) {
            empty.remove_tab(path);
        }
    }
    add_view(&mut empty, View::Alarms);
    assert_eq!(describe(&empty), ["[Alarms]"]);
}

#[test]
fn a_view_named_twice_is_dropped_and_text_that_is_no_layout_refused() {
    let text = to_ron(&default_layout(Role::Engineer)).unwrap();
    let twice = from_ron(&text.replace("Inspector", "Stations")).unwrap();
    assert_eq!(twice.dropped, ["Stations"]);
    assert!(twice.dock.find_tab(&View::Stations).is_some());

    assert!(from_ron("not a layout").is_err());
}

#[test]
fn a_saved_layout_reads_back_and_each_role_has_its_file() {
    let folder =
        std::env::temp_dir().join(format!("twin2-workbench-{}", std::process::id()));
    let path = folder.join("layouts").join("layout.ron");
    let dock = default_layout(Role::Operator);
    save(&dock, &path).unwrap();
    let restored = from_ron(&std::fs::read_to_string(&path).unwrap()).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(describe(&restored.dock), describe(&dock));

    let app = "org.example.workbench";
    if let Some(engineer) = default_layout_path(app, Role::Engineer) {
        assert!(engineer.ends_with(Path::new(app).join("layout-engineer.ron")));
        assert_ne!(default_layout_path(app, Role::Operator), Some(engineer));
    }
}

#[test]
fn chords_read_back_as_written() {
    for spec in SHORTCUTS {
        for chord in spec.defaults {
            assert_eq!(
                chord.to_string().parse::<Chord>(),
                Ok(*chord),
                "{}",
                spec.id
            );
        }
    }
    let save_as: Chord = "Primary+Shift+KeyS".parse().unwrap();
    assert_eq!(save_as, Chord::primary(KeyCode::KeyS).shift());
    assert_eq!(
        " Shift + F1 ".parse::<Chord>(),
        Ok(Chord::key(KeyCode::F1).shift())
    );
    assert!("Alt+KeyS".parse::<Chord>().is_err());
    assert!("Primary+Banana".parse::<Chord>().is_err());
}

#[test]
fn menus_show_chords_as_the_platform_writes_them() {
    let primary = if cfg!(target_os = "macos") {
        "Cmd+"
    } else {
        "Ctrl+"
    };
    let shortcuts = Shortcuts::default();
    let label = |action| shortcuts.label(action);
    assert_eq!(
        label(WorkbenchAction::SaveScenarioAs),
        Some(format!("{primary}Shift+S"))
    );
    assert_eq!(label(WorkbenchAction::Faster).as_deref(), Some("]"));
    // The first shortcut that runs the action: the scene's.
    assert_eq!(label(WorkbenchAction::NextStation).as_deref(), Some("→"));
    assert_eq!(label(WorkbenchAction::ShowShortcuts).as_deref(), Some("F1"));
    assert_eq!(label(WorkbenchAction::Restart), None);
    assert_eq!(Chord::key(KeyCode::Digit1).label(), "1");
}

/// No chord means two things at once: not within a context, and not in two
/// contexts that are active together (the scene and the table never are).
#[test]
fn every_chord_runs_one_action_wherever_it_applies() {
    let ids: BTreeSet<&str> = SHORTCUTS.iter().map(|s| s.id).collect();
    assert_eq!(ids.len(), SHORTCUTS.len());
    let exclusive = |a: Context, b: Context| {
        matches!(
            (a, b),
            (Context::Scene, Context::Table) | (Context::Table, Context::Scene)
        )
    };
    let chords: Vec<(Context, Chord, &str)> = SHORTCUTS
        .iter()
        .flat_map(|s| s.defaults.iter().map(move |c| (s.context, *c, s.id)))
        .collect();
    for (i, (context, chord, id)) in chords.iter().enumerate() {
        for (other_context, other_chord, other_id) in &chords[i + 1..] {
            assert!(
                chord != other_chord || exclusive(*context, *other_context),
                "{chord} runs both {id} and {other_id}"
            );
        }
    }
}

#[test]
fn a_chord_is_held_only_with_exactly_its_modifiers() {
    let primary = Chord::primary_keys()[0];
    let mut keys = ButtonInput::<KeyCode>::default();
    keys.press(KeyCode::KeyS);
    assert!(Chord::key(KeyCode::KeyS).is_held(&keys));
    assert!(!Chord::primary(KeyCode::KeyS).is_held(&keys));
    keys.press(primary);
    assert!(Chord::primary(KeyCode::KeyS).is_held(&keys));
    assert!(!Chord::key(KeyCode::KeyS).is_held(&keys));
    keys.press(KeyCode::ShiftRight);
    assert!(Chord::primary(KeyCode::KeyS).shift().is_held(&keys));
    assert!(!Chord::primary(KeyCode::KeyS).is_held(&keys));
}

#[test]
fn the_focused_tab_and_typing_decide_which_keys_count() {
    let focus = |tab, typing| KeyFocus { tab, typing };
    let active = |focus: KeyFocus| -> Vec<Context> {
        Context::ALL
            .into_iter()
            .filter(|c| focus.is_active(*c))
            .collect()
    };
    use Context::{Operator, Scene, Table, Workbench};
    assert_eq!(active(focus(None, false)), [Workbench, Operator]);
    assert_eq!(
        active(focus(Some(View::Scene), false)),
        [Workbench, Scene, Operator]
    );
    assert_eq!(
        active(focus(Some(View::Stations), false)),
        [Workbench, Table, Operator]
    );
    assert_eq!(active(focus(Some(View::Scene), true)), [Workbench]);
    assert_eq!(
        active(focus(Some(View::Trends), false)),
        [Workbench, Operator]
    );
}

#[test]
fn a_trend_keeps_its_newest_samples_in_order() {
    let mut trend = Trend::with_capacity(3);
    assert!(trend.is_empty() && trend.span().is_none());
    for (t, value) in [(0.0, 1.0), (1.0, 2.0), (0.5, 9.0), (2.0, 3.0), (3.0, 4.0)] {
        trend.push(t, value);
    }
    // The sample from the past is dropped, the oldest makes room.
    assert_eq!(trend.len(), 3);
    assert_eq!(trend.span(), Some((1.0, 3.0)));
    assert_eq!(trend.last(), Some([3.0, 4.0]));
    assert_eq!(
        trend.envelope(0.0, 10.0, 100),
        [[1.0, 2.0], [2.0, 3.0], [3.0, 4.0]]
    );
}

#[test]
fn an_envelope_keeps_the_extremes_of_each_column() {
    let mut trend = Trend::with_capacity(10_000);
    let values: Vec<f64> = (0..10_000)
        .map(|i| {
            let t = f64::from(i) / 100.0;
            let spike = if i == 4_321 { 5.0 } else { 0.0 };
            trend.push(t, (t * 7.0).sin() + spike);
            trend.last().unwrap()[1]
        })
        .collect();
    // The visible part, one sample beyond each end.
    let few = trend.envelope(10.0, 10.05, 50);
    assert_eq!(few.first().unwrap()[0], 9.99);
    assert_eq!(few.last().unwrap()[0], 10.06);
    assert_eq!(few.len(), 8);

    let reduced = trend.envelope(0.0, 100.0, 50);
    assert!(reduced.len() <= 2 * 50 + 2, "{}", reduced.len());
    assert!(reduced.windows(2).all(|w| w[0][0] <= w[1][0]));
    // The spike survives the reduction, and so does the lowest value.
    let highest = |points: &[f64]| points.iter().copied().fold(f64::MIN, f64::max);
    let lowest = |points: &[f64]| points.iter().copied().fold(f64::MAX, f64::min);
    let kept: Vec<f64> = reduced.iter().map(|p| p[1]).collect();
    assert_eq!(highest(&kept), highest(&values));
    assert!(highest(&values) > 5.0);
    assert_eq!(lowest(&kept), lowest(&values));
    assert!(trend.envelope(200.0, 300.0, 50).len() <= 1);
}

#[test]
fn run_times_read_as_a_clock() {
    assert_eq!(clock_text(0.0), "00:00:00");
    assert_eq!(clock_text(3_725.9), "01:02:05");
    assert_eq!(clock_text(-5.0), "00:00:00");
    assert_eq!(clock_text(100.0 * 3_600.0), "100:00:00");
}

#[test]
fn pseudo_localization_shows_untranslated_text() {
    let pseudo = Localization::new("en-XA");
    assert_eq!(pseudo.language().to_string(), "en-XA");
    // Accented look-alikes, and a third more length.
    assert_eq!(pseudo.text("menu-file"), "Fílé~~");
    assert_eq!(pseudo.number(1.5, 2), "1.50");
}

#[test]
fn a_layout_with_no_known_view_falls_back_to_the_scene() {
    let mut text = to_ron(&default_layout(Role::Viewer)).unwrap();
    for name in ["Scene", "Stations", "Trends", "Alarms"] {
        text = text.replace(name, &format!("Retired{name}"));
    }
    let restored = from_ron(&text).unwrap();
    assert_eq!(restored.dropped.len(), 4);
    assert_eq!(describe(&restored.dock), ["[Scene]"]);
}

fn summary(run: RunState, holder: Option<&str>) -> LineSummary {
    LineSummary {
        run,
        speed: 60.0,
        holder: holder.map(str::to_string),
        now_s: 0.0,
        kpis: LineKpis::default(),
        scenario: String::new(),
    }
}

/// The run bar for Omar in `role`; its state collects what he chose.
fn run_bar_for<'a>(
    l: &'a Localization,
    role: Role,
    line: &'a LineSummary,
) -> Harness<'a, Vec<MenuChoice>> {
    Harness::new_ui_state(
        move |ui, choices: &mut Vec<MenuChoice>| {
            run_bar(ui, l, role, "Omar", line, choices);
        },
        Vec::new(),
    )
}

#[test]
fn a_viewer_sees_the_run_but_gets_no_controls() {
    let l = Localization::new("en");
    let line = summary(RunState::Running, Some("Vera"));
    let harness = run_bar_for(&l, Role::Viewer, &line);
    harness.get_by_label("Running");
    harness.get_by_label("60.0x");
    harness.get_by_label("Control: Vera");
    for button in ["Pause", "-", "+", "Take control"] {
        assert!(harness.query_by_label(button).is_none(), "{button}");
    }
}

#[test]
fn an_operator_without_control_may_only_take_it_while_it_is_free() {
    let l = Localization::new("en");
    let line = summary(RunState::Running, None);
    let mut harness = run_bar_for(&l, Role::Operator, &line);
    harness.get_by_label("Nobody has control");
    for button in ["Pause", "-", "+"] {
        let node = harness.get_by_label(button);
        assert!(node.accesskit_node().is_disabled(), "{button}");
    }
    harness.get_by_label("Take control").click();
    harness.run();
    assert!(matches!(
        harness.state()[..],
        [MenuChoice::Action(WorkbenchAction::TakeControl)]
    ));

    // Held by someone else: nothing to take.
    let line = summary(RunState::Running, Some("Vera"));
    let harness = run_bar_for(&l, Role::Operator, &line);
    assert!(harness.query_by_label("Take control").is_none());
    assert!(harness.get_by_label("Pause").accesskit_node().is_disabled());
}

#[test]
fn the_holder_of_a_paused_line_resumes_it() {
    let l = Localization::new("en");
    let line = summary(RunState::Paused, Some("Omar"));
    let mut harness = run_bar_for(&l, Role::Operator, &line);
    harness.get_by_label("Paused");
    assert!(harness.query_by_label("Pause").is_none());
    assert!(harness.query_by_label("Take control").is_none());
    let resume = harness.get_by_label("Resume");
    assert!(!resume.accesskit_node().is_disabled());
    resume.click();
    harness.run();
    harness.get_by_label("+").click();
    harness.run();
    assert!(matches!(
        harness.state()[..],
        [
            MenuChoice::Action(WorkbenchAction::TogglePause),
            MenuChoice::Action(WorkbenchAction::Faster),
        ]
    ));
}
