# Chapter 6 · Developer Tooling

Volume 1 gave you three ways to look into a running application: logs and diagnostics
(Volume 1, Chapter 14) tell you what happened and how fast, ambiguity detection
(Volume 1, Chapter 6) lists the systems the scheduler is free to reorder, and the Bevy
Remote Protocol (Volume 1, Chapter 17) lets another program read and change the world
while it runs. Each stops where a tool could take over. Diagnostics are numbers, not a
picture of the schedule. BRP has no method for a screenshot, and pressing a key through
it means writing raw window events by hand. And you could not type a command into the
application itself.

This chapter adds four tools at those points: `bevy_console`, a command line inside the
window; `bevy_mod_debugdump`, which draws schedules as graphs, the way to understand an
ordering problem in a schedule you did not write, such as Avian's physics step from
Volume 2; `bevy_brp_extras`, BRP methods with which a script or test drives the
application as a user would; and `bevy_brp_mcp`, a Model Context Protocol server
through which an AI coding assistant can launch your application, query its entities
and change them.

The last tool deserves care. An agent that can change a simulation is a useful partner
when you hunt a bug at eight times real time in the third simulated week; on a twin
connected to real equipment, it is a hazard. The chapter ends with where to draw that
line.

**In this chapter you will learn:**

- how to give a tool typed console commands with `bevy_console` and clap, and share
  them with keys and remote methods through one command layer
- what the console does inside the frame, and the three places where it needs help
- how to draw a schedule with `bevy_mod_debugdump`, and what BRP's `schedule.graph`
  tells you that a drawing does not
- how Avian's step is built from three nested schedules, and where your systems belong
- how to drive an application from outside with keys, screenshots, diagnostics and a
  clean shutdown over BRP
- what the Model Context Protocol is, and what an agent can do through `bevy_brp_mcp`
- which of these tools belong in which builds, and why none of them may write to an
  application connected to real equipment

## One command layer, many front ends

A tool collects operations that do not deserve a button: reseed the random stream,
fail a station for thirty seconds, print the KPIs of the last shift. Chapter 5 gave
operations a home that does not care who asks: a command layer, with a message that
says what the user wants and who asked, and ordinary systems that carry it out. This
chapter adds three front ends to it: a console, remote methods and, through them, AI
agents.

The chapter's crate is `code/crates/ch06-developer-tooling/`. Its model, in
`src/cell.rs`, is a small production cell: a press, a curing oven and a packer, joined
by two belts that hold four parts each. It is discrete, like Volume 2's twin in its
discrete mode, and runs in `FixedUpdate` on the virtual clock. Every type a remote
client may read is reflected under the stable type path `cell::...`, as Volume 1,
Chapter 17 recommends. The commands, in `src/command.rs`, are Chapter 5's, with
arguments:

```rust
/// Everything the cell can be asked to do. Queries (the KPIs, the state of
/// a station) are not commands: they change nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum CellCommand {
    Pause,
    Resume,
    /// Run at this multiple of real time.
    Speed(f32),
    /// Take a station out of service for a while, as if it had failed.
    Fail {
        station: String,
        seconds: f32,
    },
    /// Restart the random stream from this seed.
    Seed(u64),
}

/// Who asked. The command does not depend on it; the audit log shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    Shortcut,
    Console,
    Remote,
    Script,
}

/// A request to run a command, from any front end.
#[derive(Message, Clone, Debug, PartialEq)]
pub struct CommandRequest {
    pub command: CellCommand,
    pub via: Via,
}
```

A command changes the cell. Reading the KPIs or a station's state is not a command: it
changes nothing, and each front end answers such queries directly from the world. Who
asked (`Via`) does not change what a command does; it goes into the log.

Chapter 5's commands ran in systems that read `CommandRequest` messages, which still
suits keys and the console. But a remote method's handler runs between frames, in the
`RemoteLast` schedule (Volume 1, Chapter 17), and its client waits for an answer that a
message carried out in the next frame could not give. So both paths call one function,
on a system parameter that borrows everything a command may change:

```rust
/// Everything a command may change, borrowed for one system run.
#[derive(SystemParam)]
pub struct CellControl<'w, 's> {
    run: ResMut<'w, RunControl>,
    rng: ResMut<'w, CellRng>,
    clock: Res<'w, CellClock>,
    stations: Query<'w, 's, (&'static Station, &'static mut StationStatus)>,
    log: ResMut<'w, CommandLog>,
}

impl CellControl<'_, '_> {
    /// Carries out a command, records it, and says what happened.
    pub fn execute(
        &mut self,
        command: &CellCommand,
        via: Via,
    ) -> Result<String, String> {
        let result = self.apply(command);
        self.log.0.push(LoggedCommand {
            at_s: self.clock.now_s,
            via,
            command: command.clone(),
            ok: result.is_ok(),
        });
        match &result {
            Ok(reply) => info!(target: "audit", "{via}: {command} -> {reply}"),
            Err(error) => warn!(target: "audit", "{via}: {command} -> {error}"),
        }
        result
    }
}
```

`execute_requests`, in the `CommandSystems` set in `Update`, calls `execute` for every
`CommandRequest`; a remote handler takes `CellControl` as a parameter. Every command
leaves the same trace, naming who asked: an entry in `CommandLog` and a line on the log
target `audit`. And a command prints as the console line that runs it:

```rust
/// A command prints as the console line that runs it, so the audit log is
/// also a script that repeats a session.
impl fmt::Display for CellCommand {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            CellCommand::Pause => write!(f, "pause"),
            CellCommand::Resume => write!(f, "resume"),
            CellCommand::Speed(factor) => write!(f, "speed {factor}"),
            CellCommand::Fail { station, seconds } => {
                write!(f, "fail {station} --for {seconds}")
            }
            CellCommand::Seed(seed) => write!(f, "seed {seed}"),
        }
    }
}
```

So a session's audit log is also a script that repeats it. A test in
`tests/commands.rs`, `commands_display_as_the_lines_that_run_them`, checks that console
lines print back as themselves and parse to the same command.

![One command layer, four front ends. Keys and console lines become CommandRequest messages, carried out in Update. Remote clients, and agents through bevy_brp_mcp, call the cell.command method, whose handler runs in RemoteLast and calls the same execute function directly. Every command changes the model and writes an audit line, which the console shows.](../images/ch06-front-ends.svg)

## A console in the window

A command line suits developer operations: its grammar is easy to remember, it takes
arguments without a dialog, and a command pasted into a bug report runs again for
anyone. `bevy_console` 0.19 adds one: an egui window that opens with a key, with
history, completion and colored output. It depends on `bevy_egui` 0.43, the release
line this volume pins, and brings no second egui along:

```sh
cargo tree -p ch06-developer-tooling -i egui
```

```text
egui v0.36.2
└── bevy_egui v0.43.1
    ├── bevy_console v0.19.0
    │   └── ch06-developer-tooling v0.1.0 (...)
    └── ch06-developer-tooling v0.1.0 (...)
```

### Commands are clap structs

A console command is a struct that derives clap's `Parser` and the crate's
`ConsoleCommand`:

```rust
/// Run the cell at FACTOR times real time (0.25 to 8)
#[derive(Parser, ConsoleCommand)]
#[command(name = "speed")]
pub struct SpeedCommand {
    /// Multiple of real time
    factor: f32,
}

impl From<SpeedCommand> for CellCommand {
    fn from(command: SpeedCommand) -> Self {
        CellCommand::Speed(command.factor)
    }
}
```

```rust
/// Take a station out of service, as if it had failed
#[derive(Parser, ConsoleCommand)]
#[command(name = "fail")]
pub struct FailCommand {
    /// press, oven or packer
    station: String,
    /// Simulated seconds out of service
    #[arg(long = "for", value_name = "SECONDS", default_value_t = 60.0)]
    seconds: f32,
}

impl From<FailCommand> for CellCommand {
    fn from(command: FailCommand) -> Self {
        CellCommand::Fail {
            station: command.station,
            seconds: command.seconds,
        }
    }
}
```

A console command gets everything clap gives a command-line program: positional
arguments in field order, options from `#[arg(long = ...)]`, defaults, types checked on
parsing, and help texts from the doc comments. `speed fast` is an error, not a speed of
zero:

```text
error: invalid value 'fast' for '<FACTOR>': invalid float literal

For more information, try '--help'.
```

The `ConsoleCommand` derive adds only the command's name, implementing the crate's
`NamedCommand` trait. It takes the first `name = value` pair inside
`#[command(...)]`, whatever its key, so keep `name` first: a probe with
`#[command(about = "Run fast", name = "speed")]` got a command named `Run fast`. The
`From` implementations are the whole connection to the command layer.

### The command system

A command runs in a system with the parameter `ConsoleCommand<T>`, whose `take` returns
`None` when the line entered was not this command, `Some(Ok(command))` when clap parsed
it, and `Some(Err(error))` when clap did not, in which case the parameter has already
printed clap's message to the console. `reply`, `reply_ok` and `reply_failed` (and the
macros `reply!`, `reply_ok!`, `reply_failed!` with `format!` arguments) print lines.
Every command that changes the cell does the same, so one generic system serves them
all:

```rust
/// One system for every command that changes the cell: parse, then hand
/// the command to the command layer, which reports the outcome in the log.
fn forward<T: Command + Into<CellCommand>>(
    mut console: ConsoleCommand<T>,
    mut requests: MessageWriter<CommandRequest>,
) {
    // `None`: not this command. `Some(Err(..))`: the parameter has already
    // printed clap's message, with the usage, to the console.
    if let Some(Ok(command)) = console.take() {
        requests.write(CommandRequest {
            command: command.into(),
            via: Via::Console,
        });
    }
}
```

The reply comes later, from the command layer, as the audit line. `kpi`, a query,
answers in its own system:

```rust
/// A query changes nothing, so it answers in the console directly.
fn kpi_command(
    mut kpi: ConsoleCommand<KpiCommand>,
    clock: Res<CellClock>,
    kpis: Res<Kpis>,
    run: Res<RunControl>,
    stations: Query<(&Station, &StationStatus)>,
    belts: Query<&Belt>,
) {
    let Some(Ok(_)) = kpi.take() else {
        return;
    };
    let state = if run.paused { "paused" } else { "running" };
    reply!(
        kpi,
        "t {:.0} s, {state} at {}x: {} shipped, {:.1}/h, wip {}",
        clock.now_s,
        run.speed,
        kpis.parts_out,
        kpis.per_hour,
        kpis.wip
    );
    let mut rows: Vec<_> = stations.iter().collect();
    rows.sort_by_key(|(station, _)| station.index);
    for (station, status) in rows {
        let utilization = status.busy_s / clock.now_s.max(1.0) * 100.0;
        reply!(
            kpi,
            "  {:<7} {:<8} {:>4} parts  {:>3.0} % busy",
            station.name,
            status.label(clock.now_s),
            status.parts_done,
            utilization
        );
    }
    for belt in &belts {
        reply!(
            kpi,
            "  {:<7} {}/{} parts",
            belt.name,
            belt.parts.len(),
            belt.capacity
        );
    }
}
```

`add_console_command::<T, _>(system)` registers both halves: in `Startup`, the
command's clap definition goes into `ConsoleConfiguration::commands`, which the console
uses to recognize names, complete them and print `help`; the system goes into `Update`,
in the set `ConsoleSet::Commands`. The crate's plugin puts it together:

```rust
pub struct CellConsolePlugin;

impl Plugin for CellConsolePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ConsoleConfiguration {
            // The backquote key, left of 1 on a US keyboard, opens it.
            keys: vec![KeyCode::Backquote],
            left_pos: 24.0,
            top_pos: 290.0,
            width: 820.0,
            height: 400.0,
            ..default()
        })
        .add_plugins(ConsolePlugin)
        .add_console_command::<PauseCommand, _>(forward::<PauseCommand>)
        .add_console_command::<ResumeCommand, _>(forward::<ResumeCommand>)
        .add_console_command::<SpeedCommand, _>(forward::<SpeedCommand>)
        .add_console_command::<FailCommand, _>(forward::<FailCommand>)
        .add_console_command::<SeedCommand, _>(forward::<SeedCommand>)
        .add_console_command::<KpiCommand, _>(kpi_command)
        // The crate orders its sets only in the egui pass; the command
        // systems and the log output run in `Update`, where nothing orders
        // them. The command layer goes between the two.
        .configure_sets(
            Update,
            (
                ConsoleSet::Commands.before(CommandSystems),
                ConsoleSet::PostCommands.after(CommandSystems),
            ),
        )
        .add_systems(
            EguiPrimaryContextPass,
            keep_console_focus.after(ConsoleSet::ConsoleUI),
        );
    }
}
```

`ConsoleConfiguration` holds the keys that open the console (`Backquote` by default),
its position and size, the history length, the prompt symbol, colors, the number of
completions shown, and two blocking options for later. The plugin only initializes the
resource, so inserting it first works; it also brings the default commands `help`,
`clear` and `exit` (the `default-commands` feature), and adds `EguiPlugin` if there is
none.

### Where the console runs in the frame

A system in `EguiPrimaryContextPass`, the schedule in which bevy_egui runs the primary
context's pass inside `PostUpdate`, draws the console. On Enter, it splits the line
like a shell (with `shlex`) and, if the first word names a registered command, writes a
`ConsoleCommandEntered` message with the name and arguments; an unknown name gets
`error: Invalid command`. The command systems read the message in the next frame's
`Update` and reply with `PrintConsoleLine` messages, which the console copies into its
scrollback in that frame's egui pass. A command typed in frame *n* runs in frame
*n* + 1, and its reply shows in the same frame.

The crate configures its sets as if the command systems ran in the egui pass, where
`ConsoleSet::Commands` follows the console's window and runs only if a command was
entered, and `ConsoleSet::PostCommands` follows it. But the command systems are in
`Update`, where nothing configures the sets, so neither the ordering nor the run
condition applies: every command system runs every frame, cheaply. The plugin above
adds the ordering in `Update`, with the command layer between the two sets.

### What the scheduler cannot see

A system parameter tells the scheduler what it touches, in `SystemParam::init_access`,
so that systems with conflicting access never run at once (Volume 1, Chapter 6).
`ConsoleCommand<T>` reads `ConsoleCommandEntered` messages and writes
`PrintConsoleLine` messages through a reader and a writer of its own, but its
`init_access` is empty. A test in `tests/remote.rs` shows what that means for
ambiguity detection:

```rust
/// Two systems that both write `PrintConsoleLine` messages: is the
/// conflict visible to ambiguity detection (Volume 1, Chapter 6)?
fn conflicts_seen<M>(second: impl IntoScheduleConfigs<ScheduleSystem, M>) -> bool {
    fn reply(mut lines: MessageWriter<PrintConsoleLine>) {
        lines.write(PrintConsoleLine::new("ok".into()));
    }
    let mut world = World::new();
    world.init_resource::<Messages<PrintConsoleLine>>();
    world.init_resource::<Messages<ConsoleCommandEntered>>();
    let mut schedule = Schedule::default();
    schedule.set_build_settings(ScheduleBuildSettings {
        ambiguity_detection: LogLevel::Error,
        ..default()
    });
    schedule.add_systems((reply, second));
    schedule.initialize(&mut world).is_err()
}

#[test]
fn the_scheduler_cannot_see_what_a_console_command_writes() {
    fn plain(mut lines: MessageWriter<PrintConsoleLine>) {
        lines.write(PrintConsoleLine::new("ok".into()));
    }
    fn speed(mut command: ConsoleCommand<SpeedCommand>) {
        if let Some(Ok(_)) = command.take() {
            command.reply("ok");
        }
    }
    // A plain writer conflicts with another writer...
    assert!(conflicts_seen(plain));
    // ...but `ConsoleCommand` writes the same messages and declares nothing.
    assert!(!conflicts_seen(speed));
}
```

Two plain `MessageWriter<PrintConsoleLine>` parameters conflict, and the schedule
refuses to build; a console command and such a writer do not, as far as the scheduler
knows. So the multithreaded executor may run a command system alongside anything else
that writes console lines, another command system included: two mutable borrows of one
`Messages` resource on two threads, which `SystemParam`'s safety contract rules out.
Here that would take two replies in one frame, but the console enters one line per
frame, and the plugin orders the log output after every command system. The fix
belongs in the crate, which must declare the access of the parameters it wraps. Until
then, keep other writers of console lines in `ConsoleSet::PostCommands`, and do not
trust ambiguity reports about console commands.

### Logs in the console

A console that shows the log saves a trip to the terminal and shows what the other
front ends did. `bevy_console` captures the log with an extra `tracing` layer for
`LogPlugin::custom_layer` (Volume 1, Chapter 14): `make_layer` takes everything that
passes the global filter, `make_filtered_layer` applies a filter of its own, and a
system in `Update` moves the captured lines to the console. The first version of this
chapter's program used it, with the filter `"warn,audit=info"`, and its `--demo` run
(next section), which copies every console line to standard output, showed runs of NUL
bytes before the captured lines: 548 before the first audit line, 633, 734 and 844
before the next three.

The capture writes into a `Cursor<Vec<u8>>`. Moving the lines to the console empties
the vector but leaves the cursor where it was, so the next line is written that far
into the empty vector, after a gap of zeros. The first line captured after each flush
carries as many NULs as the log has written until then: the scrollback grows
quadratically with the session, and egui lays out every line in every frame.
`tests/log_capture.rs` pins the behavior down:

```rust
#[test]
fn every_captured_line_starts_with_all_the_bytes_logged_before_it() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        LogPlugin {
            custom_layer: |app| make_filtered_layer(app, "log_capture=info".into()),
            ..default()
        },
    ))
    .add_message::<PrintConsoleLine>()
    .init_resource::<Captured>()
    // One line per frame, flushed to the console in the same frame.
    .add_systems(
        Update,
        (|mut n: Local<u32>| {
            *n += 1;
            info!("line {}", *n);
        })
        .before(send_log_buffer_to_console),
    )
    .add_systems(
        Last,
        |mut lines: MessageReader<PrintConsoleLine>, mut captured: ResMut<Captured>| {
            captured
                .0
                .extend(lines.read().map(|line| line.line.clone()));
        },
    );
    for _ in 0..4 {
        app.update();
    }
    let lines = &app.world().resource::<Captured>().0;
    let nuls: Vec<usize> = lines.iter().map(|l| l.matches('\0').count()).collect();
    let lengths: Vec<usize> = lines
        .iter()
        .map(|l| l.len() - l.matches('\0').count())
        .collect();
    // Each line is preceded by as many NULs as the bytes of all lines
    // before it, newlines included.
    assert_eq!(lines.len(), 4, "{lines:?}");
    for i in 0..lines.len() {
        let before: usize = lengths[..i].iter().map(|n| n + 1).sum();
        assert_eq!(
            nuls[i],
            before,
            "line {i}: {:?}",
            lines[i].replace('\0', "")
        );
    }
}
```

So the crate has a layer of its own: forty lines that do the same with a buffer the
flush really empties, and without the timestamps a console does not need
(`tests/console_log.rs` checks that its lines arrive once, whole and without NULs):

```rust
/// The console's share of the log: warnings and errors from everywhere,
/// and every command from the audit log, whoever sent it. Passed to
/// `LogPlugin::custom_layer`.
///
/// `bevy_console::make_filtered_layer` does the same, but its buffer keeps
/// its write position when it is emptied, so every captured line starts
/// with as many NUL bytes as the log has written before it. This layer
/// writes into a buffer of its own, without timestamps.
pub fn console_log_layer(app: &mut App) -> Option<BoxedLayer> {
    let buffer = CapturedLog::default();
    app.insert_resource(buffer.clone())
        .add_systems(Update, flush_captured_log.in_set(ConsoleSet::PostCommands));
    let layer = tracing_subscriber::fmt::Layer::new()
        .without_time()
        .with_target(false)
        .with_writer(move || buffer.clone())
        .with_filter(EnvFilter::new("warn,audit=info"));
    Some(Box::new(layer))
}

/// Formatted log text, shared by the log layer and the ECS.
#[derive(Resource, Clone, Default)]
struct CapturedLog(Arc<Mutex<Vec<u8>>>);

impl io::Write for CapturedLog {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .map_err(|_| io::Error::other("poisoned"))?
            .extend(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Moves complete lines from the buffer to the console.
fn flush_captured_log(
    log: Res<CapturedLog>,
    mut lines: MessageWriter<PrintConsoleLine>,
) {
    let Ok(mut buffer) = log.0.lock() else {
        return;
    };
    let Some(end) = buffer.iter().rposition(|&b| b == b'\n') else {
        return;
    };
    let complete: Vec<u8> = buffer.drain(..=end).collect();
    for line in String::from_utf8_lossy(&complete).lines() {
        lines.write(PrintConsoleLine::new(line.to_string()));
    }
}
```

The filter applies to this layer only, after `LogPlugin`'s global one. The ANSI color
codes the fmt layer writes become colors in the console.

### Keeping the keyboard

The demo's first run found a second problem: after the first command, the next ones
never reached the console, and every space in them paused or resumed the cell. On
Enter, egui ends a single-line text field's input by taking the keyboard focus away,
and the console asks for the focus only when it opens, so the user must click into the
field again, and until then their keys go to the application. The crate gives the
focus back:

```rust
/// egui ends a single-line text field's input on Enter by taking the
/// keyboard focus away, and the console never asks for it back: the next
/// keys would reach the application's shortcuts. So after Enter in the
/// console, its field gets the focus again.
fn keep_console_focus(
    mut contexts: EguiContexts,
    open: Res<ConsoleOpen>,
    mut field: Local<Option<egui::Id>>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    if !open.open {
        *field = None;
        return Ok(());
    }
    match ctx.memory(egui::Memory::focused) {
        // While the user types, the focused widget is the console's field.
        Some(id) => *field = Some(id),
        None if ctx.input(|input| input.key_pressed(egui::Key::Enter)) => {
            if let Some(id) = *field {
                ctx.memory_mut(|memory| memory.request_focus(id));
            }
        }
        None => {}
    }
    Ok(())
}
```

It runs after the console's window in the egui pass, notes the focused widget (the
console's field) while the user types, and gives the focus back when Enter took it
away. A click elsewhere still moves the focus, because then Enter was not pressed.

The cell's keys, in `src/shortcuts.rs`, follow Chapter 5's rule: they go quiet while
egui has the keyboard, so typing `speed 4` does not pause the cell with its space:

```rust
fn shortcut_requests(
    keys: Res<ButtonInput<KeyCode>>,
    egui: Option<Res<EguiWantsInput>>,
    run: Res<RunControl>,
    mut requests: MessageWriter<CommandRequest>,
) {
    if egui.is_some_and(|egui| egui.wants_any_keyboard_input()) {
        return;
    }
    let (slower, faster) = (SPEED_RANGE.start(), SPEED_RANGE.end());
    let pressed = [
        // A concrete command, not a toggle: the audit log can repeat it.
        (
            KeyCode::Space,
            if run.paused {
                CellCommand::Resume
            } else {
                CellCommand::Pause
            },
        ),
        (
            KeyCode::BracketLeft,
            CellCommand::Speed((run.speed / 2.0).max(*slower)),
        ),
        (
            KeyCode::BracketRight,
            CellCommand::Speed((run.speed * 2.0).min(*faster)),
        ),
    ];
    for (key, command) in pressed {
        if keys.just_pressed(key) {
            requests.write(CommandRequest {
                command,
                via: Via::Shortcut,
            });
        }
    }
}
```

`ConsoleConfiguration::block_keyboard` does it the other way: while egui wants the
keyboard, it clears Bevy's `ButtonInput<KeyCode>` in `PreUpdate`. That silences every
key for every system, chords that should work while typing included, the
all-or-nothing behavior Chapter 5 warned about, so this chapter leaves it off.
`block_mouse` does the same for mouse buttons over egui.

### A console in a workbench tab?

Chapter 2's workbench puts every view into a tab, but the console cannot go there as it
is: a private system draws it on the primary egui context, as an `egui::Window`, and
its scrollback and history are a private resource. A workbench can still use it
unchanged, since an egui window floats above a background `Ui` such as Chapter 2's
dock. Or a tab draws a console of its own, writing `ConsoleCommandEntered` messages
(both fields are public) and collecting `PrintConsoleLine` messages; the commands, their
parsing and their replies stay as they are, since they live in `Update` and only see
messages. Exercise 2 builds that tab.

### The console program

`ch06_console` puts the cell, its view, the keys and the developer tools together:

```sh
cargo run -p ch06-developer-tooling --example ch06_console
```

The backquote key, left of 1 on a US keyboard, opens the console. With `--demo`, the
program plays a user at the keyboard, one key event per frame, addressed to the window
as the window backend would send it so that egui takes the text; it types the commands
below and, last, `help`, copying every console line to standard output. With the
screenshot tool's fixed frame time, the run behind the screenshot printed:

```text
console|  WARN Skip creating file watcher because path "..." does not exist.
console|  WARN AssetSourceId::Default does not have an AssetWatcher configured. ...
console|  WARN Bindless textures are not yet supported on metal. ...
console| $ speed 4
console|  INFO console: speed 4 -> running at 4x
console| $ fail oven --for 30
console|  INFO console: fail oven --for 30 -> oven down for 30 s
console| $ fail presss
console|  WARN console: fail presss --for 60 -> no station named `presss`
console| $ seed 42
console|  INFO console: seed 42 -> random stream restarted from 42
console| $ kpi
console| t 30 s, running at 4x: 0 shipped, 0.0/h, wip 5
console|   press   Blocked     4 parts   63 % busy
console|   oven    Down        0 parts    0 % busy
console|   packer  Starved     0 parts    0 % busy
console|   belt 1  4/4 parts
console|   belt 2  0/4 parts
```

The three warnings are Bevy's, captured at startup. `help` (typed after the screenshot,
in a run without the screenshot tool) lists each command with the first line of its
doc comment, the crate's three among them:

```text
console| $ help
console| Available commands:
console|   clear  - Clears the console
console|   exit   - Exits the app
console|   fail   - Take a station out of service, as if it had failed
console|   help   - Prints available arguments and usage
console|   kpi    - Print the KPIs and the state of every station
console|   pause  - Pause the cell
console|   resume - Resume the cell
console|   seed   - Restart the random stream from SEED
console|   speed  - Run the cell at FACTOR times real time (0.25 to 8)
```

![The console after the demo's commands, half a simulated minute in. The audit lines report each command, the mistyped station as a warning, and kpi answers directly. Above the console, the oven is down (red), belt 1 is full and the press is blocked (amber); the packer is starved.](../images/screens/ch06_console.png)

The `--for 60` in the warning was not typed: the audit line prints the command as
parsed, default included, so that it runs again as it was.

## Schedules as pictures

Ambiguity detection (Volume 1, Chapter 6) answers a precise question, which pairs of
systems conflict and are not ordered, but does not show a schedule's shape: which sets
exist, which systems sit in them, and which orderings connect them. You know the shape
of your own schedules, but not of one a plugin built; a picture is the fastest way to
learn it.

`bevy_mod_debugdump` 0.17.0, released for Bevy 0.20 on 17 October 2026, turns a
schedule into a Graphviz graph in the DOT language. Its main function,
`schedule_graph_dot(app, label, settings)`, initializes and builds the schedule if
needed and returns the DOT text; `print_schedule_graph(app, label)` prints it with
the default settings. Graphviz's `dot` program draws it:

```sh
dot -Tsvg fixed_post_update.dot -o fixed_post_update.svg
```

The `schedule_graph::Settings` decide what goes into the drawing:

| Setting | Default | Effect |
|---|---|---|
| `style` | `Style::dark_github()` | colors, font, `schedule_rankdir`, edge style; `Style::light()` for print |
| `include_system` | all | a predicate; `filter_name`, `filter_in_crate`, `filter_in_crates` set it |
| `collapse_single_system_sets` | `false` | a set with one system is drawn as one node, named after the set |
| `remove_transitive_edges` | `true` | an edge implied by a longer path is left out |
| `ambiguity_enable` | `false` | conflicting unordered pairs, as red lines labeled with what they conflict on |

A filter keeps the matching systems, the systems they are ordered against, the sets
around both, and every top-level set. It drops the other systems and the nested sets
with none of the kept systems, and with them the orderings that ran through those
sets, so a filtered drawing of a chained schedule can lose parts of its chain. The
default `cli` feature adds a plugin, `CommandLineArgs`, that dumps a schedule named on
the command line (`dump-schedule Update -o update.dot`) and exits; it also exits with
an error on any argument it does not know, so the crate, whose programs have options,
turns the feature off.

To read a graph: sets are rounded boxes, the systems in them inner boxes, and a
colored arrow is an ordering, "runs before"; blue lines tie a system to several sets it
belongs to. Systems without arrows are ordered against nothing in their set, which is
where ambiguities live. Gray boxes are systems outside a single set: the
`apply_deferred` sync points, and systems in several sets, which list them in their
label.

### schedule.graph: the same schedule as data

Bevy's built-in alternative is the BRP method `schedule.graph` (Volume 1, Chapter 17).
It takes `{"schedule_label": "FixedPostUpdate"}` and answers with the schedule's data:
its systems, its sets with their run conditions, the hierarchy, the orderings
(including those that build passes added, such as automatic sync points), the
components involved, and the conflicts the scheduler found. Behind it is the
`schedule_data` module of `bevy_dev_tools`, whose `SerializeSchedulesPlugin` writes the
same data for every schedule but `Main` to `app_data.ron` when the application starts
(Bevy's `schedule_data` cargo feature; `bevy_remote` turns it on). Neither draws
anything, but the data has something the drawing lacks: what every system reads and
writes.

> [!NOTE]
> **New in 0.20:** `schedule.graph` reports each system's accesses, in
> `filtered_accesses`: one entry per query (and per resource, since resources are
> stored on entities), with the components it reads and writes and its `With` and
> `Without` filters, as indexes into the response's `components` list. Bevy 0.19's
> response had no accesses.

A running schedule cannot be described: Bevy takes a schedule out of the world while
it runs, and BRP's handlers run inside `Main`. The driver later in this chapter gets
`Main` and `RemoteLast` back from `schedule.list` as unavailable; Avian's schedules,
the fixed schedules and `Update` are all there.

### The schedule graph program

The headless program `ch06_schedule_graphs` builds the cell's physical part, the
packer's outfeed (next section), without a window:

```rust
/// The outfeed without a window: Avian needs transforms, and nothing else
/// beyond `MinimalPlugins` with the features this crate enables.
fn outfeed_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        physics_plugins(),
        // Avian's timers, in Bevy's `DiagnosticsStore`.
        PhysicsDiagnosticsPlugin,
        PhysicsTotalDiagnosticsPlugin,
        OutfeedPlugin,
        // BRP without a transport, for the `schedule.graph` handler.
        RemotePlugin::default(),
    ))
    // Every update runs exactly one fixed step (Volume 1, Chapter 9).
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    // Avian creates resources in `finish`; an app updated by hand must
    // call it (Volume 2, Chapter 7).
    app.finish();
    app.cleanup();
    app
}
```

It writes DOT files for the three schedules of Avian's step, with print-friendly
settings, and `FixedPostUpdate` twice: whole, and with only the outfeed's systems and
Avian's own, both with the conflicts drawn:

```rust
// Light colors for print, and top to bottom, which suits a page.
let style = Style {
    schedule_rankdir: RankDir::TopDown,
    ..Style::light()
};
let settings = || Settings {
    style: style.clone(),
    ..default()
};
// `Settings` holds closures, so each graph gets its own. The first
// also draws unordered pairs of systems whose accesses conflict.
let graphs = [
    (
        "fixed_post_update",
        schedules[0].1,
        Settings {
            ambiguity_enable: true,
            ..settings()
        },
    ),
    // The same, with only the outfeed's systems and Avian's own
    // (`avian3d::schedule`), and what they are ordered against.
    (
        "fixed_post_update_outfeed",
        schedules[0].1,
        Settings {
            ambiguity_enable: true,
            ..settings()
        }
        .filter_name(|name| {
            name.starts_with("ch06_developer_tooling")
                || name.starts_with("avian3d::schedule")
        }),
    ),
    ("physics_schedule", schedules[1].1, settings()),
    ("substep_schedule", schedules[2].1, settings()),
];
println!("DOT files in {}:", out.display());
for (name, label, settings) in graphs {
    let dot = schedule_graph_dot(&mut app, label, &settings);
    let path = out.join(format!("{name}.dot"));
    std::fs::write(&path, &dot).expect("cannot write a DOT file");
    println!("  {:<30} {:>6} bytes", format!("{name}.dot"), dot.len());
}
```

and calls the handler of `schedule.graph` directly, without HTTP. The handler is a
public function of `bevy::remote::builtin_methods`; it finds the edges added by build
passes in a resource that `RemotePlugin` maintains, which is why the app has the plugin
without a transport:

```rust
// The handler BRP runs for `schedule.graph`, called without HTTP.
println!("schedule.graph:");
for (name, label) in schedules {
    let params = json!({ "schedule_label": format!("{label:?}") });
    let response = schedule_graph(In(Some(params)), app.world_mut())
        .expect("schedule.graph failed");
    let data = &response["schedule_data"];
    let count = |key: &str| data[key].as_array().map_or(0, Vec::len);
    println!(
        "  {:<16} {:>3} systems {:>3} sets {:>3} orderings {:>3} conflicts",
        data["name"].as_str().unwrap_or(name),
        count("systems"),
        count("system_sets"),
        count("dependency"),
        count("conflicts"),
    );
    if name == "fixed_post_update" {
        let path = out.join(format!("{name}.json"));
        let text = serde_json::to_string_pretty(&response).expect("not JSON");
        std::fs::write(path, text).expect("cannot write the response");
        for system in ["drive_pusher", "read_barrier"] {
            println!("    {}", access(data, system));
        }
    }
}
```

```sh
cargo run -p ch06-developer-tooling --example ch06_schedule_graphs
```

```text
DOT files in target/ch06-graphs:
  fixed_post_update.dot           15959 bytes
  fixed_post_update_outfeed.dot    6208 bytes
  physics_schedule.dot            40901 bytes
  substep_schedule.dot             8396 bytes
schedule.graph:
  FixedPostUpdate   23 systems  37 sets  49 orderings   2 conflicts
    drive_pusher: reads ["Outfeed", "Position"], writes ["LinearVelocity"]
    read_barrier: reads ["CollidingEntities", "Time<Fixed>"], writes ["Outfeed"]
  PhysicsSchedule   71 systems  99 sets 143 orderings   0 conflicts
  SubstepSchedule   13 systems  20 sets  13 orderings   0 conflicts
ran 640 fixed steps (10.0 s):
  3 boxes fed; the barrier saw boxes at 0.92 s, 4.94 s, 8.94 s
  physics step: 0.031 ms on average (avian/total_step_time)
```

The two access lines come from the data: the program's `access` looks the two systems
up and translates component indexes into names. In the response itself, `drive_pusher`
looks like this (in `components`, 3 is `Position`, 5 `LinearVelocity`, 8 `Outfeed`, 7
`IsResource` and 9 `Pusher`):

```json
{
  "name": "ch06_developer_tooling::physics::drive_pusher",
  "apply_deferred": false,
  "exclusive": false,
  "deferred": false,
  "filtered_accesses": [
    {
      "access": { "reads": [8], "writes": [], ... },
      "filter_sets": [{ "with": [7, 8], "without": [] }]
    },
    {
      "access": { "reads": [3, 5], "writes": [5], ... },
      "filter_sets": [{ "with": [3, 5, 9], "without": [4] }]
    }
  ]
}
```

The resource `Outfeed` is read like a component of an entity marked `IsResource`, and
the query for the pusher excludes `Disabled` entities (4) without being asked to: the
default query filter of Volume 1, Chapter 5.

## Reading Avian's physics step

Avian's step, introduced in Volume 2, Chapter 7, is a good schedule to learn from,
because it is built the way Volume 1, Chapter 6 recommends: named sets, chained, with
room for yours. The chapter's crate takes Avian 0.8 from the workspace, as Volume 2's
crates do, with only the features it needs:

```toml
# Physics, for the example schedule (Avian's step): Avian 0.8, from the
# workspace, which turns the default features off. They bring rendering,
# picking, scenes and colliders from meshes along, and the cell's physics runs
# headless. `bevy_diagnostic` writes Avian's timers to Bevy's
# `DiagnosticsStore`.
avian3d = { workspace = true, features = [
    "3d",
    "parry-f32",
    "parallel",
    "bevy_diagnostic",
] }
```

With these features, Avian runs under `MinimalPlugins` with `TransformPlugin` and
nothing else: the asset, mesh and scene plugins that Volume 2 needed come with the
default features `collider-from-mesh` and `bevy_scene`, which this crate leaves out.

The step is three schedules, one inside the other. `FixedPostUpdate` holds the five
`PhysicsSystems` sets, chained: `First`, `Prepare`, `StepSimulation`, `Writeback` and
`Last`. `StepSimulation` has one system, `run_physics_schedule`, which runs
`PhysicsSchedule`, with its own chain of `PhysicsStepSystems`: `First`, `BroadPhase`,
`NarrowPhase`, `Solver`, `Sleeping`, `Finalize` and `Last`. Inside `Solver`, ten
`SolverSystems` sets prepare the solver bodies, joints and contact constraints, run the
substeps, apply restitution and continuous collision detection, and write the results
back; the set `Substep` has one system, `run_substep_schedule`, which runs
`SubstepSchedule` `SubstepCount` times, six by default. A nested schedule appears as a
single system in its parent's graph, which is why the program dumps all three.

![Avian 0.8's step: three nested schedules. In FixedPostUpdate, run_physics_schedule runs PhysicsSchedule; in its Solver set, run_substep_schedule runs SubstepSchedule six times per step. The outfeed's drive is in First. Drawn by hand from the schedule.graph data; only the main sets are shown.](../images/ch06-physics-step.svg)

### FixedPostUpdate, and where your systems go

The outfeed, in `src/physics.rs`, is the packer's end of the cell: a kinematic pusher
shoves each packed box off the packer's table, through a light barrier. Its systems sit
where Volume 2, Chapters 7 to 9 put theirs:

```rust
/// The outfeed's systems, by when they must run.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OutfeedSystems {
    /// `FixedUpdate`: decide what the pusher should do.
    Control,
    /// `FixedPostUpdate`, just before the step: move the pusher.
    Drive,
    /// `FixedPostUpdate`, after the step: read the light barrier.
    Sense,
}

pub struct OutfeedPlugin;

impl Plugin for OutfeedPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Outfeed>()
            .configure_sets(
                FixedPostUpdate,
                (
                    OutfeedSystems::Drive.in_set(PhysicsSystems::First),
                    OutfeedSystems::Sense.after(PhysicsSystems::Writeback),
                ),
            )
            .add_systems(Startup, spawn_outfeed)
            .add_systems(
                FixedUpdate,
                (feed_boxes, control_pusher).in_set(OutfeedSystems::Control),
            )
            .add_systems(FixedPostUpdate, drive_pusher.in_set(OutfeedSystems::Drive))
            .add_systems(FixedPostUpdate, read_barrier.in_set(OutfeedSystems::Sense));
    }
}
```

The decision to push is made in `FixedUpdate`, like every control decision of Volume 2.
The drive writes the pusher's velocity just before the step, so that the same fixed
step integrates it:

```rust
/// Runs in `PhysicsSystems::First`: the step that follows in the same fixed
/// step integrates the velocity set here.
fn drive_pusher(
    outfeed: Res<Outfeed>,
    mut pusher: Single<(&Position, &mut LinearVelocity), With<Pusher>>,
) {
    let (position, velocity) = &mut *pusher;
    let speed = if outfeed.extend {
        PUSH_SPEED
    } else if position.x > -0.25 {
        -PUSH_SPEED
    } else {
        0.0
    };
    velocity.0 = Vec3::X * speed;
}
```

The barrier reads after `Writeback`, when `CollidingEntities` holds what this step's
narrow phase found:

```rust
/// Runs after `PhysicsSystems::Writeback`: `CollidingEntities` holds what
/// the narrow phase of this step found inside the sensor. The pusher
/// passes through the beam too; only boxes count.
fn read_barrier(
    time: Res<Time<Fixed>>,
    barrier: Single<&CollidingEntities, With<Barrier>>,
    boxes: Query<(), With<PackedBox>>,
    mut outfeed: ResMut<Outfeed>,
    mut inside: Local<usize>,
) {
    let now_inside = barrier.iter().filter(|e| boxes.contains(**e)).count();
    if now_inside > *inside {
        outfeed.detections.push(time.elapsed_secs());
    }
    *inside = now_inside;
}
```

![FixedPostUpdate, filtered to the outfeed's systems and Avian's own, drawn by bevy_mod_debugdump; rendered from target/ch06-graphs/fixed_post_update_outfeed.dot with dot -Tsvg -Gsize=6,7. The PhysicsSystems sets run top to bottom; StepSimulation holds the system that runs PhysicsSchedule, and the barrier comes after Writeback. The red line in First is a conflict: drive_pusher and Avian's assert_components_finite both use LinearVelocity, and nothing orders them.](../images/ch06-fixed-post-update.svg)

The filtered drawing leaves out the eleven systems in `Prepare`, `position_to_transform`
in `Writeback` and the four spatial-query systems at the end; the whole drawing,
`fixed_post_update.dot`, has them. `Prepare` runs Bevy's own transform propagation
(`mark_dirty_trees`, `propagate_parent_transforms` and `sync_simple_transforms`, in
Avian's `PhysicsTransformSystems::Propagate`), so that `GlobalTransform` is current
before the step, then copies changed transforms into `Position` and `Rotation` and
updates mass properties. The set `Propagate` at the bottom is Bevy's
`TransformSystems::Propagate`, empty in `FixedPostUpdate`; Avian orders its sets
before it and its spatial queries after it.

`First`, documented as empty, is not: in a build with debug assertions, Avian puts
`assert_components_finite` there, which checks every position and velocity for NaN and
infinity. It reads `LinearVelocity`, `drive_pusher` writes it, and nothing orders them:
the first of the two conflicts the program printed. It is harmless here (the check sees
the old or the new velocity, both finite) and absent from release builds, but with
ambiguity detection set to `Error` (Volume 1, Chapter 6) the schedule would fail to
build in debug builds only. Ordering the drive before `PhysicsSystems::First` instead
of inside it removes the conflict (Exercise 3). The second conflict is on the whole
world: `run_physics_schedule` is an exclusive system, so it conflicts with every system
it is not ordered with, here Bevy's `signal_message_update_system`.

### PhysicsSchedule and SubstepSchedule

`PhysicsSchedule` has 71 systems in 99 sets with these features. Drawn whole, it is
6,493 points (2.3 meters) wide, a map for the screen rather than the page
(`target/ch06-graphs/physics_schedule.dot`, after running the program); the figure
above shows its main sets. Ten of its systems are not physics at all: in Avian's
`PhysicsDiagnosticsSystems`, five reset the diagnostics of each part of the engine
before the step's `First` set and five write them to the store after its `Last`, all
marked `ambiguous_with_all`.

Both of Avian's own schedules use the single-threaded executor and set ambiguity
detection to `Error`, as Volume 2, Chapter 7 found. A system you add to one without an
ordering is an error when the schedule is first built; put it into one of the sets,
such as `PhysicsStepSystems::First`, or better, outside the step. The substep schedule
is small enough to read whole:

![SubstepSchedule, drawn by bevy_mod_debugdump; rendered from target/ch06-graphs/substep_schedule.dot with dot -Tsvg -Gsize=6,6. Each substep integrates velocities (with constant local accelerations first), warm-starts and solves the contacts, integrates positions, relaxes, and damps the joints, one set after the other.](../images/ch06-substep-schedule.svg)

### Physics diagnostics

Avian times every part of its step in diagnostics resources (Volume 2, Chapter 7).
With the `bevy_diagnostic` feature, `PhysicsDiagnosticsPlugin` writes them to Bevy's
`DiagnosticsStore`, next to the frame time, and `PhysicsTotalDiagnosticsPlugin` adds
the time of the whole step and the step count. The program's last part runs the
outfeed for ten simulated seconds and reads both:

```rust
fn run_outfeed(app: &mut App) {
    let steps = 640; // ten seconds at 64 Hz
    for _ in 0..steps {
        app.update();
    }
    let world = app.world();
    let outfeed = world.resource::<Outfeed>();
    let times: Vec<String> = outfeed
        .detections
        .iter()
        .map(|t| format!("{t:.2} s"))
        .collect();
    println!("ran {steps} fixed steps ({:.1} s):", steps as f32 / 64.0);
    println!(
        "  {} boxes fed; the barrier saw boxes at {}",
        outfeed.boxes_fed,
        times.join(", ")
    );
    let store = world.resource::<DiagnosticsStore>();
    let step = store
        .get(PhysicsTotalDiagnostics::STEP_TIME)
        .and_then(|d| d.average());
    if let Some(ms) = step {
        println!("  physics step: {ms:.3} ms on average (avian/total_step_time)");
    }
}
```

In a window, the same paths go into Volume 1, Chapter 14's `DiagnosticsOverlay`, and
Avian's `diagnostic_ui` feature adds `PhysicsDiagnosticsUiPlugin`, the panel of
Volume 2, Chapter 7:

```rust
commands.spawn(DiagnosticsOverlay::new(
    "Physics",
    vec![PhysicsTotalDiagnostics::STEP_TIME.clone().into()],
));
```

The diagnostics resources are reflected (`#[reflect(Resource)]`), so a remote client
reads them with `world.get_resources`, without the store.

## Driving the application from outside

Volume 1, Chapter 17's client read and wrote components; a test of a tool must also
press keys, look at the screen, and stop the application cleanly. `bevy_brp_extras`
0.24 adds those methods, 21 of them under the prefix `brp_extras/`:

| Group | Methods |
|---|---|
| Keyboard | `send_keys`, `type_text` |
| Mouse | `click_mouse`, `double_click_mouse`, `send_mouse_button`, `move_mouse`, `drag_mouse`, `scroll_mouse` |
| Trackpad (macOS) | `pinch_gesture`, `rotation_gesture`, `double_tap_gesture` |
| Gamepad | `connect_gamepad`, `send_gamepad_button`, `set_gamepad_button`, `set_gamepad_axis`, `disconnect_gamepad` |
| Application | `screenshot`, `get_diagnostics`, `set_window_title`, `shutdown`, `agent_tools` |

`BrpExtrasPlugin` is a constant as well as a type, so `app.add_plugins(BrpExtrasPlugin)`
works. It adds a `RemotePlugin` and a `RemoteHttpPlugin` only if the application has
none, and registers its methods into whatever `RemoteMethods` it finds. The port is
15702, or `BrpExtrasPlugin::with_port`, and the environment variable `BRP_EXTRAS_PORT`
overrides both; an existing `RemoteHttpPlugin` wins over both, with a warning. It also
adds `FrameTimeDiagnosticsPlugin`, if missing, for `get_diagnostics`. So your own
`RemotePlugin`, with your methods, goes first.

```rust
/// BRP with the cell's methods and `bevy_brp_extras`. The HTTP port is
/// 15702, or `BRP_EXTRAS_PORT` if it is set.
pub struct RemoteCellPlugin {
    /// Refuse every method that changes the application (see `read_only`).
    pub read_only: bool,
}

impl Plugin for RemoteCellPlugin {
    fn build(&self, app: &mut App) {
        // `RemotePlugin` first: `BrpExtrasPlugin` adds one only if none is
        // there, and registers its methods into the one it finds. It also
        // adds the HTTP transport and `FrameTimeDiagnosticsPlugin`.
        app.add_plugins(remote_plugin())
            .add_plugins(BrpExtrasPlugin);
        register_agent_tools(app);
    }

    fn finish(&self, app: &mut App) {
        // In `finish`, after every plugin has registered its methods.
        if self.read_only {
            read_only(app.world_mut());
        }
    }
}
```

Added after the extras, a `RemotePlugin` is a second one, which Bevy refuses, as a test
in `tests/remote.rs` shows:

```rust
/// `BrpExtrasPlugin` adds a `RemotePlugin` if it finds none, so one added
/// after it is a second one.
#[test]
#[should_panic(expected = "plugin was already added in application")]
fn the_remote_plugin_goes_before_the_extras() {
    App::new().add_plugins((MinimalPlugins, BrpExtrasPlugin, remote_plugin()));
}
```

### Keys that pass through the input layer

`send_keys` takes key codes, `{"keys": ["Space"], "duration_ms": 100}`, and its handler
writes a pressed `KeyboardInput` message for each, the same message the window backend
writes for a real key, and a `WindowEvent` carrying the same input, because picking
reads that channel. The messages name the primary window, so that egui accepts their
text for a focused field, and carry a logical key and the typed character. The handler
also spawns an entity with a timer on `Time<Real>`, and a system in `Update` writes the
release messages when it runs out, so a key comes back up even while the virtual clock
is paused.

The handler runs in `RemoteLast`, after every other schedule of the frame; in the next
frame, `InputSystems` in `PreUpdate` turns the messages into `ButtonInput<KeyCode>`,
and from then on the key is indistinguishable from a real one: Chapter 5's input
crates, the cell's shortcuts and bevy_egui all see it. `type_text` types a string one
character at a time, the keys down in one frame and up in the next, with Shift for
capitals and symbols. The mouse methods write cursor, button and wheel messages the
same way.

![A key pressed through BRP. In frame n, the send_keys handler writes the pressed messages and a release timer. In frame n + 1, Bevy's input systems and bevy_egui read them in PreUpdate, and the shortcuts see Space as just pressed in Update. The release follows after 100 ms of real time.](../images/ch06-send-keys.svg)

### Screenshots, diagnostics and shutdown

`screenshot` takes a `path` and captures the primary window, or with `camera` a
camera's viewport, or with `entity` the screen area of one entity's bounding box. It is
a watching method whose name has no `+watch`, so the HTTP transport answers it once,
when the PNG is written. A hidden, covered or locked screen gives a black image on
platforms that stop drawing it, as this machine's locked screen did. `get_diagnostics`
returns the frame-time diagnostics only: frames per second and frame time, current,
average and smoothed, and the frame count. `shutdown` answers at once and writes
`AppExit::Success` ten frames later, so that the response leaves before the server
stops. `set_window_title` changes the title; `agent_tools` comes up with agents.

### Methods of your own

`cell.command` takes a console line, in the console's grammar:

```rust
/// The parameters of `cell.command`: one console line.
#[derive(Deserialize, JsonSchema)]
pub struct CommandParams {
    /// A console command line, such as `speed 4` or `fail oven --for 60`.
    pub line: String,
}

#[derive(Serialize, JsonSchema)]
pub struct CommandReply {
    /// What happened, in a sentence.
    pub reply: String,
}

/// `cell.command`: the console's grammar over BRP. A handler runs between
/// frames with the world to itself, so it carries the command out at once
/// and can return the outcome.
fn cell_command(In(params): In<Option<Value>>, mut cell: CellControl) -> BrpResult {
    let CommandParams { line } = parse_some(params)?;
    let invalid = |message: String| BrpError {
        code: error_codes::INVALID_PARAMS,
        message,
        data: None,
    };
    let command = parse_line(&line).map_err(invalid)?;
    let reply = cell.execute(&command, Via::Remote).map_err(invalid)?;
    Ok(json!(CommandReply { reply }))
}
```

`parse_line` dispatches on the first word to the same clap structs the console uses,
and calls them as the console's parameter does:

```rust
/// Parses a console line into a command, with the console's own grammar
/// and error messages: what the remote method `cell.command` accepts.
pub fn parse_line(line: &str) -> Result<CellCommand, String> {
    type Parse = fn(&[String]) -> Result<CellCommand, String>;
    let parsers: [(&str, Parse); 5] = [
        (PauseCommand::name(), parse::<PauseCommand>),
        (ResumeCommand::name(), parse::<ResumeCommand>),
        (SpeedCommand::name(), parse::<SpeedCommand>),
        (FailCommand::name(), parse::<FailCommand>),
        (SeedCommand::name(), parse::<SeedCommand>),
    ];
    let words = shlex::split(line).ok_or("unbalanced quotes")?;
    let Some((name, args)) = words.split_first() else {
        return Err("empty command line".into());
    };
    let Some((_, parse)) = parsers.iter().find(|(known, _)| known == name) else {
        let known: Vec<&str> = parsers.iter().map(|(known, _)| *known).collect();
        return Err(format!(
            "unknown command `{name}`; known: {}",
            known.join(", ")
        ));
    };
    parse(args)
}

/// What `ConsoleCommand` does with a line, without the console.
fn parse<T: Command + Into<CellCommand>>(
    args: &[String],
) -> Result<CellCommand, String> {
    let matches = T::command()
        .no_binary_name(true)
        .try_get_matches_from(args)
        .map_err(|error| error.to_string())?;
    T::from_arg_matches(&matches)
        .map(Into::into)
        .map_err(|error| error.to_string())
}
```

A typo is the same clap message as in the console, and a command the cell refuses is a
JSON-RPC error with the reason. `cell.status` answers a query that no single component
holds: the run state, the KPIs, every station and belt, and the frame number, which the
driver uses.

### The remote driver

`ch06_remote_driver` tests the cell end to end. Started without arguments, it is a
client: it picks a free port, starts itself again with `--app` and `BRP_EXTRAS_PORT`
set (that process is the windowed cell with the developer tools), and drives it. The free port matters: BRP's HTTP server binds its port in a task, and on a
taken port the task ends with an error nobody reads while the application runs on
without a server. The client is Volume 1, Chapter 17's, with batches:

```rust
/// A JSON-RPC 2.0 client for BRP, as in Volume 1, Chapter 17, that can
/// also send a batch: several requests in one HTTP request.
pub struct Brp {
    url: String,
    agent: ureq::Agent,
}

impl Brp {
    pub fn new(port: u16) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .build();
        Self {
            url: format!("http://127.0.0.1:{port}/"),
            agent: config.into(),
        }
    }

    fn request(id: usize, method: &str, params: Value) -> Value {
        let mut request = json!({ "jsonrpc": "2.0", "id": id, "method": method });
        if !params.is_null() {
            request["params"] = params;
        }
        request
    }

    fn post(&self, body: Value) -> Result<Value, String> {
        let mut response = self.agent.post(&self.url).send_json(body);
        let response = response.as_mut().map_err(|e| e.to_string())?;
        response.body_mut().read_json().map_err(|e| e.to_string())
    }

    /// One request; its `error` becomes an `Err` with the server's message.
    pub fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        unpack(self.post(Self::request(1, method, params))?)
    }

    /// Several requests in one batch. The server still answers them one
    /// after the other, one per frame.
    pub fn batch(
        &self,
        calls: &[(&str, Value)],
    ) -> Result<Vec<Result<Value, String>>, String> {
        let body: Vec<Value> = calls
            .iter()
            .enumerate()
            .map(|(id, (method, params))| Self::request(id, method, params.clone()))
            .collect();
        let replies = self.post(Value::Array(body))?;
        let mut replies = replies.as_array().cloned().ok_or("not a batch reply")?;
        replies.sort_by_key(|reply| reply["id"].as_u64());
        Ok(replies.into_iter().map(unpack).collect())
    }
}

fn unpack(response: Value) -> Result<Value, String> {
    match response.get("error") {
        Some(error) => Err(error["message"].as_str().unwrap_or("error").to_string()),
        None => Ok(response["result"].clone()),
    }
}
```

A batch is one HTTP request, but not one frame. BRP's transport sends a batch's
requests to the application one at a time, waiting for each answer before sending the
next, and the application answers once per frame, in `RemoteLast`. So a batch of a
status, a key press and a status measures where the key lands:

```rust
// A batch: the server answers its requests one after the other, one per
// frame, so the key press lands between the two status reports.
let replies = brp.batch(&[
    ("cell.status", Value::Null),
    ("brp_extras/send_keys", json!({ "keys": ["Space"] })),
    ("cell.status", Value::Null),
])?;
let (before, after) = (replies[0].clone()?, replies[2].clone()?);
println!(
    "frame {}: paused {}; send_keys Space; frame {}: paused {}",
    before["frame"], before["paused"], after["frame"], after["paused"]
);
```

Then it sends console lines, waits three seconds, checks the result and shuts the
application down:

```rust
let diagnostics = brp.call("brp_extras/get_diagnostics", Value::Null)?;
println!(
    "diagnostics: {:.0} fps, {:.1} ms per frame (averages), frame {}",
    diagnostics["fps"]["average"].as_f64().unwrap_or(0.0),
    diagnostics["frame_time_ms"]["average"]
        .as_f64()
        .unwrap_or(0.0),
    diagnostics["frame_count"].as_f64().unwrap_or(0.0)
);
let bye = brp.call("brp_extras/shutdown", Value::Null)?;
let asked = Instant::now();
let exit = app.wait().map_err(|e| e.to_string())?;
println!("shutdown: {}", bye["message"].as_str().unwrap_or("?"));
println!(
    "the application exited ({exit}) {} ms later",
    asked.elapsed().as_millis()
);
```

```sh
cargo run -p ch06-developer-tooling --example ch06_remote_driver
```

```text
BRP is up: 46 methods, 21 from bevy_brp_extras
schedule.list: 18 schedules; running now, so not available: ["Main","RemoteLast"]
frame 13: paused false; send_keys Space; frame 15: paused true
cell.command "speed 8": "paused, speed 8x"
cell.command "resume": "running at 8x"
cell.command "fail oven --for 60": "oven down for 60 s"
cell.command "fail presss" failed: no station named `presss`
cell.status at t 24.36 s: press Blocked, oven Down, packer Starved; belts 4/4, 0/4
screenshot: completed after 67 ms, 1280 x 720 pixels
diagnostics: 60 fps, 16.7 ms per frame (averages), frame 206
shutdown: Shutdown initiated - will exit in 10 frames
the application exited (exit status: 0) 244 ms later
audit log of the application:
  shortcut: pause -> paused, speed 1x
  remote: speed 8 -> paused, speed 8x
  remote: resume -> running at 8x
  remote: fail oven --for 60 -> oven down for 60 s
  remote: fail presss --for 60 -> no station named `presss`
```

The first status was answered in frame 13, the key press in frame 14, and the status
after it, in frame 15, found the cell paused: the key became `ButtonInput` in frame
15's `PreUpdate`, and the shortcut paused the cell in that frame's `Update`, as for a
key pressed by hand. (The frame numbers vary from run to run; the two frames between
the reports do not.) The screenshot took 67 ms, four frames: the handler spawns one of Bevy's `Screenshot` entities for the
window, waits for its `ScreenshotCaptured` event, sent when the rendered image is back
from the GPU, and answers once the PNG is written.

## Agents: bevy_brp_mcp

The Model Context Protocol (MCP) is how AI assistants use tools. A *server* offers
tools, each with a name, a description and a JSON Schema of its arguments; a *client*,
the assistant, starts the server, lists its tools and calls them with JSON arguments.
Underneath it is JSON-RPC 2.0, like BRP, here over the server's standard input and
output, one message per line. A session starts with `initialize`, in which both sides
agree on a protocol version, and goes on with `tools/list` and `tools/call`. The server
answers each call with text for the model and, often, structured data.

`bevy_brp_mcp` 0.24 is such a server for Bevy applications, a program you install
rather than a library:

```sh
cargo install bevy_brp_mcp --version 0.24.1
```

0.24.1 differs from 0.24.0 only in its `serde_json`, updated for a security advisory
(RUSTSEC-2026-0649).

It offers 52 tools in ten groups (Component, Resource, Entity and Event share a row
here):

| Group | Tools |
|---|---|
| App | `brp_list_bevy`, `brp_launch`, `brp_status`, `brp_shutdown` |
| Component, Resource, Entity, Event | one per BRP method: `world_query`, `world_mutate_components`, `world_get_resources`, ... |
| Discovery | `rpc_discover`, `registry_schema`, `brp_type_guide`, `brp_all_type_guides`, `world_find_entities_by_name`, `brp_list_agent_tools` |
| Dynamic BRP | `brp_execute`: any method by name, with raw parameters |
| Extras | one per `bevy_brp_extras` method, from `brp_extras_screenshot` to `brp_extras_type_text` |
| Logging, Watch Monitoring | `brp_list_logs`, `brp_read_log`, `brp_delete_logs`; watches of components, written to log files |

Every tool carries hints for the client: `world_query` is marked read-only,
`world_mutate_components` and `brp_extras_send_keys` destructive, so an assistant can
ask before calling a tool that changes something.

The App tools are the launch model. `brp_list_bevy` finds the Bevy applications and
examples of the workspace the server runs in (or of a `path`) through `cargo
metadata`, and guesses from each one's source file whether it uses `BrpExtrasPlugin`,
`RemotePlugin` only, or neither. Here it guessed wrong twice: `ch06_console` and
`ch06_remote_driver` came back as `none`, because the crate's library adds the
plugins, and `ch06_schedule_graphs` as `brp_only`, because it names `RemotePlugin`,
without a transport. `brp_launch` builds a target and runs its binary directly, with
`args` and `env`, in the target package's directory, logging standard output and error
to a file in the system's temporary directory; with `port`, it sets `BRP_EXTRAS_PORT`.
`brp_status` checks that the process runs and answers BRP, and `brp_shutdown` calls
`brp_extras/shutdown`, or kills the process if the application has no extras.

### Tools that your application describes

`cell.command` is no MCP tool: an agent would have to guess that it exists, and what it
takes. `bevy_brp_extras` lets the application describe its own methods for agents, as
records with a name, the backing method, a description and JSON Schemas of the
parameters and the result, which the method `brp_extras/agent_tools` serves:

```rust
/// Descriptions of the cell's methods for agents, served by
/// `brp_extras/agent_tools`. They document the methods; they do not
/// register them.
fn register_agent_tools(app: &mut App) {
    app.register_agent_tool(AgentTool::new(
        "cell_status",
        "cell.status",
        "Run state, speed, seed, KPIs and the state of every station and belt \
             of the production cell. Read-only.",
    ))
    .register_agent_tool(
        AgentTool::new(
            "cell_command",
            "cell.command",
            "Run one console command in the production cell: pause, resume, \
             speed FACTOR (0.25 to 8), fail STATION [--for SECONDS], seed SEED. \
             Changes the simulation; every command is written to the audit log.",
        )
        .params_schema_for::<CommandParams>()
        .result_schema_for::<CommandReply>(),
    );
}
```

The schemas come from `schemars`, from the parameter types the handler deserializes, so
the description cannot drift from the code. An agent lists the records with
`brp_list_agent_tools` and calls one with `brp_execute`. Volume 1, Chapter 17's advice
holds twice over: type paths and method names are your API, for agents as much as for
scripts, and a description is part of it.

### A session, spoken by hand

No AI assistant took part in this chapter. To show what one would do, the driver speaks
MCP itself: with `--mcp PATH`, it starts `bevy_brp_mcp` from PATH in the workspace and
plays the client's part. The client is about seventy lines:

```rust
/// A minimal MCP client over a child process's stdin and stdout.
struct Mcp {
    server: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next_id: u64,
}

impl Mcp {
    fn start(path: &Path, workspace: &Path) -> Result<Self, String> {
        let mut server = Command::new(path)
            .current_dir(workspace)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot start {}: {e}", path.display()))?;
        let input = server.stdin.take().ok_or("no stdin")?;
        let output = BufReader::new(server.stdout.take().ok_or("no stdout")?);
        Ok(Self {
            server,
            input,
            output,
            next_id: 1,
        })
    }

    fn send(&mut self, message: &Value) -> Result<(), String> {
        writeln!(self.input, "{message}").map_err(|e| e.to_string())
    }

    /// Sends a request and reads lines until the response with its id.
    fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(
            &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
        )?;
        loop {
            let mut line = String::new();
            if self
                .output
                .read_line(&mut line)
                .map_err(|e| e.to_string())?
                == 0
            {
                return Err("the server closed its output".into());
            }
            let message: Value =
                serde_json::from_str(&line).map_err(|e| e.to_string())?;
            if message["id"] != json!(id) {
                continue; // a notification, or not ours
            }
            if let Some(error) = message.get("error") {
                return Err(format!("{method}: {error}"));
            }
            return Ok(message["result"].clone());
        }
    }

    /// `tools/call`: a tool's result is content for the model to read, and
    /// with this server also structured content.
    fn call_tool(&mut self, name: &str, arguments: Value) -> Result<Value, String> {
        let result = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )?;
        if result["isError"] == json!(true) {
            return Err(format!("{name}: {}", summary(&result)));
        }
        Ok(result)
    }
}
```

and the session drives the cell through the server, from launch to shutdown:

```rust
pub fn session(server: &Path, port: u16) -> Result<(), String> {
    // The server finds Bevy applications in the workspace it runs in.
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut mcp = Mcp::start(server, &workspace)?;

    let init = mcp.request(
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "ch06_remote_driver", "version": "0.1.0" }
        }),
    )?;
    mcp.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
    println!(
        "initialize: {} {}, protocol {}",
        init["serverInfo"]["name"].as_str().unwrap_or("?"),
        init["serverInfo"]["version"].as_str().unwrap_or("?"),
        init["protocolVersion"].as_str().unwrap_or("?")
    );

    let tools = mcp.request("tools/list", json!({}))?;
    let tools = tools["tools"].as_array().cloned().unwrap_or_default();
    let read_only = tools
        .iter()
        .filter(|t| t["annotations"]["readOnlyHint"] == json!(true))
        .count();
    println!(
        "tools/list: {} tools, {read_only} marked read-only",
        tools.len()
    );

    let app = "ch06_remote_driver";
    let start = Instant::now();
    let launch = mcp.call_tool(
        "brp_launch",
        json!({
            "target_name": app,
            "package_name": "ch06-developer-tooling",
            "args": ["--app"],
            "port": port,
        }),
    )?;
    let seconds = start.elapsed().as_secs_f32();
    println!("brp_launch ({seconds:.0} s): {}", summary(&launch));
    wait_until_running(&mut mcp, app, port)?;

    let screenshot = std::env::temp_dir().join("ch06-mcp.png");
    let steps: [(&str, Value); 5] = [
        ("brp_list_agent_tools", json!({ "port": port })),
        (
            "brp_execute",
            json!({
                "method": "cell.command",
                "params": { "line": "fail oven --for 60" },
                "port": port
            }),
        ),
        (
            "brp_extras_send_keys",
            json!({ "keys": ["Space"], "port": port }),
        ),
        (
            "brp_execute",
            json!({ "method": "cell.status", "port": port }),
        ),
        (
            "brp_extras_screenshot",
            json!({ "path": screenshot.to_string_lossy(), "port": port }),
        ),
    ];
    for (tool, arguments) in steps {
        let result = mcp.call_tool(tool, arguments)?;
        println!("{tool}: {}", summary(&result));
        // The records the application published, by name.
        for record in result["structuredContent"]["result"]["tools"]
            .as_array()
            .into_iter()
            .flatten()
        {
            println!("  {} -> {}", record["name"], record["method"]);
        }
    }
    let bye =
        mcp.call_tool("brp_shutdown", json!({ "app_name": app, "port": port }))?;
    println!("brp_shutdown: {}", summary(&bye));

    // The application's log, which the server captured, filtered for audit lines.
    std::thread::sleep(Duration::from_secs(1));
    let log = launch["structuredContent"]["result"][0]["log_file"]
        .as_str()
        .and_then(|path| Path::new(path).file_name())
        .map_or_default(|name| name.to_string_lossy().to_string());
    let audit = mcp.call_tool(
        "brp_read_log",
        json!({ "filename": log, "keyword": "audit" }),
    )?;
    let message = audit["structuredContent"]["message"].as_str().unwrap_or("");
    println!("brp_read_log: {}", cut(message));
    let lines = audit["structuredContent"]["result"].as_str().unwrap_or("");
    for line in lines.lines().map(super::strip_ansi) {
        if let Some((_, audit)) = line.split_once("audit: ") {
            println!("  {audit}");
        }
    }

    drop(mcp.input);
    let _ = mcp.server.wait();
    Ok(())
}
```

```sh
cargo run -p ch06-developer-tooling --example ch06_remote_driver -- \
    --mcp ~/.cargo/bin/bevy_brp_mcp
```

```text
initialize: rmcp 3.12.0, protocol 2025-06-18
tools/list: 52 tools, 17 marked read-only
brp_launch (7 s): Successfully launched 1 instance(s) of ch06_remote_driver on ...
brp_status (3.1 s): Process 'ch06_remote_driver' (PID: 61615) is running with BRP...
brp_list_agent_tools: Listed 2 agent tools -> {"usage":"Pass an entry's method and ...
  "cell_command" -> "cell.command"
  "cell_status" -> "cell.status"
brp_execute: Executed method cell.command -> {"reply":"oven down for 60 s"}
brp_extras_send_keys: Sent 1 keys -> {"success":true,"keys_sent":["Space"],"duratio...
brp_execute: Executed method cell.status -> {"frame":36,"time_s":0.59,"pau...
brp_extras_screenshot: Screenshot saved to $TMPDIR/ch06-mcp.png -> {"success":true,"...
brp_shutdown: Successfully initiated graceful shutdown for 'ch06_remote_dri...
brp_read_log: Read 2 lines from bevy_brp_mcp_ch06_remote_driver_port64251_1...
  remote: fail oven --for 60 -> oven down for 60 s
  shortcut: pause -> paused, speed 1x
```

Everything went through the server, down to the application's log, which the server
had captured in its log file and `brp_read_log` filtered for audit lines. Those two
lines matter beyond the session. The oven's failure is recorded as `remote`, with the
line that repeats it. The session's Space is recorded as `shortcut`, because an
injected key is indistinguishable from the user's: for anything an agent should be
accountable for, give it a method, not the keyboard.

The first launch took not seven seconds but 226. `brp_launch` builds examples with
`cargo build --workspace --example ch06_remote_driver`, from the workspace root, to
reuse what a workspace build has already compiled, says its source. This volume avoids
`--workspace` for the reason Volume 1, Chapter 28 gives: the union of the members'
features differs from the chapter crate's (Bevy gets `pan_orbit_gizmo` and `touch`,
egui `serde`), so Bevy was compiled a second time, and the example's binary replaced by
one with other features. If that matters, launch the application yourself and give the
tools only its port.

With an assistant, only who decides changes: you register the server with the
assistant by its command, `bevy_brp_mcp`, and the assistant takes the driver's place.
Asked why the press stops after a minute, it could launch the cell, call `cell_status`
until the press reports `Blocked`, see the oven `Down` and belt 1 full, and find in the
audit log the `fail oven` that started it. It chooses its calls from the tool
descriptions, which is why they are worth writing well; the calls and their answers
are the ones above.

## Where to draw the line

BRP has no authentication (Volume 1, Chapter 17): whatever can connect can read and
change every reflected component, and `bevy_brp_extras` adds the keyboard and the
mouse. An MCP server gives an agent that power, and an agent acts on its own reading of
a description. On a simulation on your own machine, that is the point; on anything
else, it needs rules.

> [!WARNING]
> Never run these tools in write mode on an application connected to real actuators.
> An agent, a script or a mistyped console command must not be one step away from a
> valve or a drive. Volume 2, Chapter 6's rules for writing to real actuators apply to
> every front end of this chapter: an explicit write mode, confirmation for operator
> commands, rate limits, a heartbeat, and a defined state on disconnect.

### Out of operator builds

The developer tools are optional dependencies of the chapter's crate, behind a feature
of its own (Volume 1, Chapter 28's advice):

```toml
[features]
default = ["dev-tools"]
# Everything this chapter adds for developers: the console, the remote
# methods and BRP extras, schedule graphs. An operator build turns it off:
#   cargo run -p ch06-developer-tooling --example ch06_console --no-default-features
dev-tools = [
    "dep:bevy_console",
    "dep:clap",
    "dep:shlex",
    "dep:bevy_brp_extras",
    "dep:schemars",
    "dep:bevy_mod_debugdump",
]
screenshots = ["bevy/bevy_ci_testing"]
```

The code that uses them exists only with the feature, in one plugin:

```rust
/// The developer tools of this chapter, in one plugin that exists only in
/// builds with the `dev-tools` feature.
#[cfg(feature = "dev-tools")]
pub struct DevToolsPlugin {
    /// Serve BRP read-only: for a twin that watches real equipment.
    pub read_only: bool,
}

#[cfg(feature = "dev-tools")]
impl Plugin for DevToolsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            console::CellConsolePlugin,
            remote::RemoteCellPlugin {
                read_only: self.read_only,
            },
        ));
    }
}
```

and the application adds it, and the console's share of the log, only when it exists:

```rust
/// The windowed cell, as the chapter's programs run it: the model, its
/// commands and keys, the 3D view and, in a build with the `dev-tools`
/// feature, the developer tools.
pub fn cell_app(read_only: bool) -> App {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(log_plugin()).set(WindowPlugin {
        primary_window: Some(Window {
            title: "Production cell".into(),
            resolution: (1280, 720).into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins((CellCorePlugin, view::CellViewPlugin));

    #[cfg(feature = "dev-tools")]
    app.add_plugins(DevToolsPlugin { read_only });
    #[cfg(not(feature = "dev-tools"))]
    if read_only {
        warn!("without the dev-tools feature there is no BRP server");
    }
    app
}

/// With the developer tools, the console gets a copy of the log.
fn log_plugin() -> LogPlugin {
    LogPlugin {
        #[cfg(feature = "dev-tools")]
        custom_layer: console::console_log_layer,
        ..default()
    }
}
```

`cargo run -p ch06-developer-tooling --example ch06_console --no-default-features` is
the operator build: the same cell, view and keys, no console, no BRP server of its own,
no extras. The two programs that are developer tools themselves declare
`required-features = ["dev-tools"]`. The feature adds 35 crates to the 460 of the build
without it (`cargo tree -e normal`, with and without `--no-default-features`), among
them clap, schemars, the three tool crates and `shlex` twice: 2.0 for `parse_line`,
and the 1.3 with which `bevy_console` splits its lines. They also change features of crates
both builds share (Bevy's `keyboard` and `mouse`, serde_json's `preserve_order`), so
the first operator build compiled Bevy again, in 2 minutes 38 seconds here. The workspace's Bevy keeps its `dev` and `bevy_remote`
features in both builds; a real operator build turns those off too.

### Read-only when a plant is attached

A twin that watches a running plant may still serve BRP to an engineer's dashboard or a
historian, but it must not accept changes. Volume 1, Chapter 17 replaced the built-in
methods that write with one that refuses. With `bevy_brp_extras` and your own methods
there are many more, so the cell's server inverts the rule and keeps only what it
knows to be safe:

```rust
/// The methods a read-only server keeps: they read the world and change
/// nothing, in the application or on the disk. Everything else, built in,
/// from `bevy_brp_extras` or our own, is refused.
const READ_ONLY_METHODS: [&str; 14] = [
    "rpc.discover",
    "registry.schema",
    "schedule.list",
    "schedule.graph",
    "world.query",
    "world.get_components",
    "world.get_components+watch",
    "world.list_components",
    "world.list_components+watch",
    "world.get_resources",
    "world.list_resources",
    "cell.status",
    "brp_extras/get_diagnostics",
    "brp_extras/agent_tools",
];

/// Replaces every method that is not on the list with one that refuses.
/// A later `insert` under the same name replaces a method (Volume 1,
/// Chapter 17); `RemoteMethods` has no way to remove one.
pub fn read_only(world: &mut World) {
    let refuse = world.register_system(refuse);
    let mut methods = world.resource_mut::<RemoteMethods>();
    for name in methods.methods() {
        if !READ_ONLY_METHODS.contains(&name.as_str()) {
            methods.insert(name, RemoteMethodSystemId::Instant(refuse));
        }
    }
}

fn refuse(In(_params): In<Option<Value>>) -> BrpResult {
    Err(BrpError {
        code: error_codes::INVALID_REQUEST,
        message: "this server is read-only".into(),
        data: None,
    })
}
```

`brp_extras/screenshot` changes nothing in the application, but it writes a PNG file
wherever the client says, with the application's permissions. `send_keys` and the
mouse methods are input, that is, operator commands. `world.observe+watch` registers an
observer. `RemotePlugin` has no way to remove a method, so refusing means replacing,
and the replacement runs in `finish`, after every plugin has registered its methods.
`ch06_console --read-only` turns it on, and a test checks it:

```rust
#[test]
fn a_read_only_server_refuses_commands_and_writes() {
    let mut app = remote_app();
    read_only(app.world_mut());
    for (method, params) in [
        ("cell.command", json!({ "line": "pause" })),
        ("world.mutate_resources", json!({})),
        ("world.write_message", json!({})),
    ] {
        let refused = call(&mut app, method, params);
        assert_eq!(
            refused,
            Err("this server is read-only".to_string()),
            "{method}"
        );
    }
    assert!(!app.world().resource::<RunControl>().paused);
    assert!(call(&mut app, "cell.status", Value::Null).is_ok());
}
```

### Record what changed

A session in which an agent changed things has to be explainable afterwards, and
repeatable. The audit log is both: every command from every front end, with its sender
and its result, as a console line that runs it again. For a twin, Volume 2,
Chapter 17's recordings are the place for it: the commands belong in the recording
next to the signals, so that a replay shows what the agent did and when.

## The twin, version 2

This chapter's tools are in `twin2-studio`, the engineering tool's binaries. Their
command lines are one grammar, parsed with `clap` as here, which the console and BRP
share: `pause`, `resume`, `speed`, `ack`, `cycle`, `save`, `load`, `restart`, `take` and
`release`, and the queries `kpi` and `still`. A line names stations; `resolve` finds their
entities, so that the command a line becomes is the one a shortcut sends.

BRP's `twin/command` takes such a line. A method runs between frames with the world to
itself, so it carries the command out at once, through the authority's `execute`, and
answers with the outcome: the same check and the same log as for a command from the
workbench or a remote operator.

```rust
/// `twin/command`: one console line, checked and carried out as the local
/// user's, with the outcome as the answer.
fn twin_command(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let CommandParams { line } = parse_some(params)?;
    let invalid = |message: String| BrpError {
        code: error_codes::INVALID_PARAMS,
        message,
        data: None,
    };
    let named = parse_line(&line).map_err(invalid)?;
    let command = resolve(named, world).map_err(invalid)?;
    let mut users = world.query_filtered::<Entity, With<LocalUser>>();
    let user = users
        .iter(world)
        .next()
        .ok_or_else(|| invalid("this process has no local user".into()))?;
    match execute(world, user, &command) {
        Outcome::Applied => Ok(json!({ "applied": command.to_string() })),
        Outcome::Rejected(reason) => Err(invalid(reason)),
    }
}
```

`twin/status` answers with the run, the KPIs, who controls the line, and every station
with its alarm; with `--read-only`, every other method is refused, with this chapter's
allow-list. The `dev-tools` feature adds the console, Chapter 1's world inspector and, in
the window, `bevy_brp_extras`, with descriptions of the twin's two methods for agents. The
extras stay out of the headless server: they inject keys, mouse and gamepad events and
take screenshots, and their systems need the input and window plugins, without which they
fail in the first frame. The schedule graphs of the physical mode are not drawn yet.

## When not to use these tools

**Operator builds.** None of them. Operators get a purpose-built interface: buttons
with confirmation, and keys from Chapter 5, not a command line that reaches
everything.

**A console as the only way to do something.** Every routine operation also needs a
button or a shortcut; a console is for developers, and for operations rare enough that
remembering their syntax is cheaper than a dialog.

**Small schedules.** For a schedule of your own with a dozen systems, ambiguity
detection and the occasional `schedule.graph` answer every question; a drawing is for
schedules too large to hold in your head.

**An agent on an application that talks to devices, or on any network you do not
control.** BRP binds to localhost for a reason. An agent on a simulation is a
colleague; on a plant, it is an unauthenticated remote control.

## Common pitfalls

- **Console commands that do not run.** Put `name` first in `#[command(...)]`: the
  derive takes the first `name = value` pair, whatever its key.
- **The second command goes to the application.** egui takes the focus from the
  console's field on Enter; give it back, as `keep_console_focus` does.
- **A console log that slows down over time.** With `make_layer` and
  `make_filtered_layer`, the first line captured after each flush starts with as many
  NUL bytes as the log has written; use a layer of your own.
- **Trusting ambiguity reports about console commands.** `ConsoleCommand<T>` declares
  no access. Order everything else that writes console lines after
  `ConsoleSet::Commands`, in `Update`.
- **A `RemotePlugin` after `BrpExtrasPlugin`.** It is a second one, and the app panics;
  add yours, with your methods, first.
- **No BRP server, and no error.** A taken port ends the server's task silently. Pick
  a free port, or check with `rpc.discover` at startup.
- **A batch as a transaction.** A batch's requests run one per frame, in turn; for
  several changes at once, write a method of your own.
- **Systems in Avian's `First` that write velocities.** They conflict with
  `assert_components_finite` in debug builds. Order them before
  `PhysicsSystems::First`.
- **`cargo install bevy_brp_mcp` fails on macOS with "Unsupported architecture".** The
  build script of its dependency `netstat2` runs bindgen on the SDK's headers, and a
  `LIBCLANG_PATH` set for Espressif's Xtensa toolchain (`espup`, Volume 2, Chapter 14)
  gives it the wrong Clang. Unset the variable for the install, or point it at Xcode's
  toolchain.

## Summary

- One command layer serves every front end: keys and console lines become messages
  carried out in `Update`, remote methods call the same function between frames, and
  every command lands in an audit log that is also a script.
- `bevy_console` commands are clap structs; `ConsoleCommand<T>` parses them and
  `add_console_command` registers them. A command typed in one frame runs in the
  next.
- In version 0.19 the console needs three fixes: the ordering of its sets in `Update`,
  a log layer without NUL bytes, and the keyboard focus after Enter. Its system
  parameter declares no access.
- `bevy_mod_debugdump` draws a schedule as a DOT graph, with settings for style,
  filters, collapsed sets and conflicts; BRP's `schedule.graph` returns it as data,
  with each system's reads and writes since Bevy 0.20.
- Avian's step is `FixedPostUpdate`'s `PhysicsSystems`, `PhysicsSchedule`'s
  `PhysicsStepSystems`, and `SubstepSchedule`, nested. Drive before the step, sense
  after `Writeback`, and keep your systems out of Avian's single-threaded schedules.
- `bevy_brp_extras` adds keys, mouse, screenshots, diagnostics and shutdown to BRP.
  Injected keys enter in `RemoteLast` and are real input in the next frame.
- MCP is JSON-RPC over stdio between an assistant and a tool server. `bevy_brp_mcp`
  offers 52 tools, launches applications of the workspace, and calls methods that the
  application describes for agents.
- Feature-gate the developer tools, serve BRP read-only with an allow-list when a
  plant is attached, and record every command.

## Exercises

1. **History as a script.** Add a console command `replay FILE` that reads console
   lines from a file and runs them, one per frame, and a `save-history FILE` that
   writes the commands of `CommandLog`.
   *Hint:* `CellCommand`'s `Display` already writes console lines, and `parse_line`
   reads them; send `CommandRequest`s with `Via::Script`.

2. **The console as a tab.** Build a console view for Chapter 2's workbench: a
   scrollback and a text field in a tab, with the crate's own window switched off.
   *Hint:* set `ConsoleConfiguration::keys` to an empty list; on Enter, write a
   `ConsoleCommandEntered` with the line split by `shlex`, and collect
   `PrintConsoleLine` messages into the tab's scrollback.

3. **No conflict in First.** Remove the conflict between `drive_pusher` and Avian's
   check, and confirm it with the program's output and the drawing.
   *Hint:* `OutfeedSystems::Drive.before(PhysicsSystems::First)`; the drive still runs
   after `FixedUpdate` and before `Prepare`.

4. **Draw from the data.** Write a converter from a `schedule.graph` response to DOT:
   sets as clusters, systems as nodes, orderings as edges, conflicts as red lines.
   *Hint:* `hierarchy` gives each set's children, `dependency` the orderings;
   `ScheduleIndex` tells systems from sets. Compare your drawing of
   `target/ch06-graphs/fixed_post_update.json` with the crate's.

5. **A test that clicks.** Extend the remote driver so that it opens the console with
   `send_keys`, types `kpi` with `type_text`, and checks the answer.
   *Hint:* the console's lines are not reflected; read them from the application's
   log file, or add a method that returns the last console lines.
