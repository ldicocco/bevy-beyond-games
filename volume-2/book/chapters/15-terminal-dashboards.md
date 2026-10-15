# Chapter 15 · Terminal Dashboards

> [!NOTE]
> **Sketch, 15 October 2026.** Part III, third chapter. Builds on Volume 1, Chapters 11
> (headless simulation and parameter sweeps) and 27 (the twin's headless batch
> runner); used again in Chapter 16 (the headless twin on a Raspberry Pi). Crates:
> `bevy_ratatui`, with `ratatui` and `crossterm`. Bevy 0.20 status: `bevy_ratatui`
> 0.13.0 supports 0.20 (12 October); can be written now. Plan: Sections 5.1, 8.6, 9.2
> and 10.

Volume 1's twin has a headless binary that simulates an eight-hour shift in well
under a second and then prints a report. For that run, a report is exactly right. Now
start a simulated year, or a sweep over hundreds of seeds, on a build server or on a
Raspberry Pi next to the line, and you see nothing until it ends: no progress, no
sign of which station has become the bottleneck, no way to stop a run that has
clearly gone wrong except killing it. You want a live view, but there is no window,
no GPU and no desktop session, only an SSH connection.

That is why a chapter about the terminal sits in a part about sensors and actuators.
The Raspberry Pi of Chapter 16 runs in a control cabinet without a screen, and you
reach it over SSH; a long batch run on a build server is no different. Both need a
view without a window, and this chapter builds it before the Pi needs it.

A terminal is a display too: a grid of character cells with colors, redrawn many
times a second. Full-screen terminal programs such as `top` have used it for decades.
Ratatui is the Rust library for such interfaces: you lay out widgets (tables, gauges,
sparklines, charts) in a frame, and it draws the frame to the terminal.
`bevy_ratatui` lets a Bevy application own that frame. Bevy runs the loop, your
systems draw, and key presses arrive as messages.

Nothing about the ECS changes. The dashboard is one more view of the same World, like
the 3D view and the BSN dashboard of Volume 1's twin, and it reads the same KPIs
through the same queries. What changes is the budget: character cells instead of
pixels, a few redraws per second instead of sixty, and a terminal that may not be
there at all when the run is started from a script.

**In this chapter you will learn:**
- when a terminal dashboard beats a final report, a window or a web page
- how `bevy_ratatui` runs Ratatui inside a Bevy app built on `MinimalPlugins`
- how to draw tables, gauges and sparklines from components and resources
- how to keep the simulation's pace independent of the dashboard's redraw rate
- how to handle keys, log output and runs without a terminal
- how to run a dashboard on a server or a Raspberry Pi over SSH

## A view made of characters

Ratatui works in immediate mode, like gizmos (Volume 1, Chapter 19): every draw
rebuilds the whole frame from the current state. Behind the scenes it keeps the
previous frame's buffer, compares the two, and writes only the cells that changed, so
a dashboard that redraws ten times a second sends little over a slow SSH link. For a
Bevy developer this is the comfortable case: a draw system reads queries and
resources and describes the screen, and there is no widget state to keep in sync
with the World.

## bevy_ratatui

Plan:
- Setup from the README: `MinimalPlugins` with
  `ScheduleRunnerPlugin::run_loop(frame_time)`, plus `RatatuiPlugins::default()`;
  a draw system takes `ResMut<RatatuiContext>` and calls `context.draw(|frame| ...)`.
- Input: crossterm key events as `KeyMessage`, read with a `MessageReader`; or
  `enable_input_forwarding`, which maps them to Bevy's own input messages.
- Terminal setup and restore, including after a panic (check what the crate does).
- The `windowed` feature renders the same interface in a window, for machines that
  have one (mention only).

## Two paces

The simulation and the dashboard want different rhythms. Volume 1's batch runner
drives the app itself, calling `app.update()` in a loop, with one simulated hour of
fixed steps per update. A dashboard wants about ten redraws per second of *wall*
time, whatever the simulation speed. Tie the two together and a fast run redraws
far too often, or a slow one too rarely.

Plan:
- Decouple them: run the simulation's fixed steps as before, and draw only when
  enough wall time has passed, with a run condition on real time.
- Check how `bevy_ratatui` behaves when the program calls `app.update()` itself
  instead of running the schedule runner.
- Measure the share of time spent drawing at several redraw rates.

## Widgets for a batch run

Plan:
- A header: seed, simulated time, speed factor relative to real time.
- A `Gauge` for progress, a `Table` with Volume 1's station report (availability,
  performance, quality, OEE, utilization, starved, blocked, failures), the bottleneck
  row highlighted.
- A `Sparkline` of hourly throughput and a pane with recent failures.
- Keys: pause, single step, abort with a report, toggle panes.

## Sweeps

Plan:
- Volume 1, Chapter 11 ran forty experiments on worker threads, one `App` each. The
  dashboard is the main thread's own `App`, fed with progress messages through a
  channel (Volume 1, Chapter 13): one row per run, a summary table when all are done.

## Logs, pipes and scripts

Plan:
- Log lines written to the terminal tear the dashboard: send them to a file or show
  them in a pane (check how Bevy's log output and `bevy_ratatui` interact).
- When standard output is not a terminal (a pipe, a CI job, a scheduled run), fall
  back to Volume 1's plain report; `std::io::IsTerminal` tells which.
- Exit codes and the final report stay the same in both modes, so scripts do not
  care which one ran.

## The example

Plan:
- `ch15_epidemic_dashboard` (terminal): Volume 1's SIR model with a live chart of the
  three compartments, the current day, and keys to pause and step.
- `ch15_sweep_monitor` (terminal): the forty-run sweep of Volume 1, Chapter 11 with a
  row per run and the summary table at the end.

## The twin, version 2

Plan:
- Plan, Section 9.2: headless batch runs that print a report get a terminal
  dashboard. `twin2-app`'s headless binary shows it when started in a terminal and
  prints the report otherwise.
- The same binary on the Raspberry Pi next to the line (Chapter 16), watched over
  SSH; `tmux` or `screen` to detach from a long run and come back to it.

## When not to use a terminal dashboard

Plan:
- Short runs: the final report is enough.
- Output for other programs: CSV or JSON files, as in Volume 1.
- Several people watching one live twin: BRP clients (Volume 1, Chapter 17);
  replicated clients follow in Volume 3, Chapter 14.
- Rich plots or 3D: a windowed application, such as the twin's own view; Volume 3,
  Chapter 2 adds a workbench.

> [!IMPORTANT]
> **Open questions.** Verify the 0.13 API against the README's shapes above, and
> check: terminal restore after a panic, how Bevy's log output is handled, input
> forwarding, and use with a program that calls `app.update()` itself. Test over SSH
> from macOS, Linux and Windows terminals, and on a Raspberry Pi. Risk: low; the crate
> is released for 0.20. If a later release breaks, Ratatui can be driven directly
> from a system, at the cost of terminal setup code. No fallback needed in plan,
> Section 10.
