//! The shortcuts as data: chord texts, the user's changes, conflicts, labels,
//! and which contexts the keyboard focus makes active.

use std::collections::BTreeMap;

use bevy::prelude::{ButtonInput, KeyCode};
use ch02_workbench::view::View;
use ch05_input_actions::command::{CellCommand, Via};
use ch05_input_actions::focus::KeyFocus;
use ch05_input_actions::shortcuts::{
    Chord, Context, KeyLabels, SHORTCUTS, ShortcutSettings, Shortcuts, chord_label,
};

fn index(id: &str) -> usize {
    SHORTCUTS.iter().position(|s| s.id == id).unwrap()
}

#[test]
fn chords_round_trip_through_text() {
    let chord: Chord = "Primary+Shift+KeyS".parse().unwrap();
    assert_eq!(chord, Chord::primary(KeyCode::KeyS).shift());
    assert_eq!(chord.to_string(), "Primary+Shift+KeyS");
    let plain: Chord = "F1".parse().unwrap();
    assert_eq!(plain, Chord::key(KeyCode::F1));
}

#[test]
fn broken_chords_are_errors() {
    assert!("Hyper+KeyS".parse::<Chord>().is_err());
    assert!("Primary+KeyQQ".parse::<Chord>().is_err());
    // A modifier is never the key of a chord.
    assert!("Primary+ShiftLeft".parse::<Chord>().is_err());
}

// ANCHOR: changes_test
#[test]
fn the_settings_hold_only_what_the_user_changed() {
    let mut shortcuts = Shortcuts::default();
    assert!(shortcuts.changes().changed.is_empty());

    shortcuts.set(index("pause"), vec![Chord::key(KeyCode::KeyP)]);
    let changes = shortcuts.changes();
    let expected = BTreeMap::from([("pause".to_owned(), vec!["KeyP".to_owned()])]);
    assert_eq!(changes.changed, expected);

    let (restored, problems) = Shortcuts::with_changes(&changes);
    assert!(problems.is_empty());
    assert_eq!(restored, shortcuts);
}
// ANCHOR_END: changes_test

#[test]
fn unknown_names_in_the_settings_are_skipped_and_reported() {
    let settings = ShortcutSettings {
        changed: BTreeMap::from([
            ("oee".to_owned(), vec!["KeyO".to_owned()]),
            (
                "step".to_owned(),
                vec!["KeyN".to_owned(), "Hyper+KeyM".to_owned()],
            ),
        ]),
    };
    let (shortcuts, problems) = Shortcuts::with_changes(&settings);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert_eq!(shortcuts.chords(index("step")), [Chord::key(KeyCode::KeyN)]);
    // Everything the file does not name keeps its defaults.
    assert_eq!(
        shortcuts.chords(index("pause")),
        Shortcuts::default().chords(index("pause"))
    );
}

// ANCHOR: conflict_test
#[test]
fn a_chord_conflicts_where_both_contexts_can_be_active() {
    let shortcuts = Shortcuts::default();
    let s = Chord::key(KeyCode::KeyS);
    // The operator's keys are active together with the scene's.
    assert_eq!(
        shortcuts.conflict(s, Context::Operator, index("step")),
        Some(index("side-view"))
    );
    // Only one tab has the focus: the table never sees the scene's S.
    assert_eq!(shortcuts.conflict(s, Context::Table, index("copy")), None);
    // The same chord with a modifier is another chord.
    let primary_s = Chord::primary(KeyCode::KeyS);
    assert_eq!(
        shortcuts.conflict(primary_s, Context::Scene, index("top-view")),
        Some(index("save-alarms"))
    );
}
// ANCHOR_END: conflict_test

#[test]
fn the_default_shortcuts_have_unique_names_and_no_conflicts() {
    let shortcuts = Shortcuts::default();
    for (index, spec, chords) in shortcuts.iter() {
        assert_eq!(SHORTCUTS.iter().filter(|s| s.id == spec.id).count(), 1);
        for chord in chords {
            assert_eq!(
                shortcuts.conflict(*chord, spec.context, index),
                None,
                "{} ({chord})",
                spec.id
            );
        }
    }
}

#[test]
fn contexts_overlap_both_ways_and_chords_come_before_single_keys() {
    for a in Context::ALL {
        for b in Context::ALL {
            assert_eq!(a.overlaps(b), b.overlaps(a), "{a:?} {b:?}");
        }
        assert!(a.overlaps(a));
    }
    assert!(!Context::Dialog.overlaps(Context::Workbench));
    assert!(!Context::Scene.overlaps(Context::Table));
    assert!(Context::Operator.overlaps(Context::Table));
    let priority = Context::ALL.map(Context::priority);
    assert_eq!(priority, [4, 3, 2, 2, 1]);
}

#[test]
fn focus_decides_which_contexts_are_active() {
    let active = |focus: KeyFocus| -> Vec<Context> {
        Context::ALL
            .into_iter()
            .filter(|c| focus.is_active(*c))
            .collect()
    };
    let scene = KeyFocus {
        tab: Some(View::Scene),
        ..Default::default()
    };
    use Context::*;
    assert_eq!(active(scene), [Workbench, Scene, Operator]);
    let table = KeyFocus {
        tab: Some(View::Stations),
        ..scene
    };
    assert_eq!(active(table), [Workbench, Table, Operator]);
    let typing = KeyFocus {
        typing: true,
        ..scene
    };
    assert_eq!(active(typing), [Workbench]);
    let modal = KeyFocus {
        modal: true,
        ..typing
    };
    assert_eq!(active(modal), [Dialog]);
}

#[test]
fn a_chord_is_held_with_at_least_its_modifiers() {
    let mut keys = ButtonInput::<KeyCode>::default();
    keys.press(KeyCode::KeyS);
    let save = Chord::primary(KeyCode::KeyS);
    let side_view = Chord::key(KeyCode::KeyS);
    assert!(side_view.is_held(&keys));
    assert!(!save.is_held(&keys));
    keys.press(Chord::primary_keys()[1]);
    keys.press(KeyCode::ShiftLeft);
    // Both are held now: the input crates' contexts and `consume_input`
    // decide which one runs.
    assert!(save.is_held(&keys));
    assert!(side_view.is_held(&keys));
    assert!(save.shift().is_held(&keys));
}

#[test]
fn a_request_needs_a_fresh_press_unless_no_chord_is_held() {
    let shortcuts = Shortcuts::default();
    let side_view = SHORTCUTS.iter().position(|s| s.id == "side-view").unwrap();
    let mut keys = ButtonInput::<KeyCode>::default();
    // No chord held: the action was mocked.
    let mocked = shortcuts.request(side_view, &keys, true).unwrap();
    assert_eq!(mocked.command, CellCommand::SideView);
    assert_eq!(mocked.via, Via::Script);

    keys.press(KeyCode::KeyS);
    let pressed = shortcuts.request(side_view, &keys, true).unwrap();
    assert_eq!(pressed.via, Via::Shortcut(Chord::key(KeyCode::KeyS)));
    // The next frame, S is still held but no longer just pressed.
    keys.clear();
    assert_eq!(shortcuts.request(side_view, &keys, true), None);
    assert!(shortcuts.request(side_view, &keys, false).is_some());
}

#[test]
fn labels_show_what_the_keyboard_prints() {
    let primary = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    let mut labels = KeyLabels::default();
    let save_as = Chord::primary(KeyCode::KeyS).shift();
    assert_eq!(chord_label(save_as, &labels), format!("{primary}+Shift+S"));
    for (key, label) in [
        (KeyCode::Digit1, "1"),
        (KeyCode::Space, "Space"),
        (KeyCode::BracketRight, "]"),
        (KeyCode::F1, "F1"),
        (KeyCode::Home, "Home"),
    ] {
        assert_eq!(chord_label(Chord::key(key), &labels), label);
    }
    // On a German keyboard, the key in the place of the US Z prints Y.
    labels.learn(KeyCode::KeyZ, "y");
    assert_eq!(chord_label(Chord::key(KeyCode::KeyZ), &labels), "Y");
    // Menus show the first chord of the first shortcut of a command.
    let shortcuts = Shortcuts::default();
    let next = shortcuts.label(CellCommand::SelectNext, &labels);
    assert_eq!(next.as_deref(), Some("Right"));
}

#[test]
fn alt_chords_round_trip_through_text_too() {
    let text = "Primary+Shift+Alt+F1";
    let chord: Chord = text.parse().unwrap();
    assert!(chord.mods.primary && chord.mods.shift && chord.mods.alt);
    assert_eq!(chord.to_string(), text);
    // Spaces around the parts are allowed; the order is fixed on output.
    let chord: Chord = "Alt + KeyQ".parse().unwrap();
    assert_eq!(chord.to_string(), "Alt+KeyQ");
}
