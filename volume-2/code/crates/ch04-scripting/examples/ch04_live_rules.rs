// harness: window frame=600
//! The twin with a rule file that reloads when it is saved (Volume 2,
//! Chapter 4).
//!
//! The plant `line1-rules` gives parts due dates; the drill takes them by
//! `rules/edd.rhai`, and the mill stops for planned services by
//! `rules/mill_service.rhai`. A scripted operator edits the drill's rule file
//! while the twin runs: first a save with a syntax error, which the twin
//! refuses (an alarm, and the previous version keeps deciding), then a
//! correct new rule, which takes over at the next decision. The panel at the
//! top right lists every version of the file and when it appeared.
//!
//! The program works on copies of `twin2-app`'s assets in a temporary folder,
//! so the operator's edits never touch the book's files.
//!
//! Run with: `cargo run -p ch04-scripting --example ch04_live_rules`

use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use twin2_control::prelude::*;
use twin2_core::prelude::*;
use twin2_scenarios::prelude::*;
use twin2_viz::TwinVizPlugin;

const RULE: &str = "rules/edd.rhai";

// ANCHOR: main
fn main() -> AppExit {
    let folder = copy_assets().expect("a temporary copy of twin2-app's assets");
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Live rules".into(),
                        resolution: (1280, 720).into(),
                        ..default()
                    }),
                    ..default()
                })
                // The copies, watched: a saved file reloads.
                .set(AssetPlugin {
                    file_path: folder.to_string_lossy().into_owned(),
                    watch_for_changes_override: Some(true),
                    ..default()
                }),
        )
        .add_plugins((
            TwinCorePlugin::default(),
            TwinScenariosPlugin {
                plant: "line1-rules".to_string(),
                seed: None,
            },
            TwinControlPlugin,
            TwinVizPlugin,
        ))
        .insert_resource(SimSpeed(600.0))
        .insert_resource(Operator {
            folder,
            step: Step::Watch,
            waited_s: 0.0,
        })
        .add_systems(Startup, spawn_rules_panel)
        // Two warm hours first, as in `twin2-app`, so that the KPIs mean
        // something by the time the operator edits the rule.
        .add_systems(
            OnEnter(AppState::Ready),
            (|world: &mut World| fast_forward(world, Duration::from_secs(7200)))
                .after(TwinStartup),
        )
        .add_systems(
            Update,
            (operate, update_rules_panel).run_if(in_state(AppState::Ready)),
        )
        .run()
}
// ANCHOR_END: main

/// Copies `twin2-app/assets` into a fresh temporary folder, canonicalized
/// because file watchers report canonical paths (Volume 1, Chapter 16).
fn copy_assets() -> std::io::Result<PathBuf> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../twin2-app/assets");
    let target = std::env::temp_dir().join("ch04_live_rules");
    if target.exists() {
        std::fs::remove_dir_all(&target)?;
    }
    copy_dir(&source, &target)?;
    target.canonicalize()
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            copy_dir(&path, &to.join(entry.file_name()))?;
        } else {
            std::fs::copy(&path, to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

// ANCHOR: operator
/// What the scripted operator does next.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    /// Watch the twin run on the first version for a while.
    Watch,
    /// A save with a syntax error is on its way.
    Broken,
    /// The corrected rule is on its way.
    Fixed,
    Done,
}

#[derive(Resource)]
struct Operator {
    folder: PathBuf,
    step: Step,
    /// Real seconds since the last step: a person types, saves and looks.
    waited_s: f32,
}

/// The broken save: the closing brace of the loop is missing.
const BROKEN: &str = "\
// Earliest due date, saved half edited.
fn dispatch(now, parts) {
    let best = parts[0];
    for part in parts {
        if part.due_s < best.due_s {
            best = part;
        }
    best.serial
}
";

/// The new rule: the part with the least slack, the time left until its
/// due date minus the work still ahead of it at this station.
const LEAST_SLACK: &str = "\
// Least slack: the part with the least time to spare.
fn dispatch(now, parts) {
    let best = parts[0];
    for part in parts {
        if part.due_s - now - part.work_s < best.due_s - now - best.work_s {
            best = part;
        }
    }
    best.serial
}
";

/// Saves the rule file twice, each time once the twin has handled the
/// previous version (refused, or loaded) and two seconds have passed.
fn operate(mut operator: ResMut<Operator>, log: Res<RuleLog>, time: Res<Time<Real>>) {
    operator.waited_s += time.delta_secs();
    let versions = log.get(RULE).map_or(0, |rule| rule.versions.len());
    let last_refused = log
        .get(RULE)
        .and_then(|rule| rule.versions.last())
        .is_some_and(|version| version.refused.is_some());
    let handled = match operator.step {
        Step::Watch => versions == 1,
        Step::Broken => versions == 2 && last_refused,
        Step::Fixed => versions == 3 && !last_refused,
        Step::Done => false,
    };
    if !handled || operator.waited_s < 2.0 {
        return;
    }
    let (step, content) = match operator.step {
        Step::Watch => (Step::Broken, Some(BROKEN)),
        Step::Broken => (Step::Fixed, Some(LEAST_SLACK)),
        _ => (Step::Done, None),
    };
    if let Some(content) = content {
        let path = operator.folder.join(RULE);
        std::fs::write(&path, content).expect("the copy of the rule file");
    }
    operator.step = step;
    operator.waited_s = 0.0;
}
// ANCHOR_END: operator

#[derive(Component)]
struct RulesPanel;

fn spawn_rules_panel(mut commands: Commands) {
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: px(84),
            right: px(12),
            width: px(560),
            padding: UiRect::axes(px(10), px(6)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.07, 0.08, 0.10, 0.85)),
        children![(
            Text::new("rules"),
            TextFont::from_font_size(FontSize::Px(13.0)),
            RulesPanel,
        )],
    ));
}

// ANCHOR: panel
/// Every version of each rule file, as the host recorded it, with the time
/// it appeared on the line's clock, and the file's calls.
fn update_rules_panel(
    log: Res<RuleLog>,
    operator: Res<Operator>,
    stations: Query<(&Name, &StationRules)>,
    mut panel: Single<&mut Text, With<RulesPanel>>,
) {
    let mut text = String::new();
    for rule in &log.rules {
        let users: Vec<String> = stations
            .iter()
            .filter(|(_, rules)| {
                rules.dispatch == rule.path || rules.service == rule.path
            })
            .map(|(name, _)| name.to_string())
            .collect();
        text += &format!(
            "{} ({}): {} calls, {} failed\n",
            rule.path,
            users.join(", "),
            rule.calls,
            rule.failures
        );
        for version in &rule.versions {
            let seconds = version.since_s.floor() as u64;
            let state = match &version.refused {
                None => "loaded".to_string(),
                Some(reason) => {
                    let short: String = reason.chars().take(34).collect();
                    format!("refused: {short}...")
                }
            };
            text += &format!(
                "  {:08x}  {:02}:{:02}:{:02}  {state}\n",
                version.hash >> 32,
                seconds / 3600,
                seconds / 60 % 60,
                seconds % 60
            );
        }
    }
    text += &format!("operator: {:?}", operator.step);
    panel.0 = text;
}
// ANCHOR_END: panel
