//! Save and load requests (`SaveScenario`, `LoadScenario`, defined next to
//! `RunState` in `twin2-core`): where the files go, and the observers that
//! perform the requests, whoever triggered them.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use twin2_core::prelude::*;

use super::file::{load_scenario, save_scenario};

/// The folder of the scenario files, relative to the working directory.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct ScenarioFolder(pub PathBuf);

impl Default for ScenarioFolder {
    fn default() -> Self {
        Self(PathBuf::from("scenarios"))
    }
}

/// The file name of scenario `name` in the scenario folder. An empty name
/// becomes one made of the run and its time, such as `run1-2h05m00s`.
pub fn scenario_path(world: &mut World, name: &str) -> PathBuf {
    let folder = world.resource::<ScenarioFolder>().0.clone();
    let name = if name.is_empty() {
        let mut lines =
            world.query_filtered::<(&LineRun, &SimClock), With<ProductionLine>>();
        match lines.iter(world).next() {
            Some((run, clock)) => {
                let s = (clock.now_s - run.started_at_s).round() as u64;
                let time = format!("{}h{:02}m{:02}s", s / 3600, s / 60 % 60, s % 60);
                format!("run{}-{time}", run.number)
            }
            None => "scenario".to_string(),
        }
    } else {
        name.to_string()
    };
    folder.join(format!("{name}.scn.ron"))
}

/// The most recently modified scenario file in `folder`.
pub fn newest_scenario(folder: &Path) -> Option<PathBuf> {
    std::fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".scn.ron"))
        .filter_map(|entry| {
            Some((entry.metadata().ok()?.modified().ok()?, entry.path()))
        })
        .max()
        .map(|(_, path)| path)
}

// ANCHOR: perform_requests
/// Performs a `SaveScenario` request, and reports the outcome in
/// `ScenarioStatus`. The save needs the whole `World`, so it runs as a
/// command, at the end of the system or observer that triggered it.
pub(crate) fn perform_save(request: On<SaveScenario>, mut commands: Commands) {
    let SaveScenario { name, note } = SaveScenario::clone(&request);
    commands.queue(move |world: &mut World| {
        let path = scenario_path(world, &name);
        let stem = path_stem(&path);
        let status = match save_scenario(world, &path, &stem, &note) {
            Ok(_) => ScenarioStatus {
                ok: true,
                message: format!("saved {}", path.display()),
            },
            Err(error) => ScenarioStatus {
                ok: false,
                message: format!("not saved: {error}"),
            },
        };
        world.insert_resource(status);
    });
}

/// Performs a `LoadScenario` request: a named file, or the newest one.
pub(crate) fn perform_load(request: On<LoadScenario>, mut commands: Commands) {
    let name = request.name.clone();
    commands.queue(move |world: &mut World| {
        let path = if name.is_empty() {
            newest_scenario(&world.resource::<ScenarioFolder>().0)
        } else {
            Some(scenario_path(world, &name))
        };
        let status = match path {
            None => ScenarioStatus {
                ok: false,
                message: "no scenario to load".to_string(),
            },
            Some(path) => match load_scenario(world, &path) {
                Ok(info) => ScenarioStatus {
                    ok: true,
                    message: format!("loaded {} (\"{}\")", path.display(), info.name),
                },
                Err(error) => ScenarioStatus {
                    ok: false,
                    message: format!("{} refused: {error}", path.display()),
                },
            },
        };
        world.insert_resource(status);
    });
}
// ANCHOR_END: perform_requests

fn path_stem(path: &Path) -> String {
    let file = path
        .file_name()
        .map_or_else(String::new, |f| f.to_string_lossy().into());
    file.trim_suffix(".scn.ron").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scenario_without_a_name_is_named_after_its_run_and_time() {
        let mut world = World::new();
        world.insert_resource(ScenarioFolder(PathBuf::from("saved")));
        assert_eq!(
            scenario_path(&mut world, ""),
            Path::new("saved/scenario.scn.ron")
        );
        world.spawn((
            ProductionLine,
            LineRun {
                number: 3,
                started_at_s: 1000.0,
            },
            SimClock {
                now_s: 1000.0 + 2.0 * 3600.0 + 5.0 * 60.0 + 0.4,
            },
        ));
        assert_eq!(
            scenario_path(&mut world, ""),
            Path::new("saved/run3-2h05m00s.scn.ron")
        );
        assert_eq!(
            scenario_path(&mut world, "before the change"),
            Path::new("saved/before the change.scn.ron")
        );
    }

    #[test]
    fn the_stem_of_a_scenario_file_drops_both_extensions() {
        assert_eq!(
            path_stem(Path::new("scenarios/run1-1h00m00s.scn.ron")),
            "run1-1h00m00s"
        );
        assert_eq!(path_stem(Path::new("notes.txt")), "notes.txt");
        assert_eq!(path_stem(Path::new("")), "");
        // A name that ends like a file keeps that ending: one suffix goes.
        assert_eq!(path_stem(Path::new("a.scn.ron.scn.ron")), "a.scn.ron");
    }

    #[test]
    fn the_newest_scenario_is_the_last_modified_scenario_file() {
        let folder = std::env::temp_dir()
            .join(format!("twin2_scenarios_newest_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(newest_scenario(&folder), None, "no folder");
        std::fs::create_dir_all(&folder).unwrap();
        let at = |minutes: u64| {
            std::time::SystemTime::UNIX_EPOCH
                + std::time::Duration::from_secs(1_800_000_000 + 60 * minutes)
        };
        for (name, minutes) in
            [("old.scn.ron", 1), ("new.scn.ron", 3), ("notes.txt", 5)]
        {
            let file = std::fs::File::create(folder.join(name)).unwrap();
            file.set_modified(at(minutes)).unwrap();
        }
        let newest = newest_scenario(&folder);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(newest, Some(folder.join("new.scn.ron")));
    }
}
