//! The shortcuts as data: chord texts, the user's changes, conflicts.

use std::collections::BTreeMap;

use bevy::prelude::KeyCode;
use ch05_input_actions::shortcuts::{
    Chord, Context, SHORTCUTS, ShortcutSettings, Shortcuts,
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
