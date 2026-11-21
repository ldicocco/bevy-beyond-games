//! Scenario files: a saved state of the line, with a header that says which
//! format and which configuration it belongs to.
//!
//! Saving is `moonshine-save`'s. Loading reads the file first as a
//! *document*, with every value kept as RON text: that works whatever types
//! the program has today, so the header can be checked, and an old format
//! upgraded, before reflection sees the file and before anything is unloaded.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use bevy::prelude::*;
use bevy::world_serialization::serde::WorldDeserializer;
use moonshine_save::SceneMapper;
use moonshine_save::load::DefaultUnloadFilter;
use moonshine_save::prelude::*;
use ron::value::RawValue;
use serde::de::DeserializeSeed;
use serde::{Deserialize, Serialize};

use crate::line::{Line, LineSetup, SimClock};

// ANCHOR: header
/// The format this program writes. Raise it with every change that old files
/// do not survive, and add a migration from the previous format.
pub const FORMAT: u32 = 2;

/// The oldest format this program can still upgrade.
pub const OLDEST_FORMAT: u32 = 1;

/// The header of every scenario file, saved as a resource. Its type is the
/// one type whose shape must never break: it is read before anything else.
#[derive(Resource, Reflect, Serialize, Deserialize, Debug, Clone, PartialEq)]
#[reflect(Resource)]
#[type_path = "scenario"]
pub struct ScenarioInfo {
    pub format: u32,
    pub name: String,
    pub note: String,
    /// The configuration the state was taken under, and its hash.
    pub config: String,
    pub config_hash: String,
    /// The model's clock when the scenario was saved.
    pub saved_at_s: f64,
}
// ANCHOR_END: header

/// Adds `moonshine-save`'s default observers, which perform a save or a load
/// when a `SaveWorld` or `LoadWorld` event is triggered.
pub struct ScenarioPlugin;

impl Plugin for ScenarioPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<ScenarioInfo>()
            .add_observer(save_on_default_event)
            .add_observer(load_on_default_event);
    }
}

/// FNV-1a over the configuration written as RON: a hash with a fixed
/// definition, like the seeds of Chapter 2.
pub fn config_hash(setup: &LineSetup) -> String {
    let text = ron::to_string(setup).expect("the configuration serializes");
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!("{hash:016x}")
}

// ANCHOR: save
/// Saves the line into `path`: every entity marked `Save`, and the header.
/// Call it between two updates, so the state is the one at a tick boundary.
pub fn save_scenario(world: &mut World, path: &Path, name: &str, note: &str) {
    let setup = world.resource::<LineSetup>();
    let header = ScenarioInfo {
        format: FORMAT,
        name: name.to_string(),
        note: note.to_string(),
        config: setup.name.clone(),
        config_hash: config_hash(setup),
        saved_at_s: line_clock(world),
    };
    world.insert_resource(header);
    world.trigger_save(
        SaveWorld::default_into_file(path).include_resource::<ScenarioInfo>(),
    );
    // The observer queued the save as a command: apply it now.
    world.flush();
}
// ANCHOR_END: save

fn line_clock(world: &mut World) -> f64 {
    let mut clocks = world.query_filtered::<&SimClock, With<Line>>();
    clocks.iter(world).next().map_or(0.0, |clock| clock.now_s)
}

// ANCHOR: document
/// A world file as a document: the same structure as Bevy's world format,
/// with every value kept as RON text, so that any world file can be read,
/// whatever types the program has today.
#[derive(Serialize, Deserialize)]
pub struct Document {
    pub resources: BTreeMap<String, Box<RawValue>>,
    pub entities: BTreeMap<u64, DocumentEntity>,
}

#[derive(Serialize, Deserialize)]
pub struct DocumentEntity {
    pub components: BTreeMap<String, Box<RawValue>>,
}

const HEADER: &str = "scenario::ScenarioInfo";

impl Document {
    pub fn header(&self) -> Result<ScenarioInfo, ScenarioError> {
        let raw = self.resources.get(HEADER).ok_or(ScenarioError::NoHeader)?;
        raw.into_rust()
            .map_err(|e| ScenarioError::Unreadable(e.to_string()))
    }
}
// ANCHOR_END: document

// ANCHOR: migrations
/// Upgrades a document by one format: `MIGRATIONS[0]` turns format 1 into
/// format 2, and so on. A migration never sees the ECS, only RON text.
type Migration = fn(&mut Document) -> Result<(), String>;

const MIGRATIONS: [Migration; (FORMAT - OLDEST_FORMAT) as usize] =
    [counters_onto_the_line];

/// Format 2 keeps the line's counters on the line entity (refactoring 10 of
/// the twin); format 1 kept them in a resource.
fn counters_onto_the_line(document: &mut Document) -> Result<(), String> {
    let counters = document
        .resources
        .remove("line::LineCounters")
        .ok_or("no `line::LineCounters` resource")?;
    let line = document
        .entities
        .values_mut()
        .find(|entity| entity.components.contains_key("line::Line"))
        .ok_or("no entity with `line::Line`")?;
    line.components
        .insert("line::LineCounters".to_string(), counters);
    Ok(())
}
// ANCHOR_END: migrations

/// Why a scenario cannot be loaded. Every check happens before anything in
/// the world is unloaded.
#[derive(Debug, Clone, PartialEq)]
pub enum ScenarioError {
    Unreadable(String),
    NoHeader,
    Newer { found: u32 },
    TooOld { found: u32 },
    Configuration { saved: String, current: String },
    Migration { to: u32, problem: String },
    State(String),
}

impl fmt::Display for ScenarioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(error) => write!(f, "not a world file: {error}"),
            Self::NoHeader => {
                write!(f, "a world file, but not a scenario: no header")
            }
            Self::Newer { found } => write!(
                f,
                "saved by a newer program (format {found}); \
                 this one reads formats {OLDEST_FORMAT} to {FORMAT}"
            ),
            Self::TooOld { found } => write!(
                f,
                "format {found} is no longer supported; \
                 this program reads formats {OLDEST_FORMAT} to {FORMAT}"
            ),
            Self::Configuration { saved, current } => {
                write!(f, "saved under configuration {saved}, not {current}")
            }
            Self::Migration { to, problem } => {
                write!(f, "cannot upgrade to format {to}: {problem}")
            }
            Self::State(error) => write!(f, "the state does not fit: {error}"),
        }
    }
}

// ANCHOR: read
/// Reads a scenario file, checks its header against this program, upgrades
/// an older format, and turns it into a `DynamicWorld`. Does not touch the
/// world's entities: a file that fails here leaves the running line alone.
pub fn read_scenario(
    world: &World,
    path: &Path,
) -> Result<(ScenarioInfo, DynamicWorld), ScenarioError> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| ScenarioError::Unreadable(e.to_string()))?;
    let mut document: Document =
        ron::from_str(&text).map_err(|e| ScenarioError::Unreadable(e.to_string()))?;
    let info = document.header()?;

    // 1. Which format? Refuse what this program cannot know.
    if info.format > FORMAT {
        return Err(ScenarioError::Newer { found: info.format });
    }
    if info.format < OLDEST_FORMAT {
        return Err(ScenarioError::TooOld { found: info.format });
    }
    // 2. Which configuration? A state only fits the line it was taken from.
    let setup = world.resource::<LineSetup>();
    let current = config_hash(setup);
    if info.config_hash != current {
        return Err(ScenarioError::Configuration {
            // Like a git commit, a hash is recognizable by its first digits.
            saved: format!("`{}` ({:.8})", info.config, info.config_hash),
            current: format!("`{}` ({current:.8})", setup.name),
        });
    }
    // 3. Upgrade, one format at a time, and say so in the header.
    for from in info.format..FORMAT {
        let to = from + 1;
        let migrate = MIGRATIONS[(from - OLDEST_FORMAT) as usize];
        migrate(&mut document)
            .map_err(|problem| ScenarioError::Migration { to, problem })?;
        let header = ScenarioInfo {
            format: to,
            ..document.header()?
        };
        let raw = RawValue::from_rust(&header).expect("the header serializes");
        document.resources.insert(HEADER.to_string(), raw);
    }
    // 4. Only now does reflection read the file, with the types of today.
    let text = ron::to_string(&document).expect("a document serializes");
    let registry = world.resource::<AppTypeRegistry>().read();
    let mut asset_server = world.resource::<AssetServer>().clone();
    let mut deserializer = ron::Deserializer::from_str(&text)
        .map_err(|e| ScenarioError::State(e.to_string()))?;
    let state = WorldDeserializer {
        type_registry: &registry,
        load_from_path: &mut asset_server,
    }
    .deserialize(&mut deserializer)
    .map_err(|e| ScenarioError::State(e.to_string()))?;
    Ok((info, state))
}
// ANCHOR_END: read

// ANCHOR: load
/// Loads a scenario: checks it, then lets `moonshine-save` unload every
/// `Save` and `Unload` entity and write the state into the world. Returns
/// the header as it was in the file.
pub fn load_scenario(
    world: &mut World,
    path: &Path,
) -> Result<ScenarioInfo, ScenarioError> {
    let (info, state) = read_scenario(world, path)?;
    world.trigger_load(LoadWorld::<DefaultUnloadFilter>::new(
        LoadInput::World(state),
        SceneMapper::default(),
    ));
    world.flush();
    Ok(info)
}
// ANCHOR_END: load

#[cfg(test)]
mod tests {
    use super::*;
    use crate::line::{build_app, demo_setup};

    fn fixture_text(format: u32) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("assets/scenarios/demo-line-format{format}.scn.ron"));
        std::fs::read_to_string(path).unwrap()
    }

    fn document(text: &str) -> Document {
        ron::from_str(text).unwrap()
    }

    /// The `line::LineCounters` of the line entity, as a RON value.
    fn counters_on_the_line(document: &Document) -> ron::Value {
        let line = document
            .entities
            .values()
            .find(|entity| entity.components.contains_key("line::Line"))
            .unwrap();
        line.components["line::LineCounters"].into_rust().unwrap()
    }

    /// Writes `text` into a scratch file and reads it as a scenario.
    fn read_text(name: &str, text: &str) -> Result<ScenarioInfo, ScenarioError> {
        let dir = std::env::temp_dir().join("ch03_scenarios_unit_tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}.scn.ron"));
        std::fs::write(&path, text).unwrap();
        let app = build_app(demo_setup());
        read_scenario(app.world(), &path).map(|(info, _)| info)
    }

    #[test]
    fn the_committed_files_belong_to_the_demo_configuration() {
        // The hash has a fixed definition: if it changed, every committed
        // scenario would be refused as one of another configuration.
        assert_eq!(config_hash(&demo_setup()), "077d4e6511e526e4");
        let mut other = demo_setup();
        other.run_seed += 1;
        assert_ne!(config_hash(&other), config_hash(&demo_setup()));
    }

    #[test]
    fn the_migration_moves_the_counters_onto_the_line() {
        let mut old = document(&fixture_text(1));
        let saved: ron::Value =
            old.resources["line::LineCounters"].into_rust().unwrap();
        MIGRATIONS[0](&mut old).unwrap();
        assert!(!old.resources.contains_key("line::LineCounters"));
        assert_eq!(counters_on_the_line(&old), saved);
        // The file of format 2 was saved from the same run: same counters.
        assert_eq!(counters_on_the_line(&document(&fixture_text(2))), saved);
    }

    #[test]
    fn a_migration_says_what_it_misses() {
        let mut empty = document("(resources: {}, entities: {})");
        assert_eq!(
            counters_onto_the_line(&mut empty),
            Err("no `line::LineCounters` resource".to_string())
        );
        let mut no_line = document(&fixture_text(1));
        no_line
            .entities
            .retain(|_, entity| !entity.components.contains_key("line::Line"));
        assert_eq!(
            counters_onto_the_line(&mut no_line),
            Err("no entity with `line::Line`".to_string())
        );
    }

    #[test]
    fn files_that_are_not_scenarios_are_refused() {
        let error = read_text("not-ron", "line: [1, 2").unwrap_err();
        assert!(matches!(error, ScenarioError::Unreadable(_)), "{error}");
        let missing = Path::new("no/such/file.scn.ron");
        let app = build_app(demo_setup());
        let error = read_scenario(app.world(), missing).map(|_| ()).unwrap_err();
        assert!(matches!(error, ScenarioError::Unreadable(_)), "{error}");
        let error =
            read_text("no-header", "(resources: {}, entities: {})").unwrap_err();
        assert_eq!(error, ScenarioError::NoHeader);
        let broken_header = fixture_text(FORMAT).replace("saved_at_s:", "saved_at:");
        let error = read_text("broken-header", &broken_header).unwrap_err();
        assert!(matches!(error, ScenarioError::Unreadable(_)), "{error}");
    }

    #[test]
    fn formats_older_than_the_oldest_are_refused() {
        let text = fixture_text(1).replace("format: 1,", "format: 0,");
        let error = read_text("format-0", &text).unwrap_err();
        assert_eq!(error, ScenarioError::TooOld { found: 0 });
        assert_eq!(
            error.to_string(),
            "format 0 is no longer supported; this program reads formats 1 to 2"
        );
    }

    #[test]
    fn a_failed_migration_names_the_format_it_was_going_to() {
        let text = fixture_text(1);
        let start = text.find("    \"line::LineCounters\"").unwrap();
        let end = start + text[start..].find("),\n").unwrap() + 3;
        let without_counters = format!("{}{}", &text[..start], &text[end..]);
        let error = read_text("format-1-no-counters", &without_counters).unwrap_err();
        assert_eq!(
            error.to_string(),
            "cannot upgrade to format 2: no `line::LineCounters` resource"
        );
    }

    #[test]
    fn an_upgraded_header_keeps_what_the_file_said() {
        let info = read_text("format-1", &fixture_text(1)).unwrap();
        assert_eq!(info.format, 1);
        assert_eq!(info.config_hash, "077d4e6511e526e4");
        assert_eq!(info.saved_at_s, 7200.0);
    }

    #[test]
    fn a_configuration_is_named_with_the_first_digits_of_its_hash() {
        let text = fixture_text(FORMAT).replace("077d4e6511e526e4", "0123456789abcdef");
        let error = read_text("other-hash", &text).unwrap_err();
        assert_eq!(
            error.to_string(),
            "saved under configuration `demo line` (01234567), not `demo line` \
             (077d4e65)"
        );
    }
}
