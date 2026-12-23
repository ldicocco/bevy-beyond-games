//! Scenario files: the twin's state, saved with `moonshine-save`, with a
//! header that says which format and which configuration it belongs to, and
//! read back as a document before anything is unloaded (Volume 2, Chapter 3).

use std::collections::BTreeMap;
use std::fmt;
use std::fs::File;
use std::path::Path;

use bevy::prelude::*;
use bevy::world_serialization::WorldFilter;
use bevy::world_serialization::serde::WorldDeserializer;
use moonshine_save::SceneMapper;
use moonshine_save::load::DefaultUnloadFilter;
use moonshine_save::prelude::*;
use ron::value::RawValue;
use serde::de::DeserializeSeed;
use serde::{Deserialize, Serialize};
use twin2_core::prelude::*;

// ANCHOR: header
/// The format this program writes. Raise it with every change to a saved
/// type that old files do not survive, and add a migration to `MIGRATIONS`.
/// Format 2 keeps the line's measurements on the line entity (refactoring
/// 10 of the plan of this series).
pub const FORMAT: u32 = 2;

/// The oldest format this program can still upgrade.
pub const OLDEST_FORMAT: u32 = 1;

/// The header of every scenario file, saved as a resource and read before
/// anything else: the one type whose shape must never break.
#[derive(Resource, Reflect, Serialize, Deserialize, Debug, Clone, PartialEq)]
#[reflect(Resource)]
#[type_path = "twin"]
pub struct ScenarioInfo {
    pub format: u32,
    pub name: String,
    pub note: String,
    /// The line the state belongs to: its name, and the hash of its
    /// structure (`structure_hash`), which a loading line must share.
    pub line: String,
    pub structure: String,
    /// The run of the saving process, and how far it had come.
    pub run: u32,
    pub run_time_s: f64,
}
// ANCHOR_END: header

// ANCHOR: structure_hash
/// The hash of what a saved state must fit: the stations, by name and in
/// process order, the number of conveyors and the length of a step. Values
/// that the core patches into a running line (cycle times, failure rates,
/// belts, positions) are not part of it: a scenario loads into a line whose
/// parameters were edited since, and takes them over (Chapter 1's rule). Nor
/// is anything a later chapter adds to the configuration, so old files stay
/// loadable. FNV-1a, a hash with a fixed definition, like the stream seeds.
pub fn structure_hash(config: &LineConfig) -> String {
    let names: Vec<&str> = config.stations.iter().map(|s| s.name.as_str()).collect();
    let structure = format!(
        "stations {}; conveyors {}; step {} s",
        names.join(", "),
        config.conveyors.len(),
        config.step_s
    );
    let hash = structure
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        });
    format!("{hash:016x}")
}
// ANCHOR_END: structure_hash

/// Why a scenario cannot be saved or loaded. A load is refused before
/// anything in the world changes.
#[derive(Debug, Clone, PartialEq)]
pub enum ScenarioError {
    NoLine,
    Write(String),
    Read(String),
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
            Self::NoLine => write!(f, "there is no line to save"),
            Self::Write(error) => write!(f, "cannot write the file: {error}"),
            Self::Read(error) => write!(f, "cannot read the file: {error}"),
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
                write!(f, "saved for another line: {saved}, not {current}")
            }
            Self::Migration { to, problem } => {
                write!(f, "cannot upgrade to format {to}: {problem}")
            }
            Self::State(error) => write!(f, "the state does not fit: {error}"),
        }
    }
}

impl std::error::Error for ScenarioError {}

// ANCHOR: save
/// Saves the twin's state into `path`: the entities of the model with the
/// components on the model's allow-list, and the header. Call it between
/// two updates, at a tick boundary.
pub fn save_scenario(
    world: &mut World,
    path: &Path,
    name: &str,
    note: &str,
) -> Result<ScenarioInfo, ScenarioError> {
    let mut lines =
        world.query_filtered::<(&LineRun, &SimClock), With<ProductionLine>>();
    let (run, clock) = lines.iter(world).next().ok_or(ScenarioError::NoLine)?;
    let (run, run_time_s) = (run.number, clock.now_s - run.started_at_s);
    let config = world.resource::<LineConfig>();
    let header = ScenarioInfo {
        format: FORMAT,
        name: name.to_string(),
        note: note.to_string(),
        line: config.name.clone(),
        structure: structure_hash(config),
        run,
        run_time_s,
    };
    world.insert_resource(header.clone());

    // Open the file here, so that a folder that cannot be written is an
    // error for the caller, not a line in the log.
    if let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(folder)
            .map_err(|e| ScenarioError::Write(e.to_string()))?;
    }
    let file = File::create(path).map_err(|e| ScenarioError::Write(e.to_string()))?;
    let mut save = SaveWorld::default_into_stream(file);
    // The model's components, and what other plugins add (Chapter 11).
    save.components = saved_components_with(world.get_resource::<SavedExtras>());
    // Since format 2, the header is the only resource.
    save.resources = WorldFilter::deny_all().allow::<ScenarioInfo>();
    world.trigger_save(save);
    // The observer queued the save as a command: apply it now.
    world.flush();
    Ok(header)
}
// ANCHOR_END: save

/// A world file as a document: Bevy's world format with every value kept as
/// RON text, so that any world file can be read whatever types it names.
#[derive(Serialize, Deserialize)]
pub struct Document {
    pub resources: BTreeMap<String, Box<RawValue>>,
    pub entities: BTreeMap<u64, DocumentEntity>,
}

#[derive(Serialize, Deserialize)]
pub struct DocumentEntity {
    pub components: BTreeMap<String, Box<RawValue>>,
}

const HEADER: &str = "twin::ScenarioInfo";

impl Document {
    /// The scenario's header, as this program reads it.
    pub fn header(&self) -> Result<ScenarioInfo, ScenarioError> {
        let raw = self.resources.get(HEADER).ok_or(ScenarioError::NoHeader)?;
        raw.into_rust()
            .map_err(|e| ScenarioError::Unreadable(e.to_string()))
    }
}

/// Upgrades a document by one format: `MIGRATIONS[0]` turns format 1 into
/// format 2, and so on.
type Migration = fn(&mut Document) -> Result<(), String>;

// ANCHOR: migrations
const MIGRATIONS: [Migration; (FORMAT - OLDEST_FORMAT) as usize] =
    [line_state_onto_the_line];

/// Format 1 to 2: the KPIs, their history, the alarm log and the part
/// serials were resources; since refactoring 10 they are components of the
/// line entity. Their values do not change, only where they are.
fn line_state_onto_the_line(document: &mut Document) -> Result<(), String> {
    let line = document
        .entities
        .values_mut()
        .find(|entity| entity.components.contains_key("twin::ProductionLine"))
        .ok_or("the file has no line entity")?;
    for path in [
        "twin::LineKpis",
        "twin::KpiHistory",
        "twin::AlarmLog",
        "twin::PartSerials",
    ] {
        let value = document
            .resources
            .remove(path)
            .ok_or_else(|| format!("a format 1 file without `{path}`"))?;
        line.components.insert(path.to_string(), value);
    }
    Ok(())
}
// ANCHOR_END: migrations

// ANCHOR: read
/// Reads a scenario file, checks its header against this program and its
/// configuration, upgrades an older format, and deserializes the state with
/// today's types. Changes nothing in the world.
pub fn read_scenario(
    world: &World,
    path: &Path,
) -> Result<(ScenarioInfo, DynamicWorld), ScenarioError> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| ScenarioError::Read(e.to_string()))?;
    let mut document: Document =
        ron::from_str(&text).map_err(|e| ScenarioError::Unreadable(e.to_string()))?;
    let info = document.header()?;
    if info.format > FORMAT {
        return Err(ScenarioError::Newer { found: info.format });
    }
    if info.format < OLDEST_FORMAT {
        return Err(ScenarioError::TooOld { found: info.format });
    }
    let config = world.resource::<LineConfig>();
    let current = structure_hash(config);
    if info.structure != current {
        return Err(ScenarioError::Configuration {
            // Like a git commit, a hash is recognizable by its first digits.
            saved: format!("`{}` ({:.8})", info.line, info.structure),
            current: format!("`{}` ({current:.8})", config.name),
        });
    }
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
/// Loads a scenario: checks it, lets `moonshine-save` replace the line with
/// the saved one, and makes the loaded line a new run of this process, as a
/// structural change of the configuration would (refactoring 6). Returns
/// the header as it was in the file.
pub fn load_scenario(
    world: &mut World,
    path: &Path,
) -> Result<ScenarioInfo, ScenarioError> {
    let (info, state) = read_scenario(world, path)?;
    // The speed is this process's, not the scenario's: the loaded line keeps
    // the speed of the line it replaces.
    let speed = world
        .try_query_filtered::<&SimSpeed, With<ProductionLine>>()
        .and_then(|mut lines| lines.single(world).ok().copied());
    world.trigger_load(LoadWorld::<DefaultUnloadFilter>::new(
        LoadInput::World(state),
        SceneMapper::default(),
    ));
    world.flush();

    // A new run of this process, which the core must not rebuild: its
    // `BuiltLine` is the configuration as the loaded line has it. If the
    // current configuration differs in values that can be patched, marking
    // it changed lets the core patch them in, by Chapter 1's path.
    let run = world
        .get_resource::<BuiltLine>()
        .map_or(1, |built| built.run + 1);
    let mut lines =
        world.query_filtered::<(&mut LineRun, &mut SimSpeed), With<ProductionLine>>();
    for (mut line_run, mut line_speed) in lines.iter_mut(world) {
        line_run.number = run;
        if let Some(speed) = speed {
            *line_speed = speed;
        }
    }
    let config = loaded_config(world);
    world.insert_resource(BuiltLine { config, run });
    world.resource_mut::<LineConfig>().set_changed();
    world.write_message(LineReconfigured {
        change: LineChange::Structure,
        run,
    });
    Ok(info)
}

/// The current configuration, with the values the loaded line holds: its
/// name, the stations' parameters and positions, and the belts.
fn loaded_config(world: &mut World) -> LineConfig {
    let mut config = world.resource::<LineConfig>().clone();
    let mut lines = world.query_filtered::<&Name, With<ProductionLine>>();
    if let Some(name) = lines.iter(world).next() {
        config.name = name.to_string();
    }
    let mut stations =
        world.query::<(&Station, &StationParams, &Placement, Option<&StationRules>)>();
    for (station, params, placement, rules) in stations.iter(world) {
        if let Some(entry) = config.stations.get_mut(station.index) {
            entry.params = params.clone();
            entry.position = placement.floor.xz();
            config.station_size_m = placement.size;
            // A file saved before Chapter 4 has no rules: Volume 1's.
            entry.rules = rules.cloned().unwrap_or_default();
        }
    }
    let mut conveyors = world.query::<(&Conveyor, &ToStation)>();
    let belts: Vec<_> = conveyors
        .iter(world)
        .map(|(conveyor, to)| (to.0, conveyor.capacity, conveyor.transit_s))
        .collect();
    for (to, capacity, transit_s) in belts {
        // The conveyor into station i is conveyor i - 1.
        let Some(index) = world.get::<Station>(to).map(|s| s.index) else {
            continue;
        };
        if let Some(belt) = index
            .checked_sub(1)
            .and_then(|i| config.conveyors.get_mut(i))
        {
            belt.capacity = capacity;
            belt.transit_s = transit_s;
        }
    }
    config
}
// ANCHOR_END: load

#[cfg(test)]
mod tests {
    use super::*;

    fn format_1_document() -> Document {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/scenarios/line1-format1.scn.ron");
        ron::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn the_structure_hash_ignores_what_the_core_patches() {
        let line1 = LineConfig::default();
        let hash = structure_hash(&line1);
        // Chapter 3 prints it, and every scenario of line 1 carries it.
        assert!(hash.starts_with("e6bd0ab1"), "{hash}");
        let mut patched = line1.clone();
        patched.name = "renamed".to_string();
        patched.seed += 1;
        patched.stations[1].position.x += 1.0;
        patched.conveyors[0].capacity += 1;
        patched.conveyors[0].transit_s *= 2.0;
        assert_eq!(structure_hash(&patched), hash);
    }

    #[test]
    fn the_structure_hash_follows_the_stations_belts_and_step() {
        let line1 = LineConfig::default();
        let hash = structure_hash(&line1);
        let changed = |change: fn(&mut LineConfig)| {
            let mut config = line1.clone();
            change(&mut config);
            structure_hash(&config)
        };
        assert_ne!(changed(|c| c.stations[0].name.push('2')), hash);
        assert_ne!(changed(|c| c.stations.swap(1, 2)), hash);
        assert_ne!(changed(|c| c.conveyors.truncate(3)), hash);
        assert_ne!(changed(|c| c.step_s = 0.25), hash);
    }

    #[test]
    fn the_migration_moves_the_line_state_onto_the_line() {
        let mut document = format_1_document();
        let moved = [
            "twin::LineKpis",
            "twin::KpiHistory",
            "twin::AlarmLog",
            "twin::PartSerials",
        ];
        let before: Vec<String> = moved
            .iter()
            .map(|path| document.resources[*path].get_ron().to_string())
            .collect();
        line_state_onto_the_line(&mut document).unwrap();
        // Only the header is left among the resources.
        let left: Vec<&str> = document.resources.keys().map(String::as_str).collect();
        assert_eq!(left, [HEADER]);
        let line = document
            .entities
            .values()
            .find(|entity| entity.components.contains_key("twin::ProductionLine"))
            .unwrap();
        for (path, value) in moved.iter().zip(before) {
            assert_eq!(line.components[*path].get_ron(), value, "{path}");
        }
    }

    #[test]
    fn a_format_1_file_that_lacks_a_piece_cannot_be_upgraded() {
        let mut document = format_1_document();
        document.resources.remove("twin::PartSerials");
        assert_eq!(
            line_state_onto_the_line(&mut document),
            Err("a format 1 file without `twin::PartSerials`".to_string())
        );
        let mut document = format_1_document();
        for entity in document.entities.values_mut() {
            entity.components.remove("twin::ProductionLine");
        }
        assert_eq!(
            line_state_onto_the_line(&mut document),
            Err("the file has no line entity".to_string())
        );
    }
}
