# Chapter 17 · Recording and Replay

> [!NOTE]
> **Sketch, 15 October 2026.** Part III, fifth chapter. Builds on Volume 1,
> Chapters 11 (headless runs, stepping an app by hand, CSV export), 14 (testing), 16
> (assets, the CSV sensor dataset), 19 (gizmo plots) and 23 (egui panels), and on
> Chapters 6 (the replay source), 13, 14 and 16 (the devices being recorded). Crates:
> `mcap`, `parquet`, `rerun` (the comparison). Bevy 0.20 status: none of these
> depends on Bevy; can be written now. Plan: Sections 8.5 and 8.7, Section 9.3
> (item 9), Section 9.5.

A plant does not repeat itself on request. The jam that stopped the line on Tuesday
night, the sensor that went silent for four seconds, the controller that sent two
commands in the wrong order: by the time you sit down to look, they are gone,
unless you recorded them.

Chapter 6 promised that a recording is just another source, and this chapter keeps
the promise. A *recorder* sits at the I/O boundary and writes every reading, command
and link change, with the device's timestamp, to a log file. A *replay source* reads
the file and feeds the same sensor entities, at the original pace, faster, or as fast
as the machine can go. The rest of the application cannot tell the difference. That
is what makes recordings useful: for debugging, for demonstrations, for regression
tests that run in `cargo test`, and for running the twin in shadow mode against real
plant data without being connected to the plant.

You will use two file formats, MCAP for recordings and Parquet for analysis, and
meet one honest comparison: if all you need is to look at recorded sensor data, a
dedicated viewer such as Rerun may serve you better than any Bevy application.

**In this chapter you will learn:**
- what to record so that a recording can be replayed: readings, commands, feedback,
  link states and configuration
- why a recording keeps two times, the device's and the application's
- how MCAP stores timestamped messages on channels, and when Parquet is the better file
- how to write logs from a recorder thread without slowing a frame
- how a replay source feeds Chapter 6's entities at the original timing or faster
- how to turn a recording into a regression test
- how to run shadow mode against recorded plant data
- when Rerun is the better tool

## What a recording contains

Record at the boundary: what the application *saw*, not what the model computed. The
model can always be computed again from its inputs; the plant's behavior on Tuesday
night cannot. Each entry names its signal and carries the value and its quality.
Commands go in with their feedback and their state changes, and link states go in as
they change, so a replay shows the same "lost" and "reconnecting" that the operator
saw. A header stores what the numbers mean: the tag map, the version of the message
crate, the application's version and its configuration. A recording without its tag
map is a pile of numbers.

Every entry keeps two times. The *device time* says when a value was true; the
*arrival time* says when the application learned it. Replaying by device time
reproduces the plant. Replaying by arrival time reproduces what the application
experienced, including late and out-of-order readings, which is often exactly the
condition under which a bug appeared. Chapter 6 kept the two apart for plots; here
they become the two ways to play a file back.

## MCAP

MCAP is a container format for timestamped messages. A file holds *channels* (a
topic name and a message encoding), *schemas* that describe the messages, and the
messages themselves, each with its channel and timestamps. Messages are grouped
into chunks, optionally compressed, and an index at the end of the file lets a
reader seek by time without scanning everything. It is the log format of Foxglove
and of ROS 2's recording tool, so your recordings open in existing viewers.

Plan:
- The `mcap` crate: `Writer` with `add_channel` and `write_to_known_channel`,
  `WriteOptions` for compression, `MessageStream` to read; reading a time range
  through the index (check the API).
- MCAP's two message timestamps (log time and publish time) and whether they carry
  arrival and device time (check their intended meaning).
- Channels: one per signal, or one per source with the signal in each message;
  existing viewers prefer the first (check).
- Encoding: `postcard` (compact, but only our programs can read it) against JSON with
  a schema (readable in viewers). Decide.
- The recorder on its own thread: a channel from the I/O boundary, the thread owns
  the file (Volume 1, Chapter 13); files rotated by size or time; finished cleanly on
  shutdown; what a crash leaves behind (check how to recover a file without its
  index).

## Parquet for analysis

Parquet is a columnar file format: each column is stored and compressed on its own,
so a question about one signal over a month reads only that column. It is what data
teams expect, and pandas, Polars, DuckDB and Spark read it directly. It is written in
row groups, though, which makes it a poor fit for appending one message at a time
from a live process. The division of labor follows: record in MCAP, and export to
Parquet when someone wants to analyze.

Plan:
- An export program: one table per value type, with columns for signal, device
  time, arrival time, value and quality.
- `parquet` through its Arrow writer (check the current path and the matching
  `arrow` version); file sizes compared with MCAP.

## Replay

The replay source reads the file and, at each step of the application, emits every
message whose time has been reached by a *replay clock*. Everything interesting is
in that clock. At the original timing, it follows the wall clock, scaled by a factor
(one, ten, a hundred). As fast as possible, it jumps from one message to the next,
and the application steps itself: the manual `app.update()` loop of Volume 1,
Chapter 11. Commands that the application issues during a replay go to a log, never
to a device, as Chapter 6's table of sources demands. Make that structural, not a
matter of discipline: a replay configuration contains no device sources at all.

Plan:
- Pausing and seeking: a timeline in an egui panel (Volume 1, Chapter 23), with the
  replayed signals as gizmo plots (Volume 1, Chapter 19); Volume 3, Chapter 2 later
  gives it a tab in the workbench. Seeking rebuilds the last value of every signal
  before the target time (periodic snapshots in the file, check the cost).
- Partial replay: some signals from the file, others from the simulation; the basis
  of shadow mode below.
- Small recordings loaded as assets (Volume 1, Chapter 16), large ones streamed from
  a task.

## Regression tests from recordings

When a bug shows up in the plant, record it, fix it, and keep the recording as a
test fixture. The test builds the application headless with the replay source,
steps it as fast as possible to the end of the file, and asserts on what matters:
the alarms raised, the commands sent, the KPIs within their bounds (Volume 1,
Chapter 14). The application's own outputs can be recorded too, as a second log,
and compared with the outputs of the fixed version. Such a test is only as
deterministic as the application: seeded streams (Chapter 2) and reproducible
physics (Chapter 11) carry over.

Plan:
- Trimming a recording to the interesting window; fixture size and where large
  files live (check the repository's policy).
- When the model changes on purpose, expected outputs are regenerated deliberately
  and reviewed, never silently.

## Shadow mode with recorded data

Shadow mode (Chapter 6) runs the twin next to the plant, fed by the plant's real
inputs, and compares what the twin predicts with what the plant measures. With a
recording, you can do it before anyone lets you near the plant network. Replay a day
of the line's inputs (parts entering the first station, the stations' states) into
the twin, let the model predict the rest (when each part reaches the end of each
belt), and compare with the recorded light barriers at the same device time. The
difference is the twin's error: a drift in transit times, a station slower than its
configuration claims.

Plan:
- Which signals drive the model and which are only compared: a property in the tag
  map.
- Residuals per signal, plotted with gizmos (Volume 1, Chapter 19) next to the
  replay timeline.
- Calibrating the model from measured transit times, as the discrete and physical
  modes calibrate each other (Chapter 20).

## Rerun, and when not to use Bevy

Rerun is an SDK and a viewer for timestamped, multimodal data. Any program logs
scalars, images, point clouds and transforms to entity paths on timelines, and the
viewer shows them with scrubbing, plots and 3D views. For a team that wants to look
at recorded sensor data, Rerun does out of the box what this part of the book builds
by hand. The question is what else you need.

| Need | Bevy application | Rerun |
|---|---|---|
| Look at recorded signals over time | build it (gizmo plots, an egui timeline) | built in |
| A model that reacts to the data (shadow mode, what-if runs) | yes | no, it is a viewer |
| Operator actions and commands to devices | yes | no |
| Views specific to your domain (the line, a schematic) | yes | limited (check) |
| Time to the first useful view | days | minutes |

Plan:
- `rerun`'s `RecordingStreamBuilder`, `log` with the `Scalars` archetype, timelines,
  `.rrd` files.
- The Bevy application logging to Rerun as one more sink next to MCAP.
- Whether Rerun's viewer opens MCAP files directly (check).

## The example

Plan:
- `ch17_record` (headless): Chapter 6's cell with simulated imperfections runs for
  ten simulated minutes and records to MCAP, including a sensor dropout and a
  command timeout.
- `ch17_replay` (headless): replays the file at 1x, 10x and as fast as possible, and
  checks that the readings and quality changes match the recording run.
- `ch17_to_parquet` (headless): exports the recording to Parquet.
- `ch17_replay_panel` (window): Chapter 6's panel with an egui timeline (play,
  pause, speed, seek) and gizmo plots of the replayed signals.
- `ch17_rerun` (headless): logs the same recording to Rerun.
- A regression test in the chapter's crate, with a small recorded fixture.

## The twin, version 2

Plan:
- In `twin2-signals`: the recorder and the replay source (plan Sections 9.3, item 9,
  and 9.5). Recordings of the twin's own runs as fixtures for `twin2-core`; from the
  nodes and the Pi (Chapters 14 and 16) for shadow mode; of Chapter 19's sessions.

## When not to record this way

Plan:
- You only look at data: Rerun or Foxglove. A few values for a report: CSV, as in
  Volume 1, Chapter 11.
- Years of plant data: a historian or a time-series database; this recorder is for
  sessions, not archives.

> [!IMPORTANT]
> **Open questions.** Choose the message encoding and the channel layout in MCAP
> after opening a test file in Foxglove and in Rerun. Check the intended meaning of
> MCAP's two timestamps, the `mcap` crate's API for reading a time range, and how to
> recover a file whose writer crashed. `parquet` and `arrow` release often (59.x
> today); pin them together. Check whether Rerun's viewer reads MCAP. Decide where
> recorded fixtures live. Risk: Rerun's API changes between releases, so keep its
> section short and its example small.
