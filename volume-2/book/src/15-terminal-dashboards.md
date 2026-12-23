# Terminal Dashboards

Volume 1's twin has a headless binary that simulates an eight-hour shift in well
under a second and then prints a report. For that run, a report is exactly right. Now
start a simulated year, or a sweep over hundreds of seeds, on a build server or on a
Raspberry Pi next to the line, and you see nothing until it ends: no progress, no sign
of which station has become the bottleneck, and no way to stop a run that has clearly
gone wrong except killing it. You want a live view, but there is no window, no GPU and
no desktop session, only an SSH connection.

That is why a chapter about the terminal sits in a part about sensors and actuators.
The Raspberry Pi of Chapter 16 runs in a control cabinet without a screen, and you reach
it over SSH; a long batch run on a build server is no different. Both need a view
without a window, and this chapter builds it before the Pi needs it.

A terminal is a display too: a grid of character cells with colors, redrawn many times
a second. Full-screen terminal programs such as `top` have used it for decades. Ratatui
is the Rust library for such interfaces: you lay out widgets (tables, gauges,
sparklines, charts) in a frame, and it draws the frame to the terminal. `bevy_ratatui`
lets a Bevy application own that frame. Bevy runs the loop, your systems draw, and key
presses arrive as messages.

Nothing about the ECS changes. The dashboard is one more view of the same World, like
the 3D view and the dashboard of Volume 1's twin, and it reads the same data. What
changes is the budget: character cells instead of pixels, a few redraws per second
instead of sixty, and a terminal that may not be there at all when the program is
started from a script.

**In this chapter you will learn:**

- what a full-screen terminal program does to your terminal, and how Ratatui draws
  only what changed
- how `bevy_ratatui` runs Ratatui inside an app built on `MinimalPlugins`, in which
  schedules, and how it gives the terminal back after an exit, a panic or a signal
- how to draw charts, tables, gauges and sparklines as a function of the World
- how to keep the simulation's pace independent of the redraw rate, also in an app
  you update yourself
- how to handle keys, log output and runs without a terminal, with the same report
  in every case
- how to test a dashboard and print its frames with Ratatui's test backend
- what to expect over SSH and on a Raspberry Pi

## A view made of characters

A terminal receives a stream of bytes and interprets most of them as text to print at
the cursor. Some sequences, starting with the escape character, are commands instead:
move the cursor to row 5, column 12; switch the foreground to red; clear the line. A
full-screen program is a program that sends mostly commands. Two of them define the
genre:

- **The alternate screen.** Terminals keep a second screen buffer. A program that
  switches to it (`ESC [ ? 1049 h`) can paint every cell without touching your shell's
  history, and when it switches back (`ESC [ ? 1049 l`), the shell's screen reappears
  as it was. `top`, `less` and `vim` all do this.
- **Raw mode.** Normally the terminal driver of the operating system edits a line for
  you, echoes what you type, delivers the line only when you press Enter, turns Ctrl+C
  into the signal SIGINT and translates `\n` into a carriage return plus line feed on
  output. Raw mode switches all of that off: every key arrives at once, nothing is
  echoed, and Ctrl+C is just another key.

Both are state outside your process, in the terminal and in the operating system's
terminal driver. A program that takes them must give them back when it ends,
whichever way it ends. A program that crashes in raw mode leaves a shell that does not
echo and prints staircases; you type `reset` blind to recover. Much of this chapter is
about never making the reader do that.

Ratatui sits on top of those commands and works in *immediate mode*, like the gizmos of
Volume 1, Chapter 19: every draw describes the whole screen anew, from the current
state. A `Terminal` keeps two buffers of cells, the frame drawn last and the frame
being drawn. You render widgets into the new one; `Terminal::draw` then compares the
two, sends the commands for the cells that changed, and swaps the buffers. A dashboard
that redraws ten times a second therefore sends little: a counter that went from 456 to
457 costs a cursor move and one character, plus a few bytes that reset the colors. For
a Bevy developer this is the comfortable case. A draw system reads resources and
queries and describes the screen, and there is no widget state to keep in sync with the
World.

Where the commands go is the *backend's* business. `CrosstermBackend` writes them to
any `std::io::Write`, normally standard output, using the `crossterm` crate, which also
reads keys and runs on Unix terminals and on the Windows console. `TestBackend` keeps
the cells in a buffer in memory, which turns out to be useful far beyond tests.

![A draw system renders widgets into a frame; the terminal compares it with the previous frame and a backend sends the changed cells to a terminal, or keeps them in memory.](../images/ch15-frame-pipeline.svg)

Ratatui's widgets cover what a dashboard needs: `Paragraph` and `Line` for text,
`Block` for borders and titles, `Table`, `Gauge` and `LineGauge`, `Sparkline`,
`BarChart`, and `Chart` for line and scatter plots. A `Layout` splits a rectangle into
rows or columns with constraints (`Length(1)`, `Fill(1)`, `Percentage(30)`), the
flexbox of the terminal. Charts get a finer resolution than one point per cell from
Unicode block characters: the quadrant characters (`▖`, `▚`, `▟` and their siblings)
split a cell into two by two points, so a chart 60 cells wide has 120 points across.
The Braille patterns split it into two by four, but fewer fonts have them; the font of
this book's listings does not, which is why the dashboards here use quadrants.

## bevy_ratatui

The crate's own minimal example is three lines of setup and one system:
`MinimalPlugins` with a schedule runner, `TerminalPlugins`, and a draw system in
`Update` that takes a `RatatuiContext`. This chapter's first program has the same
shape. Its draw system is the whole contract between the ECS and the terminal:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard/ui.rs:draw}}
```

`RatatuiContext` is not a resource but a system parameter. It borrows the context that
the app's backend installed, here `CrosstermContext`: a resource that holds the
terminal session and a Ratatui `Terminal` writing to standard output. So
`context.draw` is `Terminal::draw` from the previous section, with one addition: while
the session is suspended, it returns at once, without calling the closure. Writing to
a terminal can fail, and so does `draw` in an app without a context; the system hands
the error to Bevy with `?` (Volume 1, Chapter 14). `DashboardView` is this program's
own `SystemParam`, the resources it shows; the section on the epidemic dashboard comes
back to it.

### What the plugins do

`TerminalPlugins` is the plugin group of the terminal backend, the one the default
`crossterm` feature compiles. It adds three plugins. Here is what each one does, read
from the 0.14.0 source:

| Plugin | Schedule | What it does |
|---|---|---|
| `TerminalContextPlugin` | `PreStartup` | refuses if standard output is not a terminal; installs a panic hook that restores the terminal; enters raw mode and the alternate screen; inserts `CrosstermContext` |
| | `PreUpdate` | in a session's first update, turns on bracketed paste and, if the terminal has it, the kitty keyboard protocol |
| | `Last` | on `AppExit`, ends the session, which restores the terminal; the context stays, suspended |
| `EventPlugin` | `PreUpdate` | while a session is active, turns pending terminal input into messages; Ctrl+C writes `AppExit` |
| `TerminalKeysPlugin` | `PreUpdate` | forwards keys to Bevy's input types; turns on focus reporting |

Mouse capture is a fourth plugin, `TerminalMousePlugin`, which you add yourself if you
want it.

Three details matter later. The terminal is taken in `PreStartup`, so adding the
plugins changes nothing until the first `app.update()`, and `Startup` systems already
find the context. Input is read in `PreUpdate` with crossterm's `poll` and a timeout of
zero, so it never blocks a frame, and your systems in `Update` see this frame's keys.
And the context stays installed for the rest of the app's life; what takes the
terminal and gives it back is the *session* inside it. Ending the session, on
`AppExit` or with `CrosstermContext::suspend`, turns the modes off, leaves the
alternate screen, shows the cursor and leaves raw mode, in that order. `resume` starts
a new session, which is how a program lends the terminal to an editor for a moment.

![The systems of bevy_ratatui in one app: the terminal is taken in PreStartup, input becomes messages in PreUpdate, your systems react and draw, and an AppExit makes Last end the session, which gives the terminal back.](../images/ch15-bevy-ratatui.svg)

### Keys

`EventPlugin` writes a `KeyMessage` for every key event, a wrapper around crossterm's
`KeyEvent` with its `code`, `modifiers` and `kind`. A system reads them with a
`MessageReader` like any other message (Volume 1, Chapter 7):

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard/pace.rs:handle_keys}}
```

The check on `kind` is not decoration. By default `TerminalContextPlugin` asks the
terminal for the kitty keyboard protocol, an extension that kitty, WezTerm, foot,
Ghostty and a growing number of terminals implement. Where it is active, the terminal
reports releases and repeats as separate events, and a handler that ignores `kind`
toggles the pause twice for every press of the space bar. Where it is not, only
presses arrive, so the bug hides on the machine where you wrote the code.

Ctrl+C deserves a word. In raw mode it does not raise SIGINT; it arrives as a key, and
`EventPlugin` turns it into `AppExit::Success`, so the usual way to stop a terminal
program keeps working (`EventPlugin { control_c_interrupt: false }`, set in the group
with `TerminalPlugins.set(...)`, turns that off).

`TerminalPlugins` also forwards every key to Bevy's own input types. Its
`TerminalKeysPlugin` turns keys into Bevy's `KeyboardInput` messages in the same
update, so `Res<ButtonInput<KeyCode>>` works as in a window, and it adds Bevy's
`InputPlugin` when the app is finished, since `MinimalPlugins` has none. Terminals
without the kitty protocol never report releases, so the plugin releases a key itself,
by default in the next update (`ReleaseKey::Immediate`). `just_pressed` behaves as you
expect; `pressed`, which asks whether a key is held, turns off and on between the
terminal's repeats of a held key, so act on presses. And a `KeyCode` names a physical
key, which the plugin can only infer, from a US layout: `+` arrives as
`KeyCode::Equal`, the key that carries it on a US keyboard, whatever the keyboard in
front of the terminal. This chapter's programs react to characters, which is what a
terminal reports, so they read `KeyMessage`s and switch the forwarding off with
`TerminalPlugins.build().disable::<TerminalKeysPlugin>()`, as the crate's own `kitty`
example does.

### Leaving the terminal as you found it

All of the following was checked in a pseudo-terminal, with this chapter's programs
and a few small test programs, by inspecting the bytes written and the terminal
driver's mode afterwards:

- **A normal exit.** Q writes `AppExit`, and `TerminalContextPlugin` ends the session
  in `Last` of the same update, which restores the terminal; later output appears on
  the normal screen.
- **A panic.** The panic hook that the session installed restores the terminal before
  the message is printed, so you can read it; the exit code is 101.
- **No terminal at all.** In a CI job, with standard output in a pipe, the setup refuses
  before it touches anything ("stdout is not a terminal: run the app without
  redirecting stdout"), and Bevy's default error handler panics: exit code 101, and not
  a byte in the pipe.
- **Signals.** SIGTERM (`kill`, `systemctl stop`) and SIGHUP (a closed SSH connection)
  end the process without running any `Drop` or hook, and leave the terminal in raw
  mode on the alternate screen.

The last case needs a handler. Bevy has one: `TerminalCtrlCHandlerPlugin`, part of
`DefaultPlugins` but not of `MinimalPlugins`, installs a handler with the `ctrlc` crate
and turns the signal into `AppExit` with exit code 130. By default `ctrlc` catches only
SIGINT, which in raw mode is not what Ctrl+C sends. Its `termination` feature adds
SIGTERM and SIGHUP, and because Cargo merges the features that every package in a
build asks for, a single line in your manifest gives Bevy's handler the feature too:

```toml
{{#include ../../code/crates/ch15-terminal/Cargo.toml:ctrlc}}
```

With the plugin and the feature, SIGTERM, SIGHUP and SIGINT each ended the dashboard
with exit code 130, the terminal restored and the final report printed. SIGKILL cannot
be caught by anyone; after `kill -9`, type `reset`.

> [!NOTE]
> `bevy_ratatui` also has a `windowed` feature, which draws the same interface into a
> Bevy window, on the GPU through the `bevy_terminal_ratatui` crate, for machines that
> have a display. Features only decide what is compiled. An app chooses its backend by
> the plugin group it adds, `WindowedPlugins` with `DefaultPlugins` instead of
> `TerminalPlugins` with `MinimalPlugins`, and `RatatuiContext` draws through whichever
> context it finds, so one draw system serves both, and a binary built with both
> features can choose at run time.

## Two paces

The simulation and the dashboard want different rhythms. Volume 1's epidemic made one
`app.update()` one simulated day and ran flat out: 368 days in a tenth of a second.
Draw after every day and the screen flickers through the epidemic before you can read
it, while the run gets a fifth to a quarter slower (measured at the end of this
section). What you want is two independent paces: simulated days at a speed you choose,
and redraws at about ten per second of wall-clock time, whatever the speed.

### A day is a schedule

The first step is to stop equating an update with a day. The copy of Volume 1's model
in this chapter's crate (`code/crates/ch15-terminal/src/epidemic/`) changes one thing:
the systems of a day go into a schedule of their own.

```rust
{{#include ../../code/crates/ch15-terminal/src/epidemic/mod.rs:sim_day}}
```

Volume 1 configured its `SimSet` chain in `Update`; the copy configures it in `SimDay`,
and nothing runs `SimDay` by itself. That is the pattern of Bevy's own fixed timestep
(Volume 1, Chapter 9): `RunFixedMainLoop` runs the `FixedMain` schedule zero, one or
several times per frame, depending on how much time has accumulated. A batch program
gets Volume 1's behavior back with one system:

```rust
{{#include ../../code/crates/ch15-terminal/src/epidemic/mod.rs:one_day_per_update}}
```

The copy also leaves ending the run to the program. Volume 1's metrics plugin wrote
`AppExit` when nobody was infected any more, which is right for a batch run and wrong
for a dashboard: the user wants to look at the finished curve, and `AppExit` would make
`bevy_ratatui` give the terminal back. A test in `tests/library.rs` checks that the
copy still reproduces Volume 1's published run exactly: 368 days, a peak of 457
infected agents on day 84.

### The pace as data

The dashboard's driver is an exclusive system that runs as many days as the pace allows
in each update:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard/pace.rs:pace}}
```

`Pace` is plain data, in the spirit of the twin's `SimSpeed`: keys change it, the
driver obeys it, and a test could set it. The fraction of a day that does not fit into
this update is carried over, so 20 days per second at 50 updates per second becomes a
day every 2.5 updates on average, not zero. The cap on `elapsed` plays the role of
`Time<Virtual>`'s `max_delta`: the first update includes the terminal setup, and a
laptop that wakes from sleep should not simulate a hundred days at once.

### Redraws on the wall clock

The draw system runs ten times per second with a run condition from the chapter's
library crate:

```rust
{{#include ../../code/crates/ch15-terminal/src/lib.rs:wall_clock_interval}}
```

Bevy has `on_real_timer`, and in this program it would work. It reads `Time<Real>`,
and `Time<Real>` follows the wall clock when the app's clock is updated automatically.
It does not when the program drives time itself. Look at `time_system` in `bevy_time`:
under `TimeUpdateStrategy::FixedTimesteps(n)`, it advances `Time<Real>` by `n` fixed
timesteps, the same simulated amount as the other clocks. Volume 1's twin runs its
batch mode exactly that way, 7,200 steps of 0.5 s per update, so each update moves
"real" time forward by an hour while taking about 80 ms. A test in `tests/library.rs`
pins this down: after such an update, `Time<Real>::delta()` is 3,600 seconds. A
dashboard for the twin would redraw on every update under `on_real_timer`. `Instant`
measures what the person in front of the terminal experiences, under every clock
strategy.

### Updating the app yourself

The dashboard does not call `app.run()`. It drives the app with its own loop:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard.rs:run_until_exit}}
```

This is the loop of Volume 1's parameter sweep, with a sleep added so that each update
lasts at least one frame. The reason is the one Volume 1, Chapter 11 gave: `run()`
consumes the app, and this program wants to print its report from the World after the
loop. `bevy_ratatui` works in such a loop without changes, and the order of events is
worth knowing. The terminal is taken in the first `update()`, when `PreStartup` runs.
Input is read in every update. When a key or a signal writes `AppExit`, the same
update's `Last` schedule ends the session, so by the time `should_exit()` reports the
exit, the terminal is already back to normal and the report lands on the shell's
screen.

Two things are now your responsibility. The loop must check `should_exit()`, or Q and
Ctrl+C write their `AppExit` into the void and nothing stops the program. And a loop
that ends for its own reasons (a batch runner that reaches its simulated hour, for
example) never writes `AppExit`, so the session never ends: end it yourself with
`app.world_mut().resource_mut::<CrosstermContext>().suspend()` before you print. Both
were checked: with the suspension, the report appears on the shell's screen; without
it, the report is written to the alternate screen, in raw mode, and vanishes when the
context is finally dropped.

### What drawing costs

How much do redraws cost? The `--measure` option runs the epidemic flat out twice:
without drawing, and drawing after every simulated day into a `CrosstermBackend` that
writes into a byte counter. The backend produces the escape sequences it would send to
a terminal, so the counter sees what would cross an SSH connection:

```sh
cargo run -p ch15-terminal --example ch15_epidemic_dashboard -- --measure
```

```text
Simulated 368 days without drawing in 0.097 s (0.26 ms per day).
Drew the 88x26 dashboard after each day: 368 frames, 0.07 ms per frame.
Escape sequences: 2870 bytes for the first frame, 285 per frame after it (at most 1185).
Redrawing at a fixed rate costs, per second of wall-clock time:
   rate   drawing time   share of one core   output
    1 Hz       0.07 ms            0.01 %      0.3 kB/s
   10 Hz       0.68 ms            0.07 %      2.9 kB/s
   30 Hz       2.03 ms            0.20 %      8.6 kB/s
   60 Hz       4.06 ms            0.41 %     17.1 kB/s
```

These numbers come from the course's dev profile on the author's laptop. The byte
counts are the same in every run; the times are not: in repeated runs the simulation
took between 0.26 and 0.42 ms per day, and a frame 0.07 to 0.08 ms. On a wall-clock
budget, drawing is cheap: ten frames per second cost under a millisecond per second and
a few kilobytes per second of output. Tied to the simulation, it is not: drawing after
every day makes the run a fifth to a quarter slower and sends almost a megabyte per
second to the terminal, whose own work of parsing and painting is not even counted
here.

## Putting it together: the epidemic dashboard

The first program, `code/crates/ch15-terminal/examples/ch15_epidemic_dashboard.rs`
with its modules in the folder of the same name, puts Volume 1's SIR model behind a
live view: a chart of the three compartments, the numbers of the current day, the new
infections of the last weeks, an events pane, and keys to pause, step and change the
speed. Run it in a terminal:

```sh
cargo run -p ch15-terminal --example ch15_epidemic_dashboard
```

Here is the dashboard on day 100, two weeks after the peak, printed by the program
itself (the next section explains how):

```text
Day 100:
 SIR · 10000 agents · RandomWalk · p 0.25 · seed 42                 day 100 · 20 days/s
┌ Agents per compartment ──────────────────────────────┐┌ Day 100 ─────────────────────┐
│10000│▀▀▀▀▀▀▄▄▄▄▄▖                                    ││ susceptible   6104   61.0 %  │
│     │           ▝▀▀▀▄▄▄▖                             ││ infected       337    3.4 %  │
│     │                  ▀▀▀▚▄▄▖                       ││ recovered     3559   35.6 %  │
│     │                        ▝▀▀▚▄▄                  ││                              │
│     │                              ▀▀▀▄▄▄            ││ peak    457 on day 84        │
│     │                                    ▀▀▀▚        ││ attack rate   39.0 %         │
│     │                                                ││                              │
│5000 │                                                │└──────────────────────────────┘
│     │                                       ▗        │┌ New infections, last 30 days ┐
│     │                                 ▗▄▄▀▀▀▘        ││ ▂     ▅▁  ▄ ▄       ▃        │
│     │                           ▗▄▄▞▀▀▀              ││██▅▇█▂▆██ ▆█▆█   ▃   █        │
│     │                     ▗▄▄▛▀▀▀                    ││████████████████▇█▃ ██▄▇  ▁  ▃│
│     │              ▗▄▄▄▛▀▀▘                          ││████████████████████████▇██▆██│
│0    │▄▄▄▄▄▄▄▄▟▀▀▀▀▀▘▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀        ││██████████████████████████████│
│     └────────────────────────────────────────────────││██████████████████████████████│
│     0                       60               120 days││██████████████████████████████│
└──────────────────────────────────────────────────────┘└──────────────────────────────┘
┌ Events ──────────────────────────────────────────────────────────────────────────────┐
│ INFO  day 95: past the peak of 457 infected (day 84)                                 │
│                                                                                      │
│                                                                                      │
│                                                                                      │
└──────────────────────────────────────────────────────────────────────────────────────┘
 Space pause · N next day · + - speed · Q quit
```

In the terminal the three curves are blue, red and green; in the text you tell them
apart by their course. The susceptible agents fall from the top left, the recovered
agents climb from the bottom left, and the infected agents are the low line along the
bottom: at this scale, the peak of 457 agents on day 84 is a bump of one row. The
events pane has its first entry, and the sparkline shows the new infections easing
off.

### The view is a function of the World

Everything the dashboard shows comes from four resources, bundled into one system
parameter:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard/ui.rs:view}}
```

A `#[derive(SystemParam)]` struct gives a group of parameters a name and methods, as
the node editor's graph parameter did in Volume 1, Chapter 22. Here it also draws a
boundary: `render` is a method on the view, it receives a Ratatui `Frame`, and it
neither knows nor cares where the frame will go.

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard/ui.rs:render}}
```

`Layout::vertical` splits the screen into a header line, a body that takes whatever is
left, an events pane of six lines and a footer; `areas` returns the rectangles as an
array that destructures into names. The body splits again into the chart and a side
panel of 32 columns. Each piece is a small method. The chart builds three datasets
from the time series:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard/ui.rs:chart}}
```

A `Dataset` borrows its points, so the vectors live in the method and the chart is
rendered before they go out of scope; with 368 days the copying is negligible. The x
axis grows in steps of 60 days, so the curve uses the width of the chart instead of
being squeezed into the first fifth of a fixed two-year axis. A `Chart` draws its
legend only where it fits, and at 88 columns it does not; the side panel names the
colors anyway. The sparkline shows the new infections of the last days, one bar per
column:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard/ui.rs:sparkline}}
```

By default a `Sparkline` scales its bars to the largest value it shows. At the end of
the run, when a handful of agents are still infected, that would draw the last quiet
days as full bars; `max(busiest)` keeps the scale of the whole run, so quiet days look
quiet.

### The program and its modes

`main` chooses what the program does with its output, and every mode starts from the
same app:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard.rs:main}}
```

This is the composition root of Volume 1, Chapter 11 once more: the model plugins are
the same in every mode, and each mode adds a driver and a front end. The terminal mode
adds `bevy_ratatui`, the pace, the keys and the redraws:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard.rs:run_in_terminal}}
```

The `LogPlugin` lines are the subject of the next section. The draw system runs in
`PostUpdate`, after the update's days have been simulated and its log lines collected,
so each frame shows the state at the end of the update. When the user quits, the
terminal is already restored and `print_report` writes Volume 1's summary lines to the
shell; the day depends on when you press Q:

```text
Finished after 101 days (stopped before the end).
  peak: 457 infected agents (4.6 %) on day 84
  attack rate: 39.3 % of the population was infected
```

## Logs, pipes and scripts

A dashboard is for a person at a terminal. The same program also runs from scripts, in
CI jobs and as a service, with its output in a pipe or a file. It should notice, and
fall back to a plain report.

### Is anyone watching?

The standard library answers the question with `std::io::IsTerminal`. The epidemic
dashboard asks it about standard output:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard.rs:mode}}
```

Standard output, specifically: the frames go there, while crossterm takes raw mode
through standard input, or `/dev/tty` if that is not a terminal. `bevy_ratatui` asks
the same question before it starts a session and refuses when the answer is no, as the
section on leaving the terminal showed. The refusal keeps escape sequences out of the
file and the keyboard out of raw mode, but it ends the program with a panic, not with a
report: a program that checks nothing, run with `> run.log` from a shell, leaves a
panic message on the screen and an empty file. Checking standard output first gives a
pipe, a file, a CI job and a service the report, and a terminal the dashboard.
`--report` forces the report.

The report mode runs one day per update, as fast as possible, and prints a line every
30 days, which is what a log file or a CI job should show:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard.rs:run_report}}
```

```sh
cargo run -p ch15-terminal --example ch15_epidemic_dashboard | cat
```

```text
SIR on a 100x100 grid: 10000 agents (RandomWalk), p = 0.25, seed 42
day  30:  9390 susceptible,  227 infected,   383 recovered
day  60:  8013 susceptible,  369 infected,  1618 recovered
day  90:  6512 susceptible,  374 infected,  3114 recovered
...
day 360:  4013 susceptible,    2 infected,  5985 recovered
Finished after 368 days (no infected agents left).
  peak: 457 infected agents (4.6 %) on day 84
  attack rate: 59.9 % of the population was infected
```

The last three lines are the same `print_report` the dashboard calls after the user
quits, and the exit code is the same too: 0 for a run that ended normally, 130 after a
signal. A script that runs the program does not need to know which mode ran. Volume
1's numbers are all there: 368 days, 457 infected agents on day 84, 59.9 percent.

### Log lines

`MinimalPlugins` has no `LogPlugin`, so `info!` and `warn!` go nowhere in a headless
app unless you add it. Its formatter writes to standard error, which in a terminal is
the dashboard's screen. A line lands after the last cell Ratatui wrote and stays there,
because Ratatui redraws only cells that changed in *its* buffers; in a test with
`LogPlugin` and a counter on the screen, each log line sat on the dashboard until the
next one covered it.

The dashboard therefore logs into two places that are not the terminal. `LogPlugin`
has two hooks for that, both plain function pointers that receive the app. `fmt_layer`
replaces the formatter:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard/events.rs:log_file_layer}}
```

and `custom_layer` adds a `tracing` layer of your own, which here sends each message
into a channel:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard/events.rs:capture_struct}}
```

The layer runs on whatever thread logged the message, so it cannot touch the World.
Its other end is a resource, and a system moves the messages into `LogLines`, which the
events pane shows (the same pattern as Bevy's `log_layers_ecs` example, with
crossbeam's `Receiver`, which can be a resource, as in Volume 1, Chapter 13):

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard/events.rs:capture_layer}}
```

The messages themselves come from a system that watches the epidemic (past the peak,
over) and from the keys (paused, resumed, a new speed). In the report mode the same
`info!` calls go through the default `LogPlugin` to standard error, as in any batch
program. Two cautions. `LogPlugin` installs a process-wide subscriber, so only the
first app in a process may add it; the sweep in the next section keeps it out of its
worker apps. And the default formatter writes ANSI color codes even into files; set the
`NO_COLOR` environment variable when standard error goes to a log file.

### Frames without a terminal

The frame of the dashboard shown earlier was not copied from a screen. The program
printed it:

```sh
cargo run -p ch15-terminal --example ch15_epidemic_dashboard -- --frames 100
```

`--frames` builds the same app with a different front end: one day per update, and a
system in `PostUpdate` that draws the view into a `Terminal` with a `TestBackend` on
the days asked for, and prints the cells:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard/ui.rs:print_frames}}
```

`DashboardView::render` is called exactly as in the terminal mode; only the terminal
behind `draw` differs. (`TestBackend` implements `Display`, but it wraps every line in
quotes for assertion messages, so the crate has a small `buffer_to_text` that prints
just the cells.) Because the test backend's error type is `Infallible`,
`let Ok(frame) = ...` needs no error handling at all.

The same idea makes the dashboard testable. A test can run the model to day 84, draw
one frame into memory and look at the text:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_epidemic_dashboard/ui.rs:test}}
```

`SystemState` builds the system parameter from the World outside any system, so the
test calls the very `render` that the terminal mode uses. The test lives in the example,
and `test = true` in the example's `[[example]]` section of the manifest makes
`cargo test -p ch15-terminal` run it. A comparison with a whole reference frame, as
snapshot-testing tools do, is one step further; Exercise 4 takes it.

## A sweep with a monitor

The second program, `ch15_sweep_monitor`, is Volume 1, Chapter 11's parameter sweep
with a dashboard: forty runs of the epidemic, five infection probabilities times four
seeds times two kinds of mobility, each in an `App` of its own on a worker thread. The
dashboard has a row per run while it runs and the summary tables when all are done.

Volume 1's sweep already had the right shape for this. Its workers pulled job indices
from an atomic counter and returned their results through `join`; nothing left a
worker while it ran. A monitor needs a second path, from the workers to the main
thread, while they work: a channel, as in Volume 1, Chapter 13.

![Worker threads run one App per run and send progress messages through a channel; the monitor App on the main thread drains it each update and draws; Q sets a flag that the workers check between days.](../images/ch15-sweep-monitor.svg)

### Progress from the workers

Each worker's app gets one more resource, the sending end of the channel, and one more
system, which reports after every simulated day:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_sweep_monitor/sweep.rs:progress}}
```

`run_job` is Volume 1's `run_to_completion` with the reporting system and a
cancellation check:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_sweep_monitor/sweep.rs:run_job}}
```

The check sits between days, where stopping is clean: the worker leaves its loop,
drops its app, and returns what it finished. Stopping a thread from the outside is not
something Rust offers, and for good reasons; asking it to stop and letting it check is
the standard design, and an `AtomicBool` is the whole mechanism. The workers are
Volume 1's, with the channel and the flag added:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_sweep_monitor/sweep.rs:spawn_workers}}
```

Each worker owns a clone of the sender, and the original is dropped when
`spawn_workers` returns. The channel is disconnected once the last worker has finished
and dropped its clone, and a receiver that iterates over it with a plain `for` loop
then simply ends. The report mode relies on that:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_sweep_monitor/sweep.rs:report}}
```

### The monitor is an app that only displays

The terminal mode runs a second kind of Bevy app on the main thread, one that
simulates nothing. Its state is the sweep as the monitor knows it, a row per run:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_sweep_monitor/monitor.rs:sweep_state}}
```

and one system brings it up to date with whatever arrived since the last update.
`try_iter` never blocks, so a slow worker cannot stall the screen:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_sweep_monitor/monitor.rs:receive}}
```

This app has no reason to drive itself, so it uses the schedule runner the way the
crate's README does, at 30 updates per second, redrawing on each one; there is no
simulation to protect from the cost of drawing:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_sweep_monitor/monitor.rs:monitor_run}}
```

The program's `main` puts the pieces together. The workers start inside
`std::thread::scope`, the front end runs on the main thread while they work, and
`join` collects the summaries in job order, as in Volume 1:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_sweep_monitor.rs:main}}
```

The summary is printed after the scope, on the normal screen, in every mode. The
terminal mode cancels the workers when the monitor ends, however it ends; the report
mode waits for the channel to close. Without a terminal, the program prints this:

```sh
cargo run -p ch15-terminal --example ch15_sweep_monitor | cat
```

```text
 10 of 40 runs finished after 0.15 s
 20 of 40 runs finished after 0.19 s
 30 of 40 runs finished after 0.22 s
 40 of 40 runs finished after 0.24 s
Sweep: 40 runs on 14 workers in 0.25 s

Local contacts (random walk), mean of 4 seeds, 10000 agents:
     p   peak infected   peak day   duration   attack rate (min - max)
  0.10              22          4        112     1.3 % (0.8 - 2.0 %)
  0.15              39         40        173     3.7 % (2.3 - 5.9 %)
  0.20             102        170        366    19.3 % (15.7 - 22.0 %)
  0.25             312         96        319    50.4 % (47.8 - 53.2 %)
  0.30             580         61        281    68.9 % (61.6 - 73.7 %)

Well-mixed agents vs. the SIR equations (agents: runs with a major outbreak):
                          peak infected      peak day        attack rate
     p   R0   outbreaks   agents      ODE   agents   ODE   agents      ODE
  0.10  0.8      0 of 4        -       20        -     0        -    1.0 %
  0.15  1.2      3 of 4      187      164      105   133   29.7 %   32.1 %
  0.20  1.6      4 of 4      891      825       74    70   65.5 %   64.4 %
  0.25  2.0      4 of 4     1541     1544       52    48   79.9 %   79.7 %
  0.30  2.4      4 of 4     2190     2193       40    37   87.4 %   87.9 %
```

The numbers are Volume 1's to the last digit; the second table is laid out in 80
columns so that the dashboard can show the same text. The whole sweep takes about a
quarter of a second on fourteen cores, which leaves nothing to watch. `--scale 4` makes
every run a model with sixteen times as many agents on a grid four times as wide, at
the same density, and `--workers 4` gives the sweep the four cores of a Raspberry Pi.
Here is the monitor after twelve runs, about five seconds into the sweep:

```sh
cargo run -p ch15-terminal --example ch15_sweep_monitor -- --scale 4 --workers 4
```

```text
 Parameter sweep · 40 runs · 4 workers · 4.8 s
██████████████████████████       12 of 40 runs finished
┌ Runs ────────────────────────────────────────────────────────────────────────────────┐
│#  mobility    p    seed status       infected over time         peak attack          │
│11 random walk 0.20 3    done 517 d   ▇███▇▆▄▃▂▁▁▁▁▁▁▁▁          1735 23.6 %          │
│12 random walk 0.20 4    done 730 d   ▆███▇▅▄▄▃▂▂▁▁▁▁▁▁▁▁▁▁▁▁▁   1734 24.9 %          │
│13 random walk 0.25 1    w2  day 192  ▅███▇▅▄                                         │
│14 random walk 0.25 2    w3  day 100  ▅███                                            │
│15 random walk 0.25 3    w1  day 41   ▆█                                              │
│16 random walk 0.25 4    w0  day 0                                                    │
│17 random walk 0.30 1    queued                                                       │
│18 random walk 0.30 2    queued                                                       │
...
└──────────────────────────────────────────────────────────────────────────────────────┘
 Q stop and quit
```

The table follows the first unfinished run, and its running rows are yellow on the
screen. Each row's sparkline is a string built from the eight bar characters that
Ratatui's `symbols::bar` module provides, since a `Table` cell holds text, not widgets:

```rust
{{#include ../../code/crates/ch15-terminal/examples/ch15_sweep_monitor/monitor.rs:row_sparkline}}
```

The bigger grid shows something the default sweep hides. On the grid, an epidemic is a
front moving from cell to cell, and a grid four times as wide takes longer to cross:
runs 10 and 12 ($p = 0.20$) hit the safety limit of 730 days, where Volume 1's grid
needed a year on average. The well-mixed runs behave as before, with peaks sixteen
times as high, as the equations predict. In repeated runs on the author's laptop the
sweep took 14 to 26 seconds on four workers and 6 to 9 on fourteen, with about 0.5 GB
and 1.1 GB of memory.

## Over SSH and on a Raspberry Pi

SSH changes nothing in the program. The SSH server gives the session a
pseudo-terminal, so standard output is a terminal and the dashboard starts, with raw
mode and the alternate screen applied to that pseudo-terminal. A command started
directly, as in `ssh pi ./twin`, gets no pseudo-terminal and prints its report;
`ssh -t` requests one. Beyond that, what is known from how the pieces work:

- **Bandwidth is small:** a few hundred bytes per frame and a few kilobytes per second
  at ten frames per second, as measured above. The first frame and a full redraw after
  a resize are larger.
- **The size follows the window.** Ratatui checks the size on every draw and redraws
  everything when it changed; SSH forwards size changes, and `bevy_ratatui` reports
  them as `ResizeMessage`.
- **Characters need UTF-8.** Box drawing and block elements are Unicode. A multiplexer
  in between may look at the locale to decide whether to pass UTF-8 through, so give
  minimal systems a UTF-8 locale (`LANG=C.UTF-8`). Many fonts lack the Braille
  patterns, one more reason for quadrants. Ratatui's named colors are the sixteen basic
  ANSI colors, which every terminal has.
- **Keys make a round trip:** latency is the connection's round-trip time plus up to
  one redraw interval. In the first update, crossterm asks the terminal about the kitty
  protocol and waits up to two seconds for an answer; if the dashboard takes that long
  to appear, turn the protocol off with
  `TerminalPlugins.set(TerminalContextPlugin { enable_kitty_protocol: false })`.
- **Disconnects end the run, unless you detach.** A dropped connection sends SIGHUP,
  which ends the program cleanly with the `termination` feature. For long runs, use
  `tmux` or `screen`: the program keeps its pseudo-terminal when you detach, and the
  dashboard is there when you attach again. A multiplexer is a terminal of its own, so
  the keyboard features the program sees are the multiplexer's.
- **No terminal is fine too.** A systemd service gets the report mode, and
  `systemctl stop` sends SIGTERM, which ends the run with its report in the journal.

The programs were run in pseudo-terminals on macOS and, built for 64-bit ARM Linux, in
a Debian container, with identical reports and the same dashboard behavior. They were
not tried on Windows, where crossterm drives the console. A Raspberry Pi 4 or 5 runs the
same Linux binaries, only slower, which matters for the drawing budget of the section
"Two paces". This is `--measure` on a Raspberry Pi 4 Model B (4 GB, 1.8 GHz, 64-bit
Raspberry Pi OS trixie), with the course's dev profile, built in an arm64 Debian
container (`rust:1.99.1-bookworm`: a binary linked against bookworm's older C library
runs on trixie too) and copied over:

```text
Simulated 368 days without drawing in 0.835 s (2.27 ms per day).
Drew the 88x26 dashboard after each day: 368 frames, 0.60 ms per frame.
Escape sequences: 2870 bytes for the first frame, 285 per frame after it (at most 1185).
Redrawing at a fixed rate costs, per second of wall-clock time:
   rate   drawing time   share of one core   output
    1 Hz       0.60 ms            0.06 %      0.3 kB/s
   10 Hz       6.00 ms            0.60 %      2.9 kB/s
   30 Hz      18.01 ms            1.80 %      8.6 kB/s
   60 Hz      36.02 ms            3.60 %     17.1 kB/s
```

The byte counts are the laptop's to the byte: they depend on the dashboard, not on the
machine. The times are eight to nine times the laptop's: in ten runs the simulation took
2.23 to 2.32 ms per day and a frame 0.60 ms, against 0.26 to 0.29 and 0.07 on the
laptop the same day. The budget still holds, with ten frames per second at 0.6 % of
one core. Tied to the simulation, drawing makes the run a quarter slower, as on the
laptop, and sends about 100 kB/s instead of almost a megabyte, since the Pi makes fewer
frames per second. Half of the runs were started with a pseudo-terminal (`ssh -t`) and
half without, with the same times: `--measure` draws into its byte counter and never
into the terminal, so it measures the program, not the connection, and a local terminal
gives the same numbers.

## The twin, version 2

The twin's headless binary, `twin2-headless`, now behaves like this chapter's
programs. Started in a terminal, its batch mode shows the run as it happens; started
from a script, a CI job or a service, or with `--report`, it prints exactly the report
it printed before; and `--frames` prints the dashboard at chosen simulated hours as
text. The choice is the one the epidemic dashboard made, in
`code/crates/twin2-app/src/bin/twin2-headless.rs`:

```rust
{{#include ../../code/crates/twin2-app/src/bin/twin2-headless.rs:headless_output}}
```

The dashboard itself is a plugin in `twin2-app`'s library,
`code/crates/twin2-app/src/dashboard.rs`, so that other programs, such as those of the
Raspberry Pi in Chapter 16, can add it to their own apps:

```rust
{{#include ../../code/crates/twin2-app/src/dashboard.rs:twin_dashboard_plugin}}
```

Its view, `TwinDashboardView`, is a `SystemParam` over the twin's resources and
stations, like the epidemic's. It draws the seed, the simulated time and the speed
against real time, a progress gauge, Volume 1's station report with the bottleneck
marked, the line's KPIs, and a pane that Tab switches between the good parts per hour
and the recent failures. With `terminal: false` the plugin takes no terminal, which is
how the frames and the tests below are made.

### Keys write the run state

Keys do not change the twin directly. They become messages:

```rust
{{#include ../../code/crates/twin2-app/src/dashboard.rs:dashboard_actions}}
```

and one system applies them. Pausing writes the `RunState` component on the line entity
(Chapter 1), exactly as the window's pause button does; `SimState` follows it, and the
dashboard never writes `NextState<SimState>`. The step key sets `RunState::Running` and
notes the next full hour, and a second system pauses the line again when the run gets
there.

### Pacing a clock that is driven by hand

The batch mode updates the app itself with `TimeUpdateStrategy::FixedTimesteps`, an
hour of fixed steps per update in the plain report. An hour of today's twin takes about
a quarter of a second, too long for keys and redraws to wait, so under the dashboard
the plugin gives every update five simulated minutes:

```rust
{{#include ../../code/crates/twin2-app/src/dashboard.rs:pace_clock}}
```

Pausing needs nothing from the pacer, and that is worth a moment, because it was not
always so. Bevy fixes an update's time delta in `First`; a pause written during the
previous update reaches `SimState` only in this update's state transition, after the
delta is fixed, so the first paused update still runs a chunk of fixed steps, with the
simulation's systems switched off. In the first version of this dashboard, the twin's
KPIs took their time from Bevy's fixed clock, which moved on during those steps, and
the dashboard had to give a paused line no steps at all. Since Chapter 3, the twin's
time is its own `SimClock`, which only ticks that run advance, so such steps change
nothing. A clock driven by hand makes gaps of this kind visible, and a model that owns
its time removes them. A test pins the behavior:

```rust
{{#include ../../code/crates/twin2-app/tests/dashboard.rs:pause_test}}
```

The loop of the batch mode is the one from "Updating the app yourself", flat out while
the line runs and relaxed while it is paused, when there is nothing to simulate:

```rust
{{#include ../../code/crates/twin2-app/src/bin/twin2-headless.rs:run_dashboard}}
```

When the run reaches its target, the line pauses and the header says "finished" until
Q, Ctrl+C or a signal ends the dashboard. The binary then calls `release_terminal`,
which suspends the session if it is still active: a safety net for an exit that
`bevy_ratatui` did not see (one written in `Last` after its system ran, as the serve
mode's check for the end of the run can be). Then it prints what the report mode
prints. Its wall time runs until the target was reached, pauses included.

### The dashboard as text

Here is an eight-hour run with seed 42 after six simulated hours, printed by
`--frames`:

```sh
cargo run -p twin2-app --bin twin2-headless -- --hours 8 --frames 6
```

```text
Plant line1: Line 1 - pump housings, 5 stations, loaded in 0.02 s
After 6 h:
 Line 1 - pump housings · seed 42                              6.0 h · 15486x real time
███████████████████████████████████████6.0 of 8 h ████████████████
┌ Stations ────────────────────────────────────────────────────────────────────────────┐
│station  avail   perf   qual    OEE   util starved blocked fails status               │
│Saw      92.7%  60.6%  99.7%  56.0%  62.9%   0.0%   29.8%      5 Blocked              │
│Mill     88.8%  85.7%  98.5%  74.9%  84.6%   4.1%    0.0%      5 Working bottleneck   │
│Drill   100.0%  61.5% 100.0%  61.5%  69.1%  30.9%    0.0%      0 Working              │
│Wash    100.0%  48.1% 100.0%  48.1%  54.0%  46.0%    0.0%      0 Starved              │
│Inspect  99.6%  41.6%  96.4%  39.9%  46.8%  52.7%    0.0%      1 Working              │
└──────────────────────────────────────────────────────────────────────────────────────┘
┌ Line ──────────────────────────┐┌ Good parts per hour, last 6 h ─────────────────────┐
│ output     319 good, 18 scrap  ││█ ▆                                                 │
│ failures   11                  ││█▃█ ▇                                               │
│ throughput 53.2 parts/h        ││███ ██                                              │
│ lead time  8.7 min             ││███ ██                                              │
│ WIP        8 now, 8.21 avg     ││███ ██                                              │
│ line OEE   73.1 %              ││███▃██                                              │
│                                ││██████                                              │
│                                ││██████                                              │
│                                ││██████                                              │
│                                ││██████                                              │
│                                ││██████                                              │
└────────────────────────────────┘└────────────────────────────────────────────────────┘
 Space pause · N next hour · Tab failures · Q stop and report
Simulated 8 h (seed 42) in 1.84 s of wall time: 15647x real time
...
```

Mill is the bottleneck, as in Volume 1: the most utilized station, never blocked, with
Saw blocked behind it for almost a third of the time and the stations after it starved
more the farther they are. The run went on after the frame and printed its report;
because pacing in chunks of five minutes changes how often the app updates but not a
single fixed step, its CSV file is byte for byte the one the plain report mode writes
for the same seed.

Started with `--serve`, the binary shows the dashboard for the live twin as well; its
clock runs by itself there, so the plugin does not pace it and the step key does
nothing. Over SSH, start long runs inside `tmux`: a simulated year (`--hours 8760`)
takes about 34 minutes at the speed in the header. As a service, the binary
has no terminal and writes its report to the journal. Chapter 16 builds it for the
Raspberry Pi and runs it there.

## When not to use a terminal dashboard

A dashboard costs code and a terminal. Several situations do not need either:

- **Short runs.** A run that ends in a second or two needs its final report, nothing
  more. Volume 1's twin printed one for an eight-hour shift, and it was enough.
- **Output for other programs.** CSV and JSON files, as in Volume 1, Chapters 11 and
  27, and an exit code. A dashboard is for people.
- **Unattended services.** A service writes logs and reports where operators already
  look, the system journal or a metrics system; nobody watches its terminal, because
  it has none.
- **Several people watching one live twin.** A terminal has one viewer, or a few who
  share a `tmux` session. Remote clients over the Bevy Remote Protocol (Volume 1,
  Chapter 17) let any number of tools watch; Volume 3 adds replicated clients.
- **Rich plots or 3D.** Character cells cannot show a 3D line or a plot you can zoom.
  That is the windowed application's job, such as the twin's own view; Volume 3 builds
  a workbench around it.

And the crate itself? `bevy_ratatui` is small, and what it does you could do by hand:
a Ratatui `Terminal` in a resource, `crossterm::terminal::enable_raw_mode` and the
alternate screen in a startup system, a system that polls for events, and the
restoring in a `Drop`. The crate gets the details right (the order of cleanup with the
kitty protocol, bracketed paste and the mouse, the panic hook, Ctrl+C in raw mode, the
refusal without a terminal, the input forwarding), and a hand-built version would grow
to the same size. Volume 1's Appendix E also asks how a crate followed past Bevy
releases. `bevy_ratatui` lives in the Ratatui project's organization and has two
authors. Its first release for Bevy 0.20, 0.13.0, came four days after Bevy's; for
0.18 it took about five weeks, and for 0.19 almost three months. 0.14.0 followed eight
weeks after 0.13.0, still for Bevy 0.20, and reworked the API this chapter uses, with
a migration guide whose examples are compiled as tests. Should the crate lag again,
the fallback is the hand-built version just described, a few dozen lines, and the rest
of this chapter stays as it is.

## Common pitfalls

- **Acting on releases.** With the kitty protocol a key arrives twice; check
  `kind == KeyEventKind::Press`.
- **Starting the dashboard without a terminal.** `bevy_ratatui` refuses, and the
  program panics; check `stdout().is_terminal()` and fall back to a report.
- **Printing the report too early.** While the session is active, output goes to the
  alternate screen; suspend the `CrosstermContext` first in a loop that ends on its
  own.
- **A manual loop that ignores `should_exit()`.** Then Q, Ctrl+C and signals cannot
  stop it.
- **Log lines on the dashboard.** Route `LogPlugin`'s formatter to a file or a pane.
- **Redrawing per simulation step.** Redraw on wall-clock time, measured with
  `Instant`, not on updates and not on `Time<Real>` under a manual clock.
- **A model that takes its time from Bevy's clock.** Under a clock driven by hand, an
  update can run fixed steps while the model is paused; keep the model's time in its
  own data, as the twin's `SimClock` does (Chapter 3).

## Summary

- A full-screen terminal program takes the alternate screen and raw mode, which live
  outside the process and must be given back on every path out.
- Ratatui draws in immediate mode and sends only the cells that changed, which keeps
  redraws cheap, also over SSH.
- `bevy_ratatui` takes the terminal in `PreStartup`, turns input into `KeyMessage`s in
  `PreUpdate` and ends its session, giving the terminal back, in `Last` after an
  `AppExit`, or from a panic hook. `TerminalCtrlCHandlerPlugin` with `ctrlc`'s
  `termination` feature does the same for SIGTERM and SIGHUP.
- Separate the simulation's pace from the redraw rate: a schedule for one step that the
  program runs as often as it likes, and redraws on wall-clock time.
- A view that is a function of the World draws into the terminal, into memory for a
  test, or into text for a document.
- Fall back to a plain report when standard output is not a terminal, with the same
  final report and exit codes, and keep log lines off the dashboard.
- A monitor for parallel work is an app that only displays, fed through a channel, with
  a shared flag to stop the workers.

## Exercises

1. **Pause the sweep.** Add a key that pauses all workers and resumes them, and show
   the state in the monitor's header.
   *Hint:* a second `AtomicBool`, checked by each worker between days; a paused worker
   sleeps for a few milliseconds and checks again instead of spinning.
2. **Scroll the runs.** Let the arrow keys scroll the monitor's table, and return to
   following the first unfinished run when the user presses F.
   *Hint:* keep an `Option<usize>` offset in a resource; `None` means "follow". For
   highlighting a selected row, Ratatui has `TableState` and
   `Frame::render_stateful_widget`.
3. **Too small.** Make the epidemic dashboard show a one-line message instead of a
   squeezed layout when the terminal is smaller than 60 by 16 cells, and check it with
   `--frames 84 --size 50x12`.
   *Hint:* compare `frame.area()` with the minimum at the top of `render`.
4. **A snapshot test.** Save the frame of day 84 in a text file next to the example and
   make a test compare the whole frame with it.
   *Hint:* `include_str!` reads the file at compile time; produce it once with
   `--frames 84`, without the first line, and check the diff when a change to the
   layout is intended.
5. **Events from the workers.** Give the sweep monitor an events pane that shows a
   line whenever a run ends with an attack rate above 50 percent, logged with `info!`
   by the worker.
   *Hint:* `LogPlugin` is process-wide, so add it to the monitor app only; the workers'
   `info!` calls reach the same subscriber from their threads. Start the monitor app
   before the workers, so that nothing is logged before the subscriber exists.
