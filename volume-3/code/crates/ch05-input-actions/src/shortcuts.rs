//! The tool's shortcuts as data: which chords run which command in which
//! context. This is the source of truth for both input crates, for the menus
//! that show shortcuts, for the rebinding dialog and for the settings file.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use bevy::settings::{ReflectSettingsGroup, SettingsGroup};
use serde::Deserialize;
use serde::de::IntoDeserializer;
use serde::de::value::Error as ValueError;

use crate::command::{CellCommand, CommandRequest, Via};

// ANCHOR: context
/// Where a shortcut applies. Several contexts are active at once; which
/// ones depends on who has the keyboard (`focus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Reflect)]
pub enum Context {
    /// A modal dialog: while one is open, no other context is active.
    Dialog,
    /// Chords and function keys, which never type text: active even while
    /// a text field has the keyboard.
    Workbench,
    /// The 3D view, while its tab has the focus.
    Scene,
    /// The station table, while its tab has the focus.
    Table,
    /// Single keys that run the cell: off while a text field has the
    /// keyboard.
    Operator,
}
// ANCHOR_END: context

impl Context {
    pub const ALL: [Context; 5] = [
        Context::Dialog,
        Context::Workbench,
        Context::Scene,
        Context::Table,
        Context::Operator,
    ];

    // ANCHOR: context_rules
    /// The order in which contexts see a key, highest first. Chords come
    /// before single keys, so that Ctrl+S reaches Save before S reaches
    /// anything else.
    pub fn priority(self) -> usize {
        match self {
            Context::Dialog => 4,
            Context::Workbench => 3,
            Context::Scene | Context::Table => 2,
            Context::Operator => 1,
        }
    }

    /// Whether the two can be active at the same time, so that one chord
    /// in both would be a conflict. A modal dialog excludes everything
    /// else, and only one tab has the focus.
    pub fn overlaps(self, other: Context) -> bool {
        use Context::*;
        match (self, other) {
            (Dialog, Dialog) => true,
            (Dialog, _) | (_, Dialog) => false,
            (Scene, Table) | (Table, Scene) => false,
            _ => true,
        }
    }
    // ANCHOR_END: context_rules
}

// ANCHOR: chord
/// The modifier keys of a chord. `primary` is Cmd on macOS and Ctrl
/// elsewhere, so that one settings file works on every platform.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Mods {
    pub primary: bool,
    pub shift: bool,
    pub alt: bool,
}

/// A key with the modifiers that must be held with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub key: KeyCode,
    pub mods: Mods,
}
// ANCHOR_END: chord

impl Chord {
    pub const fn key(key: KeyCode) -> Self {
        Self {
            key,
            mods: Mods {
                primary: false,
                shift: false,
                alt: false,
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

    /// The physical keys behind the primary modifier on this platform.
    pub fn primary_keys() -> [KeyCode; 2] {
        if cfg!(target_os = "macos") {
            [KeyCode::SuperLeft, KeyCode::SuperRight]
        } else {
            [KeyCode::ControlLeft, KeyCode::ControlRight]
        }
    }

    /// Whether the chord is held now: its key and at least its modifiers,
    /// which is what both input crates check.
    pub fn is_held(&self, keys: &ButtonInput<KeyCode>) -> bool {
        let held = Mods::held(keys);
        keys.pressed(self.key)
            && (held.primary || !self.mods.primary)
            && (held.shift || !self.mods.shift)
            && (held.alt || !self.mods.alt)
    }
}

impl Mods {
    /// The modifiers held now.
    pub fn held(keys: &ButtonInput<KeyCode>) -> Mods {
        Mods {
            primary: keys.any_pressed(Chord::primary_keys()),
            shift: keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]),
            alt: keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]),
        }
    }
}

/// Keys that are modifiers, never the key of a chord.
pub fn is_modifier(key: KeyCode) -> bool {
    matches!(
        key,
        KeyCode::ShiftLeft
            | KeyCode::ShiftRight
            | KeyCode::ControlLeft
            | KeyCode::ControlRight
            | KeyCode::AltLeft
            | KeyCode::AltRight
            | KeyCode::SuperLeft
            | KeyCode::SuperRight
            | KeyCode::Fn
            | KeyCode::CapsLock
    )
}

// ANCHOR: chord_text
/// The settings file stores chords as text, such as `Primary+Shift+KeyS`:
/// readable, and the same on every platform.
impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (held, name) in [
            (self.mods.primary, "Primary"),
            (self.mods.shift, "Shift"),
            (self.mods.alt, "Alt"),
        ] {
            if held {
                write!(f, "{name}+")?;
            }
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
                "Alt" => mods.alt = true,
                other => return Err(format!("unknown modifier {other:?} in {text:?}")),
            }
        }
        // `KeyCode` deserializes from the name of its variant, so serde
        // knows every key name and this code needs no table of its own.
        let key = KeyCode::deserialize(key.into_deserializer())
            .map_err(|e: ValueError| format!("{text:?}: {e}"))?;
        if is_modifier(key) {
            return Err(format!("{text:?}: a modifier cannot be the key of a chord"));
        }
        Ok(Chord { key, mods })
    }
}
// ANCHOR_END: chord_text

// ANCHOR: labels
/// What the user's keyboard prints on each key, learned from key presses.
///
/// A `KeyCode` names a position: `KeyCode::KeyZ` is the key that says Z on
/// a US keyboard and Y on a German one. Bevy 0.20 cannot ask the keyboard
/// layout what a key prints; it reports the character only when the key is
/// pressed, as the `logical_key` of a `KeyboardInput` message.
#[derive(Resource, Default)]
pub struct KeyLabels(HashMap<KeyCode, String>);

impl KeyLabels {
    pub fn learn(&mut self, key: KeyCode, label: &str) {
        self.0.insert(key, label.to_uppercase());
    }
}

/// Learns the printed character of every key pressed without modifiers.
pub fn learn_key_labels(
    mut reader: MessageReader<KeyboardInput>,
    keys: Res<ButtonInput<KeyCode>>,
    mut labels: ResMut<KeyLabels>,
) {
    let plain = Mods::held(&keys) == Mods::default();
    for event in reader.read() {
        if let (true, Key::Character(text)) = (plain, &event.logical_key)
            && labels.0.get(&event.key_code).map(String::as_str) != Some(text)
        {
            labels.learn(event.key_code, text);
        }
    }
}
// ANCHOR_END: labels

/// A chord as the user reads it: Cmd or Ctrl, and the key's label.
pub fn chord_label(chord: Chord, labels: &KeyLabels) -> String {
    let mut text = String::new();
    let primary = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    for (held, name) in [
        (chord.mods.primary, primary),
        (chord.mods.shift, "Shift"),
        (chord.mods.alt, "Alt"),
    ] {
        if held {
            text.push_str(name);
            text.push('+');
        }
    }
    text.push_str(&key_label(chord.key, labels));
    text
}

fn key_label(key: KeyCode, labels: &KeyLabels) -> String {
    if let Some(label) = labels.0.get(&key) {
        return label.clone();
    }
    let fixed = match key {
        KeyCode::Space => "Space",
        KeyCode::Period => ".",
        KeyCode::Comma => ",",
        KeyCode::BracketLeft => "[",
        KeyCode::BracketRight => "]",
        KeyCode::Minus => "-",
        KeyCode::Equal => "=",
        KeyCode::NumpadAdd => "Num +",
        KeyCode::NumpadSubtract => "Num -",
        KeyCode::ArrowLeft => "Left",
        KeyCode::ArrowRight => "Right",
        KeyCode::ArrowUp => "Up",
        KeyCode::ArrowDown => "Down",
        KeyCode::Enter => "Enter",
        KeyCode::Escape => "Esc",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.to_owned();
    }
    // `KeyA` -> `A`, `Digit1` -> `1`; `F1` and `Home` stay as they are.
    let name = format!("{key:?}");
    name.strip_prefix("Key")
        .or_else(|| name.strip_prefix("Digit"))
        .unwrap_or(&name)
        .to_owned()
}

// ANCHOR: spec
/// One shortcut of the tool, with its default chords.
pub struct ShortcutSpec {
    /// The name in the settings file.
    pub id: &'static str,
    pub name: &'static str,
    pub command: CellCommand,
    pub context: Context,
    /// Runs again and again while the chord is held.
    pub repeats: bool,
    pub defaults: &'static [Chord],
}
// ANCHOR_END: spec

const fn spec(
    id: &'static str,
    name: &'static str,
    command: CellCommand,
    context: Context,
    defaults: &'static [Chord],
) -> ShortcutSpec {
    ShortcutSpec {
        id,
        name,
        command,
        context,
        repeats: false,
        defaults,
    }
}

use CellCommand as C;
use Context::{Dialog, Operator, Scene, Table, Workbench};
use KeyCode as K;

// ANCHOR: table
/// Every shortcut of the tool. The order is the order of the shortcuts
/// window; a context's shortcuts stay together.
pub const SHORTCUTS: &[ShortcutSpec] = &[
    spec(
        "save-alarms",
        "Save alarms",
        C::SaveAlarms,
        Workbench,
        &[Chord::primary(K::KeyS)],
    ),
    spec(
        "save-alarms-as",
        "Save alarms as...",
        C::SaveAlarmsAs,
        Workbench,
        &[Chord::primary(K::KeyS).shift()],
    ),
    // ANCHOR_END: table
    spec(
        "open",
        "Open recording...",
        C::OpenRecording,
        Workbench,
        &[Chord::primary(K::KeyO)],
    ),
    spec(
        "shortcuts",
        "Keyboard shortcuts",
        C::ShowShortcuts,
        Workbench,
        &[Chord::key(K::F1)],
    ),
    spec(
        "quit",
        "Quit",
        C::Quit,
        Workbench,
        &[Chord::primary(K::KeyQ)],
    ),
    spec(
        "pause",
        "Pause or resume",
        C::TogglePause,
        Operator,
        &[Chord::key(K::Space)],
    ),
    // ANCHOR: table_step
    ShortcutSpec {
        repeats: true,
        ..spec("step", "Step", C::Step, Operator, &[Chord::key(K::Period)])
    },
    // ANCHOR_END: table_step
    spec(
        "faster",
        "Faster",
        C::Faster,
        Operator,
        &[Chord::key(K::BracketRight), Chord::key(K::NumpadAdd)],
    ),
    spec(
        "slower",
        "Slower",
        C::Slower,
        Operator,
        &[Chord::key(K::BracketLeft), Chord::key(K::NumpadSubtract)],
    ),
    spec(
        "acknowledge",
        "Acknowledge alarm",
        C::Acknowledge,
        Operator,
        &[Chord::key(K::KeyA)],
    ),
    spec(
        "frame",
        "Frame selection",
        C::FrameSelection,
        Scene,
        &[Chord::key(K::KeyF)],
    ),
    spec(
        "top-view",
        "Top view",
        C::TopView,
        Scene,
        &[Chord::key(K::KeyT)],
    ),
    spec(
        "side-view",
        "Side view",
        C::SideView,
        Scene,
        &[Chord::key(K::KeyS)],
    ),
    spec(
        "reset-view",
        "Reset view",
        C::ResetView,
        Scene,
        &[Chord::key(K::Home)],
    ),
    spec(
        "scene-next",
        "Next station",
        C::SelectNext,
        Scene,
        &[Chord::key(K::ArrowRight)],
    ),
    spec(
        "scene-previous",
        "Previous station",
        C::SelectPrevious,
        Scene,
        &[Chord::key(K::ArrowLeft)],
    ),
    spec(
        "copy",
        "Copy rows",
        C::CopyRows,
        Table,
        &[Chord::primary(K::KeyC)],
    ),
    spec(
        "table-next",
        "Next row",
        C::SelectNext,
        Table,
        &[Chord::key(K::ArrowDown)],
    ),
    spec(
        "table-previous",
        "Previous row",
        C::SelectPrevious,
        Table,
        &[Chord::key(K::ArrowUp)],
    ),
    spec(
        "confirm",
        "Confirm",
        C::Confirm,
        Dialog,
        &[Chord::key(K::Enter)],
    ),
    spec(
        "cancel",
        "Cancel",
        C::Cancel,
        Dialog,
        &[Chord::key(K::Escape)],
    ),
];

// ANCHOR: shortcuts
/// The chords in use, one list per entry of `SHORTCUTS`: the defaults, with
/// the user's changes applied. Both input crates build their bindings from
/// this resource, and rebuild them when it changes.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Shortcuts(Vec<Vec<Chord>>);

impl Default for Shortcuts {
    fn default() -> Self {
        Self(SHORTCUTS.iter().map(|s| s.defaults.to_vec()).collect())
    }
}

impl Shortcuts {
    /// Every shortcut with its chords.
    pub fn iter(
        &self,
    ) -> impl Iterator<Item = (usize, &'static ShortcutSpec, &[Chord])> {
        SHORTCUTS
            .iter()
            .zip(&self.0)
            .enumerate()
            .map(|(i, (spec, chords))| (i, spec, chords.as_slice()))
    }

    pub fn chords(&self, index: usize) -> &[Chord] {
        &self.0[index]
    }

    pub fn set(&mut self, index: usize, chords: Vec<Chord>) {
        self.0[index] = chords;
    }

    /// The shortcut that already uses `chord` where `context` would also be
    /// active, other than the shortcut at `except`.
    pub fn conflict(
        &self,
        chord: Chord,
        context: Context,
        except: usize,
    ) -> Option<usize> {
        self.iter()
            .find(|(i, spec, chords)| {
                *i != except
                    && spec.context.overlaps(context)
                    && chords.contains(&chord)
            })
            .map(|(i, ..)| i)
    }
    // ANCHOR_END: shortcuts

    /// The label of the first chord of the first shortcut that runs
    /// `command`, for menus.
    pub fn label(&self, command: CellCommand, labels: &KeyLabels) -> Option<String> {
        self.iter()
            .filter(|(_, spec, _)| spec.command == command)
            .find_map(|(_, _, chords)| chords.first())
            .map(|chord| chord_label(*chord, labels))
    }

    // ANCHOR: request
    /// The request the shortcut at `index` makes now that its action
    /// started, or `None`.
    ///
    /// Both input crates read the *state* of keys. Release Ctrl+S in the
    /// wrong order and an S is left that is held but was never pressed on
    /// its own, and Side view starts. With `require_press`, a shortcut runs
    /// only in the frame its key went down, as a key press would in any
    /// other program. An action that started with no chord held was mocked:
    /// a test or a script asked.
    pub fn request(
        &self,
        index: usize,
        keys: &ButtonInput<KeyCode>,
        require_press: bool,
    ) -> Option<CommandRequest> {
        let held = self.0[index].iter().copied().find(|c| c.is_held(keys));
        let via = match held {
            Some(chord) if require_press && !keys.just_pressed(chord.key) => {
                return None;
            }
            Some(chord) => Via::Shortcut(chord),
            None => Via::Script,
        };
        Some(CommandRequest {
            command: SHORTCUTS[index].command,
            via,
        })
    }
    // ANCHOR_END: request

    // ANCHOR: overrides
    /// Applies the user's changes. A shortcut the file does not name keeps
    /// its defaults, so a new version can change the defaults the user never
    /// touched. Unknown names and broken chords are skipped and reported.
    pub fn with_changes(changes: &ShortcutSettings) -> (Self, Vec<String>) {
        let mut shortcuts = Self::default();
        let mut problems = Vec::new();
        for (id, texts) in &changes.changed {
            let Some(index) = SHORTCUTS.iter().position(|s| s.id == id) else {
                problems.push(format!("unknown shortcut {id:?}"));
                continue;
            };
            let mut chords = Vec::new();
            for text in texts {
                match text.parse::<Chord>() {
                    Ok(chord) => chords.push(chord),
                    Err(e) => problems.push(e),
                }
            }
            shortcuts.set(index, chords);
        }
        (shortcuts, problems)
    }

    /// The shortcuts that differ from their defaults, for the settings file.
    pub fn changes(&self) -> ShortcutSettings {
        let changed = self
            .iter()
            .filter(|(_, spec, chords)| *chords != spec.defaults)
            .map(|(_, spec, chords)| {
                (
                    spec.id.to_owned(),
                    chords.iter().map(|c| c.to_string()).collect(),
                )
            })
            .collect();
        ShortcutSettings { changed }
    }
    // ANCHOR_END: overrides
}

/// Whether non-repeating shortcuts run only in the frame their key goes
/// down (`Shortcuts::request`). On by default; the trial turns it off to
/// show what the input crates do on their own.
#[derive(Resource)]
pub struct RequireKeyPress(pub bool);

impl Default for RequireKeyPress {
    fn default() -> Self {
        Self(true)
    }
}

// ANCHOR: settings
/// The user's changes to the default shortcuts, saved by `bevy_settings`
/// (Volume 1, Chapter 26) in `settings.toml`:
///
/// ```toml
/// [shortcuts.changed]
/// step = ["KeyN"]
/// ```
#[derive(Resource, SettingsGroup, Reflect, Clone, PartialEq, Debug, Default)]
#[reflect(Resource, SettingsGroup, Default)]
#[settings_group(group = "shortcuts")]
pub struct ShortcutSettings {
    pub changed: BTreeMap<String, Vec<String>>,
}
// ANCHOR_END: settings
