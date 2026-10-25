//! The workbench's shortcuts as data (Chapter 5): which chords run which
//! action in which context. The menus show them, and the input adapter
//! (`enhanced`) builds its bindings from them.

use std::fmt;

use bevy::prelude::*;
use serde::Deserialize;
use serde::de::IntoDeserializer;
use serde::de::value::Error as ValueError;

use crate::actions::WorkbenchAction;

// ANCHOR: context
/// Where a shortcut applies; which contexts are active depends on who has
/// the keyboard (`focus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Context {
    /// Chords and function keys, which never type text.
    Workbench,
    /// The 3D view, while its tab has the focus.
    Scene,
    /// The station table, while its tab has the focus.
    Table,
    /// Single keys that run the line: off while a text field has the keys.
    Operator,
}
// ANCHOR_END: context

impl Context {
    pub const ALL: [Context; 4] = [
        Context::Workbench,
        Context::Scene,
        Context::Table,
        Context::Operator,
    ];

    /// The order in which contexts see a key, highest first: chords before
    /// single keys, so that Ctrl+S reaches Save before S reaches Side view.
    pub fn priority(self) -> usize {
        match self {
            Context::Workbench => 3,
            Context::Scene | Context::Table => 2,
            Context::Operator => 1,
        }
    }
}

/// The modifiers of a chord. `primary` is Cmd on macOS, Ctrl elsewhere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods {
    pub primary: bool,
    pub shift: bool,
}

/// A key with the modifiers that must be held with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub key: KeyCode,
    pub mods: Mods,
}

impl Chord {
    pub const fn key(key: KeyCode) -> Self {
        Self {
            key,
            mods: Mods {
                primary: false,
                shift: false,
            },
        }
    }

    pub const fn primary(key: KeyCode) -> Self {
        let mut chord = Self::key(key);
        chord.mods.primary = true;
        chord
    }

    pub const fn shift(mut self) -> Self {
        self.mods.shift = true;
        self
    }

    pub fn primary_keys() -> [KeyCode; 2] {
        if cfg!(target_os = "macos") {
            [KeyCode::SuperLeft, KeyCode::SuperRight]
        } else {
            [KeyCode::ControlLeft, KeyCode::ControlRight]
        }
    }

    /// Whether the chord is held now, with exactly its modifiers.
    pub fn is_held(&self, keys: &ButtonInput<KeyCode>) -> bool {
        let primary = keys.any_pressed(Chord::primary_keys());
        let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        keys.pressed(self.key)
            && primary == self.mods.primary
            && shift == self.mods.shift
    }

    /// How a menu shows the chord: "Cmd+S" on macOS, "Ctrl+S" elsewhere.
    pub fn label(&self) -> String {
        let mut text = String::new();
        if self.mods.primary {
            text.push_str(if cfg!(target_os = "macos") {
                "Cmd+"
            } else {
                "Ctrl+"
            });
        }
        if self.mods.shift {
            text.push_str("Shift+");
        }
        let key = format!("{:?}", self.key);
        let key = key
            .strip_prefix("Key")
            .or_else(|| key.strip_prefix("Digit"))
            .unwrap_or(&key);
        text.push_str(match key {
            "BracketRight" => "]",
            "BracketLeft" => "[",
            "ArrowRight" => "→",
            "ArrowLeft" => "←",
            "ArrowUp" => "↑",
            "ArrowDown" => "↓",
            other => other,
        });
        text
    }
}

/// Chords as text, as Chapter 5's settings file stores them:
/// `Primary+Shift+KeyS`.
impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.mods.primary {
            write!(f, "Primary+")?;
        }
        if self.mods.shift {
            write!(f, "Shift+")?;
        }
        write!(f, "{:?}", self.key)
    }
}

impl std::str::FromStr for Chord {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let mut mods = Mods::default();
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let key = parts.pop().unwrap_or_default();
        for part in parts {
            match part {
                "Primary" => mods.primary = true,
                "Shift" => mods.shift = true,
                other => return Err(format!("unknown modifier {other:?} in {text:?}")),
            }
        }
        let key = KeyCode::deserialize(key.into_deserializer())
            .map_err(|e: ValueError| format!("{text:?}: {e}"))?;
        Ok(Chord { key, mods })
    }
}

/// One shortcut, with its default chords.
pub struct ShortcutSpec {
    pub id: &'static str,
    pub action: WorkbenchAction,
    pub context: Context,
    pub defaults: &'static [Chord],
}

const fn spec(
    id: &'static str,
    action: WorkbenchAction,
    context: Context,
    defaults: &'static [Chord],
) -> ShortcutSpec {
    ShortcutSpec {
        id,
        action,
        context,
        defaults,
    }
}

use Context::{Operator, Scene, Table, Workbench};
use KeyCode as K;
use WorkbenchAction as A;

// ANCHOR: table
/// Every shortcut of the workbench. Commands that change the line from a
/// single key live in the Operator context, which is off while the user
/// types; the scene's keys work while its tab has the focus.
pub const SHORTCUTS: &[ShortcutSpec] = &[
    spec(
        "save",
        A::SaveScenario,
        Workbench,
        &[Chord::primary(K::KeyS)],
    ),
    spec(
        "save-as",
        A::SaveScenarioAs,
        Workbench,
        &[Chord::primary(K::KeyS).shift()],
    ),
    spec(
        "open",
        A::OpenScenario,
        Workbench,
        &[Chord::primary(K::KeyO)],
    ),
    spec(
        "load-newest",
        A::LoadNewest,
        Workbench,
        &[Chord::primary(K::KeyL)],
    ),
    spec(
        "export",
        A::ExportAlarms,
        Workbench,
        &[Chord::primary(K::KeyE)],
    ),
    spec(
        "shortcuts",
        A::ShowShortcuts,
        Workbench,
        &[Chord::key(K::F1)],
    ),
    spec("quit", A::Quit, Workbench, &[Chord::primary(K::KeyQ)]),
    spec("pause", A::TogglePause, Operator, &[Chord::key(K::Space)]),
    spec(
        "faster",
        A::Faster,
        Operator,
        &[Chord::key(K::BracketRight), Chord::key(K::NumpadAdd)],
    ),
    spec(
        "slower",
        A::Slower,
        Operator,
        &[Chord::key(K::BracketLeft), Chord::key(K::NumpadSubtract)],
    ),
    spec(
        "acknowledge",
        A::Acknowledge,
        Operator,
        &[Chord::key(K::KeyA)],
    ),
    spec("frame", A::FrameSelection, Scene, &[Chord::key(K::KeyF)]),
    spec("line-view", A::LineView, Scene, &[Chord::key(K::Home)]),
    spec("top-view", A::TopView, Scene, &[Chord::key(K::KeyT)]),
    spec("side-view", A::SideView, Scene, &[Chord::key(K::KeyS)]),
    spec("look", A::ToggleLook, Scene, &[Chord::key(K::KeyV)]),
    spec(
        "scene-next",
        A::NextStation,
        Scene,
        &[Chord::key(K::ArrowRight)],
    ),
    spec(
        "scene-previous",
        A::PreviousStation,
        Scene,
        &[Chord::key(K::ArrowLeft)],
    ),
    spec(
        "scene-clear",
        A::ClearSelection,
        Scene,
        &[Chord::key(K::Escape)],
    ),
    spec(
        "table-next",
        A::NextStation,
        Table,
        &[Chord::key(K::ArrowDown)],
    ),
    spec(
        "table-previous",
        A::PreviousStation,
        Table,
        &[Chord::key(K::ArrowUp)],
    ),
    spec(
        "table-clear",
        A::ClearSelection,
        Table,
        &[Chord::key(K::Escape)],
    ),
];
// ANCHOR_END: table

/// The chords in use, one list per entry of `SHORTCUTS`. The adapter
/// rebuilds its bindings whenever this changes.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Shortcuts(pub Vec<Vec<Chord>>);

impl Default for Shortcuts {
    fn default() -> Self {
        Self(SHORTCUTS.iter().map(|s| s.defaults.to_vec()).collect())
    }
}

impl Shortcuts {
    /// The first chord of the first shortcut that runs `action`, for menus.
    pub fn label(&self, action: WorkbenchAction) -> Option<String> {
        SHORTCUTS
            .iter()
            .zip(&self.0)
            .find(|(spec, _)| spec.action == action)
            .and_then(|(_, chords)| chords.first())
            .map(Chord::label)
    }
}
