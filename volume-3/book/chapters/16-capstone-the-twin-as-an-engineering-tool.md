# Chapter 16 · Capstone: The Twin as an Engineering Tool

> [!NOTE]
> **Preliminary, 26 October 2026.** Part III, second and last chapter. This chapter is
> written before the volume's cutoff for crates in spring 2027, on the preliminary
> release of Volume 2's twin, `volume-2-twin-0.1.0` (Volume 2, Chapter 20). Three
> pieces waited for crates: the particles of Chapter 12 and the outlines of Chapter 10
> until Hanabi's release on 1 November and `bevy_mod_outline`'s on 7 November, and the
> schematic of Chapters 8 and 9 for Vello, until the plan stopped waiting on 12 November
> and built it with lyon and Chapter 9's symbols. All three are behind cargo features,
> and the tool runs without them, as this chapter shows.
> Whenever a chapter of this volume changes, this one is checked with it, and it is
> revised after the cutoff.

Volume 2 ended with a twin that does far more than Volume 1's. Its core runs as a
queueing model or as an Avian simulation, its signal layer takes readings from the
model, a recording or an ESP32, and a soft PLC can drive the line while the twin plays
the plant. Its interface, though, is still the one Volume 1 built: Feathers and BSN
panels, a hand-built inspector, a KPI dashboard, a camera that knows only the mouse,
and keys read directly. That was deliberate. Volume 2 had to stand on Volume 1 alone,
so its twin kept the tools Volume 1 had taught.

This volume turned that twin into an engineering tool, one chapter at a time: an
application that engineers arrange around their work, that shows the line in a
drawing and under the sky, that a tablet could run beside the line, and that several
people use at once. Every chapter ended with a section on its piece, and the pieces
are built: six crates beside Volume 2's, on a tagged release of its twin, which
they leave as it is. This chapter writes little new code. It looks at the whole: how
the pieces meet, where Volume 2's seams took them and where they did not reach, and
whether the result still computes what Volume 2's twin computed.

That is also where the volume's organizing idea closes its circle. Volume 1 built an
inspector, a dashboard, a node editor, a camera mapping and its keys by hand, to show
how each one works; every chapter of this volume replaced one of them with a crate
and asked when the hand-built version is enough. Here they are replaced together, in
one application, and the question gets an answer for the whole, with numbers: what the
crates gave, and what they cost.

The new code is one view, a recording of the signals on a timeline, which the plan
left for this chapter, and two programs that measure: what moving around a recording
costs, and what the new interface costs per frame.

**In this chapter you will learn:**

- how to give a working simulation a new interface without touching its model, and
  how to show that you did not
- how the seams Volume 2 cut took this volume's crates, and what had to go around them
- how one command layer serves shortcuts, menus, the console, BRP and remote operators
- how one selection drives the 3D view, the tables, the inspector and a recording
- what a recording of signals can show of a line, and what jumping around in one costs
- what each crate gained over Volume 1's hand-built version, and what it cost, measured

## Where Volume 2 left off

Volume 2's twin, at the release this volume builds on (`volume-2-twin-0.1.0`), is
twelve crates and its ESP32 firmware, about 38,000 lines with their tests. The model runs in a discrete and a physical mode; the
signal layer stands between the plant and everything outside it; the line comes from
TOML files and saves itself as scenarios; and its binaries offer a window, a headless
batch run, a terminal dashboard and a server for BRP, OPC UA, Modbus and MQTT. Version
2 checked itself twice: the complete twin gives, seed for seed, the hourly rows of its
core alone, and it is equivalent to Volume 1's twin on throughput, lead time and work
in progress.

Four of its twelve refactorings were made partly with this volume in mind, and they
decided how much work the engineering tool would be:

| # | Refactoring of Volume 2 | What this volume needed it for |
|---|---|---|
| 1 | The model's types apart from the simulation | the inspector and remote clients register the types without running the tick |
| 5 | Entity references that survive | replication maps the entities a component names |
| 7 | The view split into plugins | the workbench, the models and the touch camera replace plugins one by one |
| 10 | Line-wide state on the line entity | replication carries entities, not resources |

All four held. Nothing in this chapter needed a fifth.

## Starting from a release

Volume 2 started from a tagged copy of Volume 1's twin, because Volume 1's chapter
includes forty regions of that code and could not see it change. This volume does not
copy. Its twin pieces depend on a tagged release of Volume 2's crates, and a crate
would be copied only if this volume had to change it (decision 30 of the plan):

| | A tagged copy | A dependency on the release (chosen) |
|---|---|---|
| The 3D view and the binaries | extended in place | `twin2-viz-extras` and `twin2-studio`, beside Volume 2's crates |
| Volume 2's seams | may be cut again, drifting from Volume 2's text | must carry every extension, which tests them |
| A newer Bevy | ported with the copy | waits for Volume 2's next edition; both volumes stay on 0.20 |
| A fix in Volume 2 | copied by hand | a new release of the twin, and a version bump here |

The release is the git tag `volume-2-twin-0.1.0`, on the commit that holds Volume 2,
Chapter 20's preliminary version. The pieces are a workspace of their own,
`volume-3/code/twin/`, beside the chapters' workspace, whose crates depend on nothing
of Volume 2. The workspace names its release in its manifest, and its path
dependencies point into a folder of that name:

```toml
[workspace.metadata.twin2]
release = "volume-2-twin-0.1.0"

[workspace.dependencies]
twin2-core = { path = "volume-2-twin-0.1.0/crates/twin2-core" }
twin2-viz = { path = "volume-2-twin-0.1.0/crates/twin2-viz" }
twin2-app = { path = "volume-2-twin-0.1.0/crates/twin2-app", default-features = false }
```

The folder is not in the repository. `tools/twin_release.py` exports it from the tag,
with `git archive`, and `--check` compares an existing export with the tag; the
folder is listed in the workspace's `exclude`, because Cargo would otherwise make the
release's crates members of this workspace, and they would inherit its dependencies
instead of keeping Volume 2's. Two alternatives were weighed and left (decision 38): a
git dependency on the book's repository, which Cargo would clone, all 455 MiB of it,
for every reader, and path dependencies from the chapters' workspace, which would have
made the export a setup step for every chapter of the volume.

```sh
python3 tools/twin_release.py            # once, and after a new release
cd volume-3/code/twin
cargo run -p twin2-studio
```

The settings this volume adds, the station models, the site and time of the
realistic view and its quality, live in a view configuration of its own (Chapter 7),
next to Volume 2's line configuration, which stays as released. Volume 2's twin needed
no change for any of the pieces: there is no release 0.1.1.

## The assembled tool

The engineering tool is six crates and about 15,100 lines with their tests:

- `twin2-commands`: one command layer for every front end (Chapters 5, 6 and 15);
- `twin2-workbench`: the docked egui workbench, with the inspector, tables, trends,
  dialogs, two languages, input actions and the recording view (Chapters 1, 2, 5 and
  this one);
- `twin2-viz-extras`: the touch camera, CAD station models with colliders, the
  highlight and the two looks, and, behind cargo features, the flows and the outlines
  (Chapters 4, 7, 10, 12 and 13);
- `twin2-schematic`: the 2D schematic, lyon's shapes with SVG symbols and annotations,
  in a workbench tab behind the cargo feature `schematic` (Chapters 8 and 9);
- `twin2-net`: several operators sharing one twin (Chapter 15);
- `twin2-studio`: the binaries, with the console and BRP (Chapters 6 and 13).

The window shows how they meet. `studio_app`, in `twin2-studio/src/window.rs`, builds
it for the binary `twin2-studio` and for the frame-time program at the end of this
chapter:

```rust
/// The window: the twin (or a client of one), Volume 2's scene, this
/// volume's pieces of the 3D view, the workbench, and in developer builds
/// Chapter 6's tools.
pub fn studio_app(args: &StudioArgs) -> Result<App, String> {
    let mut app = App::new();
    add_view_assets(&mut app);
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: PLANT_ASSETS.into(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Production line digital twin - engineering tool".into(),
                    resolution: (1600, 900).into(),
                    ..default()
                }),
                ..default()
            }),
    );
    match args.connect {
        // A client of a twin served elsewhere (Chapter 15).
        Some(server) => {
            add_client(&mut app, args, server);
            app.add_plugins(DiscreteColliderPickingPlugin);
        }
        None => {
            // The physical mode and its view before the twin's view, which
            // sizes its parts when it is built (as in Volume 2's window).
            add_physics(&mut app, args.physical)?;
            if args.physical {
                app.add_plugins(TwinPhysicsViewPlugin)
                    .insert_resource(PhysicalViewStart::Hall);
            } else {
                app.add_plugins(DiscreteColliderPickingPlugin);
            }
            add_twin(&mut app, args);
            app.add_systems(OnEnter(AppState::Ready), warm_up(args).after(TwinStartup));
        }
    }
    app.add_plugins(
        // Volume 2's scene; its panels and keys give way to the workbench.
        twin_view()
            .disable::<TwinPanelsPlugin>()
            .disable::<TwinKeysPlugin>(),
    )
    .add_plugins(TwinVizExtrasPlugins)
    .add_plugins(WorkbenchPlugin {
        language: args.language.clone(),
        layout: args.layout.clone(),
    })
    .insert_resource(ViewConfigPath(format!(
        "{VIEW_ASSETS}://views/{}.view.toml",
        args.view
    )))
    .insert_resource(args.look)
    .insert_resource(args.clone())
    // Chapter 6's console and BRP, in developer builds.
    .add_plugins(DevTools)
    // Chapter 12's flows at the stations, in builds with `particles`.
    .add_plugins(Flows)
    // Chapter 10's outlines in place of the boxes, in builds with `outlines`.
    .add_plugins(Outlines)
    .add_systems(OnEnter(AppState::Ready), select.after(TwinStartup))
    .add_systems(OnEnter(AppState::Failed), exit_on_failure);
    // A recording named on the command line opens as if chosen in the File
    // menu's dialog.
    if let Some(path) = args.recording.clone() {
        app.insert_resource(RecordingStart(args.recording_at))
            .add_systems(Startup, move |world: &mut World| {
                world.write_message(FileChosen {
                    request: FileRequest::OpenRecording,
                    path: path.clone(),
                });
            });
    }
    Ok(app)
}
```

Read it from the top. The window has a twin of its own, or joins one served elsewhere
with `--connect` (Chapter 15), in which case it has the model's types and never its
tick. A twin of its own is Volume 2's, assembled as Volume 2's binaries assemble it,
in `add_twin`: the core, the plant from its files, the stations' rules, plus this
volume's command layer for the local user. The physical mode comes from Volume 2's
library, `twin2-app`, unchanged, and in the discrete mode the tool adds Avian with
static colliders only, so that stations are picked by their models' triangle meshes in
both modes (Chapter 10).

Then comes the view, and with it the seam that made the rest possible. `twin_view` is
Volume 2's `TwinVizPlugins` without the three plugins that `twin2-viz-extras` replaces:

```rust
/// Volume 2's view without the plugins this crate replaces: the scene stays,
/// with its panels and keys unless the caller leaves them out too.
pub fn twin_view() -> PluginGroupBuilder {
    TwinVizPlugins
        .build()
        .disable::<TwinCameraPlugin>()
        .disable::<TwinStationBoxesPlugin>()
        .disable::<TwinSelectionPlugin>()
}

/// This volume's pieces of the 3D view.
pub struct TwinVizExtrasPlugins;

impl PluginGroup for TwinVizExtrasPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(camera::TouchCameraPlugin)
            .add(cad::CadPlugin)
            .add(config::ViewConfigPlugin)
            .add(models::StationModelsPlugin)
            .add(highlight::HighlightPlugin)
            .add(picking::GatePickingPlugin)
            .add(looks::LooksPlugin)
    }
}
```

The studio disables two more, the Feathers panels and the keys, which the workbench
replaces. What stays of Volume 2's view is `TwinScenePlugin`, the hall, the belts, the
parts and where each station stands. A plugin group lets an application change the set
before it is built, and Volume 2 made each plugin of the group independent of the
others (refactoring 7), so nothing here copies a line of Volume 2's view. The last
lines add the developer tools in builds with `dev-tools` (Chapter 6), the flows and
the outlines in builds with `particles` and `outlines` (Chapters 12 and 10), select the
station that `--select` names once the line exists, and open a recording that
`--recording` names, as if it had been chosen in a dialog.

![The engineering tool on Volume 2's release: the binaries add this volume's four crates, which meet Volume 2's twin at a few places (red). Two crates disable plugins of Volume 2's view; the command layer is the only code that writes the model, through its run control and parameters, and it adds two components of its own; replication carries the model's types as they are.](../images/ch16-architecture.svg)

The red edges are everything this volume does to Volume 2's twin. Two of them take
plugins out of its view. One writes the model: the authority of `twin2-commands`,
through the run state and the speed, as Volume 2's own dashboard did, and a station's
parameters; it also puts two components of its own on the model's entities,
`LineControl` on the line and `StationAlarm` on a station that broke down.
And `twin2-net` replicates the model's components as they are. Everything else reads.

The headless binary, `twin2-studio-headless`, builds the same twin on `MinimalPlugins`.
By default it runs a batch, flat out, and prints Volume 2's report; with `--serve` it
runs the twin in scaled real time and serves it twice, over BRP on localhost and to
operators in windows on port 5720.

## What this version replaces

Each row is one chapter's piece, with its state on 26 October. Where a crate is
missing, the fallback stays inside this volume: Volume 2 is published first, so
nothing can fall back into it.

| Volume 2's twin (Volume 1's interface) | This version | Chapter | On 26 October |
|---|---|---|---|
| A hand-built inspector panel (Feathers) | `bevy-inspector-egui` in a tab, read-only | 1 | built |
| KPI dashboard, alarm list, signal panel | a docked egui workbench; `rfd` dialogs; English and German | 2 | built; Fluent through `fluent-bundle`, kept after `bevy_fluent`'s release (Chapter 2) |
| A mouse-only mapping for the built-in camera | the built-in camera with touch input | 4 | built |
| Keys read directly (Space pauses) | input actions for every command, with `bevy_enhanced_input` | 5 | built; no rebinding dialog yet |
| A BRP server with a custom method | console commands, `twin/command`, `bevy_brp_extras` | 6 | built; no schedule graphs yet |
| Boxes as stations | CAD station models with colliders | 7 | built, with this volume's loaders |
| No 2D view | a schematic in a workbench tab: lyon shapes, SVG symbols, annotations | 8, 9 | built on 12 November, without Vello; behind the `schematic` feature |
| Emissive hover, a gizmo box for selection | highlight channels, or outlines | 10 | built with Chapter 10's boxes and markers; outlines on 12 November, behind the `outlines` feature |
| No flows | particles at the stations, illustrative | 12 | built on 2 November, after Hanabi's release; behind the `particles` feature |
| One look | an engineering drawing and a presentation under the sky | 13 | built; no path-traced still yet |
| BRP for every other program | several operators with roles | 15 | built |
| No way to look back | a recording of the signals on a timeline | this one | built |

Three pieces waited: the particles and the outlines until their releases, and the
schematic until the plan stopped waiting for Vello. None of them blocks the tool: each is a plugin that is either there or not, and nothing else
depends on it. That was a rule from the
plan's first day, and it is the reason the tool runs today.

## One command layer

Volume 1's twin already got one thing right: its dashboard buttons changed the run
state and the speed, never the widgets, so the dashboard stayed correct whoever
changed the model (Volume 1, Chapter 27). The engineering tool takes the idea to its
end. A command, such as pausing, setting the speed or acknowledging an alarm, is a
value:

```rust
/// Everything the twin does on request, whoever asks. The variants say what
/// the user wants, not which key, button, console line or client sent it.
/// Commands that name a station carry its entity; a client of `twin2-net`
/// names it by its own entity, which the network maps to the server's.
#[derive(Serialize, Deserialize, Reflect, Clone, Debug, PartialEq)]
pub enum TwinCommand {
    /// Become the one operator who runs the line (Chapter 15).
    TakeControl,
    ReleaseControl,
    Pause,
    Resume,
    /// Simulated seconds per real second: the line's `SimSpeed`.
    SetSpeed(f64),
    /// Acknowledges the station's alarm: someone has seen it.
    Acknowledge {
        station: Entity,
    },
    /// The station's mean cycle time, in its `StationParams`.
    SetCycleTime {
        station: Entity,
        seconds: f32,
    },
    /// Saves the twin's state as a scenario (Volume 2, Chapter 3); an empty
    /// name lets the twin choose one.
    SaveScenario {
        name: String,
    },
    /// Replaces the twin's state with a saved scenario; an empty name loads
    /// the newest.
    LoadScenario {
        name: String,
    },
    /// Starts a new run of the same line, with another seed if one is given
    /// (Volume 2, Chapter 2).
    Restart {
        seed: Option<u64>,
    },
}
```

The variants say what the user wants, not which key, button, console line or client
sent it. Commands that name a station carry its entity, and `TwinCommand` implements
`MapEntities`, so that a command from a client of Chapter 15, which names the station
by the client's entity, arrives naming the server's.

Five front ends produce these values, and one function decides whether each may run:

```rust
/// Whether `who` may run `command` now. The one place that decides, and
/// pure, so that it can be tested without an app.
pub fn check(
    who: &Operator,
    control: &LineControl,
    command: &TwinCommand,
) -> Result<(), String> {
    let needs = match command {
        TwinCommand::TakeControl
        | TwinCommand::ReleaseControl
        | TwinCommand::Acknowledge { .. }
        | TwinCommand::Pause
        | TwinCommand::Resume
        | TwinCommand::SetSpeed(_)
        | TwinCommand::SaveScenario { .. } => Role::Operator,
        TwinCommand::SetCycleTime { .. }
        | TwinCommand::LoadScenario { .. }
        | TwinCommand::Restart { .. } => Role::Engineer,
    };
    if who.role < needs {
        return Err(format!("{:?} may not {command}", who.role));
    }
    let holds_control = control.holder.as_deref() == Some(who.name.as_str());
    match command {
        TwinCommand::TakeControl => match &control.holder {
            Some(holder) if *holder != who.name => Err(format!("{holder} has control")),
            _ => Ok(()),
        },
        TwinCommand::ReleaseControl if !holds_control => {
            Err("you do not have control".into())
        }
        // Acknowledging says that someone saw the alarm; it changes nothing
        // in the line, so it needs no control.
        TwinCommand::Acknowledge { .. } | TwinCommand::ReleaseControl => Ok(()),
        _ if !holds_control => Err("take control first".into()),
        TwinCommand::SetSpeed(speed) if !(0.1..=1200.0).contains(speed) => {
            Err(format!("speed {speed} is outside 0.1 to 1200"))
        }
        TwinCommand::SetCycleTime { seconds, .. }
            if !(1.0..=3600.0).contains(seconds) =>
        {
            Err(format!("cycle time {seconds} s is outside 1 to 3600 s"))
        }
        TwinCommand::SaveScenario { name } | TwinCommand::LoadScenario { name }
            if name.contains(['/', '\\', '.']) =>
        {
            Err(format!("{name}: a scenario's name, not a path"))
        }
        _ => Ok(()),
    }
}
```

`check` is pure: it takes who asks, who controls the line and the command, and
answers. The role comes first, a viewer watches, an operator runs the line, an engineer
also changes it; then control, which only one user holds at a time (Chapter 15), and
which acknowledging an alarm does not need, because acknowledging changes nothing in
the line, it says that someone has seen the alarm; then the ranges. Being pure, it is
tested without an app, and it is the only place where those rules live.

Around it, the authority's `execute` carries a command out if `check` lets it, writes
the model, and logs what happened, applied or not, with who asked. It runs where the
simulation runs: in a standalone twin, or in the server. A front end never calls it,
with one exception below; it writes an `Issue`, and the desk of `twin2-commands` gives
the command an id, keeps it as pending, and sends a `CommandRequest`. In a standalone
twin, the request reaches the authority as the local user's through a hop of two small
systems; in a client, it travels over renet2 and reaches the server's authority as the
connected user's. The reply comes back the same way, and the desk settles the entry.
A pause from a shortcut is therefore checked, logged and answered exactly as a pause
from a remote operator, and the status bar shows the outcome of either.

![One command layer, five front ends. Shortcuts and menus become workbench actions; those that change the line, and console lines, become an Issue for the desk, which sends a request to the authority, through a local hop or the network, and settles the reply. A BRP method runs between frames with the world to itself, so it calls the authority's execute directly. Every command is checked, applied or refused, and logged.](../images/ch16-commands.svg)

The exception is BRP. A BRP method runs between frames, with the world to itself
(Chapter 6), so `twin/command` parses its console line, resolves the station names to
entities and calls `execute` directly, as the process's local user, and the answer is
the outcome. The console parses the same grammar with `clap`, but goes through the
desk, like a shortcut. Whichever way a command comes, the authority logs it, with who
sent it and what came of it, and the headless server prints each entry as it is made;
the walkthrough at the end of this chapter shows a few.

Two consequences are worth stating. A viewer's window does not merely hide the Pause
button; its shortcut still sends the request, which the authority refuses, so the
rule holds even for a front end that forgot to hide something. And a front end that
does not exist yet, a web page or an agent, needs no rules of its own: it produces
`TwinCommand` values, and the authority decides.

## The workbench

The workbench is the window. Its views are a plain enum, nine of them since this
chapter: the 3D scene, the stations, trends, alarms, the inspector, the selected
station's signals, the commands this window sent, the recording view and, in
developer builds, the whole world. Every view is a function of the world that draws
into the `Ui` it is given and knows nothing about tabs, so `egui_dock` arranges them
as the user likes (Chapter 2). The arrangement is saved per role, one file each, in
the user's preferences directory: an engineer who also operates the line keeps both
layouts. A layout written by a later version, naming a view this one does not have,
loses that view and keeps the rest.

The role shapes more than the layout. A viewer's menu bar has no Run menu, and the
scenario entries of its File menu are disabled; an operator saves scenarios but loads
none, since loading replaces the line's state; an engineer gets everything. The run
bar shows who has control and offers to take it when it is free. Underneath, every
menu entry and every shortcut writes the same `WorkbenchAction`, and an action that
changes the line becomes a `TwinCommand` for the desk, so the role in the menus is a
convenience and the authority is the rule.

Three views needed a decision of their own.

- **The inspector is read-only.** Chapter 1's widgets edit any reflected field, and
  the tool shows the station's components through them. But what the simulation writes
  must not be edited, and what a user may change must not be edited in place either:
  on a client, the component is a replica that the next update overwrites. So the tab
  shows every component read-only, and the one field an engineer may change, the mean
  cycle time, is a number box whose change becomes a `SetCycleTime` command.
- **The signals tab shows quality.** A reading without its quality is a number you
  cannot trust (Volume 2, Chapter 6); the tab shows each of the selected station's
  signals with its value and its quality, colored when it is not good.
- **The alarms are the tool's own.** Volume 2's twin logs what happens, the newest
  eight entries on the line entity, but keeps no state that anyone could acknowledge.
  `twin2-commands` raises a `StationAlarm` on a station when it breaks down and keeps
  it until the station is both repaired and acknowledged, the usual rule in plant alarm
  systems; replication carries it with the station, so every operator sees the same
  alarms.

The shortcuts are Chapter 5's table, with contexts that follow who has the keyboard:
the scene's keys work while its tab has the focus, and the keys that change the line
from a single press, Space, the brackets and A, are in an Operator context that is off
while the user types. The languages are English and German, compiled in rather than
loaded, so that the workbench has all its texts from the first frame.

## A recording on a timeline

The plan left one piece to this chapter: a timeline for a recording of Volume 2,
Chapter 17, "played through the replay source, so the other tabs show the replayed
line without knowing it". Building it showed why that sentence could not stand.

A recording holds the plant's signals, not the model. Volume 2's recorder writes every
sample of every sensor and actuator, the changes of their quality, the actuators'
commands and the states of the links, each signal on its own channel of an MCAP file
with an index at the end. What it does not hold is the model: no part on a belt, no
queue, no KPI. Played through a replay source, a recording feeds the signal layer, and
only what reads signals would follow it: the signals tab would show the night, while
the stations, the trends and the 3D view kept showing the live line, which still runs
its own simulation. Worse, a replay source replaces the simulation as the source of
those signals, so the live twin would lose its own readings for as long as the
replay ran. Volume 2's replay is meant for that: its shadow mode feeds a running
twin's sensors from a recording on purpose and compares (Volume 2, Chapter 17).

So the recording view reads the file, as Chapter 17's replay panel did, and leaves the
live twin alone. At its cursor it shows what the sensors said then, station by
station; the stations are the live line's, so a click on one selects it in the 3D view
and the inspector too. The whole piece is one module, `twin2-workbench/src/timeline.rs`,
and one resource:

```rust
/// An open recording, its moments, and where the cursor stands.
#[derive(Resource)]
pub struct RecordingTimeline {
    pub recording: McapRecording,
    /// The file's name, for the view's title.
    pub name: String,
    /// The stations in the recording: the equipment with a `busy` sensor.
    pub stations: Vec<String>,
    /// The moments worth a jump, in the recording's time.
    pub marks: Vec<Mark>,
    /// Good parts out of the last station, for the overview.
    pub output: Vec<[f64; 2]>,
    /// The cursor, in the recording's time: seconds since its start.
    pub cursor_s: f64,
    /// Every signal's last sample before the cursor, by tag.
    pub state: BTreeMap<String, RecordedSample>,
    pub playing: bool,
    /// Recorded seconds per real second while playing.
    pub speed: f64,
    /// What the last move of the cursor cost.
    pub last_move: Option<Move>,
}

/// A moment in the recording: a station broke down, went into maintenance,
/// or one of its signals lost its quality.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub at_s: f64,
    pub station: String,
    pub kind: MarkKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    Breakdown,
    Maintenance,
    BadSignal,
}

/// How the cursor got where it is, and what that cost.
#[derive(Clone, Copy, Debug)]
pub struct Move {
    /// A step reads the samples between the old and the new cursor; a jump
    /// reads the state of every signal at the new one.
    pub jump: bool,
    pub samples: usize,
    pub took: Duration,
}
```

Opening a recording reads its summary and its tag map, and then two signals per
station: `fault` and `maintenance`. A rising edge of a station's `fault` sensor is a
breakdown, and a mark on the timeline; a signal whose quality turned uncertain or bad
after its first value is a mark too:

```rust
/// Opens a recording made by Volume 2's recorder and finds its moments:
/// the rising edges of the stations' `fault` and `maintenance` sensors,
/// and every signal that turned uncertain or bad after its first value.
pub fn open(path: &Path) -> Result<Self, String> {
    let failed = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let recording = McapRecording::open(path).map_err(|e| failed(&e))?;
    let mut stations: Vec<String> = Vec::new();
    let mut station_of = HashMap::new();
    for row in recording.tag_rows() {
        // Belts carry signals too; stations are what can be busy.
        let busy = format!("{}.{}", station_prefix(&row.station), suffix::BUSY);
        if row.tag == busy && !stations.contains(&row.station) {
            stations.push(row.station.clone());
        }
        station_of.insert(row.tag.clone(), row.station.clone());
    }
    let start = recording.start_s();
    let tags = |end: &str| -> Vec<String> {
        let tags = stations
            .iter()
            .map(|s| format!("{}.{end}", station_prefix(s)));
        tags.filter(|tag| recording.signal(tag).is_some()).collect()
    };
    let mut marks = Vec::new();
    for (end, kind) in [
        (suffix::FAULT, MarkKind::Breakdown),
        (suffix::MAINTENANCE, MarkKind::Maintenance),
    ] {
        let selection = Selection::all().tags(tags(end));
        let samples = recording.samples(&selection).map_err(|e| failed(&e))?;
        let mut on: HashMap<&str, bool> = HashMap::new();
        for sample in &samples {
            let now = sample.value.as_bool() == Some(true);
            let was = on.insert(&sample.tag, now).unwrap_or(false);
            if now && !was {
                marks.push(Mark {
                    at_s: sample.arrived_s - start,
                    station: station_of
                        .get(&sample.tag)
                        .cloned()
                        .unwrap_or_default(),
                    kind,
                });
            }
        }
    }
    let events = recording.quality_events(&Selection::all());
    for event in events.map_err(|e| failed(&e))? {
        if event.from != Quality::Bad(Cause::NoValue) && !event.to.is_good() {
            marks.push(Mark {
                at_s: event.at_s - start,
                station: station_of.get(&event.tag).cloned().unwrap_or_default(),
                kind: MarkKind::BadSignal,
            });
        }
    }
    marks.sort_by(|a, b| a.at_s.total_cmp(&b.at_s));
    let name = path
        .file_name()
        .map_or_else(String::new, |f| f.to_string_lossy().into_owned());
    let mut timeline = Self {
        recording,
        name,
        stations,
        marks,
        output: Vec::new(),
        cursor_s: 0.0,
        state: BTreeMap::new(),
        playing: false,
        speed: 60.0,
        last_move: None,
    };
    timeline.order_like(&[]).map_err(|e| failed(&e))?;
    Ok(timeline)
}
```

The stations are whatever has a `busy` sensor: belts carry signals too, and the tag
map knows no other difference. Nor does it keep the line's order, so the view puts the
stations in the live line's order once the line exists, and the overview above the
tables draws the good parts of the last one, the line's output.

What a station "is" at the cursor comes from its sensors, by the model's names, so
that the table colors them as the live tables do:

```rust
/// A station as its sensors saw it at the cursor: its status, by the
/// model's names, and its good parts.
pub fn station_at(&self, station: &str) -> (StationStatus, u64) {
    let prefix = station_prefix(station);
    let sample = |end: &str| self.state.get(&format!("{prefix}.{end}"));
    let on = |end: &str| sample(end).and_then(|s| s.value.as_bool()) == Some(true);
    let status = if on(suffix::FAULT) {
        StationStatus::Down
    } else if on(suffix::MAINTENANCE) {
        StationStatus::Maintenance
    } else if on(suffix::BLOCKED) {
        StationStatus::Blocked
    } else if on(suffix::BUSY) {
        StationStatus::Working
    } else {
        StationStatus::Starved
    };
    let good = sample(suffix::GOOD_COUNT).map_or(0.0, |s| s.value.to_f64());
    (status, good as u64)
}
```

### What a jump costs

The plan asked one question about the timeline: what seeking back costs. A recording
is read forward, chunk by chunk, so the obvious way to show the state at 07:58 is to
read everything from the start to 07:58. The MCAP index allows another: for each
signal, read backwards from the target time and stop at the first sample. The view
uses both:

```rust
/// Moves the cursor. A short move forward reads only the samples in
/// between, as playing does; a move back, or far ahead, asks the file
/// for the state of every signal at the new cursor: one read backwards
/// through the index per signal, which stops at its last sample.
pub fn seek(&mut self, to_s: f64) -> Result<Move, RecordingError> {
    let to_s = to_s.clamp(0.0, self.length_s());
    let start = self.recording.start_s();
    let started = Instant::now();
    let ahead = to_s - self.cursor_s;
    let jump = !(0.0..STEP_LIMIT_S).contains(&ahead) || self.state.is_empty();
    let samples = if jump {
        let state = self.recording.state_at(start + to_s, &Selection::all())?;
        self.state.clear();
        state
    } else {
        let between = Selection::between(start + self.cursor_s, start + to_s);
        self.recording.samples(&between)?
    };
    let count = samples.len();
    for sample in samples {
        self.state.insert(sample.tag.clone(), sample);
    }
    self.cursor_s = to_s;
    let moved = Move {
        jump,
        samples: count,
        took: started.elapsed(),
    };
    self.last_move = Some(moved);
    Ok(moved)
}
```

A short move forward, which is what playing does, reads the samples in between and
applies them; anything else, a move back or a jump across the night, asks
`state_at` for the last sample of every signal before the new cursor. The program
`twin2_timeline` records a night and measures each kind of move:

```sh
cargo run -p twin2-studio --example twin2_timeline
```

```text
Simulated 8 h of line1 (seed 7) in 0.45 s
Signals recorded to night.mcap: 96955 samples of 55 signals, 55 events, 3048 KiB

Opened in 10.53 ms: 55 signals over 07:59:59, in 481 chunks
Marks: 12 breakdowns, 0 maintenance stops, 0 signals turned bad

Moves of the cursor:
  to the first breakdown, 00:06:57     jump,    55 samples, 2.11 ms
  a minute on, a second at a time      60 steps,   205 samples, 2.23 ms
  to the last breakdown, 07:58:01      jump,    55 samples, 4.24 ms
  back to the first one                jump,    55 samples, 2.02 ms
  on to the last one                   jump,    55 samples, 4.21 ms
  from the start to the last, in order read,  96562 samples, 40.62 ms
  to hours 0 to 7                      1.0, 2.3, 2.5, 2.7, 2.9, 3.3, 3.6, 3.9 ms

The line at 07:58:01, as its sensors saw it:
  Saw      Working       412 good
  Mill     Working       408 good
  Drill    Down          407 good
  Wash     Working       408 good
  Inspect  Starved       402 good
```

An eight-hour shift of line 1 is 96,955 samples of 55 signals, three megabytes in 481
chunks. A jump costs a few milliseconds wherever it lands, forward or back: 55 reads
backwards through the index, one per signal. It costs more the later it lands, one
millisecond at the start of the night and four at its end, because each read works
through the index entries of every chunk before the target that holds its signal; a
signal that rarely changes, such as a station's `fault`, is in few chunks and the
cheapest to find. Reading in order from the start costs under a millisecond at seven
minutes and 41 ms at the end, ten times a jump, and it grows ten times faster with
the length of the recording. Steps are what make
playing cheap: a minute of the night, a second at a time, is a few hundred samples.
The answer to the plan's question is that seeking back costs what seeking forward
costs, a few milliseconds, as long as the file has its index; a recording whose writer
crashed has none until Volume 2's `recover` rebuilds it.

A test keeps the two kinds of move honest. A jump and a run of steps must land on the
same state, and every breakdown of a recorded run must be a mark, at a station the
recording shows down:

```rust
#[test]
fn the_timeline_shows_what_the_twin_recorded() {
    let file = std::env::temp_dir().join(format!("twin2-{}.mcap", std::process::id()));
    let mut app = batch_app("line1", Some(7), true);
    add_signal_files(&mut app, Some(&file), None).unwrap();
    run_batch(&mut app, 4.0).unwrap();
    finish_signal_files(app.world_mut()).unwrap();
    let world = app.world_mut();
    let failures: u32 = (world.query::<&StationStats>().iter(world))
        .map(|stats| stats.failures)
        .sum();

    // Every breakdown of the run is a mark, at a station that was down.
    let mut jumped = RecordingTimeline::open(&file).unwrap();
    let breakdowns: Vec<_> = (jumped.marks.iter())
        .filter(|m| m.kind == MarkKind::Breakdown)
        .cloned()
        .collect();
    assert!(failures > 0);
    assert_eq!(breakdowns.len(), failures as usize);
    for mark in &breakdowns {
        jumped.seek(mark.at_s + LAND_AFTER_S).unwrap();
        let (status, _) = jumped.station_at(&mark.station);
        assert_eq!(
            status,
            StationStatus::Down,
            "{} at {}",
            mark.station,
            mark.at_s
        );
    }

    // A jump reads the state at the cursor from the index; steps add up
    // the samples in between. Both must land on the same state.
    let at = 0.75 * jumped.length_s();
    let mut stepped = RecordingTimeline::open(&file).unwrap();
    assert!(stepped.seek(at - 300.0).unwrap().jump);
    for second in 1..=300 {
        assert!(!stepped.seek(at - 300.0 + f64::from(second)).unwrap().jump);
    }
    assert!(jumped.seek(at).unwrap().jump);
    assert_eq!(stepped.state, jumped.state);
    std::fs::remove_file(&file).unwrap();
}
```

The recording opens from the File menu, through the same asynchronous `rfd` dialog as
the scenarios (Chapter 2), or with `--recording FILE.mcap` on the command line, which
writes the same `FileChosen` message a dialog would; `--recording-at` places the
cursor. The view comes to the front when a recording opens, next to the trends, and
the batch run of the headless binary writes recordings with `--record-signals`, using
Volume 2's recorder as Volume 2's headless binary does.

![The engineer's window, a client of the server of this chapter's walkthrough, with last night's recording open at its last breakdown, the Drill's, at 07:58: the overview with the good parts and the twelve breakdowns, the stations as their sensors saw them then, and the Drill's signals, its fault set. The scene, the station table and the alarms above show the live line, eighteen minutes into the morning's run, with the Drill selected in all of them; the Saw's alarm waits to be acknowledged.](../images/screens/ch16_recording.png)

What the view cannot show is as instructive. It cannot show the parts on the belts at
07:58, because no signal carries them; the belts' `infeed_count` sensors say how many,
not which. A study that needs the line's full state at a moment loads a scenario saved
then (Volume 2, Chapter 3), and a twin that must be able to look back at everything
saves scenarios on a schedule, next to its recording.

## One selection, several views

Selection is a marker on the model's entity, not on any view's copy of it. Chapter 10
made it the `Selected` component of `twin2-viz-extras`, and the first station selected
is also Volume 2's `SelectedStation` resource, which its own views read. The two are
kept in step both ways: a click in the scene sets both, and when something else sets
the resource, a row of the station table, a station of the recording view, a body of
the physical mode, the marker follows (Chapter 10's `follow`).

Every view that shows a station reads the same selection. The scene draws Chapter
10's box around the station's parts, dashed where they are hidden, or, in a build with
`outlines`, its outline; the station table
fills the row; the inspector and the signals tab show that station; the recording view
marks its row and lists its recorded signals. Status stays in the surface color of
each station's own material, and an alarm pulses above the station until it is
acknowledged, so selection, status and alarm never compete for one channel. The
outlines make them compete, on purpose: an active alarm takes the outline from the
selection, by Chapter 10's precedence, and the marker stays.

The schematic of Chapters 8 and 9 is one more reader, in builds with the feature
`schematic`. Its drawings are entities of their own, related to the stations, since a
station's transform belongs to the 3D view (Chapter 9); a click on a station's body or
symbol sets the same `Selected` marker and `SelectedStation`, and a selection made
anywhere else thickens the station's frame. With the feature, the workbench starts with
the schematic in a tab below the scene:

```sh
cargo run -p twin2-studio --features schematic -- --warmup-hours 3.5 --select Wash
```

![The engineering tool built with the schematic, at 03:30 of simulated time. The scene above and the Schematic tab below show the same line: the Saw blocked, four parts waiting before the Mill, the Mill down with alarm markers in the scene and a red body and symbol in the schematic, the other stations starved. The Wash is selected in the three views that show stations: a blue box in the scene, the highlighted row of the station table, a thick blue frame in the schematic.](../images/screens/ch16_schematic_tab.png)

## Several operators

The headless binary serves the twin; windows join it with a role:

```sh
cargo run -p twin2-studio --bin twin2-studio-headless -- --serve --speed 60
cargo run -p twin2-studio -- --connect 127.0.0.1:5720 --name Omar --role operator
```

A client has the model's types and never its simulation. Its state turns ready once
the line arrives, and its views wait for that as they wait for a plant to load.
Replication carries Volume 2's model components as they are: they derive `Reflect`,
not serde's traits, and the release cannot change, so `twin2-net` gives each of them a
replication rule with functions of its own, which serialize through the type registry
and map the entities a component names (Chapter 15). Selection, camera, layout and
language stay in each window; only the model travels, ten times a second on a timer of
real time, since the twin speeds up virtual time.

The session test of `twin2-net` runs a server and two clients in one process, over
real sockets on localhost:

```rust
#[test]
fn a_viewer_watches_and_an_operator_runs_the_twin() {
    let mut server = server();
    let mut vera = client("Vera", Role::Viewer, 1);
    let mut omar = client("Omar", Role::Operator, 2);
    let mut apps = [&mut server, &mut vera, &mut omar];

    // Both clients mirror the line: its stations, by name and in order.
    run_until(&mut apps, Duration::from_secs(10), |apps| {
        apps[1..].iter_mut().all(|app| stations(app).len() == 5)
    });
    let names = stations(apps[0]);
    assert_eq!(stations(apps[1]), names);
    assert_eq!(
        *apps[1].world().resource::<State<AppState>>().get(),
        AppState::Ready
    );

    // The viewer may not pause; the operator takes control and does.
    issue(apps[1], TwinCommand::Pause);
    issue(apps[2], TwinCommand::TakeControl);
    run_until(&mut apps, Duration::from_secs(5), |apps| {
        apps[1].world().resource::<Desk>().pending() == 0
            && apps[2].world().resource::<Desk>().pending() == 0
    });
    assert_eq!(
        last_outcome(apps[1]),
        DeskState::Rejected {
            reason: "Viewer may not pause".into()
        }
    );
    assert!(matches!(last_outcome(apps[2]), DeskState::Applied { .. }));
    issue(apps[2], TwinCommand::Pause);
    run_until(&mut apps, Duration::from_secs(5), |apps| {
        run_state(apps[1]) == RunState::Paused
    });
    assert_eq!(run_state(apps[0]), RunState::Paused);

    // Who controls the line travels too, and the authority logged all
    // three commands, with who sent them.
    let world = apps[1].world_mut();
    let control = world.query::<&LineControl>().single(world).unwrap().clone();
    assert_eq!(control.holder.as_deref(), Some("Omar"));
    let log = apps[0].world().resource::<CommandLog>();
    let who: Vec<&str> = log.0.iter().map(|e| e.who.as_str()).collect();
    assert_eq!(who, ["Vera", "Omar", "Omar"]);
}
```

The viewer's pause is refused with the authority's reason; the operator takes control
and pauses; the viewer's replica stops; and the server's log has all three commands
with who sent them. The test takes a third of a second.

Two windows of one tool can differ in what they offer and still agree on the line.
Here a viewer has joined the served twin of the walkthrough below: no Run menu, no
buttons on the run bar, no Acknowledge, and the same alarms, figures and stations as
everyone else.

![A viewer's window joined to the served twin: the same line and alarm as the engineer's, with no Run menu, no run controls and a disabled Acknowledge button; the layout is the viewer's default, without the desk. Its trends begin at 0.38 h, when it joined: a client samples the replicated figures from the moment it arrives.](../images/screens/ch16_viewer.png)

Two questions of the plan have answers now. On a client, the inspector would edit a
replica that the next update overwrites; the inspector is read-only everywhere, and
an engineer's change is a command, so the question went away. And the tablet beside
the line is a client with touch input, which Chapter 4's recognizer gives the
built-in camera; it was never run on a tablet for this book. A native client on a
tablet is the same program; a web client is not tried yet, though Replicon with
renet2 keeps it possible, through renet2's WebTransport and WebSocket sockets
(decision 4).

## Run for run

A new interface must not change what the twin computes. Volume 2 proved its own
refactorings with byte-for-byte comparisons where it could and statistics where it
could not; this volume can do the first everywhere, because it leaves the model alone.
The headless batch run of the studio writes Volume 2's hourly CSV, and with the same
seed it must write the same bytes as Volume 2's own binary:

```sh
cargo run -p twin2-studio --bin twin2-studio-headless -- --seed 7 --hours 8
cd ../../../volume-2/code
cargo run -p twin2-app --bin twin2-headless -- --seed 7 --hours 8 --report
cmp twin2_kpis.csv ../../volume-3/code/twin/twin2_studio_kpis.csv
```

```text
Simulated 8 h of line1 (seed 7) in 0.35 s of wall time
...
Hourly KPIs written to twin2_studio_kpis.csv
Plant line1: Line 1 - pump housings, 5 stations, loaded in 0.01 s
Simulated 8 h (seed 7) in 0.43 s of wall time: 67220x real time
...
Hourly KPIs written to twin2_kpis.csv
```

`cmp` prints nothing: the files are equal, and so are the two reports, line for line.
A test does the same in one process, for two
seeds, with and without the command layer, which adds observers and a component to
the line and must change nothing:

```rust
#[test]
fn the_twin_runs_as_volume_2_runs_it() {
    for seed in [7, 42] {
        let (report, csv) = run(seed, false);
        let (with_commands, csv_with_commands) = run(seed, true);
        assert_eq!(csv, csv_with_commands, "seed {seed}");
        assert_eq!(report, with_commands, "seed {seed}");
        assert_eq!(csv.lines().count(), 9, "a header and eight hours");
    }
}
```

The physical mode needed a test of its own, because the station models bring colliders
into the same physics world as the parts. Chapter 7's test runs four simulated minutes
of the physical mode with and without the models' colliders and compares every
part's position, bit for bit; they are equal, because the colliders sit in a collision
layer of their own that filters no other. With the colliders in Avian's default layer,
the same test fails: parts 9, 11 and 12 move. A picking collider that is also a
physical one is an easy mistake to make and a hard one to see, and a bit-for-bit test
is the cheapest way to rule it out.

## Hand-built or crate: the balance

Every chapter of this volume asked when Volume 1's hand-built version is enough. The
capstone can answer for a whole application, because it has both: Volume 2's release
still runs Volume 1's interface, and this version replaces it piece by piece. The
plan asked for numbers, not opinions.

### Piece by piece

The lines are the files of each piece, with their tests: Volume 2's interface in
`twin2-viz`, and this volume's replacement. The days are from Bevy 0.20's release on
8 October to the release of the crate the piece uses.

| Piece | Volume 2 (Volume 1's design) | This volume | Its crate for 0.20 |
|---|---|---|---|
| Inspector | 164 lines, formatted text | 242 lines, every reflected type | `bevy-inspector-egui`, 17 October (9 days) |
| Dashboard, alarms, signal panel | 767 lines, Feathers and egui | 2,186 lines: dock, tables, trends, dialogs, two languages | `bevy_egui` 10 October; `egui_dock`, `egui_table`, `egui_extras` before 0.20 |
| Camera input | 116 lines, mouse | 634 lines, mouse, trackpad and touch | none: Bevy's camera, hand-written gestures |
| Keys | 52 lines, `ButtonInput` | 638 lines: actions, contexts, a table | `bevy_enhanced_input`, 14 October (6 days) |
| Selection and stations | 50 lines and boxes | 1,680 lines: models, colliders, channels | Avian, 20 October (12 days); `bevy_mod_outline`, 7 November (30 days), for the optional outlines |

Every piece grew, by a factor of two to twelve, and that is not the crates' fault. The
crates carried what the pieces have in common with every other application, the
widgets, the docking, the reflection walk, the action state machines, the collision
queries; what grew is what the twin asked for and Volume 1's twin never had: a layout
per role, an inspector that is read-only on purpose, shortcuts that know who has the
keyboard, gestures for a tablet, a highlight that keeps four meanings apart. Measured
against what each piece does, the crates saved far more code than the table shows;
measured against what Volume 1's twin needed, they cost more. Both readings are right,
and which one matters depends on the application.

The camera row is the surprise: there the crate lost. Bevy absorbed a CAD camera into
its own crates for 0.20, which suits a scene of many objects; the turntable crate,
which suits one object, reached Bevy 0.20 twelve days after it (Chapter 4); and the
twin's touch input is written by hand, because no input crate recognizes two-finger
gestures for a camera. Pieces move between the ecosystem and the engine in both
directions, and a piece that moves into the engine stops being a dependency to wait
for.

### The whole application

| | Volume 2's window | The engineering tool |
|---|---|---|
| Crates in the build (normal dependencies, macOS) | 634 | 689 |
| Units compiled in a first build | 682 | 742 |
| First build, dev profile, empty target directory | 309 s | 324 s |
| First build, release profile | 210 s | 218 s |
| Binary, release (stripped) | 228 MB (142 MB) | 247 MB (153 MB) |
| Main app per frame, engineering look | 1.76 ms | 2.04 ms |

The first builds ran one at a time on the idle M4 Pro, each into an empty target
directory, and the release profile is Cargo's default, so its binaries keep their
symbols. Measured so, the engineering tool costs four to five percent more build time
than Volume 2's window, and eight percent more binary. The tool adds 56 crates to Volume 2's window. Their names tell where they come from:
the inspector and its derive macros; `bevy_enhanced_input`; Replicon, renet2 and the
cryptography of netcode's connect tokens (`chacha20poly1305` and its relatives);
`egui_dock`, `egui_table` and `egui_extras`, since `bevy_egui` and `egui_plot` were
already there for Volume 2's signal panel; Project Fluent's five crates; `rfd`; `clap`
for the command lines; the two mesh parsers; and the tool's own five crates. One crate
left: `fsevent-sys`, which Volume 2's window has for watching its asset folder.

The frame time is the main app's time per frame, from the start of `First` to the end
of `Last`, measured by the program `twin2_frame_time` over 1,200 frames once the line
is ready: the twin's systems, the interface's and Bevy's own, without the wait for the
display and without the render world, which runs beside them. Both windows hold 60
frames per second on the M4 Pro with vsync on, and the new interface costs about 0.3
ms per frame more:

```sh
cargo run -p twin2-studio --example twin2_frame_time -- volume2
cargo run -p twin2-studio --example twin2_frame_time -- studio
cargo run -p twin2-studio --example twin2_frame_time -- studio --look presentation
```

```text
volume2              1.76 ms per frame (median 1.75, 95th percentile 2.00), 60/s
studio, engineering  2.04 ms per frame (median 2.00, 95th percentile 2.40), 60/s
studio, presentation 1.71 ms per frame (median 1.66, 95th percentile 2.03), 60/s
```

The presentation look takes slightly less of the main app than the engineering one;
what it costs is on the GPU, which this number does not see, and Chapter 13 measured
the looks there.

### What waiting cost

The plan asked, from 8 October on, how long each crate took to reach Bevy 0.20 and what
each fallback cost. Of the crates the tool uses, the developer tools came first (the
BRP extras the day after Bevy's release, the console two days after), `bevy_egui` two
days after, the input actions in six, Replicon within a week, renet2's transport in
eight, the inspector in nine and Avian in twelve. Five pieces met a crate without a
release for 0.20: three took a fallback, one waited for its crate, and one waited until
the plan gave up on its crate and took a fallback too.

- **Localization:** `bevy_fluent`'s release came after the tool was built, on 26
  October (eighteen days), from a contributor's port opened on 12 October. The
  fallback cost almost nothing: `fluent-bundle` does not depend on Bevy, and an asset
  loader of twenty lines connects it (Chapter 2); the twin's workbench does not even
  need that, since it compiles its two languages in, which `bevy_fluent` cannot do.
  Chapter 2 ran the release next to its loader and keeps the loader; so does the tool.
- **The mesh loaders:** `bevy_stl` has no 0.20 release, and `bevy_obj`'s came after
  the tool was built, on 25 October (seventeen days). Chapter 7's loaders over `tobj`
  and `stl_io` replaced both, about 700 lines that also convert units and axes, name
  their sub-assets and build the colliders, none of which `bevy_obj` 0.20 does; the
  tool keeps them.
- **Outlines:** `bevy_mod_outline` saw no work from July until its owner opened a port
  to Bevy 0.20 on 31 October, and released it on 7 November (thirty days). Chapter
  10's boxes and markers had taken its place, and they stay the tool's default; the
  outlines came as an option, behind the feature `outlines`, which puts them in place
  of the boxes.
- **The particles** had no fallback, and waited: Hanabi's port was merged on 15
  October and released on 1 November (twenty-four days), and the piece was built the
  next day. It is behind a cargo feature, so the tool measured in this chapter has no
  flows.
- **The schematic** waited for Vello. Lyon's release came on 10 November
  (thirty-three days), and on 12 November, with no sign of a port of `bevy_vello`,
  Chapter 9 drew the symbols as meshes through a loader of its own over `usvg`, which
  does not depend on Bevy, and the piece was built the same day, behind the feature
  `schematic`. The copied loader is 659 of its 2,406 lines. `bevy_vello` 0.15 came on
  7 December, twenty-five days later. Chapter 9 now draws the symbols with it too, and
  the schematic stays on meshes: Vello draws over every mesh of its camera, so the
  selection frame and the conveyors' slots could not stand in front of a symbol, and
  its symbols cannot turn their parts. Waiting would have cost the piece nearly a
  month, and given it a renderer it does not use.

The trade in one sentence: hand-built code is yours to keep current; a crate is someone
else's, and you wait for it. The tool waited for nothing it needed, because every
piece that might wait was optional from the start.

## Putting it together: a night, and the morning after

A shift with the tool moves between its binaries as the work does. Here is one, from
`volume-3/code/twin`.

### The night

The night shift runs headless, recording the signals as it goes:

```sh
cargo run -p twin2-studio --bin twin2-studio-headless -- --seed 7 --hours 8 \
    --record-signals night.mcap
```

```text
Simulated 8 h of line1 (seed 7) in 0.46 s of wall time

Line KPIs after 8.0 h
  output        404 good, 10 scrapped, 12 failures
  throughput    50.5 parts/h
  lead time     10.1 min (average)
  WIP           10 now, 8.72 average
  line OEE      69.4 %
  Little's law  L = 8.72, lambda * W = 8.64

station   avail   perf   qual    OEE   util starved blocked fails
Saw       97.1%  53.4% 100.0%  51.9%  57.9%    0.0%   39.2%     3
Mill      84.5%  83.8%  99.8%  70.6%  79.6%    1.1%    3.8%     5
Drill     91.0%  63.3%  99.5%  57.4%  64.4%   26.6%    0.0%     4
Wash     100.0%  44.7% 100.0%  44.7%  50.0%   50.0%    0.0%     0
Inspect  100.0%  38.5%  98.3%  37.9%  42.8%   57.2%    0.0%     0

Hourly KPIs written to twin2_studio_kpis.csv
Signals recorded to night.mcap: 96955 samples of 55 signals, 55 events, 3048 KiB
```

The report is Volume 2's, to the last digit, since the model is; the last line is
Volume 2's recorder, which wrote 55 signals for eight hours into three megabytes.

### The morning

In the morning the twin runs as a server, at sixty times real time, so that an hour of
the line passes in a minute:

```sh
cargo run -p twin2-studio --bin twin2-studio-headless -- --serve --speed 60
```

An engineer, Erin, joins with last night's recording, opened at the night's last
breakdown, and the Drill selected; that is the screenshot of the recording view above.
A viewer, Vera, joins a little later and sees the same line without its controls; that
is the viewer's screenshot. Then a script talks to the twin over BRP, which acts as
the server's own user, an engineer who holds no control:

```sh
cargo run -p twin2-studio -- --connect 127.0.0.1:5720 --name Erin --role engineer \
    --select Drill --recording night.mcap --recording-at 28681.5
cargo run -p twin2-studio -- --connect 127.0.0.1:5720 --name Vera --role viewer
```

```sh
twin() {
  curl -s -X POST http://127.0.0.1:15702 \
    -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"twin/command\",\
\"params\":{\"line\":\"$1\"}}"
  echo
}
twin "ack Saw"
twin "pause"
twin "take"
twin "pause"
```

```text
{"jsonrpc":"2.0","id":1,"result":{"applied":"acknowledge an alarm"}}
{"jsonrpc":"2.0","id":1,"error":{"code":-32602,"message":"take control first"}}
{"jsonrpc":"2.0","id":1,"result":{"applied":"take control"}}
{"jsonrpc":"2.0","id":1,"result":{"applied":"pause"}}
```

Acknowledging needs no control, so the server's user acknowledges the Saw's alarm,
which had cleared already, and the alarm goes; pausing needs control, and the authority
refuses it until the user takes control. The server printed the whole session as it
went, who joined and left, and every command with who sent it and what came of it:

```text
serving line1 at 60x: operators on port 5720, BRP on 127.0.0.1:15702
0.00 h, Running at 60x: 0 good, 0.0/h, WIP 0, OEE 0.0 %
00:10:11 Erin joined as Engineer
00:18:45 Erin left
00:22:56 Vera joined as Viewer
00:29:28 Vera left
00:29:37 server (Engineer) acknowledge an alarm: applied
00:29:38 server (Engineer) pause: refused: take control first
00:29:39 server (Engineer) take control: applied
00:29:41 server (Engineer) pause: applied
...
```

The times are the run's: at sixty times real time, the session took half a minute of
the clock on the wall, and each window stayed just long enough for its screenshot. The
binary of the night and the binary of the morning are the same; the role, the mode and
the server are choices made at startup.

## Crates and process

The tool's crates, with what each holds and the chapters that built it; the lines are
every Rust file of the crate, its tests and examples included, counted the way Volume
2's were:

| Crate | Contents | Chapters | Lines |
|---|---|---|---|
| `twin2-commands` | commands, roles, control, the authority, the desk, alarms, the local user | 5, 6, 15 | 1,337 |
| `twin2-workbench` | the dock, views, inspector, trends, dialogs, languages, shortcuts, the recording view, the schematic's tab | 1, 2, 5, 9, 16 | 4,395 |
| `twin2-viz-extras` | touch camera, CAD loaders and models, highlight, picking, two looks, the view configuration; flows and outlines behind features | 4, 7, 10, 12, 13 | 5,725 |
| `twin2-schematic` | drawings related to the model, Chapter 9's symbol loader, outline labels, the camera, picking (feature `schematic`) | 8, 9 | 2,406 |
| `twin2-net` | replication rules, identities, server, client | 15 | 941 |
| `twin2-studio` | the window, the headless authority, command lines, BRP, the console, two programs that measure | 6, 13, 16 | 2,015 |

Together, 16,819 lines and 100 tests, beside Volume 2's 38,000. Three
rules kept the work small where it could be.

- **Volume 2's twin is used as released.** Every piece goes beside it, as a plugin, a
  component of this volume's own, or a function of its library; the release has no
  patch, and a fix that the tool needed would have become Volume 2's release 0.1.1.
  None was needed.
- **Each piece goes into the crate it belongs to, with a test, and the chapter shows
  it.** The chapter crates teach with small examples; the twin's crates keep what the
  tool needs, and each chapter's last section shows the tool's version.
- **No piece needs a crate that might miss a Bevy release, unless the piece is
  optional.** The schematic, the outlines and the flows are left out of the measured
  build; the tool runs without them. A crate that misses the cutoff takes its piece out of the
  tool, not the tool out of the book.

This chapter is preliminary, like Volume 2's capstone, and follows the chapters the
same way: whenever a chapter of this volume changes, a section that waited for its
crate written, a piece of the tool changed, this chapter is checked with it. A new
release of Volume 2's twin means a new name in the workspace's manifest, a new export,
and every test and program of the workspace run again.

## What the capstone leaves out

- **The optional pieces not built:** the node-graph editor of Chapter 3, the site map
  of Chapter 11 and the scanned hall of Chapter 13; and the path-traced still of Chapter
  13, which needs its camera and plugins before the app is built. The particles of
  Chapter 12 are in the tool only when it is built with `--features particles`, the
  outlines of Chapter 10 with `--features outlines`, and the schematic of Chapters 8
  and 9 with `--features schematic`.
- **A real-time ray-traced look.** Chapter 14 runs the hall with Solari's real-time
  lighting and MetalFX ray reconstruction, as a preview on an unreleased Bevy. The tool
  stays on Bevy 0.20; its presentation look can gain the real-time one, from Chapter
  14's `RealtimeCamera`, once a Bevy release has the denoiser.
- **Smaller pieces of earlier chapters:** Chapter 5's rebinding dialog, Chapter 6's
  schedule graphs of the physical mode, and signals on clients, which stay on the
  server, where its protocols serve them.
- **The command log in the recording.** The authority logs every command, but Volume
  2's recorder knows only signals, and the release cannot learn more; Exercise 1 writes
  the log beside the recording.
- **Any change to the model,** the turntable camera (decision 23), client-side
  prediction (Chapter 15), authentication beyond roles, and XR (open decision 10).

## When not to build an engineering tool

- **When nobody arranges anything.** Capacity studies and batch runs need Volume 2's
  headless twin and its terminal dashboard (Volume 2, Chapter 15), not a workbench. An
  operator with one fixed task needs a fixed screen (Volume 1, Chapter 21).
- **When the plant already has its screens.** A twin that only serves a plant's
  SCADA through its protocol servers (Volume 2, Chapter 13) has its interface already,
  and the operators keep the SCADA's own.
- **When one person uses it at one desk.** Leave out `twin2-net`; the command layer
  costs nothing in a standalone twin and keeps the door open.
- **When you cannot follow Bevy.** The tool adds 56 crates, each of which must move with
  every Bevy release, or hold the tool back. Every crate added here is a promise to wait.

## Common pitfalls

- **egui capturing the pointer everywhere.** bevy_egui's picking integration blocks
  picking wherever egui wants the pointer, and a dock that covers the window wants it
  everywhere. The workbench turns the capture off and lets the scene tab's gate decide,
  for picking as for the camera.
- **Systems that need a window in a headless build.** `bevy_brp_extras` injects input
  and takes screenshots, and its systems need the input and window plugins; in a
  headless server they fail in the first frame. Keep window-only tools in the window.
- **A feature that changes a headless build.** With Avian's `collider-from-mesh` on in a
  build, Avian reads mesh asset events, so a headless twin in the same build needs the
  `Mesh` assets registered. Cargo unifies features across a build, not per binary.
- **Views that run before the line exists.** An egui pass runs from the first frame,
  while the plant still loads; a view that assumes the line entity panics. Every view
  must handle "not yet".
- **Replaying into a live twin.** A replay source replaces the simulation as the
  source of the signals it feeds. To look at a recording beside a running twin, read
  the file; to compare a recording with the model, use shadow mode on purpose.
- **A picking collider in the physics world.** A collider for picking in Avian's default
  layer takes part in the simulation. Give it a layer of its own, and prove it with a
  bit-for-bit test.
- **Counting lines against the wrong baseline.** A piece replaced by a crate usually
  grows, because the new version does more. Compare what each version does before you
  compare its size.

## Summary

- The engineering tool is six crates beside Volume 2's twin, on a tagged release
  that they use unchanged, in a workspace of their own whose dependencies point into
  an export of the tag.
- Volume 2's refactorings decided the work: the view as a plugin group let the tool
  replace five plugins without copying one, the model apart from its tick gave
  clients and the inspector the types, and line-wide state on the line entity made
  replication a matter of rules.
- One command layer serves every front end: commands are values, `check` is a pure
  function of who asks, who controls the line and what is asked, and the authority
  is the only code that writes the model.
- One selection, a marker on the model's entity kept in step with Volume 2's resource,
  drives the scene, the tables, the inspector and the recording view.
- A recording holds signals, not the model, so the recording view reads the file and
  leaves the live twin alone; with the file's index, a jump costs a few milliseconds
  in either direction, and reading from the start grows with the recording.
- The tool computes what Volume 2's twin computes, byte for byte, in both modes.
- Every piece grew over Volume 1's design, because it does more; the tool added 56
  crates, and the waiting cost three fallbacks and two missing pieces, none of which
  the tool needs to run.

## Exercises

1. **The command log beside the recording.** Write the authority's `CommandLog` to a
   CSV file next to the recording, with the recording's time, and show its entries as
   marks on the timeline.
   *Hint:* the log's `at_s` is the run's time and the recording's is the signal clock;
   record the offset between them when the recording starts, as a row of the CSV file.
2. **The stations as a strip.** Add a strip per station under the overview, colored by
   its status over the whole night, as the live trends show the belts' loads.
   *Hint:* read the five status sensors of a station once, when the recording opens,
   and turn their samples into intervals; `egui_plot` draws a filled polygon per
   interval, or a `BoxPlot` turned sideways.
3. **Checkpoints.** Make jumps cheaper by keeping the state every ten minutes of the
   recording, built in one pass when it opens, and measure a jump against `state_at`.
   *Hint:* a checkpoint is the `state` map; a jump starts from the checkpoint before
   the target and steps the rest. Compare the memory a night of checkpoints takes with
   the size of the file.
4. **A web viewer.** Build the window for the web as a viewer that joins the server
   over renet2's WebSocket transport, and find what else must change.
   *Hint:* `rfd` and the preferences directory behave differently in a browser; start
   with the scene and the station table only.
5. **The rebinding dialog.** Bring Chapter 5's rebinding dialog into the twin's
   workbench, with the user's changes saved beside the layouts, one file per user.
   *Hint:* the shortcut table is data already; a user's changes are a list of
   `(id, chords)` pairs applied over it when the workbench starts.
