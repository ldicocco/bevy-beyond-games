# Chapter 19 · Virtual Commissioning and Hardware in the Loop

A new line's control program usually meets the machine for the first time during
commissioning: weeks in which mechanics, wiring and software come together, and in
which every logic error costs time on a line that should already be producing.
*Virtual commissioning* moves that first meeting earlier. The controller runs its real
program against a simulation of the plant, which answers through the same signals the
machine will: the light barrier reports a part when one arrives, the quill goes down
when its valve opens. An error found against the twin costs an afternoon at a desk.

The whole volume leads here. Chapter 4 separated the plant from the decisions taken
for it, Chapter 6 made sensors and actuators entities with interchangeable sources,
Chapter 9 wrote the robot cell's pick-and-place sequence as control logic over ten
signals, and Chapters 13 and 14 put protocol servers and ESP32 nodes at the twin's
edge. This chapter hands the robot cell to two controllers outside the twin: OpenPLC, a
free soft PLC that runs a program in the languages of IEC 61131-3 and reaches the twin
over Modbus, and an ESP32 that runs the cell's control firmware with its inputs taken
from the twin instead of its pins, which is hardware in the loop. Then it does what
commissioning is for: it injects the faults that nobody wants to create on a real cell,
and checks each controller's reaction.

Running real controllers against the twin found three things that the twin's own
sequence never noticed: a signal that lasts one step, a part that a sensor could not
see after the cup let go of it, and a watchdog that drops whatever the cup holds. Each
is a section of this chapter. The chapter's programs are in
`code/crates/ch19-commissioning`, with the OpenPLC project in its `openplc/` folder;
the firmware is a new pair of crates in `code/firmware/`, and the twin gains a module
in `twin2-physics`, `cell_io`, and options in `twin2-protocols` and `twin2-app`.

**In this chapter you will learn:**

- what shadow mode, virtual commissioning and hardware in the loop each test, and what
  each leaves untested
- how the twin hands a piece of equipment to a controller outside it, and what it can
  then no longer know
- how OpenPLC Runtime 4 runs an IEC 61131-3 program against the twin, compiled and
  uploaded from the command line
- how latency adds up between a polling controller and the twin, and how it meets the
  controller's time limits
- why every value a remote I/O serves should last long enough to be polled
- how an ESP32 runs its control firmware against the twin, and how a board in the loop
  is kept from driving a real cell
- how to inject faults on purpose and turn them into a commissioning test suite

## Three ways to put a twin next to a controller

| Setup | Real | Simulated | What it tests | Chapters |
|---|---|---|---|---|
| Shadow mode | the plant and its controller | the twin, alongside | the model | 14, 16, 17 |
| Virtual commissioning | the controller and its program | the plant | the control program | 19 |
| Hardware in the loop | one device and its firmware | everything around it | the device, its firmware, its link | 19 |

Each setup proves something different and leaves something unproven. Shadow mode tells
you whether the model is right, but the twin never acts. Virtual commissioning tests
the control logic against every situation the twin can produce, but not the wiring,
nor the timing of real inputs. Hardware in the loop runs the production firmware on the
production chip, but only for that one device, and only as well as the twin imitates
what the device would see.

The robot cell is a good subject for both. Its sequence is control logic that a PLC or
a small controller runs on a real cell: it waits for switches, drives two valves, and
tells a robot controller which taught position to go to. Chapter 9 wrote it in Rust,
inside the twin, where it reads every signal at every step. A controller outside the
twin sees less, later: whatever its protocol polled, as often as it polled it.

## Handing the cell over

The twin is ready for a controller outside it at the level of decisions (Chapter 4) and
of signals (Chapter 6): a station whose rules are `external` takes a part only while
its `load` actuator says so, and a client of the twin's Modbus server may write it
(Chapter 13). The robot cell is the next step down: there, the controller writes the
plant's actuators themselves. One key of the line file decides who runs it. The plant
`line1-commissioning` is the fast line of Chapter 11, whose cell decides the
throughput, with its cell handed out:

```toml
# Who runs the robot cell: `twin` (the default) or `external`.
cell_control = "external"
```

```rust
/// Who runs the robot cell's pick-and-place sequence (Volume 2, Chapters 9
/// and 19). The line file's `cell_control`.
#[derive(Reflect, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum CellControl {
    /// The twin's own sequence (Chapter 9).
    #[default]
    Twin,
    /// A controller outside the twin, through a protocol server or a node
    /// in the loop: the twin only simulates the plant, and the cell's
    /// actuators take the commands their clients write.
    External,
}
```

A new module of `twin2-physics`, `cell_io`, follows the key, also while the twin runs:

```rust
/// Follows the line file's `cell_control`, also while the twin runs. A
/// cell the twin runs has its `Sequence`; a cell under outside control has
/// none, and a reset button instead. Its actuators keep the last commands
/// they received until the new controller writes its own.
fn hand_over_cell(
    mut commands: Commands,
    config: Res<LineConfig>,
    sources: Res<TwinSources>,
    cells: Query<CellHands, With<PickPlaceCell>>,
) {
    let outside = config.cell_control == CellControl::External;
    for (cell, name, twin_runs, button) in &cells {
        match (outside, twin_runs) {
            (true, true) => {
                commands.entity(cell).remove::<Sequence>();
                if button.is_none() {
                    let reset = spawn_reset_button(
                        &mut commands,
                        name,
                        cell,
                        sources.simulation,
                        config.seed,
                    );
                    commands.entity(cell).insert(CellButton { reset });
                }
            }
            (false, false) => {
                commands.entity(cell).insert(Sequence::default());
                if let Some(button) = button {
                    commands.entity(button.reset).try_despawn();
                    commands.entity(cell).remove::<CellButton>();
                }
            }
            _ => {}
        }
    }
}
```

A cell the twin runs has its `Sequence` component, Chapter 9's state machine. A cell
under outside control has none, because the twin cannot know in which step another
controller is. That changes what the twin can say about it. It counted the parts the
cell had picked in its sequence, and the exit belt's gate (Chapter 9) uses that count
to decide whether the last station may hand off another part; under outside control,
`CupGrips` counts grips at the cup instead, which any controller produces. The twin no
longer raises an alarm when the cell stops in a fault, either: the fault is the
controller's, and so is the alarm. What the twin keeps is the plant: it still knows
where every part is, and it still measures what the switches report.

The operator's reset is the other loose end. Chapter 9's cell is reset by an event,
`ResetCell`, which its sequence handles; a PLC is reset by a button among its inputs. A
cell under outside control gets one, a sensor named `cell.reset`, and a single event
reaches whoever runs the cell:

```rust
/// An operator presses the cell's reset button, after clearing a fault's
/// cause. The twin's sequence takes it as `ResetCell` (Chapter 9); an
/// outside controller sees its button input go on for half a second.
#[derive(EntityEvent, Debug, Clone)]
pub struct PressReset {
    pub entity: Entity,
}

/// How long the button stays pressed, in simulated seconds: longer than a
/// few polls of any controller that reads it.
pub const PRESS_S: f64 = 0.5;
```

```rust
/// Routes the operator's reset to whoever runs the cell.
fn press_reset(
    press: On<PressReset>,
    cells: Query<(Has<Sequence>, Option<&CellButton>)>,
    clock: Res<SignalClock>,
    mut truths: Query<&mut TrueValue>,
    mut commands: Commands,
) {
    let Ok((twin_runs, button)) = cells.get(press.entity) else {
        return;
    };
    if twin_runs {
        commands.trigger(ResetCell {
            entity: press.entity,
        });
    } else if let Some(button) = button
        && let Ok(mut truth) = truths.get_mut(button.reset)
    {
        truth.0 = Value::Bool(true);
        let until = clock.now_s + PRESS_S;
        commands.entity(button.reset).insert(PressedUntil(until));
    }
}
```

Half a second is longer than a few polls of any controller in this chapter; a button
that a PLC never sees pressed is a button that does nothing.

### Who may write

Chapter 13's rule stands: the servers let clients write exactly the actuators that the
line file hands to a controller outside the twin. The cell's three join the stations':

```rust
/// The actuators a client may write: those the line file hands to a
/// controller outside the twin, and none of the stations' while the twin
/// runs its own program over the signals.
pub fn twin_writes(config: &LineConfig) -> Writes {
    let mut tags = HashSet::new();
    let stations = match config.signal_program {
        SignalProgram::None => config.stations.as_slice(),
        SignalProgram::Builtin => &[],
    };
    for station in stations {
        let prefix = station_prefix(&station.name);
        if station.rules.dispatch.trim() == "external" {
            tags.insert(format!("{prefix}.load"));
        }
        if station.rules.service.trim() == "external" {
            tags.insert(format!("{prefix}.service"));
        }
    }
    // The robot cell of the physical mode, under outside control (Chapter 19).
    if config.cell_control == CellControl::External {
        tags.extend(["cell.arm", "cell.quill", "cell.vacuum_valve"].map(String::from));
    }
    if tags.is_empty() {
        Writes::None
    } else {
        Writes::Tags(tags)
    }
}
```

### Addresses for the cell

Chapter 9 left the cell's signals without protocol addresses. They get a Modbus block
of their own, after the standard signals of up to eight stations:

```rust
/// The cell's points on Modbus: a block of their own after the standard
/// signals of up to eight stations (`di:0` to `di:63`). The encoders travel
/// as tenths of a degree, the arm's position as a signed number, -1 while
/// it moves. Reading an actuator's register gives its feedback and writing
/// it gives a command, as for the stations' coils (Chapter 13).
pub const CELL_ADDRESSES: [(&str, &str, f64); 11] = [
    ("part_at_pick", "di:64", 1.0),
    ("place_occupied", "di:65", 1.0),
    ("quill_up", "di:66", 1.0),
    ("quill_down", "di:67", 1.0),
    ("vacuum", "di:68", 1.0),
    // The operator's reset button, under outside control only.
    ("reset", "di:69", 1.0),
    ("shoulder", "ir:64:i16", 0.1),
    ("elbow", "ir:65:i16", 0.1),
    ("quill", "coil:64", 1.0),
    ("vacuum_valve", "coil:65", 1.0),
    ("arm", "hr:64:i16", 1.0),
];

/// The address and scale of the cell's signal `name` (without its prefix).
pub fn cell_address(name: &str) -> Option<(&'static str, f64)> {
    let (_, address, scale) = CELL_ADDRESSES.iter().find(|(n, ..)| *n == name)?;
    Some((address, *scale))
}
```

The encoders travel as tenths of a degree in signed registers, and the arm's position
as a signed number, because its feedback is -1 while the arm moves. Reading an
actuator's register gives its feedback, writing it gives a command, as for the
stations' coils in Chapter 13: the PLC writes holding register 64 to send the arm to a
position, and reads the same register to learn where the arm stands. The register map
is the contract between the twin and whoever programs the controller, so
`ch19_serve_cell`, the chapter's program that serves the twin to a PLC, prints the
cell's block as the twin serves it, built from the latest snapshot, since the physical
mode's signals are not in the plant's tag map:

```rust
/// The cell's block of the register map, as the twin serves it: built from
/// the latest snapshot's layout, since the cell's signals are the physical
/// mode's and not in the plant's tag map. `None` before the first snapshot.
pub fn cell_register_map(world: &World) -> Option<String> {
    let snapshot = world.get_resource::<ProcessImage>()?.latest();
    if snapshot.step == 0 {
        return None;
    }
    let writes = twin_writes(world.resource::<LineConfig>());
    let map = RegisterMap::new(&snapshot.layout, &writes).ok()?;
    let table = map.describe();
    let mut lines = table.lines();
    let header = lines.next()?;
    let cell = lines.filter(|line| line.contains(" cell."));
    Some(
        std::iter::once(header)
            .chain(cell)
            .collect::<Vec<_>>()
            .join("\n"),
    )
}
```

```text
table address  type     access     tag                    unit   scale
coil  64       bit      read/write cell.quill             bool
coil  65       bit      read/write cell.vacuum_valve      bool
di    64       bit      read       cell.part_at_pick      bool
di    65       bit      read       cell.place_occupied    bool
di    66       bit      read       cell.quill_up          bool
di    67       bit      read       cell.quill_down        bool
di    68       bit      read       cell.vacuum            bool
di    69       bit      read       cell.reset             bool
ir    64       i16      read       cell.shoulder          deg    x 0.1
ir    65       i16      read       cell.elbow             deg    x 0.1
hr    64       i16      read/write cell.arm               position
```

## OpenPLC drives the cell

OpenPLC is an open-source PLC: an editor for programs in the IEC 61131-3 languages
(ladder diagram, function block diagram, structured text and others) and a runtime
that executes them on Linux, Windows, a Raspberry Pi or a microcontroller. Its third
runtime, the one most tutorials describe, has a web page for uploading programs and a
table of "slave devices" to poll; its repository was archived in April 2026. This
chapter uses the current one, OpenPLC Runtime 4 (4.3.1), with OpenPLC Editor 4
(4.3.2). Runtime 4 is headless: a REST API on port 8443, with logins and TLS, through
which the editor uploads a compiled program and starts and stops it. There is no web
page any more.

The twin plays the cell's remote I/O. In the editor, it is a *remote device* of the
project, Modbus TCP, with I/O groups: each group is one Modbus request, a function
code, a first address, a length and a polling period, whose values land at IEC
addresses that the program declares as located variables. The editor turns the
project's remote devices into the configuration of the runtime's Modbus master, a
plugin that polls each device on a thread of its own. Every cycle it reads the groups
that are due, then writes the groups that are due, whether or not their values
changed: a PLC writes its outputs on every cycle, which is also what keeps a watchdog
at the other end quiet.

### The program

The program is Chapter 9's sequence in structured text, one of the IEC 61131-3
languages: a `CASE` over the step, a timer for the step's time limit, and the reset
button behind a rising-edge detector. It is in
`code/crates/ch19-commissioning/openplc/cell-sequence/pous/programs/main.st`. The
declarations bind each variable to an IEC address, which the remote device fills or
empties:

```text
VAR
  (* Inputs, from the twin's Modbus server: discrete inputs 64 to 69
     and holding register 64, the arm's feedback. *)
  part_at_pick AT %IX100.0 : BOOL;
  place_occupied AT %IX100.1 : BOOL;
  quill_up AT %IX100.2 : BOOL;
  quill_down AT %IX100.3 : BOOL;
  vacuum AT %IX100.4 : BOOL;
  reset_button AT %IX100.5 : BOOL;
  arm_at AT %IW100 : INT;
  (* Outputs, to the twin: coils 64 and 65, holding register 64. *)
  quill AT %QX100.0 : BOOL;
  vacuum_valve AT %QX100.1 : BOOL;
  arm AT %QW100 : INT;
  (* The sequence: its step, the step that timed out, the time limit
     of the current step, and what it counted. *)
  step : CellStep := WaitPart;
  next : CellStep := WaitPart;
  fault_step : CellStep := WaitPart;
  limit : TIME := T#0s;
  step_timer : TON;
  reset_pressed : R_TRIG;
  picked : DINT := 0;
  placed : DINT := 0;
END_VAR
VAR CONSTANT
  (* The arm's taught positions, and its feedback while it moves. *)
  HOME : INT := 0;
  PICK : INT := 1;
  PLACE : INT := 2;
END_VAR
```

`%IX100.0` is bit 0 of input byte 100, `%IW100` input word 100, `%QX` and `%QW` the same
for outputs. The steps are an enumerated data type of the project, `CellStep`. Every
step that the cell carries out itself has a time limit, counted from the step's start:

```text
(* Waiting for material has no time limit; everything the cell does
   itself has one, counted from the start of the step. *)
CASE step OF
  Grip, Release:
    limit := T#500ms;
  Down, Up, PlaceDown, Leave:
    limit := T#1500ms;
  ToPlace:
    limit := T#3s;
ELSE
  limit := T#0s;
END_CASE;
step_timer(IN := limit > T#0s, PT := limit);
reset_pressed(CLK := reset_button);

(* Each step waits for the sensor that confirms the last command,
   then gives the next one. *)
next := step;
CASE step OF
  WaitPart:
    arm := PICK;
    IF arm_at = PICK AND part_at_pick AND quill_up THEN
      quill := TRUE;
      next := Down;
    END_IF;
  Down:
    IF quill_down THEN
      vacuum_valve := TRUE;
      next := Grip;
    END_IF;
  Grip:
    IF vacuum THEN
      quill := FALSE;
      picked := picked + 1;
      next := Up;
    END_IF;
  Up:
    IF quill_up THEN
      next := WaitPlace;
    END_IF;
  WaitPlace:
    IF NOT place_occupied THEN
      arm := PLACE;
      next := ToPlace;
    END_IF;
  ToPlace:
    IF arm_at = PLACE THEN
      quill := TRUE;
      next := PlaceDown;
    END_IF;
  PlaceDown:
    IF quill_down THEN
      vacuum_valve := FALSE;
      next := Release;
    END_IF;
  Release:
    IF NOT vacuum THEN
      quill := FALSE;
      placed := placed + 1;
      next := Leave;
    END_IF;
  Leave:
    IF quill_up THEN
      next := WaitPart;
    END_IF;
  Fault:
    (* The operator cleared the cause and pressed reset: the quill
       comes up with whatever the cup holds. *)
    IF reset_pressed.Q THEN
      quill := FALSE;
      IF fault_step = Up OR fault_step = WaitPlace
          OR fault_step = ToPlace OR fault_step = PlaceDown THEN
        next := Up;
      ELSE
        vacuum_valve := FALSE;
        next := Leave;
      END_IF;
    END_IF;
END_CASE;

IF next <> step THEN
  step := next;
  step_timer(IN := FALSE);
ELSIF step_timer.Q THEN
  fault_step := step;
  step := Fault;
  step_timer(IN := FALSE);
END_IF;
```

> [!NOTE]
> **STruC++ and `CASE` labels.** Editor 4.3 translates structured text into C++ with
> STruC++ (0.7.0 here) instead of the C of the older `matiec`, and the runtime compiles
> the result with `g++`. The program's first version named its steps with `VAR
> CONSTANT` integers and used them as `CASE` labels. The editor compiled it without a
> complaint, and the runtime's compiler refused it: the constants became members of the
> program's class, which C++ does not accept as `case` labels. An enumerated type
> becomes a C++ enumeration and compiles. Compile for the runtime before you trust a
> program the editor accepted.

The remote device is in the project's `project.json`. Its first two groups read the
six switches and the arm's register every 50 ms:

```json
{
  "id": "switches",
  "name": "switches",
  "functionCode": "2",
  "cycleTime": 50,
  "offset": "64",
  "length": 6,
  "errorHandling": "set-to-zero",
  "ioPoints": [
    { "id": "1", "name": "part_at_pick", "type": "BOOL", "iecLocation": "%IX100.0" },
    { "id": "2", "name": "place_occupied", "type": "BOOL", "iecLocation": "%IX100.1" },
    { "id": "3", "name": "quill_up", "type": "BOOL", "iecLocation": "%IX100.2" },
    { "id": "4", "name": "quill_down", "type": "BOOL", "iecLocation": "%IX100.3" },
    { "id": "5", "name": "vacuum", "type": "BOOL", "iecLocation": "%IX100.4" },
    { "id": "6", "name": "reset_button", "type": "BOOL", "iecLocation": "%IX100.5" }
  ]
},
{
  "id": "arm_feedback",
  "name": "arm feedback",
  "functionCode": "3",
  "cycleTime": 50,
  "offset": "64",
  "length": 1,
  "errorHandling": "set-to-zero",
  "ioPoints": [
    { "id": "7", "name": "arm_at", "type": "INT", "iecLocation": "%IW100" }
  ]
},
```

Two more write the valves (function code 15, coils 64 and 65, from `%QX100.0`) and the
arm's register (function code 6, from `%QW100`), at the same period.

The group's `errorHandling` decides what the program sees while the twin does not
answer: `set-to-zero` for the inputs, so that a lost connection reads as every switch
open and the arm moving, never as the last good picture; `keep-last-value` for the
outputs, which are the program's own.

### Building and running it

The editor is a desktop application, and since version 4 it has a command line,
`openplc-cli`, that runs the same code as its buttons: `create`, `compile`, `upload`,
`debug`. It runs without a display. The chapter's script, `openplc/openplc.sh`, puts the
editor's Linux build into a container image, starts the runtime's official image, and
compiles and uploads the project; on macOS with Docker Desktop, the runtime reaches the
twin at `host.docker.internal`:

```sh
cd code/crates/ch19-commissioning/openplc
./openplc.sh image       # once: the editor's command line, in an image
./openplc.sh runtime     # the runtime, on port 8443
./openplc.sh upload      # compile cell-sequence, upload it, start it
```

```text
Authenticating with openplc-runtime…
--yes given: stopping the PLC before the build…
Building and uploading "cell-sequence" for OpenPLC Runtime v4…
...
STruC++ available at version 0.7.0
Generating Structured Text...
Compiling Structured Text to C++ with STruC++...
Generating Runtime v4 conf files...
Composing Runtime v4 upload bundle...
Runtime v4 bundle composed: 35 files
...
Uploading Runtime v4 bundle...
Runtime compilation started: COMPILING
...
Compiling core/generated/pou_MAIN.cpp...
...
Build complete: build/new_libplc.so
...
Compilation completed successfully (exit code: 0).
PLC started.
Upload complete.
```

The upload is in two halves. The editor compiles locally, from the project to
structured text to C++, and writes the Modbus master's configuration; the runtime
receives the bundle, compiles it with `g++` into a shared library, loads it and starts
the program's task every 10 ms. Then the twin goes on, served at real time, in the
physical mode, with a watchdog of one second:

```sh
cargo run -p ch19-commissioning --example ch19_serve_cell
```

```text
line1-commissioning, physical mode, real time; Modbus TCP at 0.0.0.0:5020, watchdog 1 s
...
  30.0 s:   4 grips,   3 packed, cycle 5.85 s (4.66 to 7.55)
  60.0 s:   6 grips,   8 packed, cycle 5.36 s (4.98 to 6.11)
  90.0 s:   6 grips,  14 packed, cycle 5.07 s (4.83 to 5.31)
 120.0 s:   5 grips,  20 packed, cycle 5.27 s (4.77 to 5.80)
 150.0 s:   6 grips,  26 packed, cycle 5.26 s (5.16 to 5.45)
 180.0 s:   6 grips,  31 packed, cycle 5.36 s (4.81 to 6.27)
whole run:
 180.0 s:  33 grips,  31 packed, cycle 5.36 s (4.66 to 7.55)
Client writes: cell.arm 3470, cell.quill 3470, cell.vacuum_valve 3470
```

The cell runs. It picks a part every 5.36 s, where the twin's own sequence picks
one every 4.3 s on the same line. The 3,470 writes per actuator are the Modbus
master's cycle, 20 a second whether anything changed or not. An earlier run of this
program picked nothing at all: the PLC had kept running while the twin stopped and
restarted, its inputs had read zero, its step had timed out, and it waited in its
fault for a reset nobody pressed. A controller's state outlives the twin's; restart
both, or reset the cell, before a run you want to compare.

## Real time, and the latency budget

A PLC cannot run faster than real time. Its scan, its timers and its I/O cycle follow
the wall clock, so the twin must as well: virtual commissioning runs at a simulation
speed of one, the opposite of Volume 1's batch runs, and in the physical mode, whose
1/64 s step is short against a light barrier interrupted for a fraction of a second.

Where did the extra second of each cycle go? Every step of the sequence is a round trip
between the program and the plant: the program sets an output, the output reaches the
twin, the twin's plant reacts, a switch changes, the switch reaches the program. The
cell's cycle has nine such hand-offs, and each pays the same delays:

![The latency budget of one hand-off between a PLC and the twin. The program's output waits for the Modbus master's next write, the twin applies it at its next step, the plant takes its own time, and the switch that confirms it waits for the master's next read and the program's next scan. Polling twice per hand-off, once each way, dominates.](../images/ch19-latency.svg)

| Delay | Bound | On average |
|---|---|---|
| Output written by the Modbus master | one polling period (50 ms) | 25 ms |
| Write applied at the twin's next step | one step (15.6 ms) | 8 ms |
| The plant: a stroke, a swing, the vacuum | Chapter 9's figures | as in the twin |
| Switch read by the Modbus master | one polling period | 25 ms |
| Program's next scan | one task period (10 ms) | 5 ms |

About 60 ms per hand-off, nine hand-offs: the budget predicts about half a second more
per cycle; OpenPLC took a second more. The table misses the master's own time, four
requests one after the other in each cycle, and one more delay that no table of
latencies shows, which the next section finds.

To measure without OpenPLC at hand, the chapter's crate has a soft PLC in a few dozen
lines: the cell's sequence as the ESP32 runs it (later in this chapter), driven over
Modbus the way the runtime's master drives a program, reading the inputs and writing
the outputs every polling period while the program scans every 10 ms:

```rust
/// The program and the I/O cycle, interleaved on one clock: the program
/// scans every `scan`, and every `poll` the inputs it scans on are read
/// anew and its outputs written.
async fn run(twin: SocketAddr, timing: PlcTiming, shared: &Shared) {
    let started = Instant::now();
    let mut sequence = Sequence::default();
    let (mut inputs, mut arm_at) = (Inputs::default(), -1);
    let mut modbus: Option<Context> = None;
    let wall = |period: Duration| period.div_f64(timing.speed);
    let mut next_io = Instant::now();
    let mut scan = tokio::time::interval(wall(timing.scan));
    while !shared.stop.load(Ordering::Relaxed) {
        scan.tick().await;
        let now_us = (started.elapsed().as_secs_f64() * timing.speed * 1e6) as u64;
        let outputs = sequence.scan(now_us, inputs, arm_at);
        if Instant::now() >= next_io {
            next_io += wall(timing.poll);
            if shared.silent.load(Ordering::Relaxed) {
                continue;
            }
            let result = io_cycle(&mut modbus, twin, outputs).await;
            let mut state = lock(&shared.state);
            state.io_cycles += 1;
            match result {
                Ok((read, at)) => (inputs, arm_at) = (read, at),
                Err(error) => {
                    modbus = None;
                    state.errors += 1;
                    state.last_error = Some(error.to_string());
                }
            }
        }
        let mut state = lock(&shared.state);
        state.step = Some(sequence.step);
        state.cause = sequence.cause;
        state.picked = sequence.picked;
        state.placed = sequence.placed;
    }
}

/// One I/O cycle: read the switches and the arm's feedback, write the
/// valves and the arm's command.
async fn io_cycle(
    modbus: &mut Option<Context>,
    twin: SocketAddr,
    outputs: Outputs,
) -> Result<(Inputs, i32), Box<dyn std::error::Error>> {
    if modbus.is_none() {
        *modbus = Some(tcp::connect_slave(twin, Slave(1)).await?);
    }
    let modbus = modbus.as_mut().expect("connected");
    let switches = modbus.read_discrete_inputs(SWITCHES, 6).await??;
    let arm_at = modbus.read_holding_registers(ARM, 1).await??[0] as i16;
    modbus
        .write_multiple_coils(VALVES, &[outputs.quill, outputs.vacuum])
        .await??;
    modbus
        .write_single_register(ARM, outputs.arm as u16)
        .await??;
    let bits = (0..)
        .zip(switches)
        .filter(|(_, on)| *on)
        .map(|(i, _)| 1 << i);
    Ok((Inputs(bits.sum()), i32::from(arm_at)))
}
```

`ch19_soft_plc` runs it at polling periods from 20 to 250 ms, each for 90 simulated
seconds. Twin and PLC run four times faster than real time, on scaled clocks, so the
whole table takes three minutes:

```sh
cargo run -p ch19-commissioning --example ch19_soft_plc
```

```text
poll    hold     grips  cycle [s]              the cell
 20 ms  -           14  4.79 (4.34 to 6.88)    ran
 20 ms  0.04 s      14  4.84 (4.16 to 7.33)    ran
 50 ms  -           13  5.27 (4.94 to 6.20)    ran
 50 ms  0.10 s      13  5.08 (4.48 to 6.16)    ran
100 ms  -            6  6.64 (5.39 to 8.39)    stopped at 54.2 s: ToPlace timed out
100 ms  0.20 s      12  5.71 (5.11 to 6.11)    ran
250 ms  -            1  -                      stopped at 25.0 s: ToPlace timed out
250 ms  0.50 s       0  -                      stopped at 8.5 s: Release timed out
```

Read the rows with a hold for the cost of polling; the next section explains the
hold. From 20 to 100 ms the cycle grows from 4.84 to 5.71 s, 0.87 s for 80 ms more of
polling: about one polling period for each of the nine hand-offs, as the budget says.
At 250 ms the cell stops: the grip and the release have time limits of half a second,
and a write followed by a read can take two polling periods. The limits were set for a
controller next to the cell, and a controller behind remote I/O polled every 250 ms
cannot meet them. That is a finding, not a bug of either side: the time limits belong
to the program, and they must include the I/O's latency.

The rows without a hold are worse, and at 100 ms the cell stops in some runs and not in
others: in this one after 54 s, with the arm at the place spot and the program timed
out waiting for it to get there. OpenPLC, polling every 100 ms, stopped the same way
after 16 s.

## Edges shorter than a poll

The arm stood at the place spot, within a fifth of a degree of its taught position,
and its feedback still said `moving`. Chapter 9's robot controller reports a
position when the arm is within half a degree of it *and* moving slower than a limit,
and the arm, holding a part, shakes by a few tenths of a degree, its sign changing at
every step: a 32 Hz oscillation of the simulated motors, too small to see. While it
lasts, the feedback reads `place` only at the turning points. Measured over five
minutes of the twin's own sequence on this line (`ch19_in_position`):

```text
300 s: 65 moves to the place spot, 117 runs of `place`
  108 runs of 1 step(s), 15.6 ms
    7 runs of 2 step(s), 31.2 ms
    2 runs of 3 step(s), 46.9 ms
```

The twin's own sequence reads every step, takes the first `place`, and goes on; it
never noticed. Chapter 11's calibration met the same glimpses at the pick spot, where
they cost it a measurement, and worked around them there. A program that polls every
100 ms samples the feedback at a random moment of each period, and catches a glimpse
of one step about one time in six. Whether it catches one before the step's three
seconds run out depends on how many come while the arm waits; in the runs above, it
sometimes did not, and the cell stopped. At 50 ms it caught one in every run, but
often a poll or two late, at every move to the place spot.

The same problem exists on real lines, with real remote I/O: a part that passes a
light barrier between two polls is invisible to the controller, and a short pulse from
a machine is lost. Chapter 13's pitfalls named two remedies. One is a counter: the
twin's stations already serve `good_count` and `infeed_count`, which a controller can
difference between polls without losing a part. The other is a hold, which remote I/O
modules call an input hold or a pulse stretch: every value is served for at least a
minimum time once it appears. The twin's process image, which every server answers
from, gets one:

```rust
impl ProcessImage {
    /// Serves every value for at least `seconds`, as the input hold (or
    /// pulse stretch) of a remote I/O module does: a value that lasts one
    /// step still reaches a client that polls twice in `seconds` (Chapter
    /// 19). A new value is served at once, unless the one before is still
    /// in its hold: then it waits for the hold's end, and a value that is
    /// over by then is not served at all. The hold promises that every
    /// value served lasts, not that every value is served.
    pub fn hold(&mut self, seconds: f64) {
        self.hold_s = seconds.max(0.0);
    }

    /// Replaces the points whose value changed too recently with the value
    /// served before, until it has been served for the hold time.
    fn hold_points(&mut self, points: &mut [Point], now_s: f64, new_layout: bool) {
        if self.hold_s == 0.0 {
            return;
        }
        if new_layout || self.served.len() != points.len() {
            self.served = points.iter().map(|point| (*point, now_s)).collect();
            return;
        }
        for (point, (served, since_s)) in points.iter_mut().zip(&mut self.served) {
            if point.value == served.value {
                *served = *point;
            } else if now_s - *since_s < self.hold_s {
                *point = *served;
            } else {
                (*served, *since_s) = (*point, now_s);
            }
        }
    }
}
```

`publish_image` calls `hold_points` on the points of each new snapshot, and `--hold S`
sets the hold of every server of a twin. A hold of two polling periods makes a value
of one step visible to at least one poll, and the rows with a hold show it: at 100 ms
the cell runs, and at 50 ms its cycle is two tenths of a second shorter; at 20 ms the
difference is within the spread between runs, and at 250 ms no hold makes the round
trip shorter than the program's limits. The hold is not free. Each value now lasts at
least the hold, so the controller sees changes late when two come close together; and
a value that comes and goes within the hold of the one before it is not served at all,
which the hold's tests show. A hold suits a signal that lingers in one value and visits
another; for counting events, serve a counter.

OpenPLC, three minutes each with `ch19_serve_cell`, the polling period set in the
project's I/O groups and the hold with `--hold`:

| Polling | Hold | Cycle | The cell |
|---|---|---|---|
| 50 ms | none | 5.36 s (4.66 to 7.55), 33 grips | ran |
| 50 ms | 0.1 s | 5.14 s (4.39 to 7.27), 34 grips | ran |
| 100 ms | none | (2 grips) | stopped after 16 s |
| 100 ms | 0.2 s | 5.68 s (5.16 to 7.41), 31 grips | ran |

> [!NOTE]
> **A flaw of the model, found by a controller.** The jitter of Chapter 9's arm is the
> model's, not the plant's, and a real robot controller would report its position
> with a settling time instead of glimpses. A hold on the I/O fixes what the controller
> sees without changing the twin's own runs, whose figures earlier chapters quote; the
> proper fix belongs in the model of the robot controller, and is an exercise. Either
> way, the twin's own sequence was the worst possible test of its signals: it reads
> every step, sees everything, and forgives everything. A controller outside the twin
> is a much better one.

## An ESP32 in the loop

The second controller is an ESP32 that runs the cell's sequence on its own. Its
firmware is two crates in `code/firmware/`: `twin2-cell-logic`, which knows no
hardware, and `twin2-cell`, which gives it pins and a link. The logic sees the cell
through one trait, as Chapter 14's node sees its bench:

```rust
/// Everything the controller needs from the hardware. The firmware reads
/// its pins or takes the inputs from the application; the simulated node
/// and the tests use [`LoopIo`].
pub trait CellIo {
    /// The node's clock: microseconds since boot.
    fn now_us(&self) -> u64;
    /// The switches and buttons, now.
    fn inputs(&mut self) -> Inputs;
    /// The robot controller's feedback: a position, or `MOVING`.
    fn arm_at(&mut self) -> i32;
    /// Drives the valves, and sends the arm to a position.
    fn drive(&mut self, outputs: Outputs);
    /// In the loop, the inputs the application writes; `None` when they
    /// come from pins.
    fn host_inputs(&mut self) -> Option<&mut HostInputs> {
        None
    }
}

/// The inputs as the application last wrote them, and when.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostInputs {
    pub inputs: Inputs,
    pub arm_at: i32,
    /// When the application last wrote anything, on the node's clock.
    pub written_us: Option<u64>,
}
```

The switches are one word, a bit each, as a digital input module reports them, and the
node has six points: the word and the arm's feedback, the three outputs, and the step,
for whoever watches. The sequence is Chapter 9's, step for step, on the node's clock in
microseconds:

```rust
/// One scan: from the inputs and the arm's feedback to the outputs. Each
/// step gives its command once and waits for the switch that confirms
/// it; a confirmation that does not come in time stops the cell.
pub fn scan(&mut self, now_us: u64, inputs: Inputs, arm_at: i32) -> Outputs {
    let on = |bit| inputs.has(bit);
    let reset = on(Inputs::RESET) && !self.reset_was;
    self.reset_was = on(Inputs::RESET);
    let out = &mut self.outputs;
    let next = match self.step {
        Step::WaitPart => {
            out.arm = position::PICK;
            (arm_at == position::PICK
                && on(Inputs::PART_AT_PICK)
                && on(Inputs::QUILL_UP))
            .then(|| {
                out.quill = true;
                Step::Down
            })
        }
        Step::Down => on(Inputs::QUILL_DOWN).then(|| {
            out.vacuum = true;
            Step::Grip
        }),
        Step::Grip => on(Inputs::VACUUM).then(|| {
            out.quill = false;
            self.picked += 1;
            Step::Up
        }),
        Step::Up => on(Inputs::QUILL_UP).then_some(Step::WaitPlace),
        Step::WaitPlace => (!on(Inputs::PLACE_OCCUPIED)).then(|| {
            out.arm = position::PLACE;
            Step::ToPlace
        }),
        Step::ToPlace => (arm_at == position::PLACE).then(|| {
            out.quill = true;
            Step::PlaceDown
        }),
        Step::PlaceDown => on(Inputs::QUILL_DOWN).then(|| {
            out.vacuum = false;
            Step::Release
        }),
        Step::Release => (!on(Inputs::VACUUM)).then(|| {
            out.quill = false;
            self.placed += 1;
            Step::Leave
        }),
        Step::Leave => on(Inputs::QUILL_UP).then_some(Step::WaitPart),
        // The operator cleared the cause: the quill comes up with
        // whatever the cup holds.
        Step::Fault => reset.then(|| {
            out.quill = false;
            let holding = matches!(
                self.cause,
                Some(Cause::TimedOut(
                    Step::Up | Step::WaitPlace | Step::ToPlace | Step::PlaceDown
                ))
            );
            if !holding {
                out.vacuum = false;
            }
            self.cause = None;
            if holding { Step::Up } else { Step::Leave }
        }),
    };
    match next {
        Some(step) => self.enter(step, now_us),
        None => {
            let waited = now_us.saturating_sub(self.since_us);
            if self.step.timeout_us().is_some_and(|limit| waited > limit) {
                self.stop(Cause::TimedOut(self.step), now_us);
            }
        }
    }
    self.outputs
}
```

### Pins or the loop, never both

On the cell, the inputs are pins. Six switches switch to ground with the board's
pull-ups, the robot controller says on three more inputs whether its arm is in position
and at which, and four outputs drive the two valves and select the arm's next
position:

```rust
/// The cell, wired to an ESP32-S3. Six switches and buttons switch to
/// ground, with the internal pull-ups; the robot controller says when its
/// arm stands at a taught position, and which, on three more inputs. Four
/// outputs, through valve drivers and the robot controller's inputs: the two
/// valves, and the two bits that select the arm's next position.
#[cfg(feature = "pins")]
pub struct PinIo {
    /// In the order of `Inputs`' bits: part at pick, place occupied, quill
    /// up, quill down, vacuum, reset button.
    pub switches: [Input<'static>; 6],
    pub in_position: Input<'static>,
    pub position_bits: [Input<'static>; 2],
    pub quill: Output<'static>,
    pub vacuum: Output<'static>,
    pub select_bits: [Output<'static>; 2],
}

#[cfg(feature = "pins")]
impl CellIo for PinIo {
    fn now_us(&self) -> u64 {
        Instant::now().as_micros()
    }

    fn inputs(&mut self) -> Inputs {
        let bits = (0..).zip(&self.switches);
        Inputs(
            bits.filter(|(_, pin)| pin.is_low())
                .map(|(i, _)| 1 << i)
                .sum(),
        )
    }

    fn arm_at(&mut self) -> i32 {
        if self.in_position.is_high() {
            return position::MOVING;
        }
        let [low, high] = &self.position_bits;
        i32::from(low.is_low()) | i32::from(high.is_low()) << 1
    }

    fn drive(&mut self, outputs: Outputs) {
        let level = |on: bool| if on { Level::High } else { Level::Low };
        self.quill.set_level(level(outputs.quill));
        self.vacuum.set_level(level(outputs.vacuum));
        let [low, high] = &mut self.select_bits;
        low.set_level(level(outputs.arm & 1 != 0));
        high.set_level(level(outputs.arm & 2 != 0));
    }
}
```

In the loop, the inputs are whatever the twin last wrote, and the outputs go nowhere
but into the node's reports:

```rust
/// In the loop: the inputs are what the twin last wrote, and the outputs go
/// nowhere but into the node's reports. No pin is touched, so a board in
/// the loop cannot move a real cell, whatever is wired to it.
#[cfg(feature = "loop")]
#[derive(Default)]
pub struct TwinIo {
    host: HostInputs,
}

#[cfg(feature = "loop")]
impl CellIo for TwinIo {
    fn now_us(&self) -> u64 {
        Instant::now().as_micros()
    }

    fn inputs(&mut self) -> Inputs {
        self.host.inputs
    }

    fn arm_at(&mut self) -> i32 {
        self.host.arm_at
    }

    fn drive(&mut self, _outputs: Outputs) {}

    fn host_inputs(&mut self) -> Option<&mut HostInputs> {
        Some(&mut self.host)
    }
}
```

Which of the two a firmware has is decided when it is built, by a Cargo feature, and
asking for both stops the build:

```rust
#[cfg(not(any(feature = "pins", feature = "loop")))]
compile_error!("choose where the inputs come from: the feature `pins` or `loop`");
#[cfg(all(feature = "pins", feature = "loop"))]
compile_error!(
    "`pins` and `loop` exclude each other: firmware in the loop drives no pin"
);
```

That is a safety measure, not a convenience. A board in the loop drives no pin at all,
so it cannot move a real cell, whatever is wired to it; and the twin can tell the two
apart before it trusts a board, because the node says where its inputs come from in
its `Hello`:

```rust
/// The node's introduction. Its inputs are writable exactly when they
/// come from the application: that is how the application tells a node
/// in the loop from one wired to a real cell.
pub fn hello(&self, io: &mut impl CellIo) -> NodeMessage {
    let in_loop = io.host_inputs().is_some();
    let mut points = heapless::Vec::new();
    for (index, name) in POINTS.iter().enumerate() {
        let name = PointName::try_from(*name).expect("point names are short");
        let input =
            index == usize::from(INPUTS.0) || index == usize::from(ARM_AT.0);
        let writable = input && in_loop;
        let _ = points.push(PointInfo { name, writable });
    }
    NodeMessage::Hello(Hello {
        protocol: PROTOCOL,
        node: self.name.clone(),
        uptime_us: io.now_us(),
        points,
    })
}
```

```rust
/// A message from the application. In the loop, a write to an input is
/// the plant's new state; with pins, the inputs are the pins', and a
/// write is refused. The outputs are the controller's alone.
pub fn receive(
    &mut self,
    message: HostMessage,
    io: &mut impl CellIo,
    out: &mut impl FnMut(NodeMessage),
) {
    let now = io.now_us();
    match message {
        HostMessage::Describe => {
            out(self.hello(io));
            self.reported = None;
        }
        HostMessage::Heartbeat { .. } => {}
        HostMessage::Write { seq, point, value } => {
            let refused = match (io.host_inputs(), point, value) {
                (Some(host), INPUTS, Value::Int(bits)) => {
                    host.inputs = Inputs(bits as u8);
                    host.written_us = Some(now);
                    None
                }
                (Some(host), ARM_AT, Value::Int(at)) => {
                    host.arm_at = at;
                    host.written_us = Some(now);
                    None
                }
                (Some(_), INPUTS | ARM_AT, Value::Bool(_)) => {
                    Some(Refusal::WrongType)
                }
                (_, p, _) if usize::from(p.0) >= POINTS.len() => {
                    Some(Refusal::UnknownPoint)
                }
                _ => Some(Refusal::NotWritable),
            };
            out(NodeMessage::Ack { seq, refused });
        }
    }
}
```

A node in the loop also guards against the twin falling silent. Its inputs say nothing
once the twin stops writing them, so the sequence waits for the first inputs after a
start, and stops in a fault when inputs it had stop coming:

```rust
/// One scan of the node: the sequence on the current inputs, the
/// outputs driven, and what changed reported. In the loop, the sequence
/// waits for the application's first inputs, and inputs that stop
/// coming stop the cell.
pub fn scan(&mut self, io: &mut impl CellIo, out: &mut impl FnMut(NodeMessage)) {
    let now = io.now_us();
    if !self.said_hello {
        self.said_hello = true;
        out(self.hello(io));
    }
    let written = io.host_inputs().map(|host| host.written_us);
    let (inputs, arm_at) = (io.inputs(), io.arm_at());
    let outputs = match written {
        // In the loop, before the first inputs: nothing to act on yet.
        Some(None) => self.sequence.outputs(),
        Some(Some(at)) if now.saturating_sub(at) > INPUTS_TIMEOUT_US => {
            self.sequence.stop(Cause::InputsLost, now);
            self.sequence.outputs()
        }
        _ => self.sequence.scan(now, inputs, arm_at),
    };
    io.drive(outputs);
    let current = Reported {
        inputs,
        arm_at,
        outputs,
        step: self.sequence.step,
    };
    let refresh = now >= self.next_refresh_us;
    if refresh {
        self.next_refresh_us = now + REFRESH_US;
    }
    self.report(current, refresh, now, out);
}
```

The first version stopped in that fault at boot, before the twin had written anything:
the rule "inputs older than half a second are not trusted" also applied to inputs that
had never come. The tests now include a node that waits, and a node whose inputs stop.

### The twin's side

To the twin, a node in the loop is one more client of the process image, like a PLC
over Modbus. `twin2-protocols` gets a driver for it, `node::hil::NodeInTheLoop`, a
`ProtocolServer` whose writes the twin checks with the same rules and the same
watchdog:

![The ESP32's firmware runs one sequence behind one of two implementations of CellIo, chosen when it is built: pins wired to the real cell, or inputs written by the twin, with no pin touched. On the twin's side, NodeInTheLoop writes the inputs from the process image and turns the outputs the node reports into writes of the cell's actuators.](../images/ch19-in-the-loop.svg)

A `LoopMap` says which signals become which points:

```rust
/// Which of the twin's signals a controller in the loop reads and writes,
/// by the names of the node's points.
#[derive(Clone, Debug)]
pub struct LoopMap {
    /// The point that carries the switches as one word, and which tag each
    /// bit comes from.
    pub word: String,
    pub bits: Vec<(u8, String)>,
    /// Number inputs: point, and the tag whose reading it gets.
    pub numbers: Vec<(String, String)>,
    /// Outputs: point, and the actuator its value commands.
    pub outputs: Vec<(String, String)>,
}

impl LoopMap {
    /// The robot cell whose tags start with `prefix` (`cell`), for the
    /// firmware of `twin2-cell-logic`.
    pub fn cell(prefix: &str) -> Self {
        let tag = |name: &str| format!("{prefix}.{name}");
        let switches = [
            "part_at_pick",
            "place_occupied",
            "quill_up",
            "quill_down",
            "vacuum",
            "reset",
        ];
        Self {
            word: "inputs".to_string(),
            bits: (0..).zip(switches.map(tag)).collect(),
            numbers: vec![("arm_at".to_string(), tag("arm"))],
            outputs: ["arm", "quill", "vacuum"]
                .iter()
                .zip(["arm", "quill", "vacuum_valve"].map(tag))
                .map(|(point, tag)| (point.to_string(), tag))
                .collect(),
        }
    }

    /// The input points' values, from a snapshot of the process image: the
    /// word, then the numbers. A switch that is missing reads as off.
    pub fn inputs(&self, snapshot: &Snapshot) -> Vec<(String, wire::Value)> {
        let on = |tag: &str| {
            snapshot
                .get(tag)
                .is_some_and(|(_, point)| point.value == Value::Bool(true))
        };
        let word: i32 = self
            .bits
            .iter()
            .filter(|(_, tag)| on(tag))
            .map(|(bit, _)| 1 << bit)
            .sum();
        let mut values = vec![(self.word.clone(), wire::Value::Int(word))];
        for (point, tag) in &self.numbers {
            let number = snapshot
                .get(tag)
                .and_then(|(_, point)| point.value.as_number())
                .unwrap_or(0.0);
            values.push((point.clone(), wire::Value::Int(number.round() as i32)));
        }
        values
    }
}
```

Before anything else, the driver checks the node's introduction, and refuses a node
whose inputs come from pins:

```rust
/// Takes a node into the loop only if it speaks this protocol, has every
/// point the map names, and lets the twin write its inputs. A node whose
/// inputs are not writable reads them from pins: it is wired to a real
/// cell, and the twin must not be its controller's world.
fn check_hello(
    map: &LoopMap,
    hello: &wire::Hello,
) -> Result<Vec<(String, bool)>, DriverError> {
    let node = hello.node.as_str();
    if hello.protocol != PROTOCOL {
        return Err(format!(
            "{node} speaks protocol {}, we speak {PROTOCOL}",
            hello.protocol
        )
        .into());
    }
    let points: Vec<(String, bool)> = hello
        .points
        .iter()
        .map(|p| (p.name.to_string(), p.writable))
        .collect();
    let find = |name: &str| points.iter().find(|(n, _)| n == name);
    let inputs = std::iter::once(&map.word).chain(map.numbers.iter().map(|(p, _)| p));
    for input in inputs {
        match find(input) {
            None => return Err(format!("{node} has no point `{input}`").into()),
            Some((_, false)) => {
                return Err(format!(
                    "{node} reads `{input}` from its pins: it is wired to a real \
                     cell, not to the twin, and stays out of the loop"
                )
                .into());
            }
            Some(_) => {}
        }
    }
    for (output, _) in &map.outputs {
        if find(output).is_none() {
            return Err(format!("{node} has no point `{output}`").into());
        }
    }
    Ok(points)
}
```

Then it writes the node's inputs whenever they change, and at least twenty times a
second, and turns the outputs the node reports into writes of the cell's actuators:

```rust
/// Writes the node's inputs whenever they change, and at least every
/// `refresh`; turns the outputs it reports into writes of the cell's
/// actuators.
async fn run(
    &mut self,
    mut connection: Connection,
    session: &mut Session<ClientRequest, ()>,
) -> Result<(), DriverError> {
    let point = |name: &str| {
        let index = connection.points.iter().position(|(n, _)| n == name)?;
        Some(Point(index as u8))
    };
    let inputs: Vec<(Point, String)> = std::iter::once(self.map.word.clone())
        .chain(self.map.numbers.iter().map(|(p, _)| p.clone()))
        .map(|name| (point(&name).expect("checked"), name))
        .collect();
    let outputs: Vec<(Point, String)> = self
        .map
        .outputs
        .iter()
        .map(|(name, tag)| (point(name).expect("checked"), tag.clone()))
        .collect();
    let mut received = std::mem::take(&mut connection.early);
    let mut buf = [0u8; 256];
    let mut sent: Vec<(String, wire::Value)> = Vec::new();
    let mut seq = 0u64;
    let mut refresh = interval(self.refresh);
    let mut deadline = Instant::now() + self.silence;
    let stopping = session.stopping();
    tokio::pin!(stopping);
    self.round_trips.new_session();
    loop {
        for message in received.drain(..) {
            match message {
                NodeMessage::Reading(reading) => {
                    let tag = outputs.iter().find(|(p, _)| *p == reading.point);
                    if let Some((_, tag)) = tag {
                        let value = match reading.value {
                            wire::Value::Bool(b) => Value::Bool(b),
                            wire::Value::Int(i) => Value::Number(f64::from(i)),
                        };
                        let client = connection.node.clone();
                        let tag = tag.clone();
                        session
                            .send(ClientRequest::Write { tag, value, client })
                            .await?;
                    }
                }
                NodeMessage::Ack {
                    refused: Some(why), ..
                } => {
                    return Err(
                        format!("the node refused an input: {why:?}").into()
                    );
                }
                // A node that boots while the twin connects sends its
                // own `Hello`, then the answer to `Describe`: the same
                // boot, as long as its clock did not start again.
                NodeMessage::Hello(hello)
                    if hello.uptime_us >= connection.uptime_us =>
                {
                    connection.uptime_us = hello.uptime_us;
                }
                NodeMessage::Hello(_) => return Err("the node restarted".into()),
                NodeMessage::Ack { seq, .. } => self.round_trips.answered(seq),
            }
        }
        let write_all = tokio::select! {
            read = connection.port.read(&mut buf) => {
                let n = read?;
                if n == 0 {
                    return Err("end of stream".into());
                }
                deadline = Instant::now() + self.silence;
                connection.deframer.feed(&buf[..n], |m| received.extend(m.ok()));
                continue;
            }
            changed = self.image.changed() => {
                changed?;
                false
            }
            _ = refresh.tick() => true,
            _ = sleep_until(deadline) => return Err("node silent".into()),
            _ = &mut stopping => return Ok(()),
        };
        let values = self.map.inputs(&self.image.borrow());
        for (name, value) in &values {
            let changed = !sent.iter().any(|(n, v)| n == name && v == value);
            if !(changed || write_all) {
                continue;
            }
            let (point, _) =
                inputs.iter().find(|(_, n)| n == name).expect("mapped");
            seq += 1;
            let write = HostMessage::Write {
                seq,
                point: *point,
                value: *value,
            };
            self.round_trips.sent(seq);
            send(&mut connection.port, &write).await?;
        }
        sent = values;
    }
}
```

On the way, `round_trips` notes when each write leaves and when the node's `Ack` for it
comes back: the link's round trip, which the end of this section measures.

A `Hello` in the middle of a session ends it, since a node that restarted has lost its
step and its outputs, unless the node's uptime went on: a board that boots while the
twin connects sends the `Hello` of its boot and then its answer to `Describe`
(Chapter 14, "Frames on a serial line").

The twin takes a node with `--cell-node LINK`, where `LINK` is a serial port
(`serial:PATH`), the first ESP32 on USB (`usb`), a pseudo-terminal (`pty:PATH`), or
`sim`: the firmware's logic, simulated on the computer behind a pseudo-terminal, as
Chapter 14 simulated its node:

```rust
/// The cell's controller on a thread of its own. Dropping it stops it: to
/// the twin, a controller that falls silent.
pub struct SimCellNode {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl SimCellNode {
    /// A controller named `name`, whose clock runs `speed` times faster
    /// than the wall clock, like a twin served at `--speed`.
    pub fn start(name: &str, speed: f64) -> Self {
        let shared = Arc::new(Shared::default());
        let node = shared.clone();
        let name = name.to_string();
        let thread = std::thread::spawn(move || run_pty(&name, speed, &node));
        let started = Self {
            shared,
            thread: Some(thread),
        };
        let deadline = Instant::now() + Duration::from_secs(2);
        while started.port().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        started
    }

    /// The path of the node's pseudo-terminal.
    pub fn port(&self) -> Option<String> {
        self.shared.port.lock().unwrap().clone()
    }

    /// Finds the port for `NodeInTheLoop`, as `find_esp32` finds a board.
    pub fn find_port(&self) -> FindPort {
        let shared = self.shared.clone();
        Box::new(move || {
            let port = shared.port.lock().unwrap().clone();
            port.ok_or_else(|| "the simulated controller has no port".into())
        })
    }

    /// The sequence's step, and the parts it has picked and placed.
    pub fn status(&self) -> Option<CellStatus> {
        *self.shared.status.lock().unwrap()
    }

    /// A switch that hangs the controller (`true`) and lets it run again,
    /// for fault drills: a hung board neither scans nor talks.
    pub fn silence_switch(&self) -> impl Fn(bool) + Send + Sync + 'static {
        let shared = self.shared.clone();
        move |silent| shared.silent.store(silent, Ordering::Relaxed)
    }
}
```

`ch19_serve_cell` takes the simulated node with `--node`, instead of waiting for a PLC
(the headless twin takes it with `--cell-node sim`):

```sh
cargo run -p ch19-commissioning --example ch19_serve_cell -- --node --minutes 1.5
```

```text
line1-commissioning, physical mode, real time; the ESP32's logic in the loop, watchdog 1 s
...
  30.0 s:   5 grips,   3 packed, cycle 5.61 s (4.58 to 7.78)
  60.0 s:   6 grips,   9 packed, cycle 4.29 s (3.86 to 4.62)
  90.0 s:   7 grips,  16 packed, cycle 4.33 s (4.08 to 4.61)
whole run:
  90.0 s:  18 grips,  16 packed, cycle 4.80 s (3.86 to 7.78)
```

Once the line has warmed up, the cell picks a part every 4.3 s, as under the twin's own
sequence: the node gets every change a millisecond or two after the twin's step, so a
hand-off costs it little more than it costs the twin. That is software in the loop:
the production logic, on the computer. The production binary comes next, the `loop`
build for the chip:

```sh
cd code/firmware
cargo build --release -p twin2-cell --no-default-features --features loop
espflash save-image --chip esp32s3 --merge \
    target/xtensa-esp32s3-none-elf/release/twin2-cell cell.bin
```

```text
App/part. size:    116,752/4,128,768 bytes, 2.83%
```

The build with pins is 119,616 bytes. With `--merge`, the image holds the whole flash,
bootloader included, which is what Chapter 14's emulator of the ESP32-S3 runs: the
binary in the loop without the chip. `ch14_emulated_node --serve` puts the emulated
chip's USB port on a pseudo-terminal, and `--bare` leaves its pins and I²C bus
unconnected, since in the loop the firmware touches neither:

```sh
cd ..      # back in code/
cargo run -p ch14-esp32 --example ch14_emulated_node -- --serve --bare firmware/cell.bin
```

```text
firmware/cell.bin on /dev/ttys000
 0.01  log:  WARN - Ignoring out-of-range RC_FAST_CLK frequency: 38400375 Hz
 0.01  log:  INFO - cell-ctl: inputs from the twin
```

The warning comes from the emulator, as in Chapter 14; a board does not print it.
`ch19_serve_cell` takes it with `--node-at LINK`, where `LINK` is any of the headless
twin's `--cell-node` links:

```sh
cargo run -p ch19-commissioning --example ch19_serve_cell -- \
    --node-at pty:/dev/ttys000 --minutes 1.5
```

```text
line1-commissioning, physical mode, real time; the ESP32's firmware in the loop, watchdog 1 s
...
  30.0 s:   5 grips,   3 packed, cycle 5.51 s (4.16 to 8.12)
  60.0 s:   6 grips,   9 packed, cycle 4.50 s (4.34 to 4.72)
  90.0 s:   7 grips,  16 packed, cycle 4.23 s (4.08 to 4.39)
whole run:
  90.0 s:  18 grips,  16 packed, cycle 4.82 s (4.08 to 8.12)
link: 4277 writes, round trip 2.30 ms (median), 3.20 ms (99 %), 5.25 ms at most
```

The compiled firmware runs the cell as its logic did on the computer, within the
variation of a run in real time: its tasks, its USB port and its clock add nothing the
cell notices. On the board,
`cargo run --release -p twin2-cell --no-default-features --features loop` flashes the
same build to the production chip, which takes the twin's inputs over its USB port, and
`--node-at usb` finds it. An ESP32-S3 running it printed the emulated chip's lines
above, to the hundredth of a second: the twin's physics steps on its own clock, and
both answer within a step. Over five minutes, the board kept the cell at that pace:

```sh
cargo run -p ch19-commissioning --example ch19_serve_cell -- --node-at usb --minutes 5
```

```text
line1-commissioning, physical mode, real time; the ESP32's firmware in the loop, watchdog 1 s
link cell-node: Connecting -> Connected
...
 270.0 s:   7 grips,  57 packed, cycle 4.22 s (3.89 to 4.47)
 300.0 s:   6 grips,  64 packed, cycle 4.42 s (4.20 to 4.59)
whole run:
 300.0 s:  65 grips,  64 packed, cycle 4.52 s (3.89 to 8.12)
link: 13729 writes, round trip 1.14 ms (median), 2.53 ms (99 %), 7.05 ms at most
```

The last line is the link's round trip, from the twin's `Write` to the node's `Ack`,
over every write of the run. Most of it is the node's own wait: it takes its messages
once per scan, every 2 ms, so a write waits a millisecond on average before the node
sees it. The USB port adds too little to tell apart from that wait: the simulated logic,
behind a pseudo-terminal on the same computer, answered in 1.37 ms (median) over 90 s,
and the emulated chip above in 2.30 ms, because the emulator runs the chip's clock in
software. All three are small against the latency budget: the twin applies a write at
its next step, 8 ms later on average, and OpenPLC's master polled every 50 ms. In the
loop, the node sees the plant almost as a controller wired to the cell would.

The other build stays out of the loop. Flashed with its default feature `pins`
(`cargo run --release -p twin2-cell`), the same board introduces its inputs as
read-only, and `check_hello` refuses it:

```sh
cargo run -p ch19-commissioning --example ch19_serve_cell -- --node-at usb --minutes 0.25
```

```text
line1-commissioning, physical mode, real time; the ESP32's firmware in the loop, watchdog 1 s
link cell-node: Connecting -> Lost: cell-ctl reads `inputs` from its pins: it is wired to a real cell, not to the twin, and stays out of the loop
whole run:
  15.0 s:   0 grips,   0 packed, no cycle yet
```

The link keeps trying, and the cell never moves: a controller built for the real cell
cannot be commissioned against the twin by mistake.

## Faults on purpose

The value of virtual commissioning lies in the situations nobody wants to create on a
real cell: a torn vacuum cup, a reed switch that is stuck, a place spot that never
clears, a controller that falls silent in the middle of a swing. The twin produces them
on command. A torn cup is Chapter 9's fault drill, `VacuumCup::leaking`; a stuck
switch is new in the simulation source of `twin2-signals`:

```rust
/// A sensor fault on purpose, for commissioning drills (Chapter 19): the
/// simulated sensor reports this value whatever the plant does. A reed
/// switch welded shut, a barrier knocked out of line, a broken wire on a
/// contact that then reads open. Insert it on the signal's entity, and
/// remove it to repair the sensor.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Component)]
pub struct StuckAt(pub Value);

/// `Acquire`, before the source measures: a stuck sensor's true value is
/// the one it is stuck at. The plant writes the real value again at its
/// next step, so a repaired sensor reports the plant at once.
fn apply_stuck(mut signals: Query<(&StuckAt, &mut TrueValue)>) {
    for (stuck, mut truth) in &mut signals {
        truth.0 = stuck.0;
    }
}
```

A silent controller is a cut cable in front of a PLC, or a board that hangs: the
chapter's crate has a TCP proxy that can be cut (as in Chapter 13), and the simulated
node has a switch that stops it scanning and talking.

A commissioning test is a fault, a moment of the cycle to inject it, and an expected
reaction, judged by what the plant shows, since the twin cannot see into the
controller:

```rust
/// A fault the twin can inject into its own cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fault {
    /// The cup is torn: the vacuum never builds (Chapter 9's drill).
    LeakingCup,
    /// A switch reports this value whatever happens: welded shut (`true`),
    /// or a broken wire on a contact that then reads open (`false`).
    Stuck(&'static str, bool),
    /// The controller stops talking: a pulled cable, a PLC put in STOP.
    SilentController,
}

/// When in the cycle the fault strikes, so that every controller meets it
/// in the same place. Each is judged from what reached the actuators and
/// what the switches say: the arm's own feedback flickers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// The quill is on its way down to a part at the pick spot.
    AtPick,
    /// The cup holds a part and the quill is on its way up.
    Lifting,
    /// The arm swings toward the place spot with a part.
    Swinging,
}

/// What a correct controller does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    /// It stops within the step's time limit and holds still, nothing
    /// falls, and after the repair and a reset it packs again.
    StopsAndRecovers,
    /// It waits, without stopping: as soon as the fault clears it goes on,
    /// without a reset.
    Waits,
    /// Whatever it does, nothing falls.
    NothingFalls,
}

#[derive(Debug, Clone, Copy)]
pub struct FaultCase {
    pub name: &'static str,
    pub fault: Fault,
    pub at: Moment,
    pub expect: Expect,
}

/// The suite. Each case is a situation that nobody wants to create on the
/// real cell.
pub const SUITE: [FaultCase; 5] = [
    FaultCase {
        name: "the cup is torn",
        fault: Fault::LeakingCup,
        at: Moment::AtPick,
        expect: Expect::StopsAndRecovers,
    },
    FaultCase {
        name: "the quill's down switch is dead",
        fault: Fault::Stuck("quill_down", false),
        at: Moment::AtPick,
        expect: Expect::StopsAndRecovers,
    },
    FaultCase {
        name: "the quill's up switch is dead",
        fault: Fault::Stuck("quill_up", false),
        at: Moment::Lifting,
        expect: Expect::StopsAndRecovers,
    },
    FaultCase {
        name: "the place spot reads occupied",
        fault: Fault::Stuck("place_occupied", true),
        at: Moment::Lifting,
        expect: Expect::Waits,
    },
    FaultCase {
        name: "the controller falls silent",
        fault: Fault::SilentController,
        at: Moment::Swinging,
        expect: Expect::NothingFalls,
    },
];
```

The moments are judged from what reached the actuators and what the switches say,
never from the arm's feedback, which we now know flickers. Each case watches the cell
for six seconds after the fault: a cell that stopped made its last move early and then
stood still. Then it repairs the fault, presses reset where the case expects a stop
(and once more five seconds later if the cell has not gripped, as an operator would
for a controller that has just got its link back), and waits for the cell to grip
again:

```rust
/// The verdict of a case, from what the plant showed: while the fault was
/// in, and after the repair.
fn judge(case: FaultCase, seen: Seen, recovered_after_s: Option<f64>) -> Verdict {
    let after = match case.expect {
        Expect::Waits => "the spot cleared",
        _ => "the reset",
    };
    let again = match recovered_after_s {
        Some(s) => format!("gripped again {s:.1} s after {after}"),
        None => "did not grip again".to_string(),
    };
    let (passed, detail) = match (case.expect, seen.stopped_after_s) {
        _ if seen.lost > 0 => {
            (false, format!("it lost {} part(s); {again}", seen.lost))
        }
        (Expect::StopsAndRecovers, Some(after)) => (
            recovered_after_s.is_some(),
            format!("stood still from {after:.1} s after the fault; {again}"),
        ),
        (Expect::StopsAndRecovers, None) => {
            (false, format!("it did not stop; {again}"))
        }
        (Expect::Waits, _) if seen.swung => {
            (false, "it swung to an occupied spot".to_string())
        }
        (Expect::Waits, _) => (
            recovered_after_s.is_some(),
            format!("held its part and went on by itself; {again}"),
        ),
        (Expect::NothingFalls, _) => (true, format!("it kept its part; {again}")),
    };
    Verdict {
        case: case.name,
        passed,
        detail,
    }
}
```

"Lost" counts what a correct controller must never do, whatever the fault: let go of a
part with the quill up, anywhere but at a spot, and parts that reach the floor:

```rust
/// Parts the cell lost: let go of by the cup anywhere but with its quill
/// down, and parts that reached the floor.
#[derive(Resource, Debug, Default)]
pub struct Lost {
    pub dropped: Vec<Entity>,
    pub fell: u32,
    holding: Option<Entity>,
}

impl Lost {
    pub fn count(&self) -> u32 {
        self.dropped.len() as u32 + self.fell
    }
}

/// Counts the parts the cup lets go of with its quill up: in the air.
fn count_drops(
    cells: Query<&PickPlaceCell>,
    cups: Query<&VacuumCup>,
    quills: Query<&CylinderState>,
    mut lost: ResMut<Lost>,
) {
    let Some(cell) = cells.iter().next() else {
        return;
    };
    let held = cups.get(cell.bodies.cup).ok().and_then(|c| c.held);
    let down = quills
        .get(cell.bodies.quill_joint)
        .is_ok_and(|q| q.extended);
    if let (Some(part), None, false) = (lost.holding, held, down) {
        lost.dropped.push(part);
    }
    lost.holding = held.map(|(part, _)| part);
}

/// Counts the parts that reach the floor, unless the cup dropped them.
fn count_falls(
    hit: On<CollisionStart>,
    floors: Query<(), With<Floor>>,
    parts: Query<(), With<Finished>>,
    mut lost: ResMut<Lost>,
) {
    let part = hit.collider2;
    if floors.contains(hit.collider1)
        && parts.contains(part)
        && !lost.dropped.contains(&part)
    {
        lost.fell += 1;
    }
}
```

`ch19_fault_suite` runs the suite against one controller: `twin`, `node`, `soft-plc`,
or `modbus`, any controller that connects to port 5020 through the cuttable cable.
Against the twin's own sequence:

```sh
cargo run -p ch19-commissioning --example ch19_fault_suite
```

```text
fault suite: line1-commissioning, controller twin
the cup is torn                    pass
    stood still from 0.2 s after the fault; gripped again 0.8 s after the reset
the quill's down switch is dead    pass
    stood still from 0.0 s after the fault; gripped again 0.8 s after the reset
the quill's up switch is dead      pass
    stood still from 0.0 s after the fault; gripped again 4.0 s after the reset
the place spot reads occupied      pass
    held its part and went on by itself; gripped again 3.8 s after the spot cleared
the controller falls silent        pass
    not applicable: the twin's own sequence cannot fall silent
5 of 5 cases passed
```

"Stood still from 0.0 s" means that the cell made no move at all after the fault: with
the down switch dead, the controller waited for it, and its time limit stopped the
sequence where it was. Against the ESP32's logic in the loop:

```sh
cargo run -p ch19-commissioning --example ch19_fault_suite -- --controller node
```

```text
fault suite: line1-commissioning, controller node
the cup is torn                    pass
    stood still from 0.2 s after the fault; gripped again 0.8 s after the reset
the quill's down switch is dead    pass
    stood still from 0.0 s after the fault; gripped again 0.8 s after the reset
the quill's up switch is dead      pass
    stood still from 0.0 s after the fault; gripped again 3.8 s after the reset
the place spot reads occupied      pass
    held its part and went on by itself; gripped again 4.3 s after the spot cleared
    watchdog: 3 actuator(s) to their defined state
the controller falls silent        FAIL
    it lost 1 part(s); gripped again 1.8 s after the reset
4 of 5 cases passed
```

And against OpenPLC, with the program above, polled every 50 ms and the values held for
0.1 s:

```sh
cargo run -p ch19-commissioning --example ch19_fault_suite -- --controller modbus --hold 0.1
```

```text
waiting for a controller at 0.0.0.0:5020
fault suite: line1-commissioning, controller modbus, values held 0.1 s
the cup is torn                    pass
    stood still from 0.3 s after the fault; gripped again 1.0 s after the reset
the quill's down switch is dead    pass
    stood still from 0.0 s after the fault; gripped again 1.0 s after the reset
the quill's up switch is dead      pass
    stood still from 0.0 s after the fault; gripped again 4.4 s after the reset
the place spot reads occupied      pass
    held its part and went on by itself; gripped again 4.3 s after the spot cleared
    watchdog: 3 actuator(s) to their defined state
the controller falls silent        FAIL
    it lost 1 part(s); gripped again 2.8 s after the reset
4 of 5 cases passed
```

### A watchdog that drops the part

Both controllers outside the twin fail the last case, and they are not to blame. When
the controller falls silent in mid-swing, the twin's watchdog does what Chapter 13
built it to do: after a second without a word, every actuator written through the
server goes to its defined state, off or zero. Off, for the vacuum valve, means
letting go of the part in the air; zero, for the arm, means swinging home.

"Off" is the right default for a heater or a belt drive and the wrong one here. Remote
I/O modules let each output choose its substitute value for exactly this reason:
off, on, or hold the last value. The twin's servers get the same choice, the actuators
that keep their last command when the watchdog trips:

```rust
/// `Control`: turns the writes the servers received into commands, as if
/// the client were a controller of this application, and runs the
/// servers' watchdogs.
pub(crate) fn apply_client_writes(
    clock: Res<SignalClock>,
    index: Res<SignalIndex>,
    mut servers: Query<(Entity, &mut Inbox<ClientRequest>, &mut ServerWrites)>,
    mut actuators: Query<(&Signal, &mut ActuatorCommand)>,
    mut commands: Commands,
) {
    let now = clock.now_s;
    for (server, mut inbox, mut state) in &mut servers {
        for request in inbox.drain(1024) {
            state.last_alive_s = Some(now);
            state.tripped = false;
            let ClientRequest::Write { tag, value, client } = request else {
                continue;
            };
            let found = index
                .tag(&tag)
                .and_then(|e| Some((e, actuators.get_mut(e).ok()?)));
            let Some((entity, (signal, mut command))) = found else {
                continue;
            };
            // The server checked both; a layout that changed meanwhile
            // must not let a write through.
            if !state.writes.allows(&signal.tag, signal.kind)
                || value.kind() != signal.value
            {
                continue;
            }
            command.set(value);
            state.written.insert(entity);
            commands.trigger(ClientWrote {
                entity,
                server,
                value,
                client,
            });
        }
        let silent_s = state.last_alive_s.map_or(0.0, |t| now - t);
        if let Some(limit) = state.watchdog_s
            && silent_s > limit
            && !state.tripped
        {
            state.tripped = true;
            let mut set = 0;
            for &entity in &state.written {
                if let Ok((signal, mut command)) = actuators.get_mut(entity)
                    && !state.holding.contains(&signal.tag)
                {
                    command.set(signal.value.zero());
                    set += 1;
                }
            }
            commands.trigger(WatchdogTripped {
                entity: server,
                silent_s,
                actuators: set,
            });
        }
    }
}
```

`--watchdog-hold cell.vacuum_valve,cell.arm` sets it for the twin's servers and for a
node in the loop. The quill still goes up, since its valve's off state is up; the
vacuum holds the part, and the arm stops where it is. Against OpenPLC again:

```sh
cargo run -p ch19-commissioning --example ch19_fault_suite -- --controller modbus \
    --hold 0.1 --watchdog-hold cell.vacuum_valve,cell.arm
```

```text
waiting for a controller at 0.0.0.0:5020
fault suite: line1-commissioning, controller modbus, values held 0.1 s
the cup is torn                    pass
    stood still from 0.3 s after the fault; gripped again 1.0 s after the reset
the quill's down switch is dead    pass
    stood still from 0.0 s after the fault; gripped again 1.0 s after the reset
the quill's up switch is dead      pass
    stood still from 0.0 s after the fault; gripped again 4.4 s after the reset
the place spot reads occupied      pass
    held its part and went on by itself; gripped again 4.4 s after the spot cleared
    watchdog: 1 actuator(s) to their defined state
the controller falls silent        pass
    it kept its part; gripped again 3.3 s after the reset
5 of 5 cases passed
```

On a real cell the equivalent is a vacuum valve that holds without power (a bistable
valve, or a check valve with an ejector) and a robot controller that stops on a lost
connection. The suite found it in an afternoon, before anyone had to pick up a part
from the floor. The test `a_silent_controller_drops_its_part_unless_the_outputs_hold`
keeps it found:

```rust
/// A controller that falls silent in mid-swing: with every output off, the
/// cup lets go of its part; with the vacuum valve and the arm holding, the
/// part stays in the cup.
#[test]
fn a_silent_controller_drops_its_part_unless_the_outputs_hold() {
    let silent = [SUITE[4]];
    for (hold, keeps) in [(HashSet::new(), false), (holding(), true)] {
        let speed = 4.0;
        let options = TwinOptions {
            speed,
            modbus: Some("127.0.0.1:0".parse().unwrap()),
            watchdog_hold: hold,
            ..default()
        };
        let app = commissioning_twin(&options).unwrap();
        let twin = app.world().resource::<TwinEndpoints>().modbus.unwrap();
        let timing = PlcTiming {
            poll: Duration::from_millis(20),
            scan: Duration::from_millis(10),
            speed,
        };
        let plc = SoftPlc::start(twin, timing);
        let switch = SilenceSwitch(Some(Box::new(plc.silence_switch())));
        let verdicts = run(app, &silent, switch);
        assert_eq!(verdicts[0].passed, keeps, "{}", verdicts[0]);
    }
}
```

### A part the barrier could not see

One more finding came from the suite, in the twin itself. After a torn cup was repaired
and the cell reset, the cup let go of the part it had gripped in the meantime, the part
stayed at the pick spot, and the pick barrier said there was nothing there. The cell
waited for a part that sat under its cup.

The cause is in Avian. A part in the cup changes its collision layers, so that cup and
part stop pushing each other apart (Chapter 9), and the cup's release gives them back.
In Avian 0.8, inserting new layers updates the collider's entry in the broad phase's
tree, but the broad phase looks for new pairs only among the colliders that moved since
the last step, and a part released where it rests has not moved. No new pair, no
contact, and the barrier, a sensor, sees nothing until the part moves. The workaround marks every collider whose layers changed as moved:

```rust
/// Makes the broad phase pair the colliders whose layers just changed. In
/// Avian 0.8, it looks for new pairs only among proxies that moved: a part
/// that the cup lets go of where it rests gets its layers back but no
/// contacts, and a barrier under it never sees it (Chapter 19).
fn pair_relayered(
    changed: Query<&ColliderTreeProxyKey, Changed<CollisionLayers>>,
    mut moved: ResMut<MovedProxies>,
) {
    for key in &changed {
        moved.insert(*key);
    }
}
```

A part released at the place spot is still moving when the cup lets go, so the twin's
normal cycles never met the problem: over two minutes, the grips of the twin's own
sequence are at the same times, to the step, with and without the workaround.

## Safety

In virtual commissioning nothing moves, and that is the point. Benches for hardware in
the loop, though, mix real and simulated parts: an ESP32 with a relay board on its
pins, a PLC whose outputs are wired. Chapter 6's rule applies (Bevy supervises, while
real-time control and safety stay in the controller), with one addition: make the
boundary physical. Disconnect real actuators from a controller under test, or build its
firmware so that it drives no pin at all, as `twin2-cell`'s `loop` does. A twin that
tests a controller must never be one configuration change away from running a real
cell, and the twin should check what it is talking to, as `check_hello` does.

The suite is no safety validation either. It shows that a controller reacts to the
faults on its list as intended, in the twin's physics. Emergency stops, guards, safe
torque off and the rest of a machine's safety functions are designed and validated on
the real machine, with the procedures its standards prescribe.

## Putting it together: the commissioning window

`ch19_commissioning` shows the cell in the twin's 3D view, run by a controller outside
it (by default the ESP32's logic in the loop), with a panel of the cell's I/O as the
controller sees it, its counts, and a checkbox for each fault:

```rust
match controller.as_str() {
    "node" => {
        add_cell_node(&mut app, &CellNodeLink::Sim, 1.0, &watchdog_hold)
            .expect("the node");
        let node = &app.world().resource::<SimulatedCellNode>().0;
        let switch = node.silence_switch();
        app.insert_resource(SilenceSwitch(Some(Box::new(switch))));
    }
    "twin" => {
        app.add_systems(
            OnEnter(AppState::Ready),
            |mut config: ResMut<LineConfig>| {
                config.cell_control = CellControl::Twin;
            },
        );
    }
    "modbus" => {
        let options = ProtocolOptions {
            modbus: Some("0.0.0.0:5020".parse().expect("an address")),
            modbus_watchdog_s: Some(1.0),
            hold_s: Some(0.1),
            watchdog_hold,
            ..default()
        };
        add_protocols(&mut app, &options, PLANT).expect("the server binds");
    }
    other => panic!("unknown controller {other}"),
}
```

```sh
cargo run -p ch19-commissioning --example ch19_commissioning
```

![The commissioning window, 28 seconds into a run with the ESP32's logic in the loop. At 20 s the cup was torn: the controller sent the quill down onto the part and opened the vacuum valve, the vacuum switch never came on, and half a second later its Grip step timed out. It stands still, quill down, both valves open, as a correct controller should; the twin's alarm list is empty, because the fault is the controller's.](../images/screens/ch19_commissioning.png)

Keys `1` to `5` inject the faults, `0` repairs them, `R` presses the reset button.
`--controller twin` gives the cell back to the twin's own sequence, and `--controller
modbus` serves it to OpenPLC, with a hold of 0.1 s.

## The twin, version 2

Virtual commissioning is the plan's last capability of the twin's version 2 (plan
Section 9.5): a PLC or an ESP32 controls the simulated line. The pieces:

- **`twin2-core`**: the line file's `cell_control`, read live.
- **`twin2-physics`**: the module `cell_io`, with the cell's Modbus addresses, the hand-
  over, the grip count and the reset button; the exit belt's gate counts grips at the
  cup under outside control; and `pair_relayered`, the workaround for colliders whose
  layers change at rest.
- **`twin2-signals`**: `StuckAt`, a sensor stuck on purpose.
- **`twin2-protocols`**: the process image's hold, the watchdog's holding actuators, and
  the controller in the loop (`node::hil`, with its simulation in `node::sim_cell`).
- **`twin2-app`**: `--hold S` and `--watchdog-hold TAGS` for the servers, and
  `--cell-node LINK` for a controller in the loop, in the headless binary.
- **The firmware**: `twin2-cell-logic` and `twin2-cell`, which Chapter 20 lists with the
  twin's other crates.

The twin's own runs are unchanged: its sequence, its figures and its tests are those of
Chapters 9 to 11.

## When not to commission against this twin

- **Vendor PLCs in a commercial project.** The vendors' simulators and commissioning
  suites integrate with their engineering tools, their hardware configurations and
  their safety programs; a twin over Modbus tests the logic, not the project.
- **Safety functions.** They are validated on the real machine, by certified
  procedures, whatever a simulation has shown.
- **Motion control with tight timing.** Servo loops and synchronized axes run in
  microseconds, on the drive's own hardware; a twin that steps at 64 Hz behind a
  network cannot stand in for their plant.
- **A controller's state machine alone.** If the question is whether the sequence's
  steps follow each other correctly, unit tests in the controller's own language,
  against a scripted plant, are faster and say more (`twin2-cell-logic`'s tests do
  that for the ESP32's).

## Common pitfalls

- **Time limits without the I/O's latency.** A limit that a controller next to the
  plant meets may be shorter than two polling periods of remote I/O. Budget each
  hand-off: the write, the step, the plant, the read, the scan.
- **States shorter than a poll.** A polled controller sees what lasts; serve counters
  for events, and hold the values that linger, as the twin's `--hold` does.
- **A twin that controls itself.** Its own sequence reads every step and forgives what
  a real controller would not; test the signals with a controller outside the twin.
- **A controller's state across runs.** A PLC that kept running while the twin
  restarted carries a fault, or a half-done step, into the next run. Restart or reset
  both.
- **"Off" as every output's defined state.** A watchdog that switches off a vacuum
  valve drops a part. Choose each output's substitute value.
- **Constants as `CASE` labels with STruC++.** The editor accepts them and the
  runtime's compiler refuses them; use an enumerated type.
- **A board that could drive a real cell.** Build firmware for the loop without pins,
  and have the twin refuse a board whose inputs are wired.
- **Layers changed on a resting body** (in Avian 0.8): it gets no new contacts until it
  moves. Mark it moved, as `pair_relayered` does.

## Summary

- Shadow mode tests the model, virtual commissioning the control program, hardware in
  the loop one device and its firmware; each leaves the others' questions open.
- The twin hands its robot cell to a controller outside it with one key of the line
  file. It keeps the plant, and gives up what only the controller knows: the step, the
  fault, the alarm. It counts grips at the cup, and gets a reset button for the
  controller.
- OpenPLC Runtime 4 is headless: the editor's command line compiles a project into C++
  and uploads it, and the runtime's Modbus master polls the twin as remote I/O, reading
  and writing every cycle. The register map is the contract; print it from the twin.
- Every hand-off between a polled controller and the twin pays a polling period each
  way, a step and a scan: half a second per cycle at 50 ms, a stopped cell at 250 ms,
  where the program's time limits are shorter than the round trip.
- A value that lasts one step reaches a polling controller only by luck. The cell's
  in-position feedback did, and the twin's own sequence never noticed. A hold on the
  served values fixes what a controller sees; counters serve events.
- An ESP32 runs the cell's sequence from one `no_std` crate on its pins or in the loop,
  chosen when it is built, never both; in the loop it drives no pin, and the twin
  refuses a board that reports pins.
- Faults on purpose make a test suite: a fault, a moment, a reaction judged from the
  plant. It passed against the twin, the ESP32's logic and OpenPLC, and found a watchdog
  that drops the part, fixed by choosing each output's defined state, and a part that a
  barrier could not see, fixed in the twin.

## Exercises

1. **A settling time.** Fix the flicker in the model instead of the I/O: let the robot
   controller report a position only once the arm has been within the tolerance for
   50 ms, and hold it until the arm leaves a wider band. Run `ch19_soft_plc` without a
   hold, and the twin's own runs of Chapters 9 and 11: what changes?
   *Hint:* the feedback is computed in `measure_cells`; keep the time the arm entered
   the band in a component on the cell.
2. **A fault output.** Give the OpenPLC program an output that is on while it is in its
   fault, and let the twin raise an alarm from it, so that an outside controller's fault
   appears in the twin's alarm list.
   *Hint:* to the twin, the output is a lamp on the cell's panel: an actuator,
   `cell.fault_lamp`, on a coil the client may write, whose feedback an observer of
   `CommandStateChanged` or a system turns into an alarm.
3. **Commissioning a station.** Write the drill's dispatch logic of `line1-plc`
   (Chapter 13) in structured text: load a part when one has arrived and the drill is
   free, and request service every two operating hours. Add the station's points to the
   remote device, and test it with a fault: a stuck `infeed_arrived`.
   *Hint:* the station's register map is printed by `twin2-headless --plant line1-plc
   --print-register-map`.
4. **The node over Wi-Fi.** Add an MQTT link to `twin2-cell` and to `NodeInTheLoop`, as
   Chapter 14's node has one, and measure what the cell's cycle costs over Wi-Fi against
   USB.
   *Hint:* the node's points become topics (`twin2_messages::topics`); the inputs need
   QoS 0 and a refresh, like the serial link's.
5. **A fault of your own.** Add a case to the suite: the packers stop, so that parts
   back up on the packing belt and the place spot fills for real. What should a correct
   controller do, and how would you judge it from the plant?
   *Hint:* `pack_parts` takes the parts off the packing belt; a resource that pauses it
   is enough, and the expected reaction is the one of "the place spot reads occupied".
