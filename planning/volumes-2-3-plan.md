# Volumes 2 and 3 (ecosystem crates): analysis and plan

Planning notes for the volumes that follow Volume 1, dedicated to crates from the Bevy
ecosystem: **Volume 2, *Simulation, Physics and Devices***, and **Volume 3,
*Engineering Tools and Visualization*** (decision 28). They were planned as one volume
until 15 October 2026. Not part of the book build
(`tools/build_book.py` reads only the volumes' `book/src/`).

**Snapshot: 12 October 2026**, four days after the Bevy 0.20.0 release, **refreshed
on 15, 16, 19, 20, 22 and 23 October 2026**. Crate versions and Bevy support change weekly at this
point in the release cycle; Appendix B explains how the data was collected so it can be
refreshed before any decision, and Appendix C lists what each refresh changed. **Decisions
registered on 15 October 2026** are in Section 2; the rest of the document follows
them. Chapter numbers are per volume: "Volume 2, Chapter 6", or in tables "Vol. 2: 6".

## Contents

1. [Summary](#1-summary)
2. [Decisions](#2-decisions)
3. [How Volume 1 relates to the ecosystem](#3-how-volume-1-relates-to-the-ecosystem)
4. [Organizing ideas for Volumes 2 and 3](#4-organizing-ideas-for-volumes-2-and-3)
5. [Candidate crates](#5-candidate-crates)
6. [Table of contents](#6-table-of-contents)
7. [Avian across both volumes](#7-avian-across-both-volumes)
8. [Sensors and actuators](#8-sensors-and-actuators)
9. [The twin, version 2](#9-the-twin-version-2)
10. [Versions and publishing](#10-versions-and-publishing)
11. [The pan-orbit camera](#11-the-pan-orbit-camera)
12. [Notes for Volume 1](#12-notes-for-volume-1)
13. [Open decisions](#13-open-decisions)
- [Appendix A. Survey data](#appendix-a-survey-data)
- [Appendix B. Method](#appendix-b-method)
- [Appendix C. Refresh log](#appendix-c-refresh-log)

---

## 1. Summary

- **Two volumes** (decision 28). The plan grew to 34 chapters, about 800 pages at
  Volume 1's density (28 chapters in 674 pages), so it is split. **Volume 2,
  *Simulation, Physics and Devices*** (20 chapters) comes first; **Volume 3,
  *Engineering Tools and Visualization*** (16 chapters) builds on it and on its twin.
  Every planned chapter stays (Section 6).
- **Volume 1 is almost entirely first-party.** The only third-party Bevy crates are
  `bevy_egui` and `egui_plot` (Chapter 23, crate `code/crates/egui-tools`).
- **Volume 1 hand-builds simple versions of several things that ecosystem crates do
  in full**, or points to a crate without using it: per-agent random streams, the
  tokio bridge, the reflection inspector, asset loaders, the node editor, the input
  mapping of the pan-orbit camera, file dialogs. Each of those places is a natural
  chapter of Volume 2 or 3.
- **Organizing principle:** a chapter starts from the Volume 1 chapter where the
  reader built the mechanism, then introduces the crate: what it adds, how it works,
  and when the hand-built version is enough. Volume 3 follows it throughout; Volume 2
  adds a second idea, from a simulated plant to a connected one (Section 4).
- **Decisions (Section 2):** Volume 2 targets Bevy 0.20, with a cutoff in mid-January
  2027, and Volume 3 stays on 0.20 with a cutoff in spring 2027; physics is Avian, with a role well beyond one chapter; vector graphics use
  lyon, with SVG symbols tessellated by it too, since Vello had no 0.20 release, and
  Volume 3, Chapter 9 draws them with `bevy_vello` 0.15 as well since 7 December
  (decisions 3, 42 and 46); the scope covers every candidate chapter, in two volumes;
  Volume 2's capstone builds a new version of Volume 1's twin that uses the
  ecosystem, leaving Volume 1's code unchanged, and Volume 3's capstone extends it;
  sensors and actuators, on Raspberry Pi and ESP32 boards, are Volume 2's main theme.
- **Volume 2** (Section 6.1), four parts: foundations (data formats, randomness,
  saving, rules, async, the signal model), physics with Avian (six chapters), sensors
  and actuators (protocols, ESP32, terminal dashboards, Raspberry Pi, recording,
  robots), and closing the loop (virtual commissioning, the capstone).
- **Volume 3** (Section 6.2), three parts: building tools (inspector, workbench, node
  graphs, cameras, input, developer tooling), geometry and visualization (CAD
  geometry, lyon, SVG symbols and annotations, outlines, large worlds, particles, realistic views and
  splats), and several users
  with a capstone.
- **Sensors and actuators** (Section 8): simulated and real ones share one signal
  model in the ECS, with the device, the simulation or a recording as
  interchangeable sources. ESP32 boards are the sensor and actuator nodes, Raspberry
  Pis the gateways and edge computers, and the desktop runs the twin. Bevy stays
  supervisory: real-time control and safety stay in the controllers.
- **The capstones** (Section 9). Volume 2's "twin, version 2" replaces what Volume 1's
  twin built by hand in its model, refactors its structure for physics, saving,
  external control and, later, several users, and runs in a discrete and a physical
  mode; it keeps Volume 1's interface. Volume 3's capstone, "the twin as an
  engineering tool", gives it a workbench, a schematic view and several operators.
- **Readiness on 22 October:** Avian 0.8, its release for Bevy 0.20, came out on 20
  October. Volume 2's physics chapters, its Chapter 19 and Volume 3's Chapters 6 and 7,
  written on the merge commit of its port, build the release since that day, rerun
  against it (Section 7.3, Appendix C). Volume 2 waited for Copper, for Chapter 18's
  Copper section only: Chapter 18 was written on 23 October up to that section, with
  Zenoh and ROS 2, and the section on 29 November on Copper's default branch, which
  moved to Bevy 0.20 on 25 November; on 10 December the section moved to Copper 1.4.0,
  the first release with the port, of 9 December (decision 45; Appendix C). Chapter 12, written on 22 October with track-guided
  vehicles and the twin's tote carriers, waited for a navigation crate for its
  free-navigation section; `bevy_landmass` 0.13.0 and the Recast crates came on 26 and
  27 October, and the section was written on 27 October (Appendix C). Its other
  crates are released or do not depend on Bevy. In
  Volume 3, `bevy-inspector-egui` and `bevy_mod_debugdump` were released on 17
  October, and Chapters 1 and 6 were written on 19 October; so were Chapter 7, with
  its fallback loaders over `stl_io` and `tobj` since the CAD-format crates have no
  0.20 work, and Chapter 12, on `bevy_hanabi`'s merged but unreleased port (on a later
  commit of its main, with the first fixes, since 25 October; on Hanabi's release,
  0.20.0 of 1 November, since 2 November).
  `bevy_panorbit_camera` 0.36.0 was released for 0.20 on 20 October, and Chapter 4's
  comparison now runs on it. On 21 October lightyear 0.31.0 and `bevy_ecs_tilemap`
  0.20.0 followed; Chapter 15 and Chapter 11's tilemap section were written on 22
  October, and so was Chapter 10 up to its outlines (Appendix C). `bevy_gaussian_splatting`
  9.0.0 followed on 25 October, and Chapter 13's scanned hall was written the same day.
  `bevy_obj` 0.20.0 followed that evening, and on 26 October Chapter 7 ran it next to
  its own loader; `bevy_fluent` 0.16.0 followed on 26 October, and on 27 October
  Chapter 2 ran it next to its own loader too. `bevy_mod_outline` 0.14.0 followed on 7
  November and `bevy_prototype_lyon` 0.18.0 on 10 November; on 12 November Chapter 10's
  outline section and Chapter 8 were written, with the twin's outlines behind a feature
  (Appendix C).
  Still without a release: Vello (no 0.20 work at all until 0.15.0 on 7 December), `bevy_stl`, `big_space` and
  `bevy_slippy_tiles`.
  Each waiting chapter has a fallback (Section 10). **On 12 November** the author decided
  to stop waiting for Vello (decision 42): Chapter 9 became *Symbols and Annotations*,
  written that day with a loader of its own over `usvg` and lyon's tessellator, text as
  outlines, and `resvg`. `bevy_vello` 0.15.0 for Bevy 0.20 came on 7 December, and the
  author chose to add it to Chapter 9 beside the meshes, the schematic unchanged
  (decision 46, Appendix C).
- **Volume 2's preliminary edition (16 October):** Chapters 1–6 and 13–17 are written,
  with their code in `volume-2/code/` and the twin's version 2 built piece by piece in
  the `twin2-*` crates. **On 19 October** Chapters 7 to 11 followed, against Avian's
  merged port: the twin got its physical mode (`--physical`), its robot cell, sensors
  from spatial queries with a watch for jams, physics state in its scenarios, and a
  discrete model of the robot cell calibrated from the physical mode. Chapter 19
  followed the same day: OpenPLC Runtime 4 and the ESP32's control logic in the loop
  run the twin's robot cell, and a suite of faults on purpose checks them. **On 22
  October** the twin's last two refactorings were finished, the view split into a
  plugin group (7) and the line-wide state on the line entity (10), with the scenario
  format 2; all twelve are now done (Section 9.3). Chapter 12 was written that day, and
  **on 23 October** Chapter 18, each up to the section whose crate has no 0.20 release.
  **On 25 October** Chapter 20, the capstone, in a preliminary version before the cutoff
  (decision 35): the assembled twin, refactorings 7 and 10, `twin2-compare` (the
  complete twin against Volume 1's, and the two modes against each other), a profile
  that made the discrete mode twice as fast, and the twin's release 0.1.0 for Volume 3,
  tagged `volume-2-twin-0.1.0` (decision 36; Appendix C). **On 27 October** Chapter 12's
  last section: mobile robots on a navigation mesh, built by Recast from the hall's
  Avian colliders, with `bevy_landmass` planning and steering (Appendix C).
- **Volume 3's preliminary edition (16 October):** Chapters 2 to 5 are written,
  with their crates in `volume-3/code/`, and Chapters 1, 6, 7 and 12 followed on 19
  October;
  the order in which the other chapters are written, from a crate survey of the same
  day, is Section 10.1. Chapter 5's trial
  chose `bevy_enhanced_input` for input actions (decision 5); Chapter 4 gives the
  built-in camera touch input and, since 20 October, puts the same bench and scripted
  gestures under `bevy_panorbit_camera` 0.36.0 (`ch04_turntable`,
  `ch04_turntable_trace`). On 22 October Chapter 15 followed, whose trial chose
  `bevy_replicon` with renet2 for the twin (decision 4), Chapter 11 up to its crates
  without a release, and Chapter 10 up to its outline section, highlighting with gizmos
  and materials and measuring mesh against collider picking on Chapter 7's models.
  **On 25 October** the twin's pieces of the written chapters were built on the tag
  `volume-2-twin-0.1.0`, in a workspace of their own, `volume-3/code/twin/` (decision
  38): `twin2-commands` (one command layer, new), `twin2-viz-extras`, `twin2-workbench`,
  `twin2-net` and `twin2-studio`, 10,339 lines and 21 tests. The tool runs Volume 2's
  twin unchanged: its headless run writes `twin2-headless`'s hourly CSV byte for byte
  (Appendix C). **On 26 October** Chapter 16, the capstone, in a preliminary version
  before the cutoff (decision 39), with the recording view on a timeline, a measured
  balance of hand-built against crate (lines, crates, build time, binary size, frame
  time, days to 0.20) and a walkthrough (Appendix C). The same day, at the author's
  request, a new Chapter 14, *Real-Time Ray Tracing: A Preview*: Solari's real-time
  lighting with MetalFX ray reconstruction on Bevy at the head of its pull request
  #26306, in a workspace of its own, on Bevy's Solari demo room and Chapter 13's hall;
  Multi-User Tools and the capstone became Chapters 15 and 16 (decision 40).
- **What is left** (Section 10.2): no chapter is a sketch any more (Volume 3's 9 was
  written on 12 November, decision 42), and both
  capstones, Volume 2's Chapter 20 and Volume 3's Chapter 16, are preliminary. Volume 2's
  Chapter 18 and Volume 3's Chapter 11 are partly written, each waiting for a crate in
  one or two sections; Volume 3's Chapter 14 is a preview on an unreleased Bevy. Ready:
  18 of Volume 2's 20 chapters (three with Draft boxes for runs on real hardware) and 13
  of Volume 3's 16. Of Volume 3's twin pieces, the optional ones wait, but for the
  particles, the outlines and the schematic, built on 2 and 12 November behind features
  (the schematic without Vello, decision 42).
- **Realistic rendering (decision 32, 23 October):** Volume 3's Chapter 13 became
  *Realistic Views*, written the same day up to its scans: two looks of one world on
  render layers, physical light and exposure, Bevy's atmosphere with a sun placed by
  NOAA's solar position, plant materials, measured costs, and path-traced stills with
  Solari on the Mac. Real-time ray tracing, DLSS and the game technologies go to a
  Volume 4, whose questions are open decision 33 (`realistic-rendering-proposal.md`).
- **The pan-orbit camera:** Bevy 0.20's built-in `PanOrbitCamera` is an upstreamed
  `bevy_editor_cam`, not `bevy_panorbit_camera`. They share a type name but differ in
  model and features; the built-in one ships with no input mapping at all. For the cube
  simulator, staying with `bevy_panorbit_camera` is the better choice, and its 0.20
  release, 0.36.0, came out on 20 October (Section 11).
- **Volume 1 is revised with Volumes 2 and 3 in mind** (Section 12): the series
  framing, forward references, Appendix E and the final `bevy_egui` release.

## 2. Decisions

Registered on 15 October 2026. Decisions 1 to 7 keep the numbers of the open
decisions they close; 11 and 12 are directions given later the same day, and 13 to 17
settle questions those directions raised. 8, 9 and 18 to 27 accept the suggestions
the plan made for them on 15 October (Appendix C). 28 splits the plan into two
volumes; 29 and 30 accept the suggestions made the same day for Volume 3's version and
code; 31 settles a conflict between two refactorings. 5 was settled on 16 October by
the trial in Volume 3, Chapter 5, and 4 on 22 October by the trial in Volume 3,
Chapter 15. 32 places realistic rendering (23 October). 14 was revised and 34 added
the same day: the ESP32-S3, and an emulator for the firmware. 35 to 38 were decided on
25 October: the capstone before the cutoff, the twin's tags, the bounds between the
two modes, and how Volume 3's code reaches a tag; 39 on 26 October, Volume 3's capstone
before its cutoff, and 40 the same day, a preview chapter on real-time ray tracing,
Volume 3's Chapter 14, which renumbered the two chapters after it; 41 on 27 October,
the Raspberry Pi examples on a Pi 4 with trixie; 42 on 12 November, Volume 3 without
Vello, which revises 3; 43 the same day, Rust 1.99.1 as the minimum; 44 on 18
November, `bevy_mod_scripting` 0.24 with Lua and Rune; 45 on 29 November, Volume 2,
Chapter 18's Copper section kept on its commit at the cutoff (moot since Copper 1.4.0,
10 December); 46 on 7 December, Volume 3,
Chapter 9 with `bevy_vello` 0.15 beside its meshes, which revises 3 and 42. The remaining questions are in
Section 13. Chapter numbers below are the current ones, per volume.

| # | Decision |
|---|---|
| 1 | The first version of Volume 2 targets **Bevy 0.20**. |
| 2 | Physics uses **Avian**, and Avian gets a larger role across the volume. |
| 3 | Vector graphics use **both lyon and Vello**, unless there is a reason to do otherwise. Revised by 42: Vello had no 0.20 release, and lyon draws the symbols too. Revised by 46: Volume 3, Chapter 9 uses both, the twin's schematic lyon alone. |
| 4 | Multi-user tools and the twin's `twin2-net` use **`bevy_replicon` with `bevy_replicon_renet2`** (netcode connect tokens carry the user's role), chosen by a trial in Volume 3, Chapter 15 (22 October); lightyear stays in the chapter as the comparison, quinnet as the alternative transport where TLS is required. |
| 5 | Input actions use **`bevy_enhanced_input`**, chosen by a trial in Volume 3, Chapter 5 (16 October); `leafwing-input-manager` stays in the chapter as the comparison. |
| 6 | The scope is **expanded**: every candidate chapter, plus the ones decisions 2 and 3 add. |
| 7 | Volume 2's capstone builds **a new version of Volume 1's twin** that actively uses the ecosystem crates Volume 1 does not use, refactoring existing parts on the way. Volume 2 refers to Volume 1's twin; Volume 1's code stays unchanged. **Narrowed on 21 November** (the author's choice): Volume 1's code, the twin included, may change in style and tests, never in behaviour (every program's output and screenshot stays the same); Volume 2's figures for it (line counts) are those of the tag `volume-1-twin`. |
| 8 | The cutoff for crates to reach 0.20 is **mid-January 2027**. |
| 9 | Volume 2's code lives in **its own Cargo workspace**, in this repository (`volume-2/code/`), like Volume 3's (`volume-3/code/`). |
| 11 | **Sensors and actuators**, simulated and real, are a main theme: a part of their own and a signal layer in the twin. |
| 12 | The hardware is mainly the **Raspberry Pi and ESP32** families. |
| 13 | The controllers of virtual commissioning (Volume 2, Chapter 19) are an **ESP32 running the book's own control firmware** (hardware in the loop) and **OpenPLC** as a free soft PLC; vendor simulators appear only as pointers. |
| 14 | The ESP32 examples use the **ESP32-S3** (revised on 23 October; it was the RISC-V C3 or C6): the author's team builds on it, and moves to its RISC-V successor, the **ESP32-S31**, as that becomes available, so the firmware also stays buildable for the S31. |
| 15 | "Raspberry Pi" means the **classic, Linux-based boards**, not the Pico microcontrollers. |
| 16 | **ROS 2 only for interoperability:** the robots chapter (Volume 2, Chapter 18) is built on Zenoh and Copper, and reaches ROS 2 through Zenoh or the pure-Rust `ros2-client`, in one section. |
| 17 | ESP32 code is **`no_std` with Embassy** (`esp-hal`, `esp-rtos`, `esp-radio`), not the `std` route over ESP-IDF. |
| 18 | The physical mode steps at **64 Hz**, Bevy's default fixed step. |
| 19 | Raspberry Pi: **`gpiocdev` with `gpiocdev-embedded-hal`** for GPIO, **`linux-embedded-hal`** for I²C and SPI. |
| 20 | Line-wide state moves **onto the line entity** (refactoring 10); discrete part positions come from conveyor loads, and only the physical mode replicates transforms. |
| 21 | The robot cell feeds **a short packing line** from the end of the main line. |
| 22 | `egui_dock` or `egui_tiles` is **decided by a trial** in the workbench chapter's example (Volume 3, Chapter 2). The trial (16 October) chose **`egui_dock`**. |
| 23 | The twin uses the **built-in camera with touch input** (added in Volume 3, Chapter 4). |
| 24 | **Volume 2, Chapter 2** presents the comparison with Volume 1's twin as a method, **Chapter 20** the result, from Volume 1's CSV output. |
| 25 | A **`twin2-control`** crate; saveable random state and a loading state join the refactorings; the generator is chosen in Volume 2, Chapter 2. |
| 26 | The twin's configuration is **TOML**. |
| 27 | No capstone piece from the robots chapter (Volume 2, Chapter 18); an **optional** editor from the node-graph chapter (Volume 3, Chapter 3). |
| 28 | The plan is split into **two volumes**: Volume 2, *Simulation, Physics and Devices* (20 chapters, written first), and Volume 3, *Engineering Tools and Visualization* (15 chapters), which builds on Volume 2. |
| 29 | Volume 3 also targets **Bevy 0.20**, with a cutoff in **spring 2027**; the choice is reviewed at Volume 2's cutoff in mid-January 2027. |
| 30 | Volume 3's code **depends on a tagged release** of Volume 2's `twin2-*` crates, and copies a crate only if it must change it. |
| 31 | **Run state as data, loading as a state:** the line entity holds whether the twin runs (refactoring 10); `SimState` follows it, as a sub-state of an application state that handles loading (refactoring 12). |
| 32 | **Realistic rendering, split by readiness** (23 October; questions D1 and D2 of `realistic-rendering-proposal.md`): Volume 3, Chapter 13 becomes *Realistic Views*, with what runs on every desktop on Bevy 0.20 and path-traced stills, and keeps the scanned hall as its last section; a Volume 4 takes real-time ray tracing, DLSS and the game technologies (open decision 33). The author's hardware stays the Mac (question D5). |
| 34 | Readers without a board run the firmware itself in **esp32sim**, an ESP32 emulator in Rust (23 October): its crates from GitHub, which include the fixes `esp-hal` firmware needed (upstream since 25 October; until then, patched copies in `volume-2/code/vendor/esp32sim/`): at commit `f1b5c5d5` from 25 October, at the tag of the release 0.4.0 from 18 November, at the tag of the release 0.5.0 since 23 December. 0.5.0 resets the coprocessor-enable register to 0xff as a board does (#373, merged 23 November), so the host no longer sets it (`emu::Esp32s3::enable_fpu` removed). |
| 35 | Volume 2's capstone is **written in a preliminary version before the cutoff** (25 October), so that Volume 3's twin pieces need not wait for January; whenever a Volume 2 chapter is written or changed, Chapter 20 is checked and updated with it, and it is revised after the cutoff. |
| 36 | The twin's releases are **tagged `volume-2-twin-<version>`**, with the workspace's version: `0.1.0` is Chapter 20's preliminary release, a fix that Volume 3 needs becomes `0.1.1`, and the release after the cutoff `1.0.0`. Volume 3's twin pieces depend on a tag, never on Volume 2's working tree. |
| 37 | The two modes **agree within the margins of the comparison with Volume 1**: throughput 2 %, lead time 5 %, WIP 5 % of the discrete mode's mean, tested on pairs of runs with the same seed (Volume 2, Chapter 20, `twin2-compare modes`; proposed and accepted on 25 October). |
| 38 | Volume 3's twin pieces are **a workspace of their own**, `volume-3/code/twin/`, whose path dependencies point into **an export of the tag** that `tools/twin_release.py` makes (`git archive`, not committed). Chosen on 25 October over a git dependency on the repository, which Cargo would clone (455 MiB packed) for every reader, even to build a chapter's crate, and over path dependencies from the chapters' workspace, which would make the export a setup step for the whole volume. |
| 39 | Volume 3's capstone is **written in a preliminary version before the cutoff** (26 October), on the twin's release 0.1.0, as asked by the author after decision 35's example; whenever a Volume 3 chapter is written or changed, Chapter 16 is checked and updated with it, and it is revised after the spring 2027 cutoff. Capstones may be substantially longer than other chapters. |
| 40 | Volume 3 gets **Chapter 14, *Real-Time Ray Tracing: A Preview*** (26 October, the author's request after the MetalFX trial of `realistic-rendering-proposal.md`, Section 5.2): Solari's real-time lighting with MetalFX ray reconstruction, on Bevy at the head of its pull request #26306 (commit `1d8c5af`), in a workspace of its own, `volume-3/code/preview/`; it renders both Bevy's Solari demo room and Chapter 13's hall, and no length rule applies to it. Multi-User Tools becomes Chapter 15 and the capstone Chapter 16 (crate `ch15-multi-user`; Appendix C keeps the numbers of its time). It is the series' only code on an unreleased Bevy: when Bevy 0.21 is released the workspace moves to it, and if 0.21 has no MetalFX denoiser, the author decides at the spring 2027 cutoff whether the chapter stays a pinned preview or waits for a later edition. |
| 41 | The Raspberry Pi examples are **run on a Raspberry Pi 4 with 64-bit Raspberry Pi OS trixie** (27 October, the author's decision after Chapter 15's measurement and Chapter 16's runs without new hardware showed that a Pi 4 is enough): no Pi 5 is needed. The chapters still say where a Pi 5 differs (the RP1 I/O controller, VideoCore VII, PCIe), from documentation and sources; Chapter 16's Draft boxes ask for a Pi 4 only. |
| 42 | **Volume 3 is written as if Vello will not be available before publishing** (12 November, the author's direction: `bevy_vello` had no sign of work toward Bevy 0.20, its last push on 21 August). Volume 3, Chapter 9 becomes *Symbols and Annotations*: SVG symbols through an asset loader of its own over `usvg` and lyon's tessellator (as Chapter 7 wrote its own STL and OBJ loaders), labels as glyph outlines or as `Text2d` rasterized again per zoom level, dimension lines, leaders and keys, and `resvg` for what a mesh cannot show; it describes `bevy_vello` from its last release (0.14.0, Bevy 0.19). The twin's schematic (`twin2-schematic`) draws its symbols the same way. **If a release of `bevy_vello` for Bevy 0.20, or another Vello integration for it, comes before publishing, Chapter 9, the schematic's symbols and annotations, and decision 3 are reconsidered**; the readiness checks keep watching `linebender/bevy_vello` (Appendix B). `bevy_svg` stays out (Section 5.4). Reconsidered by decision 46 (7 December). |
| 43 | **Rust 1.100 is the minimum** for the code of all three volumes, the firmware included (23 December, the author's request; 1.99.1 from 12 November, 1.97.1 before, Bevy 0.20.1's own minimum): every workspace declares `rust-version = "1.100"`, the preview's too, and so do the three firmware logic crates and `twin2-messages`, which inherits it from Volume 2's workspace. The patch number is left out: Espressif's toolchain 1.100.0.0, on which the firmware has built since 15 December (`esp-hal` 1.3 and `esp-radio` 1.0.0-rc.0 need it), is a 1.100.0 nightly and builds `twin2-messages` by path, and Cargo refuses a `rust-version` newer than the compiler. What the minimum unlocked: Cargo resolves a lock for the lowest `rust-version` among a workspace's members, which in Volume 2 was `twin2-messages`' 1.95, so the firmware's old toolchain no longer holds back the desktop crates. The steps of 12 November stay: `rerun` in Volume 2, Chapter 17 (0.43 then, 0.47 now) and `str::strip_circumfix` (1.98) in three parsers. The twin's 0.1.0 export keeps its 1.97.1, as released. |
| 44 | **`bevy_mod_scripting` 0.24, with Lua and Rune** (18 November, the author's decision): 0.24.0 (12 November) removed the Rhai backend and added Rune. Volume 2, Chapter 4 compares Lua with Rune instead of Rhai, and the twin's rule files (`twin2-control`, `twin2-app`'s plants) are Rune files (`.rn`); the host keeps the narrow door (Rune's default modules have no clock, files or random numbers; its builtins cannot be removed, but without `BMSPlugin`'s core functions the `bms` namespace has no `world`) and sets Rune's instruction budget around each call. The release 0.1.0 (`volume-2-twin-0.1.0`), which Volume 3 and `decisions-in-the-loop` build, keeps 0.23 and Rhai. |
| 45 | **Volume 2, Chapter 18's Copper section stays on its commit** (29 November, the author's decision): if no Copper release has the Bevy 0.20 port by Volume 2's cutoff in mid-January 2027, the section is published on Copper's default branch at the commit it was written on (`838db1d2`), not dropped. It is the second exception to Section 10's "only released crates", after Volume 3, Chapter 14, and a milder one: the book's code depends on nothing of Copper's, and only the section's commands check out the commit in Copper's repository. A release with the port before publishing still moves the section to it. **Moot since 10 December:** Copper 1.4.0 (9 December) has the port, and the section moved to it (Appendix C). |
| 46 | **Volume 3, Chapter 9 adds `bevy_vello` 0.15 beside its meshes** (7 December, the author's decision, after `bevy_vello` 0.15.0 for Bevy 0.20 came the same day): the chapter keeps its mesh road, and a section, *Vello beside the meshes*, replaces *Vello, when it comes*: the same symbols and labels drawn by Vello, with a loader of its own that parses with the book's font (`bevy_vello`'s loader parses without fonts, and a symbol's text vanishes), one shared scene per symbol and ink, where Vello's drawings stand (above every mesh of their camera), and measured frame costs. The twin's schematic, its capstone text aside, Volume 2 and the twin's code are unchanged: the schematic stays on meshes. Decision 3 is "both" again, within Chapter 9. The chapter may run longer than before. |
| 47 | **Volume 3, Chapter 11's map tiles on `bevy_slippy_tiles` 0.13, fetched under the program's own name** (23 December, the author's decisions: "go ahead and write the slippy tiles section", after 0.13.0 for Bevy 0.20 came on 22 December; "No repo URL in the User-Agent; I'll post the issue myself"): the crate's User-Agent is a constant naming the crate, which OpenStreetMap's tile usage policy blocks, so `ch11_site_map` fetches the tiles itself, with `ehttp`, into the crate's cache, and points the crate's own endpoint at a closed port. The program's User-Agent is `bevy-beyond-games-ch11-site-map/0.1`, with no contact and no URL, since a contact is optional and the repository's URL would name the author. The issue to `bevy_slippy_tiles` (a settable User-Agent, retries without backoff, a message after the last failed retry, sprites centred on the tile's corner, `ehttp::fetch_async`'s panic at exit) is the author's to post; the draft is not in the repository. Once the crate lets an application set its User-Agent, the fetcher can go. |

Decision 7 was refined the same day: its first wording refactored Volume 1's own twin
crates, which would have changed the 40 code regions Volume 1's Chapter 27 includes.

### 2.1 Effects

**Decision 1 (Bevy 0.20):**

- Both volumes use the same Bevy version, so readers can run Volume 1's twin and its
  new version side by side.
- The publishing gate becomes binding: published code uses only crates with a
  crates.io release for 0.20. Git dependencies on PR branches are fine while
  drafting. A chapter whose crates miss the cutoff takes its fallback or moves to the
  next edition (Section 10).
- "At least for the first version": Volume 2's first edition stays on 0.20 even if
  0.21 is out by then (around February or March 2027, judging by the cadence); later
  editions move the three volumes together (decision 29).

**Decision 2 (Avian):**

- Rapier leaves Volume 2; it appears only in the "when not to use the crate" closing
  of the first physics chapter.
- Physics grows from one chapter to a part of six (Volume 2, Part II), and Avian
  appears in seven other chapters, two in Volume 2 and five in Volume 3 (Section 7).
- Avian becomes the largest single dependency of Volume 2. Its release for 0.20, 0.8,
  came out on 20 October; Chapters 7 to 11 and 19, and Volume 3's Chapters 6 and 7,
  written on the merge commit of its port, moved to it that day (Section 7.3).
- The twin's new version gets a physical mode next to its discrete one (Section 9.4),
  the largest change to the capstone.

**Decision 3 (lyon and Vello):**

- The vector graphics chapter splits in two: shapes as entities with
  `bevy_prototype_lyon` (Volume 3, Chapter 8), and vector scenes (diagrams, text, SVG,
  Lottie) with `bevy_vello` (Volume 3, Chapter 9).
- `bevy_svg` drops out: `bevy_vello` renders SVG files itself (through `vello_svg`).
  `bevy_svg`, which tessellates SVG with lyon, stays the fallback if `bevy_vello`
  misses 0.20, but it is itself still on 0.19 with no 0.20 work, so it is not a safe
  one (Section 10). (It was released for 0.20 on 29 November, 0.20.0; decision 42 keeps
  it out.)
- In the schematic view of Volume 3's capstone, lyon draws the line elements as pickable entities
  and Vello draws standard symbols (SVG) and the annotation layer (Section 9.5).
- Neither crate has any 0.20 work yet, so the vector chapters carry two risks instead
  of one. Reasons "to do otherwise" would be one crate missing the cutoff, or the two
  not combining cleanly in one view: check how `bevy_vello` layers its output with
  Bevy's own 2D content before designing the schematic around both.
- **Revised by decision 42 (12 November).** lyon was released for 0.20 on 10 November;
  `bevy_vello` had no work at all, and the author chose to write as if it will not come.
  The layering question was answered from `bevy_vello` 0.14's source: it renders every
  scene into one canvas image, drawn by a single `Mesh2d` quad, so its drawings cannot
  interleave one by one with lyon's meshes. The symbols are now meshes themselves.
- **Revised by decision 46 (7 December).** `bevy_vello` 0.15.0 came for Bevy 0.20, and
  Chapter 9 uses both: meshes first, then the same symbols and labels drawn by Vello. Its
  layering changed from 0.14: each camera with `VelloView` renders its Vello drawings into
  a texture of its viewport and draws it after the camera's 2D pass, so Vello stands
  above every mesh of that camera, whatever their `z`; Bevy content in front of it needs
  a later camera or UI. The schematic stays on meshes, for its layering, its turning
  parts, picking by triangles and its per-frame cost.

**Decision 5 (input actions):**

- The trial ran the same key scripts through both crates, with the same shortcut table
  and focus rules (Volume 3, Chapter 5). `bevy_enhanced_input` resolves Ctrl+S before S
  across contexts (priority and `consume_input`); `leafwing-input-manager` resolves
  clashes only within one `InputMap`, so it needs one map for all contexts. `Pulse`
  repeats and `require_reset` have no leafwing counterpart.
- Volume 3's tools and the twin (`twin2-workbench`, Section 9.7) use
  `bevy_enhanced_input`; Chapter 5 keeps `leafwing-input-manager` as the comparison,
  with the same shortcuts (`--leafwing`).
- Chapter 5's command layer (`CommandRequest`) and shortcut table carry over to the
  twin; the run commands write the line entity's `RunState` (decision 31), never
  `NextState<SimState>`.
- **Risk:** `bevy_enhanced_input` changes its API often (0.23 in February 2026 to 0.27
  in October; `actions!` and `bindings!` deprecated in 0.26 for BSN). The shortcuts are
  data and the adapter is about 130 lines, so a new release costs that adapter.

**Decision 6 (scope):**

- All ten optional chapters become planned chapters, and decisions 2 and 3 add five
  more (four on physics, one on vector graphics): 27 chapters. Direction 11 adds
  seven chapters on sensors and actuators, for 34 in all, more than Volume 1 (28).
  Decision 28 divides them between two volumes and gives Volume 3 a capstone of its
  own: 35 chapters.
- Grids (`bevy_ecs_tilemap`) and localization (`bevy_fluent`), previously only
  candidates, become sections of Volume 3, Chapters 11 and 2.
- The core/optional split gives way to a readiness order: write first the chapters
  whose crates are released (Section 10).
- XR and agent behaviors are candidates for further expansion (Section 13).

**Decision 7 (the twin, version 2):**

- Volume 1's code and its Chapter 27 stay unchanged; Volume 2 refers to them.
- The new version (`twin2-*` crates) starts from a tagged copy of Volume 1's twin.
  It replaces the parts Volume 1 built by hand with ecosystem crates, refactors the
  structure where physics, saving and several users need it, and adds capabilities
  Volume 1 does not have (Section 9).
- Each volume's capstone is where its crates work together, so most chapters build a
  piece of the twin. A crate that misses 0.20 removes one piece, not the capstone.

**Direction 11 (sensors and actuators):**

- One signal model for simulated and real sensors and actuators, with
  interchangeable sources: device, simulation, replay (Section 8).
- Seven chapters, all in Volume 2: Chapter 6 (signals), Chapters 13, 14 and 16 to 18
  in Part III, and Chapter 19 (virtual commissioning).
- The twin's version 2 gets a signal layer and separates the plant from its control,
  so a script, a PLC or an ESP32 can control the simulated line (Section 9.3).
- MQTT moves from the async chapter (Volume 2, Chapter 5) to the protocols chapter
  (Chapter 13).

**Direction 12 (Raspberry Pi and ESP32):**

- ESP32 boards are the sensor and actuator nodes, with Rust firmware; Raspberry Pis
  are gateways and edge computers running Linux and, headless, the twin core
  (Section 8.6). Each family gets a chapter (Volume 2, Chapters 14 and 16).
- Firmware and application share one message crate, and sensor drivers written
  against `embedded-hal` run on both kinds of board.
- `rppal` is archived; the Pi chapters use `gpiocdev` with `gpiocdev-embedded-hal` for
  GPIO and `linux-embedded-hal` for I²C and SPI (decision 19).
- Which ESP32 variants and which Pi boards: decisions 14 and 15.

**Decisions 13 to 17 (controllers, boards, robots, firmware):**

- **13:** Volume 2, Chapter 19 shows both kinds of controller. The ESP32 firmware
  reuses Chapter 14 and costs only a board; OpenPLC brings the PLC case (IEC 61131-3 programs,
  Modbus) without a vendor licence. The risk: the twin would act as OpenPLC's remote
  I/O, but OpenPLC's current runtime (version 4, 2026) is headless with a REST API, and
  polling Modbus devices is documented only for version 3. If version 4 cannot do it,
  the roles swap: OpenPLC runs its own Modbus server and the twin is the client.
  OpenPLC's runtime also runs on a Raspberry Pi, which could put the PLC on Chapter
  16's board (check with the current version).
- **14:** the reference board is the ESP32-S3-DevKitC-1. Its Xtensa cores need
  Espressif's toolchain, installed with `espup` (pinned to 1.100.0.0 since 15
  December, for `esp-hal` 1.3; every workspace and crate, the firmware's included,
  declares `rust-version = "1.100"` since 23 December, decision 43); the S31's RISC-V
  cores build with upstream
  stable Rust. With the pinned crates every build compiles for the S31, Bluetooth LE
  included, once the serial builds name the S31's USB pins (GPIO34 and GPIO33);
  flashing needs `espflash` 4.7.0 (29 October). The C3
  and C6 builds were dropped.
- **15:** firmware means ESP32 only, so `embassy-rp` and the Pico drop out. The Pi
  chapters assume a Linux board of the Pi 4 or Pi 5 class; their examples run on a Pi 4
  with trixie (decision 41).
- **16:** readers need no ROS 2 installation. Volume 2, Chapter 18 explains enough of ROS 2
  (nodes, topics, message types) to exchange messages with a ROS 2 system, and points
  to `r2r` and `rclrs` for teams that build on ROS 2.
- **17:** `esp-idf-svc` and `esp-idf-hal` drop out. The firmware uses `esp-hal` with
  Embassy through `esp-rtos` (which replaced `esp-hal-embassy`), `esp-radio` for
  Wi-Fi, Bluetooth and ESP-NOW, `embassy-net` for TCP/IP, a `no_std` MQTT client and
  `trouble-host` for Bluetooth LE; projects start from `esp-generate`. Consequences:
  - the shared message crate must work without an allocator, so its types use
    fixed-size arrays or `heapless` collections instead of `String` and `Vec`;
  - ESP-IDF's ready-made services are not available: TLS needs `embedded-tls` (or
    MQTT stays on a trusted local network), and over-the-air updates are left out or
    checked separately;
  - `esp-radio` is still in beta (1.0.0-beta.1), the main risk of the firmware
    chapters;
  - Embassy's tasks and channels on the ESP32 mirror tokio's in the application
    (Volume 2, Chapter 5), a thread Chapter 14 can follow.

**Decisions 8, 9 and 18 to 27 (suggestions accepted on 15 October):**

- **8:** crates have until mid-January 2027 to reach Bevy 0.20 (Section 10).
- **9:** Volume 2's code lives in its own Cargo workspace, so Volume 1's lock file and
  build stay as they are. It lives in this repository, which holds the three volumes
  side by side, each in its own directory with its book, its workspace and, while it
  is planned, its sketches (`volume-N/`; Appendix C, last entry).
- **18:** the physical mode steps at Bevy's default 64 Hz; only the discrete mode
  overrides the clock.
- **19:** on the Raspberry Pi, GPIO with `gpiocdev` and `gpiocdev-embedded-hal`, I²C and
  SPI with `linux-embedded-hal`.
- **20:** refactoring 10 moves line-wide state onto the line entity. In the discrete
  mode, part positions are computed from conveyor loads; only the physical mode
  replicates transforms (Section 9.3).
- **21:** the robot cell moves finished parts from the end of the line onto a short
  packing line in the configuration.
- **22:** a trial in the workbench chapter's example (Volume 3, Chapter 2) chooses
  between `egui_dock` and `egui_tiles`. It chose `egui_dock`, for its floating
  windows, `filter_map_tabs` to restore saved layouts, built-in close buttons and
  translatable texts; `egui_tiles` stays in the chapter as the comparison (Appendix C).
- **23:** the twin uses the built-in camera with touch input, added in Volume 3,
  Chapter 4, where `bevy_panorbit_camera` appears as the alternative. Volume 2's twin
  keeps Volume 1's mouse mapping.
- **24:** Volume 2, Chapter 2 presents the statistical method, Chapter 20 the result
  for the whole twin, reading the CSV files of Volume 1's `twin-headless`.
- **25:** a `twin2-control` crate holds the built-in controller and the scripting host;
  Section 9.6 maps crates to chapters; saveable random state and a loading state are
  refactorings 11 and 12; Volume 2, Chapter 2 chooses the random generator.
- **26:** the twin's configuration is TOML.
- **27:** the robots chapter (Volume 2, Chapter 18) adds no piece to the capstone; the
  node-graph chapter (Volume 3, Chapter 3) may add an optional editor for the
  simulated sensor chain (Volume 2, Chapter 6) or the dispatch rules (Volume 2,
  Chapter 4).

**Decision 28 (two volumes):**

- **Why.** 34 chapters at Volume 1's density would make about 800 pages before the
  appendices. The split follows the plan's two threads: the twin with its physics and
  devices, and the engineering tools around it.
- **Dependencies point one way.** Volume 3 builds on Volume 2: its developer tooling
  shows Avian's schedule, CAD geometry gets colliders, selection uses collider picking,
  large worlds use the vehicles' floor plans, replication carries physics. No Volume 2
  chapter needs a Volume 3 one. The new order also removes forward references of the
  single volume: the signals chapter now comes before physics, and saving physics
  state moves from the saving chapter to reproducible physics (Volume 2, Chapter 11).
- **Readiness.** Volume 2 waits only for Avian. Volume 3 holds almost every chapter
  whose crate had no 0.20 work on 15 October (Section 10), and gets more time.
- **The twin.** Volume 2's capstone builds version 2 with all twelve refactorings and
  keeps Volume 1's interface. Volume 3 starts from a tagged release of it and adds the
  workbench, the schematic and several operators (Sections 9.6 and 9.7).
- **What moves to Volume 3:** decisions 3 (lyon and Vello), 22 (the workbench layout)
  and 23 (touch input), Section 11's camera chapter, and open decisions 4
  (replication) and 5 (input). Open decision 10 divides: XR would join Volume 3,
  agent behaviors Volume 2.
- **Versions.** Decisions 1 and 8 (Bevy 0.20, the mid-January cutoff) apply to Volume
  2. Volume 3's version and cutoff are decision 29; how its code builds on Volume 2's
  twin is decision 30.
- **Organizing ideas.** Volume 3 keeps "built by hand, now the crate" throughout;
  Volume 2 adds its own (Section 4).
- **Numbering.** Chapter numbers are per volume. The earlier entries of Appendix C use
  the single-volume numbers; its last entry maps them.
- **Sketches.** Both volumes' sketches moved into their books on 16 October: the
  written chapters replaced theirs, and the others are placeholder chapters in
  `volume-N/book/src/` (Appendix C). `tools/build_sketches.py` stays for later volumes.

**Decisions 29 and 30 (Volume 3's version and code):**

- **29:** the three volumes share Bevy 0.20 in the first edition of the series. Volume 3's
  crates have until spring 2027. At Volume 2's cutoff in mid-January, the vector,
  inspector and outline crates will have shown whether they follow 0.20 at all, and
  the choice is reviewed then. Chapters whose crates miss the cutoff take their
  fallbacks (Section 10).
- **30:** Volume 3 has its own Cargo workspace, like Volume 2 (decision 9), and depends
  on Volume 2's crates at a tag. It adds crates instead of editing Volume 2's:
  `twin2-viz-extras` holds its additions to the 3D view (touch input, CAD station
  models, outlines) as plugins beside `twin2-viz`, and `twin2-studio` holds its
  binaries. Its own settings (station models, symbols, a map reference, a scanned
  hall) go in a view configuration of its own, next to Volume 2's line configuration,
  which stays as released. If `twin2-viz`'s plugins cannot be replaced from outside,
  that crate is the one to copy.
- **A fix in Volume 2** reaches Volume 3 as a version bump, and Volume 3 never shows
  twin code that differs from Volume 2's text.

**Decision 32 (realistic rendering):**

- **No renumbering.** Chapter 13 keeps its number and file slot; *Reality Capture*
  becomes its last section, which waits for `bevy_gaussian_splatting` as the chapter
  did, and is dropped at the spring 2027 cutoff if the crate is still missing. The rest
  of the chapter needs no crate and was written on 23 October (Appendix C). The
  section followed on 25 October, the day of the crate's 9.0.0 release.
- **The organizing idea has an exception.** Volume 1 built nothing realistic by hand, so
  Chapter 13 starts from Volume 1, Chapter 18's light and exposure instead, and asks of
  Bevy's own features what the other chapters ask of crates (Volume 3's preface says so).
- **The twin gets a second look.** `twin2-viz-extras` adds the presentation camera and
  the two render layers, `twin2-studio` a still on request (Section 9.7).
- **Hardware.** Everything in the chapter runs on the author's Mac; the photo mode needs
  ray tracing (an M3 Mac or newer, or a ray-tracing GPU elsewhere) and falls back to the
  rasterized view without it. No RTX machine is planned, so Volume 4 describes DLSS
  without running it (the proposal, Section 9.1).

**Decision 40 (a preview chapter):**

- **Renumbering.** Chapters 14 and 15 became 15 and 16: their files, the crate
  `ch15-multi-user` and its examples, their figures and screenshots, and every
  reference in the three volumes, the twin's code, the tools and this plan's sections;
  Appendix C's entries and the review of 16 October keep the numbers of their time.
- **A third workspace in Volume 3.** `volume-3/code/preview/` pins Bevy to a commit, and
  `Cargo.lock` pins `metalfx_wgpu` from git. Chapter 13's `hall`, `looks`, `photo`, `sky`
  and `sun` are compiled from Chapter 13's own files (`#[path]` modules), unchanged.
  `tools/volumes.py` lists the workspace; CI, which builds `volume-N/code/` on Linux,
  does not (the denoiser is macOS only).
- **The twin is unchanged.** It stays on Bevy 0.20; the capstone names the real-time look
  among what it leaves out.
- **Hardware.** The denoiser needs macOS 26 or later; Solari on a Mac an M3 or newer. The
  chapter was run on the author's M4 Pro only.

**Decision 31 (run state and loading):**

- **Loading is per process.** Every server, client and headless run loads its own
  configuration, so the application state (`Loading`, `Ready`, `Failed`; Volume 2,
  Chapter 1) is neither saved nor replicated.
- **Running or paused belongs to the twin.** It is a component on the line entity,
  saved with a scenario (Volume 2, Chapter 3) and replicated in Volume 3 (Chapter 15).
  Keys, buttons, BRP and scripts write it, never `NextState<SimState>`.
- **`SimState` stays**, as a sub-state of `Ready`, and one system mirrors the line's
  run state into it, so Volume 1's run conditions and `OnEnter` systems work
  unchanged.

## 3. How Volume 1 relates to the ecosystem

Volume 1 deliberately teaches Bevy itself. Appendix E lists ecosystem crates, but the
chapters use them only in Chapter 23. In many places, though, the text builds a
teaching version of something a crate provides, or stops at the edge of the engine:

| Chapter | What Volume 1 does | Where the ecosystem continues |
|---|---|---|
| [8](../volume-1/book/src/08-relationships-hierarchies.md) Relationships | Graphs as edge entities; suggests a `petgraph` cache for heavy algorithms | `petgraph` (not a Bevy crate) |
| [9](../volume-1/book/src/09-time-and-fixed-timestep.md) Time and fixed timestep | Fixed-step simulation; the twin's 0.5 s tick | Avian's physics schedule, substeps and transform interpolation |
| [11](../volume-1/book/src/11-headless-simulation.md) Headless simulation | Gives every agent its own `ChaCha8Rng` stream, by hand, for order-independent randomness | `bevy_rand` |
| [12](../volume-1/book/src/12-performance-parallelism.md) Performance | Spatial hash for neighbor search, by hand | Avian's spatial queries (`bevy_spatial` is stuck on Bevy 0.16) |
| [13](../volume-1/book/src/13-async-and-io.md) Async and I/O | Threads and channels; "Where tokio fits" is only a sketch | `bevy_tokio_tasks`, `bevy_defer`, `bevy_http_client`; device and protocol crates (Section 8) |
| [14](../volume-1/book/src/14-errors-testing-debugging.md) Errors, testing, debugging | Logging, diagnostics, `DiagnosticsOverlay` | `bevy_console`, `bevy_mod_debugdump`, `bevy_brp_extras` |
| [15](../volume-1/book/src/15-reflection-serialization-bsn.md) Reflection | Builds a reflection-based editor function: "Every editor, inspector and scripting bridge in the Bevy ecosystem is a more polished version of this function." Also: "Bevy 0.20 does not ship a `.bsn` loader." | `bevy-inspector-egui`, `bevy_mod_scripting`, `moonshine-save` |
| [16](../volume-1/book/src/16-assets-data-files.md) Assets | Custom loaders for CSV and RON | `bevy_common_assets`, `bevy_asset_loader` |
| [17](../volume-1/book/src/17-remote-protocol.md) Remote protocol | BRP server, custom method, `ureq` client | `bevy_brp_extras`, `bevy_brp_mcp`; for many users, replication crates; for plant equipment, OPC UA, Modbus and MQTT (Section 8) |
| [18](../volume-1/book/src/18-rendering-fundamentals.md), [19](../volume-1/book/src/19-gizmos-plots.md) Rendering, gizmos | Charts from meshes and gizmos, which have limited styling | `bevy_vector_shapes`, `bevy_prototype_lyon`, `bevy_vello` |
| [20](../volume-1/book/src/20-procedural-meshes-sciviz.md) Procedural meshes | Writes its own mouse-only input plugin for the built-in `PanOrbitCamera` (`ch20_support/pan_orbit_input.rs`, 140 lines) | touch input; `bevy_panorbit_camera` (Section 11) |
| [22](../volume-1/book/src/22-picking-node-editor.md) Picking, node editor | Node editor by hand; wires as gizmo Bézier curves; 3D selection | `egui-snarl`, `bevy_mod_outline`, Avian's collider picking |
| [23](../volume-1/book/src/23-bevy-egui.md) bevy_egui | Builds the inspector by hand because `bevy-inspector-egui` had no 0.20 release | `bevy-inspector-egui`, `egui_dock`, `egui_tiles`, `egui_table` |
| [24](../volume-1/book/src/24-offscreen-export.md) Offscreen export | Image sequences, video via the `ffmpeg` command line | (no crate needed) |
| [26](../volume-1/book/src/26-desktop-applications.md) Desktop applications | "Bevy has none built in; the `rfd` crate provides native file dialogs." | `rfd` (not a Bevy crate) |
| [27](../volume-1/book/src/27-capstone-digital-twin.md) Capstone | Discrete simulation, one user, no physics, everything hand-built | the twin, version 2 (Section 9) |

## 4. Organizing ideas for Volumes 2 and 3

**"Volume 1 built it by hand; this volume uses the crate."**

Each chapter would:

1. recall the Volume 1 mechanism in a paragraph (with a chapter reference);
2. introduce the crate: the problem it solves beyond the hand-built version;
3. explain how it works under the hood, at the level Volume 1 uses (which systems,
   in which schedules, which components and resources it adds);
4. build an example in the production-line or scientific theme;
5. close with when *not* to use the crate.

This keeps the Volume 1 voice ("why before how"), gives readers a way to judge
crates rather than copy them, and makes each chapter survive the crate being replaced:
the mechanism stays the same even if the crate changes.

A second, smaller benefit: Appendix E's advice on choosing plugins ("Prefer
ECS-native designs", "Look at the release history") can become a recurring section
in each chapter, applied to the crate at hand.

The two volumes use the idea differently (decision 28):

- **Volume 3 follows it throughout.** Its inspector, workbench, node editor, camera
  input and keys all replace something Volume 1 built by hand.
- **Volume 2 follows it where Volume 1 built something by hand** (random streams,
  configuration, saving, scripting, async, the twin's transport), and adds a second
  idea: **from a simulated plant to a connected one.** Physics, signals, protocols and
  boards are new ground rather than replacements, so those chapters start from the
  problem and from the Volume 1 mechanisms they build on (fixed time, observers,
  channels, BRP).

Decision 7 applies the idea to a whole application: Volume 2's capstone takes Volume
1's twin and replaces, piece by piece, what Volume 1 built by hand in the model, and
Volume 3's capstone does the same for its interface (Section 9.2).

## 5. Candidate crates

Status as of 19 October 2026 (Appendix C). "0.20" means a crates.io release depends on
Bevy 0.20 (or on egui 0.36, for the egui crates). "PR" means an open pull request for 0.20;
"main" means the default branch already depends on 0.20 without a release; "not yet"
means no 0.20 work was found in the repository.

### 5.1 Crates that extend a Volume 1 chapter

| Topic | Crates | Builds on | Bevy 0.20 status |
|---|---|---|---|
| Reflection inspector | `bevy-inspector-egui` | Ch. 15, 23 | 0.20 (0.38.0, 17 Oct, on `bevy_egui` 0.43) |
| Tool layout | `egui_dock` or `egui_tiles`, `egui_table`, `egui_plot`, `egui_extras` | Ch. 23, 26 | all egui 0.36, same as `bevy_egui` 0.43.1 (`egui_extras` 0.37, `egui_plot` 0.38, `egui_tiles` 0.18, `egui_table` 0.11 and `egui_dock` 0.22 need egui 0.37: keep the releases for 0.36 until `bevy_egui` moves; on 20 Oct it had only Dependabot's PR #508) |
| Node graphs | `egui-snarl` | Ch. 22 | egui 0.36 (0.12; 0.13 of 26 Nov needs egui 0.37: keep 0.12 until `bevy_egui` moves) |
| Reproducible randomness | `bevy_rand` (with `bevy_prng`) | Ch. 11 | 0.20 |
| Async ecosystems | `bevy_tokio_tasks`, `bevy_defer`, `bevy_http_client` | Ch. 13 | 0.20 |
| MQTT, OPC UA, Modbus, serial | see Section 8.7 | Ch. 13, 17 | mostly independent of Bevy |
| Data formats, loading flows | `bevy_common_assets`, `bevy_asset_loader` | Ch. 10, 16 | 0.20 |
| Saving selected state | `moonshine-save` | Ch. 15 | 0.20 |
| Remote tooling | `bevy_brp_extras` (screenshot, keyboard input, shutdown), `bevy_brp_mcp` (BRP as an MCP server, so AI agents can drive the app); `brp_launch` builds with `--workspace`, unifying features (Volume 3, Chapter 6) | Ch. 17 | 0.20 |
| Developer console | `bevy_console` 0.19.0, on `bevy_egui` 0.43; Volume 3, Chapter 6 works around three faults (its `ConsoleCommand` parameter declares no access, the ordering is configured in the wrong schedule, the log layer leaves NUL bytes) | Ch. 14 | 0.20 |
| Schedule graphs | `bevy_mod_debugdump` | Ch. 6 | 0.20 (0.17.0, 17 Oct) |
| Vector graphics | `bevy_vector_shapes` | Ch. 18, 19 | 0.20 |
| Paths, diagrams, SVG | `bevy_prototype_lyon`; SVG symbols through `usvg` and lyon, `resvg` for the rest (decision 42), and `bevy_vello` beside them in Volume 3, Chapter 9 (decision 46); `bevy_svg` out | Ch. 18, 19, 22 | lyon 0.20 (0.18.0, 10 Nov; Volume 3, Chapters 8 and 9 on it since 12 Nov); `usvg` and `resvg` 0.50.0 (11 Nov) do not depend on Bevy; `bevy_vello` 0.15.0 (7 Dec, Vello 0.12; Chapter 9 since 7 Dec); `bevy_svg` 0.20.0 (29 Nov), out all the same |
| Selection outlines | `bevy_mod_outline` | Ch. 22 | 0.20 (0.14.0, 7 Nov, the owner's port #81); Volume 3, Chapter 10's outline section on it since 12 Nov |
| Pan-orbit camera | `bevy_panorbit_camera` | Ch. 20 | 0.20 (0.36.0, 20 Oct, from a contributor's PR #148; on `bevy_egui` 0.43) (Section 11) |
| Physics | `avian3d`, `avian2d` (decision 2) | Ch. 9, 11, 12, 22, 27 | 0.20 (0.8.0, 20 Oct) |
| Multi-user | `bevy_replicon` (needs a transport), `lightyear` | Ch. 17, 27 | replicon 0.20, with two released transports (`bevy_replicon_renet2`, `bevy_replicon_quinnet`); `bevy_replicon_renet` 0.21.0 (31 Oct) since `bevy_renet` 6.0.0 (30 Oct, PR #206); lightyear 0.31.0 released for 0.20 on 21 October, replicating through replicon 0.45; decision 4 chose replicon with renet2 (Volume 3, Chapter 14, written on 22 October) |
| Mesh formats | `bevy_obj`, `bevy_stl` | Ch. 16, 20 | `bevy_obj` 0.20 (0.20.0, 25 Oct; Volume 3, Chapter 7 runs it next to its own loader since 26 Oct); `bevy_stl` still on 0.18 |
| Scripting | `bevy_mod_scripting` (Lua and Rune since 0.24; Rhai until 0.23) | Ch. 15 | 0.20 |
| Terminal dashboards | `bevy_ratatui` | Ch. 11 | 0.20 |

### 5.2 Crates for topics Volume 1 does not cover

| Topic | Crates | Status |
|---|---|---|
| Very large worlds, GIS precision | `big_space` | release candidate 0.14.0-rc.0, built against Bevy 0.20.0-rc.2, not final 0.20; draft PR #83 |
| Map tiles | `bevy_slippy_tiles` | 0.19 |
| Reality capture (scanned plants as Gaussian splats) | `bevy_gaussian_splatting` | 0.20 (9.0.0, 25 Oct); default features on stable Rust |
| Flow visualization with GPU particles | `bevy_hanabi` | 0.20 (0.20.0, 1 Nov: the port, PR #576, merged 15 Oct, and the fixes merged 24 Oct); Chapter 12 on it since 2 Nov |
| Routing for automated vehicles (material flow) | `vleue_navigator`, `bevy_landmass` | `bevy_landmass` 0.20 (0.13.0, 27 Oct), with Recast's crates, in Chapter 12; `vleue_navigator` 0.20 (0.17.0, 27 Oct), not in the same lock file as landmass (`geo` 0.33 against 0.31) |
| Keyboard shortcuts, action mapping | `leafwing-input-manager`, `bevy_enhanced_input` | both 0.20; `bevy_enhanced_input` chosen (decision 5) |
| Grid-based visualization (cellular models, floor plans) | `bevy_ecs_tilemap` | 0.20.0, released on 21 Oct (the maintainer's #647; #646 and #643 closed) |
| Localization of tools | `bevy_fluent` | 0.20 (0.16.0, 26 Oct); Chapter 2 keeps its own loader and runs it next to it |
| VR and AR | `bevy_mod_openxr` | PR #212 |
| Frame pacing | `bevy_framepace` | 0.20 (0.23.0, 5 Nov) |
| Sensor and actuator nodes, gateways | ESP32 firmware and Raspberry Pi crates (Section 8.7) | independent of Bevy |

Bevy 0.20 has no built-in action-based input mapping, so the input crates still fill
a real gap.

### 5.3 Lower priority

- **Alternative UI approaches** (`bevy_hui` HTML-like templates (0.20), `bevy_flair`
  CSS styling (0.20), `bevy_lunex`, `haalka`): small user bases, and Volume 1 already
  covers `bevy_ui`, BSN and Feathers. At most a comparison section.
- **Behavior trees and state machines** (`bevior_tree`, `seldom_state`,
  `bevy_behave`): useful for agent-based models, but small; only `bevior_tree`
  supports 0.20 (0.12.0, 15 October). A candidate for further scope (Section 13).
- **Tweening** (`bevy_tweening`): nice for UI transitions, not central.
- **Settings and key-value storage** (`bevy_pkv`, `bevy_persistent`): Bevy 0.20 has
  `bevy_settings` (Volume 1, Chapter 26).
- **Transform gizmos** (`transform-gizmo-bevy`, `transform-gizmo-egui`): Bevy has
  `TransformGizmoPlugin` since 0.19.

### 5.4 Crates to leave out

| Crate | Reason |
|---|---|
| `bevy_rapier2d`, `bevy_rapier3d` | decision 2 (Avian); mentioned only as the alternative in Volume 2, Chapter 7 |
| `bevy_svg` | decision 3: `bevy_vello` renders SVG itself; fallback if `bevy_vello` misses 0.20, though itself on 0.19 until 0.20.0 (29 November). Since decision 42 Volume 3, Chapter 9 tessellates SVG with its own loader, which is what `bevy_svg` does; it stays out |
| `bevy_spatial` | Bevy 0.16, last release May 2025; Avian's spatial queries cover neighbor search (Volume 2, Chapter 10) |
| `bevy_urdf` | Bevy 0.16 (leaves a gap for robot models; `urdf-rs` plus a custom loader is an option; Volume 2, Chapter 9 builds its robot from Avian joints directly) |
| `oxidized_navigation`, `big-brain` | Bevy 0.15 |
| `bevy_plot`, `bevy_mod_billboard`, `bevy_remote_inspector` | abandoned (Bevy 0.6, 0.14, 0.15) |
| `bevy_webview_wry`, `bevy_save` | Bevy 0.16 |
| `iyes_perf_ui` | replaced by Bevy's `DiagnosticsOverlay` |
| `bevy_simple_subsecond_system` | Bevy 0.20 has a `hotpatching` cargo feature |
| `bevy_editor_cam`, `bevy_infinite_grid` | upstreamed into Bevy |
| `bevy_file_dialog` | Bevy 0.18; using `rfd` directly is simpler |
| `bevy_mqtt` | supports 0.20, but had 87 downloads in 90 days: a risky base for a chapter |
| `bevy_ratatui_camera` | Bevy 0.17 |
| `egui_node_graph2` | egui 0.29; `egui-snarl` is the maintained option |
| `bevy_serial` | few users; Bevy 0.20 only since 0.13.0 (13 November), and `bevy_serialport` supported it first |
| `rppal` | archived in July 2025; `gpiocdev` and `linux-embedded-hal` instead (decision 19) |
| `opcua` | no release since January 2024; `async-opcua` continues it |
| `rseip` | no release since 2022 |
| `bevy-hid`, `bevy_event_bus` | Bevy 0.18 and 0.19, few users |
| `bevy-sensor` | Bevy 0.18; renders views of OBJ models for sensor simulation, which render targets already cover (Volume 1, Chapter 24) |

## 6. Table of contents

Every chapter is planned (decision 6), in two volumes (decision 28): Volume 2 first,
then Volume 3, which builds on it. Numbers in brackets are the Volume 1 chapters each
one builds on; Section 10 gives the order to write them in. Appendix C's last entry
maps the single-volume numbers of earlier notes to these.

### 6.1 Volume 2: Simulation, Physics and Devices

Twenty chapters in four parts.

**Part I. Foundations**

1. **Data formats and loading flows:** `bevy_common_assets`, `bevy_asset_loader`
   [10, 16]
2. **Reproducible randomness:** `bevy_rand` [11]
3. **Saving scenarios:** `moonshine-save` [15]
4. **User-defined rules:** `bevy_mod_scripting` [15]
5. **Async ecosystems:** `bevy_tokio_tasks`, `bevy_defer`, `bevy_http_client`; the
   foundation of the signal and device chapters [13]
6. **Signals in the ECS:** sensors and actuators as entities, tags, timestamps,
   quality, units; device, simulation and replay as sources; simulated
   imperfections [7, 8, 9, 13]

**Part II. Physics with Avian** (Section 7)

7. **The physics step:** bodies and colliders, Avian's schedule and time, substeps,
   interpolation, debug rendering, physics without a window; Rapier as the
   alternative [6, 9, 11, 19]
8. **Material flow:** conveyors, sensors and collision events [7, 27]
9. **Mechanisms:** joints, limits, motors and a robot cell [8, 9]
10. **Spatial queries:** ray and shape casts as sensors, neighbor search in place of
    Volume 1's spatial hash, collider picking [12, 22]
11. **Reproducible physics:** determinism, the `enhanced-determinism` feature, seeds
    from `bevy_rand`, saving and restoring physics state, testing a physics
    simulation [11, 14, 15]
12. **Vehicles and routing:** automated guided vehicles as Avian bodies, and mobile
    robots on a navigation mesh with Recast and `bevy_landmass` [9, 12]

**Part III. Sensors and actuators** (Section 8)

13. **Industrial protocols:** MQTT, OPC UA and Modbus, with the application as client
    and as server [13, 17]
14. **ESP32 nodes:** `no_std` firmware with `esp-hal` and Embassy on an ESP32-S3;
    a message crate shared with the Bevy application; USB serial, Wi-Fi with MQTT,
    Bluetooth LE; the firmware itself in an emulator for readers without a board [13]
15. **Terminal dashboards:** `bevy_ratatui`, for headless boards reached over SSH and
    for long batch runs [11]
16. **Raspberry Pi at the edge:** GPIO, I²C and SPI from Linux; a gateway between
    ESP32 nodes and the plant network; a headless twin on the Pi; cross-compiling and
    deployment [11, 13, 28]
17. **Recording and replay:** signal logs in MCAP or Parquet, replay into the
    application, regression tests; Rerun as the comparison [11, 14, 16]
18. **Robots:** Zenoh and Copper; exchanging messages with ROS 2 systems [8, 17]

**Part IV. Closing the loop**

19. **Virtual commissioning and hardware in the loop:** OpenPLC drives the simulated
    plant; an ESP32 runs its real control firmware against the twin [27]
20. **Capstone: the twin, version 2** [27] (Section 9)

### 6.2 Volume 3: Engineering Tools and Visualization

Sixteen chapters in three parts. Volume 3 builds on Volume 2 and starts from its
twin.

**Part I. Building tools**

1. **Inspectors from reflection:** `bevy-inspector-egui` [15, 23]
2. **A tool workbench:** `egui_dock` or `egui_tiles`, `egui_table`, `egui_plot`,
   `rfd`; localizing a tool with Fluent, next to `bevy_fluent` [23, 26]
3. **Node graphs:** `egui-snarl` compared with the Volume 1 editor [22]
4. **Cameras for inspection:** the built-in `PanOrbitCamera` with touch input, and
   `bevy_panorbit_camera` [20] (Section 11)
5. **Shortcuts and input actions:** `bevy_enhanced_input` (decision 5), compared with
   `leafwing-input-manager` [21, 26]
6. **Developer tooling:** `bevy_brp_extras`, `bevy_brp_mcp`, `bevy_console`,
   `bevy_mod_debugdump`, with Avian's physics schedule as the example graph
   [6, 14, 17]

**Part II. Geometry and visualization**

7. **Engineering geometry:** `bevy_obj`, `bevy_stl`, compared with a custom loader,
   and Avian colliders from the loaded meshes [16, 20]
8. **Shapes as entities:** `bevy_prototype_lyon`, with `bevy_vector_shapes` for
   immediate-mode drawing [18, 19, 22]
9. **Symbols and annotations:** SVG symbols through `usvg` and lyon, text that stays sharp
   under zoom, annotations, `resvg` (decision 42), and the same symbols and labels
   drawn with `bevy_vello` (decision 46) [18, 19]
10. **Selection and highlighting:** `bevy_mod_outline` [22]
11. **Maps, grids and large worlds:** `big_space`, `bevy_slippy_tiles`,
    `bevy_ecs_tilemap`
12. **Flow visualization with GPU particles:** `bevy_hanabi` [25]
13. **Realistic views:** Bevy's physical light, atmosphere, materials and Solari's
    path tracer; the scanned hall with `bevy_gaussian_splatting` [18, 24, 25]
    (decision 32)
14. **Real-time ray tracing, a preview:** Solari's real-time lighting with MetalFX ray
    reconstruction, on Bevy at the head of its pull request #26306, in a workspace of
    its own; Bevy's Solari demo room and Chapter 13's hall, measured (decision 40)

**Part III. Many users, and a capstone**

15. **Multi-user tools:** `bevy_replicon` or `lightyear`, compared with BRP;
    replicating a physics simulation [17]
16. **Capstone: the twin as an engineering tool:** Volume 2's twin with a workbench,
    a schematic view and several operators [27] (Section 9.7)

## 7. Avian across both volumes

Decision 2 gives Avian a larger role than one physics chapter. It fits that role for
two reasons:

- **It is ECS-native.** Bodies, colliders and joints are components, and Avian's
  systems run in a schedule the reader can inspect and order against, so Volume 1's
  chapters on schedules, time and observers apply directly.
- **It is also a geometry engine.** Spatial queries, sensors, collision events and
  collider picking are useful even where nothing falls under gravity, for example as
  the sensors of a production line.

Volume 2 teaches it (Part II); Volume 3 uses it.

### 7.1 What the two volumes use

From `crates/avian3d/Cargo.toml` and `src/` on Avian's main branch, 15 October, checked
again on 19 October against commit `1070759b`, the merged port to 0.20, and on 20
October against the 0.8.0 release, which adds seven PRs to that commit and changes no
feature or module in this table (Appendix C). The rows for Volume 2's Chapters 7 to 11
and Volume 3's Chapters 6 and 7 are confirmed by their code, rerun against 0.8.0;
confirm the others when their chapters are written.

| Avian provides | Cargo feature or module | Chapters |
|---|---|---|
| Rigid bodies, colliders, mass properties | default | Vol. 2: 7, 8 |
| Fixed-time physics schedule (in `FixedPostUpdate`), substeps, transform interpolation | default; interpolation is part of `PhysicsPlugins`, opt-in per entity (there is no `interpolation` feature) | Vol. 2: 7 |
| Debug rendering with gizmos | `debug-plugin` (default); `PhysicsDebugPlugin` is added on its own, not by `PhysicsPlugins` | Vol. 2: 7 to 10 |
| Physics diagnostics, with an optional UI | the resources always; `bevy_diagnostic` writes them to Bevy's store (and exports `PhysicsTotalDiagnostics`), `diagnostic_ui` adds the UI | Vol. 2: 7; Vol. 3: 6 |
| Sensors and collision events | default | Vol. 2: 8 |
| Collision hooks: contact modification, used for the belts' surface speed | default; one set of hooks per app | Vol. 2: 8 |
| Joints (fixed, distance, prismatic, revolute, spherical) and joint motors | `xpbd_joints` (default); `LinearMotor`, `AngularMotor`, three `MotorModel`s | Vol. 2: 9 |
| Ray casts, shape casts, point and shape intersections | no feature: `SpatialQueryPlugin` is always in `PhysicsPlugins`, the queries need a collider backend (`parry-f32`); `RayCaster`s cast in `SpatialQuerySystems`, after the step | Vol. 2: 10, 11, 12 |
| Collider picking backend | `bevy_picking` (default); `PhysicsPickingPlugin` is added on its own | Vol. 2: 10; Vol. 3: 10 |
| Colliders from meshes: hulls, V-HACD decompositions, triangle meshes; `ColliderCachePlugin` is part of `PhysicsPlugins` | `collider-from-mesh` (default) | Vol. 3: 7 |
| Character controller utilities (move and slide) | module `character_controller`, no feature; `MoveAndSlide` in 0.8 | Vol. 2: 12 explains it and does not use it: it slides along what it meets, and a vehicle must stop (22 October) |
| Cross-platform determinism | `enhanced-determinism` (`libm` in Avian, `bevy_math`, parry and `bevy_heavy`); Avian's CI checks a 2D scene only | Vol. 2: 11 |
| Double precision | `f64`, `parry-f64` | Vol. 3: 11 |
| Serializable physics components | `serialize` (serde); not needed to save them with `moonshine-save`, which uses reflection | Vol. 3: 15 |
| Colliders for loaded scenes | `bevy_scene` (enables `bevy/bevy_world_serialization`; not a serialization feature) | none yet: Vol. 3, Chapter 7's models are assets of its own, not scenes |
| 2D physics | `avian2d` | Vol. 2: 12 (2D floor plans; next to `avian3d` in one app only with one of their `PhysicsInterpolationPlugin`s disabled, 22 October) |

### 7.2 Avian outside Volume 2's Part II

- **Volume 2, Chapter 19, Virtual commissioning:** the controller under test moves
  Avian bodies through actuator commands and reads Avian sensors (Section 8.8).
- **Volume 2, Chapter 20, Capstone:** the twin's physical mode (Section 9.4).
- **Volume 3, Chapter 6, Developer tooling:** Avian's physics schedule, with its own
  system sets, as the example for `bevy_mod_debugdump`; physics diagnostics next to
  Bevy's `DiagnosticsOverlay`. Written on 19 October: Avian runs under `MinimalPlugins`
  with `TransformPlugin` and the features `3d`, `parry-f32`, `parallel` and
  `bevy_diagnostic`; `PhysicsSystems::First` is not empty in debug builds
  (`assert_components_finite` reads `LinearVelocity`, so a drive there is an unordered
  conflict).
- **Volume 3, Chapter 7, Engineering geometry:** colliders from loaded OBJ and STL
  meshes: convex hulls, convex decomposition, triangle meshes, and what each costs.
  Written on 19 October with the features `3d`, `parry-f32`, `parallel`,
  `collider-from-mesh` and `debug-plugin`: the constructor systems run in `Update`, read
  vertices with the accessors that panic (so a mesh kept in the render world only must
  get its collider in the frame it arrives, or from the loader), and
  `ColliderConstructorHierarchy` makes one pass; the cache keys on the mesh's id and
  hands out stale colliders after a mesh changes.
- **Volume 3, Chapter 10, Selection:** builds on Volume 2's collider picking where it
  pays off most, on detailed CAD meshes, compared with mesh picking (Volume 1,
  Chapter 22). Written on 22 October with the features `3d`, `parry-f32`, `parallel`,
  `collider-from-mesh` and `bevy_picking`. Per ray, a triangle-mesh collider costs 0.15
  to 0.23 µs at any detail (parry keeps a BVH over the triangles), against about 1 ns per
  triangle through the mesh (498 µs at 508,364 triangles), and its hits are the visible
  surface; hulls and decompositions stop up to 418 mm short in the housing's open front.
  With physics paused, a static collider spawned is picked at once; one moved while
  paused is found nowhere until a physics step, because `transform_to_position` runs in
  `FixedPostUpdate` but the tree's boxes are refreshed only in `PhysicsSchedule`. An idle
  step with 100 static colliders costs about 15 µs, so the twin's discrete mode can run
  `PhysicsPlugins` for picking. `PhysicsPickingDiagnostics` is reset in the physics step:
  read it in `PreUpdate`.
- **Volume 3, Chapter 11, Large worlds:** Avian's `f64` feature next to `big_space`
  (whether the two work together is still to check). On 22 October Avian 0.8's manifest
  has `f64` and `parry-f64`; the section waits for `big_space`'s release.
- **Volume 3, Chapter 15, Multi-user:** one authority runs the physics; clients
  receive transforms and interpolate. What to replicate and what to predict. Written on
  22 October: a chute (`ch15-multi-user/src/chute.rs`) runs Avian 0.8 with the
  features `3d`, `parry-f32` and `parallel` on the server only; clients get
  `Transform`s at 10 Hz and interpolate them, by hand over Replicon or with lightyear's
  `interpolate_with` (Bevy 0.20 has no `Ease` for `Transform`). Avian writes
  `Transform` only when `Position` or `Rotation` changed, so a resting body costs
  nothing on the wire.

What a physics scenario must store (positions, velocities, transforms) and what it
rebuilds (colliders, joints) is Volume 2, Chapter 11's, written on 19 October.

### 7.3 Risks

- **Concentration.** One crate carries Volume 2's Part II and parts of seven other
  chapters. Avian 0.8 was released for Bevy 0.20 on 20 October, so the risk that the
  release misses the cutoff is gone; what remains is churn (below).
- **From the commit to the release** (done on 20 October; Appendix C). 0.8.0 is the
  pinned commit plus seven PRs: OBVHS 0.4 with a new insertion algorithm for the
  collider trees (#1085); swept CCD on Parry's new sweep (#1058), which also makes CCD
  respect collision layers and never sweeps a moving triangle mesh, polyline, height
  field, segment, triangle or voxel shape; a wider counter type (#1087), docs (#1086), a
  benchmark (#1040), and contact clustering (#1089) with its revert (#1091). #958 (one
  `Velocity` for `LinearVelocity` and `AngularVelocity`) and #817 (the fix for issue
  #776, the extra step after pausing `Time<Physics>`) did not make it and are still
  open in the milestone, so the chapters' names stand and Chapter 7 still measures the
  delay. Both workspaces moved without a change to their code; every program and test
  of Volume 2's Chapters 7 to 11 and 19 and of Volume 3's Chapters 6 and 7 was run
  again. If #958 lands in a later release, files of Chapters 7 to 11 and
  `twin2-physics` change.
- **Contact clustering.** #1089, merged on 19 October, turned on contact clustering in
  3D by default (manifolds with nearly parallel normals merged, at most four points
  each); #1091 reverted it before the release, as it "still had some stability
  issues". 0.8.0 has none, and the manifolds that Chapter 7's chute measures
  (`measure_contacts`) and Chapter 8's belts modify (`tangent_velocity`) are as the
  chapters describe. If it returns in a later release, compare Chapter 7's chute,
  Chapter 8's belts and `ch08_transit_times`, and Volume 3, Chapter 7's trimesh
  colliders, the case clustering is meant for; `cluster_contacts: false` in
  `NarrowPhaseConfig` would keep the old manifolds (not tried).
- **Layers changed on a resting body.** In 0.8.0, as at the pinned commit, a collider whose
  `CollisionLayers` change gets no new contact pairs until it moves: the broad phase
  pairs only proxies in `MovedProxies`, and inserting layers updates the proxy without
  adding it. A part that the vacuum cup lets go of where it rests is invisible to the
  barrier under it (Volume 2, Chapter 19). `twin2-physics` adds the changed colliders to
  `MovedProxies` (`pair_relayered`). The release did not touch the broad phase's
  pairing; worth an upstream issue.
- **Joints in saved worlds.** Avian's joints implement `MapEntities` and register
  `ReflectMapEntities`, but Bevy 0.20's world loading maps a component through the
  `Component` trait's own `map_entities`, which their derive leaves empty: a loaded
  joint names the bodies of the process that saved it (Volume 2, Chapter 11 saves the
  grip as data of its own). Unchanged in 0.8.0; worth an upstream issue.
- **Colliders from meshes.** In 0.8.0, as at the pinned commit, Volume 3, Chapter 7's
  tests show three traps: the collider cache keeps a mesh's entry when the mesh changes, so a reloaded
  model gets its old collider; `ColliderConstructorHierarchy` never serves a part whose
  mesh was not loaded at its one pass; and a constructor on a mesh already extracted to
  the render world panics. The chapter builds colliders in its loader instead. The
  tests pass against 0.8.0; each trap is worth an upstream issue. New in 0.8.0: a moving
  triangle mesh is never swept, and the chapter's triangle-mesh shaft, dropped onto a
  triangle-mesh V-block at about 1 m/s, now sinks 11 mm into it (54.8 mm against 65.9 mm
  at the pinned commit, the exact height 66.2 mm), with ten times the narrow phase; the
  chapter now shows it as the tunneling Avian's documentation warns of.
- **Churn.** Avian is pre-1.0 and changes its API between releases. Crates per
  chapter contain the damage, but each Avian release means revising up to thirteen
  chapters across the two volumes.
- **Time scales.** Volume 1's twin ticks every 0.5 s of simulated time; physics needs
  steps at Bevy's default of 64 Hz (Section 9.4, decision 18).

## 8. Sensors and actuators

In the contexts Volume 2 serves (digital twins, test benches, laboratory and
production equipment, robots), Bevy applications are connected to sensors and
actuators, and the hardware is mainly Raspberry Pi and ESP32 boards (directions 11
and 12, Section 2). The plan touched the subject in several places (Avian sensors,
joint motors, an MQTT feed); this section makes it a theme of its own, fixes the
terms, and gives it most of Volume 2: Chapter 6 (signals), Part III and Chapter 19.
Chapter numbers in this section are Volume 2's.

### 8.1 Two meanings, one interface

- **Simulated** sensors and actuators live inside the application: an Avian sensor at
  the end of a belt, a ray cast as a distance sensor, a joint motor as a drive, a
  render target as a camera. They are part of the model (Part II, Section 8.8).
- **Real** sensors and actuators are devices outside the process: a light barrier
  wired to a PLC, a temperature probe on an ESP32, a relay on a Raspberry Pi's GPIO, a
  drive behind Modbus, a robot behind ROS 2. Bevy reaches them only through a driver
  or a protocol, across an I/O boundary.
- **Both look the same to the rest of the application.** A sensor is an entity with a
  reading; an actuator is an entity with a command and feedback. Where the values come
  from (a device, the simulation, a recording) is a *source* plugged in behind them.
  That is what lets one twin run against the real plant, against itself, or against
  yesterday's data, and it is the thread through Volume 2.

### 8.2 The signal model (Chapter 6)

A sketch; the names are for the chapter to design:

- **Sensor entities** carry an identity (a tag from the configuration), the latest
  reading (value, unit, the device's timestamp, and a quality such as good, uncertain
  or bad, after OPC UA's status codes), a short history for plots, and a staleness
  check (no update within the expected period).
- **Actuator entities** carry the command the application wants, the feedback the
  device reports, and the command's state (sent, acknowledged, failed, timed out). A
  command has not taken effect until the feedback says so.
- **Relationships** (Volume 1, Chapter 8) place them: a sensor mounted on a station,
  an actuator driving a conveyor.
- **A tag map**, loaded as an asset (Chapter 1), connects each entity to its external
  address (an MQTT topic, an OPC UA node, a Modbus register, a GPIO line, a field of an
  ESP32 message), with scaling and units. Units travel with the values, or are typed
  at the boundary with `uom` (to evaluate).
- **Edges and limits** (a light barrier interrupted, a temperature over its limit)
  become messages and observers (Volume 1, Chapter 7).

### 8.3 The I/O boundary (Chapters 6, 13, 14 and 16)

- **Devices never block a frame.** Drivers run on tokio tasks or threads (Volume 1,
  Chapter 13; Chapter 5) and exchange data with the ECS through channels. Inbound, a
  system drains the channel each frame or fixed step and writes readings; outbound, a
  system sends changed commands to the driver.
- **Two clocks.** Sample rates are independent of the frame rate. Readings keep the
  device's timestamp, and plots and recordings use it, not the frame time. In the
  twin, readings enter in a set before the simulation tick and commands leave in a set
  after it.
- **Links fail.** Each link has a state (connected, reconnecting, lost); a lost link
  marks its readings bad instead of leaving the last value on screen.

### 8.4 What Bevy should and should not do

- **Bevy is supervisory, not real-time control.** Its frame loop and fixed timestep
  give no hard real-time guarantees (Volume 1, Chapter 9). Closed loops with hard
  deadlines stay in the PLC, the drive or the ESP32's firmware; the Bevy application
  reads, displays, simulates, records and sends setpoints.
- **Safety never depends on the application.** Emergency stops, interlocks and guards
  stay in hardware and in the controller; commands from the application pass through
  the controller's own checks.
- **Writing to real actuators** needs an explicit write mode, confirmation for
  operator commands, rate limits, a heartbeat so the controller notices when the
  application stops, and a defined state on disconnect.
- These rules become a recurring box in every chapter that writes to a device, next to
  "when not to use the crate".

### 8.5 Sources, and what they make possible

| Source | Sensor readings come from | Actuator commands go to | Used for |
|---|---|---|---|
| Device | a driver or protocol client | the real actuator, through its controller | monitoring, operator panels, test benches |
| Simulation | the twin's model (queue state, Avian sensors, ray casts) | the twin's model (belt speeds, joint motors) | development, what-if runs, training |
| Replay | a recorded log, at its original timing or faster | a log, never a real device | debugging, regression tests, demonstrations |

Mixing sources gives the classic uses of a digital twin:

- **Shadow mode:** the twin runs next to the plant, fed by its real inputs, and
  compares predicted with measured values (drift, anomalies).
- **Virtual commissioning:** a real or soft controller runs its program against the
  simulated plant. The twin presents its simulated sensors and actuators through a
  real protocol (as an OPC UA or Modbus server), so the controller cannot tell it from
  the machine (Chapter 19, with OpenPLC; decision 13).
- **Hardware in the loop:** one real device in an otherwise simulated plant, for
  example an ESP32 running its production firmware while the twin plays everything
  around it (Chapter 19).

### 8.6 Raspberry Pi and ESP32

Direction 12 makes the devices concrete: ESP32 boards, the S3 by default (decision
14), and the classic, Linux-based Raspberry Pi, not the Pico (decision 15).
Each has its own role:

| | ESP32 family | Raspberry Pi | Desktop |
|---|---|---|---|
| Role | sensor and actuator node next to the machine | gateway and edge computer | twin, workbench, operator tools |
| Runs | `no_std` Rust firmware with Embassy: `esp-hal`, `esp-rtos`, `esp-radio` (decision 17) | Linux, Rust services, a headless Bevy app | the Bevy application |
| Reaches sensors and actuators through | its own GPIO, ADC, I²C, SPI, PWM and CAN (TWAI) | GPIO with `gpiocdev`, I²C and SPI with `linux-embedded-hal` (decision 19) | the Pi or the ESP32 |
| Talks to the rest over | USB serial, Wi-Fi (MQTT), Bluetooth LE, ESP-NOW | Ethernet or Wi-Fi: an MQTT broker, OPC UA, Modbus | MQTT, OPC UA, Modbus, serial |

What the two chapters on boards (14 and 16) teach:

- **One message crate.** A `no_std` crate with the message types (serde), encoded with
  `postcard`, shared by the ESP32 firmware, the Pi and the Bevy application. The
  compiler keeps the three in agreement, and the crate's version is the protocol's
  version. Over serial, `postcard`'s COBS framing separates the messages. The firmware
  has no allocator, so the types use fixed-size arrays or `heapless` collections, not
  `String` or `Vec`.
- **One driver, two boards.** Sensor drivers written against `embedded-hal` 1.0 run on
  the ESP32 (`esp-hal` implements the traits) and on the Pi (`linux-embedded-hal`, and
  `gpiocdev-embedded-hal` for pins), so
  the same driver crate reads the same sensor on both.
- **Three links from an ESP32 to Bevy:** USB serial straight into the application
  (`bevy_serialport`, or `serialport` on a task); Wi-Fi and MQTT through a broker,
  often on the Pi (`rust-mqtt` or `minimq` on the ESP32, both MQTT 5, `minimq` also
  3.1.1 since 0.13.6, `rumqttc` in the application); Bluetooth LE (`trouble-host` on the ESP32, `btleplug` in the
  application).
- **Bevy on the Pi.** A headless Bevy application (Volume 1, Chapter 11) runs the twin
  core next to the line and needs no GPU. A windowed or touch operator panel on the Pi
  depends on how well wgpu runs on the Pi's GPU: measure on the target model before
  planning around it.
- **Building and deploying.** Cross-compiling for 64-bit ARM Linux (`cargo-zigbuild`;
  `cross` has had no release since 2023) and running as a service on the Pi; `espflash` to flash the ESP32. The
  RISC-V members of the family (ESP32-C3, C6, H2, S31) build with upstream Rust; the
  Xtensa ones (ESP32, S2, S3) need Espressif's toolchain, installed with `espup`. The
  examples use the S3 (decision 14). Volume 1 covers neither topic.
- **Readers without hardware.** The message crate and the firmware's logic also build
  for the host, so a simulated device can stand in for a board, behind a
  pseudo-terminal; and the firmware's own image runs in esp32sim, an emulator of the
  S3, on the same simulated bench (decision 34).
- **Not `rppal`.** The usual Raspberry Pi crate was archived in July 2025: it works up
  to the Pi 5 but gets no more updates. `gpiocdev` (the Linux GPIO character device)
  and `linux-embedded-hal` work on every Pi and on other Linux boards, but they are two
  stacks: `linux-embedded-hal` builds its GPIO pins on the older `gpio-cdev`, while
  `gpiocdev-embedded-hal` gives `gpiocdev` the `embedded-hal` traits. The book uses
  `gpiocdev` with `gpiocdev-embedded-hal` for GPIO and `linux-embedded-hal` for I²C and
  SPI (decision 19).

### 8.7 The crates

Status on 15 October, versions checked again on 19 October (Appendix A.3). Most of
these are not Bevy crates but drivers and protocol stacks used from tasks, so they do
not wait for Bevy releases; that also makes the signal model and the I/O boundary
matter more than any plugin.

| Area | Crates | Notes |
|---|---|---|
| Serial ports | `bevy_serialport` (Bevy 0.20), `serialport`, `tokio-serial` | `bevy_serialport` wraps `tokio-serial`; same author as `bevy_mqtt`, small user base; 0.13 also writes bytes (`send_message(port, Bytes)`), but has no reconnection or link state, so Chapter 14 uses `tokio-serial` inside a `twin2-io` driver |
| MQTT | `rumqttc` (application), `rust-mqtt` or `minimq` (ESP32), `rumqttd` (a broker in Rust), `sparkplug-rs` (Sparkplug B payloads and topic names) | `rust-mqtt` speaks only MQTT 5 and the book's nodes use MQTT 5 (`minimq` can also speak 3.1.1 since 0.13.6, 20 November), so the broker must too (Mosquitto does, and `rumqttd`), while Sparkplug systems may expect MQTT 3.1.1; `sparkplug-rs` has no session handling (birth and death messages, sequence numbers, rebirth) |
| OPC UA | `async-opcua` (client and server, pure Rust), `open62541` (bindings to the C library) | `async-opcua` continues `opcua`, whose last release was in January 2024 |
| Modbus | `tokio-modbus` (client and server), `rmodbus` | |
| ESP32 firmware (`no_std`, decision 17) | `esp-hal`, `esp-rtos` (scheduler and Embassy integration), `esp-radio` (Wi-Fi, Bluetooth, ESP-NOW; in beta), `embassy-executor`, `embassy-net`, `embassy-sync`, `embassy-time`, `trouble-host` (Bluetooth LE), `embedded-tls`, `heapless`, `esp-generate` (project template), `espflash` | `esp-idf-svc`, the `std` route, is not used |
| Raspberry Pi | `gpiocdev` with `gpiocdev-embedded-hal` (GPIO), `linux-embedded-hal` (I²C, SPI) | decision 19; `linux-embedded-hal`'s own GPIO pins build on the older `gpio-cdev`; `rppal` is archived |
| Shared messages | `postcard`, `serde` | |
| Other buses and devices | `socketcan` (CAN on Linux, for example a CAN HAT on the Pi), `ethercrab` (EtherCAT), `hidapi`, `nusb`, `btleplug` | sections, not chapters |
| Robotics | `zenoh`, Copper (`cu29`); for ROS 2 interoperability, Zenoh or `ros2-client` (pure Rust), not `r2r` or `rclrs`, which need a ROS 2 installation (decision 16) | Copper's demo robot (`cu_rp_balancebot`) runs on Raspberry Pi drivers, or in a Bevy and Avian simulation, or as a deterministic replay of its logs; Copper's releases follow Bevy's: 1.3 on Bevy 0.19, 1.4.0 (9 December 2026) on 0.20.1 |
| Recording | `mcap` (the log format of Foxglove and ROS 2), `parquet` | |
| Sensor data outside Bevy | `rerun` | the "when not to use Bevy" comparison in Chapter 17 |
| Units | `uom` | |

### 8.8 Simulated sensors and actuators

Part II's physics chapters name the real device each simulated element stands for,
and the signal model (Chapter 6) connects them to the rest:

| Real device | Simulated as | Mechanism | Chapters |
|---|---|---|---|
| Light barrier, proximity switch | a sensor collider at the right place | Avian sensors and collision events | 8 |
| Light curtain, laser distance sensor, 2D lidar | a ray cast, or a fan of them | Avian spatial queries | 10 |
| Encoder on a belt or a joint | the body's or joint's position, read each step | transforms, joint state | 8, 9 |
| Motor, drive, belt | a joint motor, or a belt whose contacts carry a set surface speed | Avian joint motors, collision hooks | 8, 9 |
| Pneumatic cylinder, linear axis | a prismatic joint with limits and a motor | Avian joints | 9 |
| Gripper, vacuum cup | a fixed joint created on grip and removed on release | Avian fixed joints, with a `linked_spawn` relationship | 9 |
| Camera, depth camera | a render target | Bevy rendering (Volume 1, Chapter 24) | 6 |
| Temperature, pressure and other process values | a formula or a small model | plain systems | 6 |
| The imperfections of every real sensor | noise, quantization, delay, dropouts and stuck values added to the ideal value | `bevy_rand` streams (Chapter 2) | 6 |

The imperfections matter: control logic tested only against perfect signals fails on
the first noisy one.

On 19 October Chapters 8 to 10 had built their rows, except the encoder on a belt.
Chapter 10 added a beam barrier, a laser distance sensor, a measuring light curtain and
a scanner (`twin2-physics::sensing`; the 2D lidar is a `Scanner` in a horizontal
plane, used as a profile scanner in Chapter 10 and left to Chapter 12 on vehicles).
Their mechanisms live in `twin2-physics` and know nothing about the twin; the twin's
stops and drives are not actuators yet, and the robot cell's ten signals and the
belts' entry lasers (`<station>.infeed_distance`) are not in the twin's tag map
(Appendix C).

### 8.9 Effects on the rest of the plan

- **Seven chapters** (Section 6.1): Chapter 6 closes Part I, so the physics chapters
  can use the signal model; Part III holds Chapters 13, 14 and 16 to 18, next to the
  terminal dashboards (15) that the Raspberry Pi chapter uses; Chapter 19 opens Part
  IV.
- **Chapter 5** keeps tokio, `bevy_defer` and HTTP and becomes the foundation of the
  signal and device chapters; MQTT moves to Chapter 13.
- **The twin, version 2** gets a signal layer and separates the plant from its
  control (Section 9.3), so a script, a PLC or an ESP32 can control the simulated line.
- **Readiness:** Chapters 6, 13, 14, 16 and 17 depend on drivers and protocol stacks,
  not on Bevy releases, so they were written first, on 15 and 16 October (Section 10).

## 9. The twin, version 2

Volume 2 builds version 2 of the twin (Sections 9.1 to 9.6); Volume 3 extends it into
an engineering tool (Section 9.7).

### 9.1 Starting point

Volume 1's twin (Volume 1, Chapter 27) is three crates:

- `twin-core`: the simulation model, about 1,350 lines including tests. No
  rendering; it runs under `MinimalPlugins`.
- `twin-viz`: the 3D view, picking, a hand-built inspector and a KPI dashboard, with
  Feathers and BSN.
- `twin-app`: the windowed binary, and a headless binary for batch runs and a BRP
  server.

It is a time-stepped queueing model. One tick is 0.5 s of simulated time. Stations
have log-normal cycle times and exponential failures, each station with its own
hand-seeded `ChaCha8Rng`. Conveyors are FIFO queues with a capacity and a transit
time. Parts have no position in the model: `twin-viz` places them along a conveyor
from the time they got on. The line is built in code: the `Default` of `LineConfig`
(the `demo_line` region that Volume 1's Chapter 27 includes).

Volume 1's Chapter 27 includes 40 anchored regions of these crates, so Volume 1's text depends
on the code staying as it is. Decision 7 keeps it that way.

### 9.2 What version 2 replaces

Version 2 starts from a copy of Volume 1's code and refers to Volume 1, Chapter 27 for
everything it keeps. Where Volume 1 built something by hand, version 2 uses a crate:
in Volume 2 for the model, in Volume 3 for the interface.

| Volume 1's twin | Version 2, in Volume 2 | Volume 2, chapter |
|---|---|---|
| A `ChaCha8Rng` per station, seeded by hand from a master seed | `bevy_rand` streams, seeded from the line configuration | 2 |
| The line built in code (`LineConfig`'s `Default`) | Line and layout from TOML assets (decision 26), hot reloaded; loading states with `bevy_asset_loader` | 1 |
| Headless batch runs that print a report | A terminal dashboard for batch runs with `bevy_ratatui` | 15 |
| Mesh picking on station boxes | Collider picking (Avian) | 10 |
| Conveyors as FIFO queues | Kept as the discrete mode, with a physical mode next to it (Section 9.4) | 7, 8 |

Version 2 keeps the rest of Volume 1's interface: the Feathers and BSN panels, the
hand-built inspector, the KPI dashboard, the gizmo box around the selected station,
the built-in camera with Volume 1's mouse mapping, and keys read directly. Volume 3
replaces them:

| Volume 1's twin | In Volume 3 | Volume 3, chapter |
|---|---|---|
| A hand-built inspector panel (Feathers) | `bevy-inspector-egui` | 1 |
| KPI dashboard and alarm list (Feathers, BSN) | A docked egui workbench: 3D view, `egui_plot` trends, `egui_table` station lists | 2 |
| Mouse-only mapping for the built-in `PanOrbitCamera` | Touch input for the built-in camera (decision 23) | 4 |
| Hard-coded keys (Space pauses) | Input actions with `bevy_enhanced_input` (decision 5) | 5 |
| A BRP server with a custom method | Plus `bevy_brp_extras`, `bevy_brp_mcp` and `bevy_console` commands | 6 |
| Boxes as station geometry | Station models from OBJ or STL files, with colliders | 7 |
| A gizmo box around the selected station | Outlines with `bevy_mod_outline` | 10 |

### 9.3 Structural refactorings

Volume 1's structure was designed for one discrete model, one window and one user.
Version 2 changes it where the extensions of Volumes 2 and 3 need it. All twelve
refactorings happen in Volume 2 (decision 28); Volume 3 relies on them:

1. **Split the model from the simulation.** `TwinCorePlugin` registers the types,
   messages and resources and adds the systems. Split it into a model plugin (types,
   reflection, relationships, messages) and a simulation plugin (the tick).
   Scenario loading (Volume 2, Chapter 3) and, in Volume 3, the inspector and
   replication clients (Chapters 1 and 15) need the types without running the
   simulation.
2. **A transport seam.** `transfer_parts` hands parts between stations and conveyors,
   and also decides when a part has crossed a conveyor (`Conveyor::pop_arrived`).
   Separate the two: stations take parts from a conveyor's arrival end, and a
   transport model decides when parts arrive there. The FIFO with a transit time
   becomes the discrete transport; Avian is the physical one (Section 9.4).
3. **Layout in the model.** Station and conveyor positions are computed in `twin-viz`
   (`station_position`, `STATION_SPACING`). Move them into the configuration, so the
   3D view, physics and, in Volume 3, the schematic share one layout (Volume 2,
   Chapters 1 and 8; Volume 3, Chapters 8 and 9).
4. **Part positions from the transport.** `twin-viz` interpolates each part along its
   conveyor. In version 2, Avian moves the parts in the physical mode. In the discrete
   mode, positions are still computed from each conveyor's load and the clock, as in
   Volume 1, but next to the layout instead of in the view, so every view and every
   replication client computes them the same way and only the loads are replicated
   (decision 20).
5. **Entity references that survive saving and replication.** `WorkSlot::part` and
   `Carried::part` hold `Entity` values. Bevy maps relationships itself, but these
   fields need entity mapping for `moonshine-save` (Volume 2, Chapter 3) and
   `bevy_replicon` (Volume 3, Chapter 15).
6. **A configuration that can change at run time.** Volume 1 spawns the line once at
   `Startup`; version 2 rebuilds it when its configuration asset changes or a
   scenario is loaded (Volume 2, Chapters 1 and 3).
7. **The view split into plugins.** `TwinVizPlugin` adds the camera, scene, picking,
   inspector and dashboard together. Version 2 separates the 3D scene from the UI, so
   Volume 1's panels and, in Volume 3, the workbench, the schematic and a remote
   client each take what they need.
8. **Separate the plant from its control.** In Volume 1 the station systems both
   model the machines and decide what they do: take a part when starved, hand it off
   when the conveyor has room. Version 2 separates the plant (stations, belts,
   sensors, actuators) from the control logic that reads sensors and writes actuator
   commands. The built-in rules are one controller; a script (Volume 2, Chapter 4), a
   PLC or an ESP32 over a protocol are others (Volume 2, Chapters 13 and 19).
9. **A signal layer.** Sensors and actuators become entities between the model and
   everything outside it (Section 8.2). Both modes produce readings and consume
   commands, and a recording or a device can replace the model as their source.
10. **Line-wide state on the line entity.** Volume 1 keeps `LineKpis`, `AlarmLog` and
    `SimSpeed` in resources and the run state in `SimState`. `bevy_replicon` replicates
    entities and components only, so version 2 keeps this state on the line entity
    (decision 20), ready for replication in Volume 3, Chapter 15. `SimState` stays and
    follows the line's run state, so Volume 1's run conditions keep working (decision
    31).
11. **Saveable random state.** Volume 1's `StationRng` does not derive `Reflect`.
    Version 2's generators (`bevy_rand`, Volume 2, Chapter 2) must be reflectable, so
    a saved scenario restores them (Volume 2, Chapter 3; decision 25).
12. **A loading state.** Volume 1's `SimState` starts in `Running`. Version 2 starts
    in an application state that loads the configuration assets (`Loading`, `Ready`,
    `Failed`; Volume 2, Chapter 1; decision 25), with `SimState` as a sub-state of
    `Ready`. Each process loads for itself, so this state is neither saved nor
    replicated (decision 31).

**Status on 19 October**, from the code:

- **Done:** 1 (`TwinModelPlugin` and `TwinSimPlugin`), 2 and 4 (Chapter 8: `Transport`
  on each conveyor, the set `SimSystems::Transport`, `discrete_positions` in
  `twin2-core`; Chapter 9 adds a second seam, `LineExit` on the last station), 3, 5, 6,
  8 (`twin2-control`, Chapter 4), 9, 11 and 12.
- **Partly done** on 19 October: 7, where the camera, the signal panel and the view of
  the physical mode were plugins of their own, but `TwinVizPlugin` still added the 3D
  scene and the Feathers panels together; and 10, where the run state was on the line
  entity (decision 31), but `LineKpis`, `AlarmLog` and `SimSpeed` were still resources.

**Status on 22 October:** all twelve done (Appendix C).

- **7:** `TwinVizPlugins` is a plugin group of six: `TwinScenePlugin` (the hall, belts,
  parts, and each station's transform at its footprint, unscaled),
  `TwinStationBoxesPlugin` (a box per station, as a child that follows the station's
  `Pickable`), `TwinCameraPlugin`, `TwinSelectionPlugin`, `TwinPanelsPlugin` (Feathers:
  dashboard, inspector, labels) and `TwinKeysPlugin`. Any can be disabled.
- **10:** `LineKpis`, `KpiHistory`, `AlarmLog`, `PartSerials` and `SimSpeed` are
  components that `ProductionLine` requires. A rebuild needs no resets, and keeps the
  old line's run state and speed. Scenarios save the first four on the line (format 2;
  the migration from format 1 moves the resources onto the line entity); the speed is
  not saved, and a loaded line keeps the speed of the line it replaces.
  `TwinCorePlugin::speed` sets the first line's speed. `line_state` and `run_time_s`
  read the line's state from a `World`.

### 9.4 Two modes: discrete and physical

Decision 2's largest effect. Version 2 runs in either mode, chosen at startup:

| | Discrete (Volume 1's model) | Physical (Avian) |
|---|---|---|
| Conveyor | FIFO with a capacity and a transit time | A belt carrying parts as rigid bodies; capacity follows from length and part size |
| A part arrives | when `transit_s` has elapsed | when it enters a sensor at the end of the belt |
| Step | 0.5 s; 1/64 s for lines whose cycles last seconds (Chapter 11) | 64 Hz, Bevy's default (decision 18), with substeps |
| Speed | an eight-hour shift in 0.5 to 1 s, headless (Volume 1, Chapter 27), so a year in 10 to 20 minutes; at a step of 1/64 s about 30 times slower (Chapter 11) | headless, an hour in 14 to 22 s (267 times real time, 184 with the robot cell, about 165 with the line's watch; Chapters 8 to 10); in a window, at most 16 times real time |
| Good for | what-if batch runs, KPIs, optimization | mechanisms (robot cell, vehicles), collisions, jams, visual fidelity |

The two modes check each other: transit times measured in the physical mode
calibrate the discrete one (`conveyor_transit_s`), KPIs from both must agree within
known bounds, and the Little's law test from Volume 1, Chapter 27 applies to both.

Settled by Volume 2, Chapters 7 and 8 (19 October; Appendix C):

- **The clock.** The twin owns `Time<Fixed>` and sets it from the line file's
  `step_s`; Avian steps in `FixedPostUpdate`, right after the twin's tick, so every
  tick is a physics step. `TwinPhysicsPlugin` replaces a step longer than 1/30 s with
  1/64 s, and runs six substeps at a length unit of 0.1. At 1/64 s the `f32` countdowns
  are exact. Pause and speed act on the virtual clock, not on `Time<Physics>`.
- **Executors.** Every fixed schedule stays single-threaded, as in Volume 1. The
  model alone at 64 Hz ran at about 1,150 times real time, 590 with Avian's empty step,
  and 169 with Bevy's multithreaded executor in the fixed schedules. Avian's own
  schedules use the single-threaded executor anyway.
- **Speed control.** The physical mode caps the speed at 16 times real time.
- **Agreement.** An hour with seed 42 gives the same KPIs in both modes (63 good, 1
  scrapped, lead time 7.3 min), also with the robot cell. Only the front part of a
  physical belt arrives, which matters to Chapter 4's dispatch rules.

Settled by Volume 2, Chapter 11 (19 October; Appendix C):

- **Determinism.** Both modes keep a determinism test. On one machine the physical
  mode gives the same state hash however the steps are sliced into updates (1, 64 or
  3,840 per update), with Avian's `parallel` feature on one or six compute threads, and
  with the static scene spawned in reverse order. Two things break it: a stream shared
  between a sensor and the model, and an order of systems the schedule leaves open
  (unordered systems ran in the reverse of the written order). Streams are keyed by
  name, never by `Entity`. Across platforms the twin offers `enhanced-determinism` as a
  feature, off by default: it swaps the platform's math functions for `libm`, changes
  every hash on the same machine, and is checked by Avian's CI on a 2D scene only.
- **Physical state in scenarios.** `SavedExtras` lets the physics plugin add `Position`,
  `Rotation` and both velocities to the saved lists; a save after half an hour,
  continued in a new process, gives the uninterrupted hour's report. Physical branches
  run. The discrete mode refuses a physical scenario (the step is in the structure
  hash).
- **Calibration.** The discrete mode gains an optional model of the robot cell, the
  line file's `[cell]` table (`transit_s`, `cycle_s`, `cycle_cv`, `buffer`): a
  conveyor and a server, measured by `twin2-calibrate` over eight physical hours of
  `line1-fast`, a line whose cycles of about 3 s let the cell decide the throughput.
  Calibrated, the discrete mode gives the physical mode's KPIs (774 ± 62 parts an hour
  against 775 ± 62, lead time 1.96 against 1.95 min, WIP 26.1 in both, the last station
  blocked 38.4% against 38.2%); without the cell it reports 877 parts, 0.98 min and a
  WIP of 14.9. Both modes must step short against the cycles: at 0.5 s every cycle
  ends on the next tick, which cost `line1-fast` 6% of its throughput, so its file sets
  1/64 s, and the discrete mode then runs an hour in 4.2 s against the physical mode's
  38 (dev profile). The conveyors need no calibration: the physical mode sets each
  belt's speed from `transit_s`.

Settled by Volume 2, Chapter 20 (25 October; Appendix C):

- **Executors, again.** "Every fixed schedule stays single-threaded" held for the
  physical mode only: `TwinCorePlugin` switched `FixedUpdate` alone, as Volume 1's
  `twin-core` does, and Bevy puts systems of its own into the other fixed schedules
  (`bevy_time`'s `signal_message_update_system` in `FixedPostUpdate`; with gizmos, one
  per group in `FixedFirst` and `FixedLast`). A sampled profile put 43 % of the main
  thread in the multithreaded executor. The core now switches all five: an eight-hour
  shift of line 1 went from 0.96 s to 0.43 s (M4 Pro, idle, dev profile), every test and
  the golden recording unchanged. What remains: the signal layer about two fifths of the
  time, `ask_service` a fifth (nine tenths of it building a `QueryState` per tick,
  Chapter 20's Exercise 1), the transfers a tenth.
- **Agreement, measured.** `twin2-compare modes` (decision 37's margins, pairs with the
  same seed, 8 h after 1 h): on line 1, eight pairs, equivalent on throughput (+0.25
  parts/h, 90 % CI (+0.19, +0.31), margin 1.06), lead time (-0.04 min, (-0.05, -0.03),
  margin 0.49) and WIP (+0.08, (-0.08, +0.23), margin 0.44); the pilot asked for at
  most three pairs, where independent runs needed 269 per model. The throughput's offset
  is the discrete mode's half-second tick, a quarter of a second per cycle at the Mill:
  `line1-fine`, line 1 at 1/64 s, gives +0.00 on every figure, and two of three seeds
  write the physical mode's hourly CSV byte for byte (the third differs in one average
  lead time, 10.63 against 10.64 min). A physical replication of 9 h takes about 200 s,
  a discrete one 0.6 s (17.6 s at 1/64 s).

### 9.5 New capabilities

| Capability in Volume 2 | Crates | Volume 2, chapter |
|---|---|---|
| A robot cell that moves finished parts from the end of the line onto a short packing line (decision 21), with joints and motors; built on 19 October as a SCARA arm with a pneumatic quill and a vacuum cup | Avian | 9 |
| Light curtains and distance sensors as ray casts; jam detection with shape queries | Avian | 10 |
| Automated guided vehicles carrying finished parts to a warehouse: track-guided tote carriers in the physical mode, servers with measured trip times in the discrete mode (written on 22 October); mobile robots on a navigation mesh in the chapter's crate, not the twin (27 October) | Avian, `petgraph`; the chapter's robots: Recast and `bevy_landmass` | 12 |
| The signal layer: every sensor and actuator as a tag, fed by the model, a recording or a device | `mcap` | 6, 17 |
| The twin as an OPC UA and Modbus server, and as an MQTT client | `async-opcua`, `tokio-modbus`, `rumqttc` | 13 |
| ESP32 nodes measuring a real station, feeding the twin in shadow mode | `esp-hal`, Embassy, `postcard`, MQTT | 14 |
| A Raspberry Pi gateway next to the line, running the headless twin core | `gpiocdev`, `linux-embedded-hal`, an MQTT broker | 16 |
| Virtual commissioning and hardware in the loop: OpenPLC or an ESP32 controls the simulated line | the signal layer, Chapter 13's servers | 19 |
| Saved what-if scenarios, including physics state | `moonshine-save` | 3, 11 |
| User-defined dispatch and maintenance rules | `bevy_mod_scripting` | 4 |

| Capability in Volume 3 | Crates | Volume 3, chapter |
|---|---|---|
| A schematic 2D view: lyon draws the line elements as pickable entities, and standard symbols from SVG files and annotations as meshes (decision 42; Vello in the first plan, and in Chapter 9 beside the meshes since decision 46) | `bevy_prototype_lyon`, `usvg` | 8, 9 |
| Several operators watching and controlling one twin | `bevy_replicon` or `lightyear` | 15 |
| Optional: the plant on a site map, flows as particles, a scanned hall as backdrop | `big_space` and `bevy_slippy_tiles`, `bevy_hanabi`, `bevy_gaussian_splatting` | 11, 12, 13 |

### 9.6 Code and process

- **New crates named `twin2-*`**, in Volume 2's own Cargo workspace (decision 9). They
  do not depend on Volume 1's crates. The ESP32 firmware (`twin2-node`) lives in a
  workspace of its own, with its own target and toolchain, and depends on
  `twin2-messages`.

  | Crate | Contents | Built in Volume 2, chapters |
  |---|---|---|
  | `twin2-core` | the refactored model, the transport seam and the discrete transport, the decisions the plant asks, the twin's signals, the discrete model of the robot cell (`[cell]`), who runs the cell (`cell_control`), the tote dock and the discrete model of the vehicles (`[vehicles]`, `delivery`) | 1–4, 6, 8, 9, 11, 12, 19, 20 |
  | `twin2-control` | the built-in rules, the scripting host, routing to external controllers (decision 25) | 4 |
  | `twin2-scenarios` | configuration assets (TOML, CSV), the loading state, saving, with the extras other plugins add (`SavedExtras`) | 1, 3, 11 |
  | `twin2-signals` | the signal layer: sensors, actuators, quality, the tag map, simulation, replay and device sources; stuck sensors on purpose (`StuckAt`) | 6, 19 |
  | `twin2-io` | the tokio runtime, the driver shape, link state | 5 |
  | `twin2-protocols` | MQTT, OPC UA and Modbus clients and servers over the signal layer; the ESP32 node driver; the process image's hold, watchdogs that hold chosen actuators, a controller in the loop (`node::hil`, `node::sim_cell`) | 13, 14, 19 |
  | `twin2-recording` | MCAP recording and replay of signals | 17 |
  | `twin2-physics` | the physics step (`TwinPhysicsPlugin`), belts and barriers, the physical transport, mechanisms (cylinders, encoders, a vacuum cup, a SCARA arm), the robot cell and packing line, sensors from spatial queries and the line's watch (stations as bodies, entry lasers, jams), physics state in scenarios; the cell as remote I/O (`cell_io`); vehicles on a track network (`vehicles`) and the twin's tote carriers (`delivery`) | 7 to 12, 19 |
  | `twin2-messages` | `no_std` message types shared with the firmware | 14 |
  | `twin2-node` | the station node's ESP32 firmware, in its own workspace (`code/firmware/`) | 14 |
  | `twin2-cell` | the ESP32 firmware that controls the robot cell, on its pins or in the loop (with `twin2-cell-logic`, in `code/firmware/`) | 19 |
  | `twin2-viz` | the 3D scene and panels of Volume 1's twin as a plugin group (`TwinVizPlugins`, refactoring 7), with a signal panel, a view of the physical mode (feature `physics`) and collider picking | 6, 8, 9, 10, 20 |
  | `twin2-app` | the binaries (`--physical` with the feature `physics`, `--obstacle-at`, `--cell-node`, `--hold`, `--watchdog-hold`), a terminal dashboard for headless runs, BRP, `twin2-calibrate`, `twin2-compare` (with `compare` and a copy of Chapter 2's `stats`), the plants (`line1-fine` since Chapter 20) | 1, 3, 4, 8 to 11, 13 to 17, 19, 20 |
  | `twin2-edge` | the slim headless twin for the Raspberry Pi: `twin2-app`'s headless binary without rendering, windows, audio or physics, and a simulated station node | 16 |

  The table follows the code as written on 19 October. `twin2-signals` depends on
  `twin2-io` (its device source is a driver), so everything that needs both, the
  protocols and the node driver, lives in `twin2-protocols`; recording got a crate of
  its own to keep MCAP out of the signal layer.

  Volume 3 adds `twin2-workbench`, `twin2-schematic`, `twin2-net`,
  `twin2-viz-extras` and `twin2-studio` beside them (Section 9.7).
- **Start from a tagged copy** of Volume 1's twin, so Volume 2 can cite the exact
  code it diverges from.
- **Keep Volume 1's tests** (determinism, Little's law, pause, observers) as the first
  tests of `twin2-core`. With `bevy_rand` the random streams change, so version 2 will
  not match Volume 1's twin run for run; compare the two statistically instead
  (throughput and lead times over many seeds). Volume 2, Chapter 2 presents the
  method, Chapter 20 the result for the whole twin, reading the CSV files of Volume
  1's `twin-headless` (decision 24).
- **`twin2-core` comes first.** Most chapters build their piece of version 2 on it,
  next to their own smaller examples. Volume 2's capstone (Chapter 20) assembles the
  pieces, explains the refactorings and compares the two modes.
- **A crate that misses 0.20** takes its piece out of the capstone, not the capstone
  out of the book (Section 10).

### 9.7 Volume 3: the twin as an engineering tool

Volume 3 depends on a tagged release of Volume 2's twin (decisions 28 and 30; the first,
`volume-2-twin-0.1.0`, is Chapter 20's preliminary release of 25 October, decision 36) and
replaces the interface it inherited from Volume 1 with the crates Volume 3 teaches,
in crates beside Volume 2's, in a workspace of their own, `volume-3/code/twin/`
(decision 38). Its capstone (Volume 3, Chapter 16) assembles the pieces.

| Crate | Contents | Built in Volume 3, chapters |
|---|---|---|
| `twin2-commands` | one command layer for every front end: the commands, roles and the control token, the authority's check and `execute`, the stations' alarms, the desk, and a standalone twin's local user (added on 25 October: the workbench, the console, BRP and the server all need it, and the server has no egui) | 5, 6, 15 |
| `twin2-workbench` | the docked egui workbench: the inspector, tables and plots, file dialogs, localization, input actions with `bevy_enhanced_input`, and the recording view (Chapter 16) | 1, 2, 5, 16 |
| `twin2-schematic` | the 2D schematic with lyon, SVG symbols and annotations (Vello in the first plan; decision 42) | 8, 9 |
| `twin2-net` | replication with `bevy_replicon` and renet2 (decision 4), several operators with roles | 15 |
| `twin2-viz-extras` | additions to the 3D view, as plugins beside `twin2-viz`: touch input for the built-in camera (decision 23), station models from CAD files with colliders, highlighting, the engineering and presentation looks on two render layers; the view configuration; the flows at the stations and the outlines, behind the features `particles` and `outlines` (built on 2 and 12 November) | 4, 7, 10, 12, 13 |
| `twin2-studio` | the engineering tool's binaries, with console commands (among them a still; path-traced where the GPU allows it, not built yet), `bevy_brp_extras` and `bevy_brp_mcp` | 6, 13, 16 |
| optional | a node-graph editor for the simulated sensor chain or the dispatch rules; a site map; particles (in `twin2-viz-extras`, built on 2 November); a scanned hall | 3, 11, 12, 13 |

- **Built on 25 October** (Appendix C), with `twin2-commands` added to the table, and
  with these differences from the notes below: the inspector's station tab is
  read-only, and a change (the cycle time) is a command, so that it is checked and the
  same on every client; the models' colliders serve picking only, in a layer of their
  own, and the physical mode keeps Volume 2's station bodies and fixtures, since
  replacing them would change its results; Volume 2's model types replicate through
  reflection (they derive no serde traits, and Volume 2 stays as released);
  `bevy_brp_extras` runs only in the window, since it needs the input and window
  plugins; the presentation look stands outdoors, uses SMAA where the notes have TAA,
  and keeps the atmosphere's light off an inactive camera; the stations' alarms are a
  `StationAlarm` of `twin2-commands`, raised on a breakdown and kept until repaired and
  acknowledged. Volume 2's twin needed no change: no release 0.1.1.
- **Chapter 16, preliminary, on 26 October** (decision 39; Appendix C). The recording
  timeline of the notes was built differently: a recording holds signals, not the
  model, and a replay source would replace the live twin's readings, so the recording
  view (`twin2-workbench`'s `timeline`) reads the MCAP file itself, as Volume 2,
  Chapter 17's replay panel does, and shows the stations as their sensors saw them at
  its cursor, with breakdowns as marks; seeking back costs a few milliseconds through
  the index (`state_at`). The window's assembly moved into `twin2-studio`'s library
  (`studio_app`), the headless batch records with `--record-signals`, and two programs
  measure: `twin2_timeline` (the costs of moving the cursor) and `twin2_frame_time`
  (the main app's time per frame, Volume 2's interface against the tool's).

- **Volume 2's refactorings prepare it:** the model split from the simulation (1),
  entity mapping (5), the view split into plugins (7) and line-wide state on the line
  entity (10). All four are done since 22 October (Section 9.3).
- **From the chapters written on 19 October** (Volume 3, Chapters 1 and 6): the
  inspector tab of `twin2-workbench` is Chapter 1's `machine_panel` with the model's
  crate name `twin` (the core's `#[type_path = "twin"]`), registered after
  `TwinModelPlugin`; options on the statistics' `f64` fields must be
  `NumberOptions<f64>` (options are `dyn Any`; a wrong type is silently ignored); the
  twin pauses through the line's `RunState`, never `StateInspectorPlugin<SimState>`,
  which would compile (sub-states are freely mutable) and bypass it. `twin2-studio`
  adds a `twin/command` BRP method beside `twin/kpis`, `twin/save` and `twin/load`, a
  `dev-tools` feature that bundles the console, `bevy_brp_extras` and the inspector, and
  Chapter 6's read-only allow-list of methods while a device source is active.
- **From Chapters 7 and 12** (written on 19 October): `twin2-viz-extras` loads station
  models with Chapter 7's loaders, converted to meters and Y up from their `.meta`
  files, and the loader builds each station body's triangle-mesh collider on the IO
  pool, so that no constructor runs in a frame and the meshes may live in the render
  world only; the view configuration maps station types to model files. Particles
  (built on 2 November, on Hanabi 0.20.0, behind the feature `particles`, which the
  twin's workspace leaves off and `twin2-studio` passes on): the view configuration's
  `[flows]` names, per station type, a kind (coolant or vapor), a point of the model
  file and the station's signals by suffix; each flow is one instance of one of two
  `bevy_hanabi` effects (`3d` feature), a child of the station's look, switched by
  `<station>.busy` and scaled by `mill.spindle_speed` and `wash.tank_temp` (Volume 2's
  tag names), off when a reading is missing or not good, in wall-clock time (Hanabi's
  clock at the inverse of the line's speed), and labeled illustrative with the effects'
  status. `HanabiPlugin` is the app's to add; the test runs headless without it.
- **From Chapter 15** (written on 22 October): `twin2-net` registers Volume 2's model
  types with one `replication_rules` function on both sides, keeps the replication
  tick off the schedule (`ServerPlugin { tick_schedule: None }`, `increment_tick` on a
  real-time timer, 10 Hz) because the twin speeds up virtual time, takes identities from
  netcode connect tokens (`AuthMethod::Custom`; `AuthorizedClient` once the user data
  is decoded), checks commands with roles and a control token released on disconnect,
  and logs them for Volume 2, Chapter 17's recording. Server messages leave with their
  tick's replication (ordered with spawns, inserts, removals and despawns; a changed
  value goes in the same send), so in the trial no reply arrived before its change. Clients add the model plugin,
  never `TwinSimPlugin`, a view clock, and the snapshot buffer of `smooth.rs` for the
  physical mode. Discrete part positions come from conveyor loads and the clock
  (decision 20), so only loads travel. Every `Entity` field needs `#[entities]`
  (`WorkSlot`, the `Carried` queue: Bevy maps `VecDeque<T: MapEntities>`).
- **From Chapter 10** (written on 22 October): in `twin2-viz-extras`, each station
  entity becomes a `Machine` (with `Hovered`, which covers its model's parts), and one
  system derives its `Highlight` from hover, selection, alarm and status every frame,
  written with `set_if_neq` so that removals are not missed. Status is the surface color
  of the station's own material (the models' materials are shared by every station that
  loads the file); hover and selection are gizmo boxes around the union of the parts'
  `Aabb`s, the selection's hidden edges dashed (a second group, depth bias -1); alarms
  are a marker that pulses until acknowledged. Selection by click (acting at the
  machine, ignoring drags), toggle and box, with Chapter 4's `PointerGate` closed while
  Shift drags. Stations are picked by the triangle-mesh colliders Chapter 7's loader
  builds, in both modes: the discrete mode runs `PhysicsPlugins` with static colliders
  only (an idle step costs about 15 µs), since a collider moved while physics is paused
  is found nowhere. Outlines in place of the boxes since 12 November, behind the
  feature `outlines` (`StationOutlinesPlugin`; Appendix C).
- **From Chapter 13** (written on 23 October): in `twin2-viz-extras`, each station gets
  its schematic and presentation children on render layers 1 and 0, the station entity
  and its status staying Volume 2's; a presentation camera plugin with `Quality` and the
  chapter's camera bundle; a lighting section in the view configuration (site, the
  hall's north, a time or "now", the quality); Chapter 7's meshes get UVs and tangents
  through `make_ready_for_rays`. `twin2-studio` probes for ray tracing before building
  the app and adds the photo mode's plugins only then. Four Bevy 0.20 bugs shape the
  piece: no TAA on viewports (images instead), no inactive camera with the atmosphere's
  environment light, no `SolariPlugins` beside a forward camera, and no anisotropic
  materials (Appendix C).
- **From Chapters 8 and 9** (built on 12 November, without Vello, decision 42; Appendix C):
  `twin2-schematic`, behind the feature `schematic` of `twin2-workbench` and
  `twin2-studio`, off by default. Drawings are entities of their own, related to stations
  and belts (`DrawingOf`, `Drawings` with `linked_spawn`), since a station's transform is
  the 3D view's; Chapter 9's loader copied without the parsed tree; symbols per station
  type from the view configuration's new `[symbols]` (`ViewConfig::symbols`,
  `symbol_of`); render layer 3, a `Camera2d` at order 1 with `MsaaWriteback::Always`
  and a transparent clear, a paper mesh of its own, the egui camera moved to order 2;
  mesh picking for marked entities only (`require_markers`); the tab beside Trends and
  Commands in `starting_layout`, with `default_layout` (Chapter 2) unchanged; box
  selection in the 3D view starts only inside its viewport.
- **Volume 2's crates stay as released** (decision 30). Volume 3's own settings
  (station models, symbols, a map reference, a scanned hall) go in a view
  configuration next to the line configuration. Checked on 22 October: `TwinVizPlugins`
  lets Volume 3 leave out the mouse mapping (`TwinCameraPlugin`), the station boxes
  (`TwinStationBoxesPlugin`), the panels and the keys, and keep the scene; a station's
  transform stands at its footprint, unscaled, so models go below it as children.
- **The comparison closes the circle:** every piece of interface Volume 1 built by
  hand (inspector, dashboard, node editor, camera input, keys) next to the crate that
  replaced it, with what each cost in dependencies and in waiting for releases.

## 10. Versions and publishing

**The slowest crate decides**, and decision 1 fixes the version: the first edition of
Volume 2 targets Bevy 0.20, and so does Volume 3 (decision 29).

- **Only released crates.** Published code depends only on crates.io releases for
  0.20 (for crates without a Bevy dependency, on their current releases). PR branches
  and forks are for drafting. Two exceptions are by design: Volume 3, Chapter 14, a
  preview on Bevy at a commit of its pull request #26306 (decision 40), which moves to
  Bevy 0.21 when that is released; and Volume 2, Chapter 18's Copper section, which
  would have stayed on the Copper commit it was written on had no release brought the
  port by the cutoff (decision 45; moot since it moved to Copper 1.4.0 on 10 December).
- **One crate per chapter** in the volume's own Cargo workspace (decisions 9 and 30),
  as `tools/AUTHORING.md` already recommends for code
  with extra dependencies, plus the `twin2-*` crates (Section 9.6). A crate that falls
  behind then blocks one chapter, not the whole build, and chapters can be published
  (or dropped) independently.
- **Write in order of readiness, Volume 2 first** (decision 28). In Volume 2,
  Chapters 1 to 6 and 13 to 17 use crates released for 0.20 or crates that do not
  depend on Bevy (drivers, protocol stacks, `bevy_serialport`); physics (Chapters 7
  to 11) and the physical mode of Chapter 19 follow Avian.
  **Done for Volume 2 on 16 October:** Chapters 1–6 and 13–17 are written; **on 19
  October:** Chapters 7 to 11, against Avian's merged but unreleased port (Appendix C).
  **Also on 19 October:** Chapter 19, on the same commit, with OpenPLC Runtime 4
  (Appendix C). **On 20 October** all of them moved to Avian 0.8.0 (Appendix C). **On 22
  October** Chapter 12 up to its navigation section, with its fallback, track-guided
  vehicles, and the twin's tote carriers (Appendix C). **On 23 October** Chapter 18 up
  to its Copper section, with Zenoh and ROS 2 (Appendix C). **On 25 October** Chapter 20,
  the capstone, in a preliminary version (decision 35), with `twin2-compare`, and the
  twin's release 0.1.0 for Volume 3 (decision 36; Appendix C). **On 27 October** Chapter
  12's navigation section, on `bevy_landmass` 0.13.0 and the Recast crates (Appendix C).
  **On 29 November** Chapter 18's Copper section, on Copper's default branch (Appendix
  C), and **on 10 December** moved to Copper 1.4.0, its first release with the port
  (Appendix C). **Ready next in Volume 2:** none; Chapter 20 is revised after the
  January cutoff.
  **Done for Volume 3 on 16 October:** Chapters 2 to 5 are written; **on 19 October:**
  Chapters 1, 6, 7 and 12 (Appendix C). **On 20 October** Chapter 4's turntable section
  and its two programs, at `bevy_panorbit_camera` 0.36.0 (Appendix C). **On 22 October**
  Chapter 15, whose trial settled decision 4, Chapter 11 up to its crates without a
  release, with `bevy_ecs_tilemap` 0.20.0, and Chapter 10 up to its outline section
  (Appendix C). **On 25 October** the twin pieces of the written chapters, on the tag
  `volume-2-twin-0.1.0`, in `volume-3/code/twin/` (Section 10.1, step 10; decision 38;
  Appendix C). **On 26 October** Chapter 16, the capstone, in a preliminary version
  (decision 39; Appendix C). **On 12 November** Chapter 10's outline section, with the
  twin's outlines, and Chapter 8, after the releases of `bevy_mod_outline` and lyon
  (Appendix C). **Ready next in Volume 3:** the optional pieces that need no missing
  crate (Chapter 3's node-graph editor, Chapter 13's path-traced still and scanned
  hall); the other chapters wait for their crates or come last.
  Checked again on 19 October with the rule below, and once more that evening, with
  the same result (Appendix C).
- **A merged port is enough to start a chapter** (19 October). A chapter is ready to
  write when each of its crates has a 0.20 release or a 0.20 port merged on its default
  branch, released or not. An open or draft PR, a branch, or a release candidate built
  against Bevy's rc is not enough. A chapter written on a merged port depends on the
  merge commit through git, pinned, as below, or on a later commit of the same branch
  when that brings fixes (Chapter 12 since 25 October).
- **A pinned commit is a draft.** A chapter on a pinned commit is fine while drafting,
  but not for publishing: when the crate releases for 0.20, the chapter moves to the
  release and is rerun against it. Avian went that way: Volume 2's Chapters 7 to 11
  and 19 and Volume 3's Chapters 6 and 7 were written on its merge commit `1070759b` and
  moved together to 0.8.0 on 20 October, every program and test rerun (Section 7.3;
  Appendix C). So did Volume 3's Chapter 12, written on `bevy_hanabi`'s merge commit
  `77630ff1`, then on `d277555d` (24 October, from 25 October), and on 0.20.0 since 2
  November (Appendix C). No chapter is on a pinned commit now but Chapter 14, a preview
  on Bevy itself (decision 40).
- **A cutoff in mid-January 2027** for Volume 2 (decision 8): after it, chapters whose
  crates are still missing take their fallback or move to the next edition. Volume
  3's crates have until spring 2027 (decision 29).

Volume 2's chapters waiting for crates, on 19 October (Avian's rows on 20 October):

| Chapter | Waiting for | Status | Fallback at the cutoff |
|---|---|---|---|
| 7–11 Physics | Avian | released on 20 Oct (0.8.0); Chapters 7–11, written on the port's merge commit, moved to it and were rerun (Section 7.3) | none needed |
| 12 Vehicles | `vleue_navigator` or `bevy_landmass` | `bevy_landmass` 0.13.0 released on 27 Oct with `landmass_rerecast` 0.4.0, after Recast's `bevy_rerecast` 0.6.0 and `avian_rerecast` 0.7.0 of 26 Oct (all ported and published by landmass's author); the section written on 27 Oct with landmass and Recast, `vleue_navigator` described from its source (0.17.0 for Bevy 0.20 came that evening, but cannot share Volume 2's lock file with landmass) | none needed |
| 18 Robots | Copper (`cu29`) | released on 9 Dec (1.4.0, Bevy 0.20.1 and Avian 0.8.0). The chapter was written on 23 Oct up to the Copper section, and the section on 29 Nov on the default branch at `838db1d2`; it moved to the tag `v1.4.0` on 10 Dec and was rerun. It uses no dependency of the book, only commands in Copper's repository | none needed |
| 19 Virtual commissioning | Avian, for the physical mode; OpenPLC polling Modbus devices | written on 19 Oct on the merge commit, moved to Avian 0.8.0 on 20 Oct; OpenPLC Runtime 4.3.1 polls the twin as a remote device (verified) | the discrete mode only; OpenPLC as Modbus server, the twin as client |

Volume 3's chapters waiting for crates, on 19 October (Avian's and the camera's rows on 20 October, the rows of Chapters 2, 7, 9, 10, 11, 12, 13 and 15 on 22 October). Chapter 1's
`bevy-inspector-egui` (0.38.0) and Chapter 6's `bevy_mod_debugdump` (0.17.0) left the
table on 17 October, when both were released for 0.20.

| Chapter | Waiting for | Status | Fallback at the cutoff |
|---|---|---|---|
| 2 Workbench, localization section | `bevy_fluent` | 0.16.0 released on 26 Oct (a contributor's port, #61, merged by a collaborator); tried on 27 Oct and run next to the chapter's loader by `ch02_bevy_fluent`, which the chapter keeps (a second Fluent, closed bundles, no text before the folder loads, one failed file fails every language) | none needed |
| 4 Cameras | `bevy_panorbit_camera` | released on 20 Oct (0.36.0, a contributor's PR #148 merged by the maintainer; Bevy 0.20, `bevy_egui` 0.43); the turntable section and its programs `ch04_turntable` and `ch04_turntable_trace` run on it | none needed |
| 6 Developer tooling | Avian, for its schedule as the example graph | released on 20 Oct (0.8.0); written on the port's merge commit, moved to the release | none needed |
| 7 Engineering geometry | `bevy_obj`, `bevy_stl` | `bevy_obj` 0.20.0 released on 25 Oct (a contributor's port, #40, after its maintainer's offer of 20 Oct), run next to the chapter's loader by `ch07_bevy_obj` and `ch07_obj_normals` since 26 Oct; `bevy_stl` has no 0.20 work (on Bevy's git main since January) and is described from its last release; the chapter is written with its own loaders, on Avian 0.8.0 since 20 Oct | custom asset loaders over `tobj` and `stl_io` (not Bevy crates), as written; `bevy_stl` stays described |
| 8 Shapes | `bevy_prototype_lyon` | 0.18.0 released on 10 Nov (the owner's #300); the chapter written on 12 Nov with `bevy_vector_shapes` 0.14.0 | none needed |
| 9 Symbols and annotations (was *Vector Scenes with Vello*) | `bevy_vello` | no 0.20 work until 5 Dec, then 0.15.0 for Bevy 0.20 on 7 Dec; written on 12 Nov without it (decision 42), with its own loader over `usvg` and lyon, and `resvg` | none needed; on 7 December the section *Vello beside the meshes* was written on `bevy_vello` 0.15.0 (decision 46; Appendix C) |
| 10 Selection | `bevy_mod_outline` | 0.14.0 released on 7 Nov (the owner's port #81); the outline section and `ch10_outline_modes` written on 12 Nov, and the twin's outlines behind a feature | none needed |
| 11 Maps, grids | `big_space`, `bevy_slippy_tiles`, `bevy_ecs_tilemap` | `bevy_ecs_tilemap` 0.20.0 released on 21 Oct, and the chapter written on 22 Oct up to the other two: `big_space` still a release candidate on Bevy's rc with draft PR #83, `bevy_slippy_tiles` with no work (0.13.0 on 22 Dec; the tile section written on 23 Dec) | drop the missing crate's section |
| 12 Particles | `bevy_hanabi` | 0.20.0 released on 1 Nov; the chapter was written on the port's merge commit `77630ff1` (#576, 15 Oct), moved on 25 Oct to `d277555d` (24 Oct, with the fixes for #577, #578 and #582) and on 2 Nov to the release, which is that commit's source with documentation changes; two bugs of the chapter's own, not yet reported, are in the release (a component of an arithmetic expression, and effects with the same texture slots sharing their images) and do not affect its programs | none needed |
| 13 Realistic views, the scanned-hall section | `bevy_gaussian_splatting` | 9.0.0 released for 0.20 on 25 Oct (from the contributor's port #240, merged 24 Oct), default features on stable Rust; the section written on 25 Oct with a stand-in scan made in code, since no scan of a real plant can be shipped. The rest of the chapter, which needs no crate, was written on 23 Oct (decision 32) | none needed |
| 15 Multi-user | nothing: decision 4 chose `bevy_replicon` with `bevy_replicon_renet2` | written on 22 Oct on replicon 0.45.2 with renet2 1.0.0 and quinnet 0.21.0, and lightyear 0.31.0 (released 21 Oct) as the comparison | none needed |

Other rules:

- **Chapter 20 follows the chapters** (the author's direction, 25 October). Volume 2's
  capstone is written before the cutoff (decision 35), and it assembles and cites every
  chapter's section on the twin. Whenever a part of a Volume 2 chapter is written or
  changed (a section that waited for a crate, a Draft box filled from hardware, a
  changed piece of the twin or a new output of its binaries), check whether Chapter 20
  must change too, update it in the same piece of work, and say so in the Appendix C
  entry. A change to a `twin2-*` crate that Volume 3 depends on also needs a new tag
  (decision 36).
- **Chapter 16 follows the chapters** (the author's direction, 26 October), as Volume
  2's Chapter 20 does: Volume 3's capstone is written before its cutoff (decision 39).
  Whenever a part of a Volume 3 chapter is written or changed (a section that waited for
  a crate, such as the schematic, the outlines or the particles; a changed piece of the
  tool; new measurements), check whether Chapter 16 must change too (its replacement
  table, the balance's numbers, the crate table, the walkthrough's outputs), update it in
  the same piece of work, and say so in the Appendix C entry. A new release of Volume 2's
  twin means a new export and every program and test of `volume-3/code/twin/` rerun.
- **Vector graphics were Volume 3's weakest point.** The inspector and
  `bevy_mod_debugdump`, which share a maintainer and had seen no push since June, were
  both released for 0.20 on 17 October. lyon followed on 10 November, a month after
  Bevy; Vello had no 0.20 work at all, and on 12 November the author decided to write as
  if it will not come (decision 42): the symbols are tessellated by lyon too, through
  crates that do not depend on Bevy (`usvg`, `resvg`). `bevy_vello` 0.15.0 followed on 7
  December, eleven weeks after Bevy, and Chapter 9 added it (decision 46).
- **Selection criterion:** Appendix E's own advice. A crate that has followed the
  last three Bevy releases within a few weeks is likely to follow the next one. The
  survey data in Appendix A shows which ones did so for 0.20 within a week.
- **Shared egui version.** `bevy_egui`, `egui_plot`, `egui_dock`, `egui_tiles`,
  `egui_table`, `egui_extras` and `egui-snarl` must all use the same egui version
  (0.36 on 20 October), or the build contains two incompatible copies of egui. They are
  pinned together in Volume 3's workspace, with `egui_kittest` 0.36.2, which Volume 3,
  Chapter 1 uses in its tests only. egui 0.37 and `egui_extras` 0.37 were
  released on 15 October, so `egui_extras` stays at 0.36.2 until `bevy_egui` moves;
  none of the other egui crates had work for 0.37 on 16 October. On 19 October
  `egui_plot` 0.38.0, `egui_tiles` 0.18.0 and `egui_table` 0.11.0 were released for
  egui 0.37, while `bevy_egui` had only a Dependabot PR for it (#508); the workspace's
  requirements (`0.37.0`, `0.17.1`, `0.10.0`) exclude them, and they stay excluded until
  `bevy_egui` moves. A fresh `cargo add` of any of them now brings a second egui, the
  trap Volume 3, Chapter 2 shows with `egui_extras`. On 20 October `bevy_egui` was
  still on egui 0.36 (Dependabot's #508 open), and `egui_dock` and `egui-snarl` had no
  egui 0.37 work; Volume 3, Chapter 2, its workspace comment, and Volume 1's Chapter 23
  and Appendix E now name the new releases and keep the ones for egui 0.36. `bevy-inspector-egui` 0.38 is on
  `bevy_egui` 0.43 and egui 0.36, like the rest.
- **Bevy release cadence.** Judging by when plugins published their updates, Bevy
  0.18 arrived in mid-January 2026, 0.19 in mid-June 2026 and 0.20 on 8 October 2026.
  0.21 is likely around February or March 2027. The first edition of Volume 2 stays
  on 0.20 even if it ships later than that, and so does Volume 3's (decision 29),
  unless the review at Volume 2's cutoff changes that; the next edition moves the
  three volumes together.

### 10.1 The order of writing Volume 3

From the surveys of 16, 19 and 22 October (Appendix C). Chapters 1 to 7, 12, 14 and 15 are
written, and Chapters 10 and 11 up to their crates without a release; for the others, three things decide when they can be written: a crate release or a merged
port (Section 10), Avian's merged port and Volume 2's physics chapters (Chapters 7 to
11, written on 19 October), and the tagged release of Volume 2's twin, which every
piece of the twin in Volume 3 depends on (decision 30).

| Chapter | Crates on 19 October | Also needs | Can start |
|---|---|---|---|
| 5 Input actions | both candidates released (`bevy_enhanced_input` 0.27, `leafwing-input-manager` 0.22) | decision 5 | written on 16 October; the trial settled decision 5 |
| 4 Cameras | built-in camera ready; `bevy_panorbit_camera` 0.36.0 released (20 October), from a contributor's PR (#148) | — | written on 16 October; the `bevy_panorbit_camera` section and its programs on 20 October |
| 1 Inspectors | `bevy-inspector-egui` 0.38.0 released (17 October), on `bevy_egui` 0.43 | — | written on 19 October |
| 6 Developer tooling | all released: BRP extras, MCP, console, `bevy_mod_debugdump` 0.17.0 (17 October) | Avian, for its schedule as the example (0.8.0, 20 October) | written on 19 October on Avian's merge commit; on 0.8.0 since 20 October |
| 7 Engineering geometry | `bevy_obj` 0.20.0 (25 October); `bevy_stl`: no work; `tobj`, `stl_io` released | Avian, for colliders (0.8.0, 20 October) | written on 19 October, with the fallback loaders, on Avian's merge commit; on 0.8.0 since 20 October; `bevy_obj` next to the chapter's loader on 26 October |
| 10 Selection | `bevy_mod_outline` 0.14.0 (7 November, the owner's port #81) | Volume 2, Chapter 10 (collider picking, written on 19 October) | written on 22 October up to its outline section; the outline section on 12 November |
| 14 Ray tracing preview | Bevy itself, at its pull request #26306 (`1d8c5af`), with `metalfx_wgpu` from git | an M3 Mac or newer with macOS 26 | written on 26 October (decision 40); moves to Bevy 0.21 when released |
| 15 Multi-user | `bevy_replicon` 0.45.2 with `bevy_replicon_renet2` 1.0.0 and `bevy_replicon_quinnet` 0.21 (0.22 since 18 November); `lightyear` 0.31.0 (21 October) | decision 4; Volume 2's Chapters 7 to 11 (written on 19 October) | written on 22 October; its trial settled decision 4 |
| 12 Particles | `bevy_hanabi` 0.20.0 (1 November), from the port merged on 15 October (#576) and the fixes of 24 October (#579, #580, #583) | — | written on 19 October, on the merge commit `77630ff1`, pinned; on main's `d277555d` from 25 October; on 0.20.0 since 2 November |
| 8, 9 Vector graphics | lyon 0.18.0 (10 November); `bevy_vello` 0.15.0 (7 December); `usvg`, `resvg` 0.50.0 | decisions 42, 46 | Chapter 8 written on 12 November; Chapter 9 the same day without Vello (decision 42), its Vello section on 7 December (decision 46) |
| 11 Maps, grids | `bevy_ecs_tilemap` 0.20.0 (21 October); `big_space` rc on Bevy's rc, draft PR #83; `bevy_slippy_tiles` 0.13.0 (22 December) | Avian `f64` (to check) | section by section: written on 22 October up to `big_space` and the slippy-tiles half of the map tiles, that half on 23 December |
| 13 Realistic views | Bevy only; the scanned-hall section on `bevy_gaussian_splatting` 9.0.0 (25 October) | decision 32 | written on 23 October up to the scanned hall, and the scanned hall on 25 October |
| 16 Capstone | all of the above | the twin's tagged release (`volume-2-twin-0.1.0` since 25 October) | written in a preliminary version on 26 October (decision 39); revised after the cutoff |

Suggested order:

1. **Chapter 5, input actions.** Done on 16 October: the trial of both crates in the
   chapter's example chose `bevy_enhanced_input` (decision 5), on Chapter 2's
   workbench (Appendix C).
2. **Chapter 4, cameras.** Done on 16 October: touch input for the built-in camera,
   gated by the 3D view's egui response as Chapter 2 promised (Appendix C). The
   `bevy_panorbit_camera` comparison was a short section on the 0.35.1 API until the
   crate's release for 0.20 on 20 October; that day it became a full section, with the
   planned program `ch04_turntable` and a headless `ch04_turntable_trace` that plays
   the chapter's scripts through the crate (Appendix C).
3. **Chapter 1, inspectors.** Done on 19 October, with `bevy-inspector-egui` 0.38.0
   on the `bevy_egui` and egui versions Volume 3 pins (Appendix C). Its twin piece
   waits for the tagged twin, like the others (step 10).
4. **Chapter 6, developer tooling.** Done on 19 October, with `bevy_mod_debugdump`
   0.17.0 and Avian's schedule as the example graph, on the commit Volume 2 pinned; it
   moved to Avian 0.8.0 with Volume 2 on 20 October, with Avian now in Volume 3's
   workspace (Appendix C).
5. **Chapter 7, engineering geometry.** Done on 19 October, with the fallback loaders
   over `tobj` and `stl_io` and with Avian on the commit Volume 2 pinned (0.8.0 since
   20 October); `bevy_obj` and
   `bevy_stl` were described from their last releases, in a short section that grows
   into a program if they release for 0.20. `bevy_obj` did on 25 October, and the
   section runs it next to the chapter's loader since 26 October (`ch07_bevy_obj`,
   `ch07_obj_normals`; Appendix C).
6. **Chapter 12, particles.** Done on 19 October under the merged-port rule (Section
   10), with the crate pinned to `bevy_hanabi`'s merge commit `77630ff1` until the
   release. None of #577 (custom render modifiers that need the particle in the fragment
   shader), #578 (child effects) and #582 (material images missing or still loading;
   the chapter makes its images in memory) affects the chapter's effects. All three
   were fixed on main on 24 October, and the crate moved to that commit, `d277555d`,
   on 25 October, and to the release, 0.20.0, on 2 November, with the twin's particles
   (Appendix C).
7. **Chapter 10, selection.** Done on 22 October up to its outline section: hover,
   selection, status and alarm in channels of their own (gizmo boxes with hidden edges,
   a pulsing marker, status colors on each machine's own material), derived into one
   `Highlight`; click, toggle and box selection; and mesh against collider picking on
   Chapter 7's models, measured headless and in the window (Appendix C). The outline
   section and `ch10_outline_modes` followed on 12 November, after `bevy_mod_outline`
   0.14.0 (step 9).
8. **Chapter 15, multi-user tools.** Done on 22 October, the day after lightyear's
   release: the same line and commands over replicon with renet2, replicon with
   quinnet and lightyear, measured by a counting relay, and a chute replicated from
   Avian with interpolation by hand and lightyear's. The trial chose replicon with
   renet2 (decision 4; Appendix C). Its twin piece, `twin2-net`, waits for the tagged
   twin (step 10).
9. **The waiting chapters, as their ports merge:** Chapter 11 section by section (the
   tilemap section and the crate-free ones written on 22 October), Chapter 10's outline
   section (written on 12 November),
   Chapters 8 and 9 (Chapter 8 written on 12 November, after lyon's release, and Chapter
   9 the same day without Vello, by decision 42, with the twin's schematic; its Vello
   section on 7 December, by decision 46), and
   Chapter 13's scanned hall, expected last, which was written on 25 October, the day
   its crate was released; the rest of Chapter 13 was written on 23 October (decision
   32).
10. **Chapter 16, the capstone, and the twin pieces of the earlier chapters**, after
    Volume 2's Chapter 20 and the tagged release of the `twin2-*` crates. Each written
    chapter describes its piece (`twin2-workbench` in Chapter 2); the pieces are built
    in one pass on the tagged twin. Volume 2's refactorings, which the pieces rely on,
    are all done since 22 October (Sections 9.3 and 9.7). **Built on 25 October**, on
    `volume-2-twin-0.1.0`, Chapter 20's preliminary release (decisions 35 and 36), in a
    workspace of their own whose path dependencies point into an export of the tag
    (decision 38): `twin2-commands`, `twin2-viz-extras`, `twin2-workbench`, `twin2-net`
    and `twin2-studio` (Section 9.7, Appendix C). The schematic of Chapters 8
    and 9 waited for Vello until decision 42 and was built on 12 November, behind the
    feature `schematic`; not built: the optional ones; Chapter
    12's particles followed Hanabi's release on 2 November, in `twin2-viz-extras` behind
    a feature, and Chapter 10's outlines followed `bevy_mod_outline`'s on 12 November,
    behind another. **On 26 October** Chapter 16
    itself, in a preliminary version (decision 39), with the recording view and the
    measurements (Appendix C); it follows the chapters until the cutoff (Section 10).

### 10.2 Chapter status on 18 November

Every chapter of both volumes on 18 November 2026, from the chapters' files and code
after that day's readiness check, which changed nothing in this table but Chapter 14's
emulator and Chapter 15's quinnet, and after Chapter 4's move to `bevy_mod_scripting`
0.24 with Rune (decision 44; Appendix C).
**Ready** means written in full on released crates, or on crates that do not depend on
Bevy: nothing waits but the review at the volume's cutoff. **Waiting** means that a
section, the whole chapter, or the move off a pinned commit waits for a release; the
last column says what happens if it does not come. The cutoffs: Volume 2 in
mid-January 2027 (decision 8), Volume 3 in spring 2027 (decision 29). Sections 10 and
10.1 have the details.

**In short.** Volume 2: 19 of 20 chapters are ready (Chapter 18 since 10 December, with
its Copper section on Copper 1.4.0), three of them (13, 14 and 16) but for Draft boxes
that need runs on real hardware, and the capstone, Chapter 20, is preliminary until the
cutoff. Volume 3: 13 of 16 are ready
(Chapter 9 since 12 November, without Vello, decision 42, with Vello beside the meshes since 7 December, decision 46); 11 waits in two sections, 14 is a preview on an
unreleased Bevy, and the capstone, Chapter 16, is preliminary until the cutoff. **Ready
to write now:** nothing in Volume 2; in Volume 3, the optional twin pieces that need no
missing crate (Chapter 3's node-graph editor, Chapter 13's path-traced still and scanned
hall).

**Volume 2**

| Chapter | Status | Waiting for | If it does not come |
|---|---|---|---|
| 1 Data formats and loading flows | ready | nothing | |
| 2 Reproducible randomness | ready | nothing | |
| 3 Saving scenarios | ready | nothing | |
| 4 User-defined rules | ready, on `bevy_mod_scripting` 0.24.0 with Lua and Rune since 18 November (decision 44) | nothing | |
| 5 Async ecosystems | ready | nothing | |
| 6 Signals in the ECS | ready | nothing | |
| 7 The physics step | ready, on Avian 0.8.0 | nothing | |
| 8 Material flow | ready, on Avian 0.8.0 | nothing | |
| 9 Mechanisms | ready, on Avian 0.8.0 | nothing | |
| 10 Spatial queries | ready, on Avian 0.8.0 | nothing | |
| 11 Reproducible physics | ready, on Avian 0.8.0 | nothing | |
| 12 Vehicles and routing | ready since 27 October: the mobile robots on `bevy_landmass` 0.13.0 and the Recast crates | nothing; `vleue_navigator` is described from its source: 0.17.0 (Bevy 0.20, 27 October) cannot share the workspace's lock file with landmass 0.9 (`geo` 0.33 against 0.31, through `i_overlay`), so a program next to landmass would need a workspace of its own (Appendix C, 30 October) | |
| 13 Industrial protocols | ready but for one Draft box | a run with a Modbus RTU device on RS-485 | |
| 14 ESP32 nodes | ready but for three Draft boxes | runs on the S3: the serial node with an SHT40 and a relay, the MQTT node with Wi-Fi and a broker, the Bluetooth node. Also esp32sim, from GitHub at its release 0.5.0 since 23 December (0.4.0 from 18 November), which resets CPENABLE as a board does (#373), so the host no longer sets it | |
| 15 Terminal dashboards | ready since 27 October: `--measure` run on a Raspberry Pi 4 with trixie (decision 41); on `bevy_ratatui` 0.14.0 since 23 December | nothing | |
| 16 Raspberry Pi at the edge | ready but for four Draft boxes, which ask for a Pi 4 with trixie only (decision 41); on the author's Pi 4, on trixie since 27 October: the binaries, I²C and SPI on, the `--list` part of the GPIO box filled | GPIO and I²C wired (a light barrier, a relay module, an SHT40), the panel benchmark on the Touch Display and on HDMI, a CAN HAT and a second CAN device, `twin2-edge` as a service for a shift with the S3 at a station | |
| 17 Recording and replay | ready; Rerun 0.47.0 since 23 December | nothing | |
| 18 Robots | ready (Zenoh and ROS 2, 23 October; Copper, 29 November, on Copper 1.4.0 since 10 December; `ros2-client` 0.12.1 since 23 December) | nothing | |
| 19 Virtual commissioning | ready, on Avian 0.8.0, with OpenPLC Runtime 4.3.1 | nothing | |
| 20 Capstone | preliminary (decision 35, 25 October): the twin's release 0.1.0, tagged `volume-2-twin-0.1.0` | the January cutoff, then a revision: the Draft boxes once filled, any crate update; then the twin's final release, 1.0.0 | |

The Draft boxes block nothing: none changes Chapter 20, and each, once filled, is
checked against it (Section 10).

**Volume 3**

| Chapter | Status | Waiting for | If it does not come |
|---|---|---|---|
| 1 Inspectors from reflection | ready, on `bevy-inspector-egui` 0.38.0 | nothing | |
| 2 A tool workbench | ready, with its own Fluent loader; `bevy_fluent` 0.16.0 run next to it since 27 October | nothing | |
| 3 Node graphs | ready | nothing (its optional twin piece, the node-graph editor, is not built) | |
| 4 Cameras for inspection | ready, on `bevy_panorbit_camera` 0.36.0 | nothing | |
| 5 Shortcuts and input actions | ready, on `bevy_enhanced_input` 0.27.0 | nothing (the rebinding dialog, a twin piece, is not built) | |
| 6 Developer tooling | ready, on `bevy_mod_debugdump` 0.17.0 and Avian 0.8.0; `bevy_brp_extras` and `bevy_brp_mcp` 0.24.1 since 23 December | nothing (the schedule graphs, a twin piece, are not built) | |
| 7 Engineering geometry | ready, with its own loaders; `bevy_obj` 0.20.0 run next to them since 26 October | only an extra: a `bevy_stl` release (no 0.20 work) would make its half of the section a program | `bevy_stl` stays described from its 0.18 release |
| 8 Shapes as entities | ready since 12 November, on `bevy_prototype_lyon` 0.18.0 and `bevy_vector_shapes` 0.14.0 | nothing (its twin piece, the schematic, built on 12 November with Chapter 9's, decision 42) | |
| 9 Symbols and annotations | ready since 12 November, without Vello (decision 42): its own SVG loader over `usvg` and lyon 0.18.0, outline text, `resvg` (0.50.0, 0.51.0 since 23 December); since 7 December with `bevy_vello` 0.15.0 beside the meshes (decision 46) | nothing | |
| 10 Selection and highlighting | ready since 12 November: the outline section and `ch10_outline_modes` on `bevy_mod_outline` 0.14.0 | nothing | |
| 11 Maps, grids and large worlds | written but for the `big_space` sections | `big_space` (0.14.0-rc.0 on Bevy's rc.2, draft #83); the slippy-tiles half of the map tiles and `ch11_site_map` written on 23 December on `bevy_slippy_tiles` 0.13.0 (the author's go-ahead; Appendix C) | a section whose crate is still missing at the spring cutoff is dropped |
| 12 Flow visualization with GPU particles | ready, on `bevy_hanabi` 0.20.0 since 2 November | nothing (two bugs of the chapter's own are not yet reported; a contributor's #586 fixes half of one) | |
| 13 Realistic views | ready; the scanned hall on `bevy_gaussian_splatting` 9.0.0, with a stand-in scan | nothing (its twin pieces, the path-traced still and the scanned hall, are not built) | |
| 14 Real-time ray tracing: a preview | written in full as a preview (decision 40), on Bevy at pull request #26306 (`1d8c5af`), in its own workspace | Bevy 0.21, to move to it and rerun the measurements and images; whether 0.21 has the denoiser is open (the pull request has no review, and `metalfx_wgpu` needs a crates.io release) | open |
| 15 Multi-user tools | ready, on `bevy_replicon` 0.45.11 with `bevy_replicon_renet2` 1.0.2 and `bevy_replicon_quinnet` 0.23.0 (since 23 December), lightyear 0.31.0 as the comparison | nothing | |
| 16 Capstone | preliminary (decision 39, 26 October) | the spring cutoff, then a revision: any optional piece built, any crate update, the piece-by-piece line counts (from 26 October) | |

**The twin pieces** of the written chapters were built on 25 October, on
`volume-2-twin-0.1.0` (decision 36), the release Chapter 20's preliminary version
describes, in `volume-3/code/twin/` (decision 38; Section 10.1, step 10; Appendix C):
`twin2-commands` (Chapters 5, 6 and 15), `twin2-workbench` (Chapters 1, 2 and 5),
`twin2-viz-extras` (Chapters 4, 7, 10 and 13), `twin2-studio` (Chapters 6 and 13) and
`twin2-net` (Chapter 15); each chapter's section on the twin describes its piece, with a
listing. Chapter 12's particles followed on 2 November, after Hanabi's release, in
`twin2-viz-extras` behind the feature `particles`, and Chapter 10's outlines on 12
November, after `bevy_mod_outline`'s release, behind the feature `outlines`, with the
studio's `--features outlines`, and Chapters 8 and 9's schematic on 12 November, without
Vello (decision 42), in `twin2-schematic` behind the feature `schematic` (Appendix C). Not
built: Chapter 13's path-traced still and scanned hall, Chapter
5's rebinding dialog, Chapter 6's schedule graphs, and the optional pieces of Chapters 3
and 11.

## 11. The pan-orbit camera

### 11.1 Two different crates behind one name

- **`bevy_panorbit_camera`** (by Plonq; 0.36.0, Bevy 0.20, released on 20 October
  2026; 0.35.1 was its release for Bevy 0.19): a *turntable* camera.
  It orbits around a fixed `focus` and keeps `yaw`, `pitch` and `radius` as state.
- **Bevy 0.20's built-in `PanOrbitCamera`** (`bevy_camera_controller`, cargo feature
  `pan_orbit_camera`): an upstreamed fork of **`bevy_editor_cam`** (by aevyrie). It is
  a *CAD/editor* camera that orbits, pans and zooms around the point under the
  pointer. The release note says so explicitly; Volume 1's Chapter 20 does too.

Same type name, different model. That is why the built-in one does not cover
everything `bevy_panorbit_camera` does.

### 11.2 Comparison

| | Built-in (Bevy 0.20) | `bevy_panorbit_camera` 0.36 |
|---|---|---|
| Model | Anchor under the pointer, all computations in view space; the camera's state is its `Transform` | Fixed `focus`, with `yaw`, `pitch`, `radius` and animated `target_*` fields |
| Input mapping | **None.** `MinimalPanOrbitCameraPlugin` "requires an input plugin to function", and `DefaultPanOrbitCameraPlugins` does not add one. You call `start_orbit` / `start_pan` / `start_zoom`, `send_screenspace_input`, `send_zoom_input` and `end_move` yourself | Built in: configurable mouse buttons and modifier keys, trackpad behaviors, touch (`TouchControls`: one-finger orbit, pinch zoom, two-finger pan) |
| Zoom limits | `ZoomLimits { min_size_per_pixel, max_size_per_pixel, zoom_through_objects }`: world size of one pixel at the anchor | `zoom_lower_limit`, `zoom_upper_limit` on the radius |
| Angle limits | `OrbitConstraint::Fixed { up, can_pass_tdc }` (no flipping over the top) or `Free`; no yaw or pitch limits | `yaw_upper_limit`, `yaw_lower_limit`, `pitch_upper_limit`, `pitch_lower_limit`, `allow_upside_down` |
| Focus bounds | none | `focus_bounds_origin`, `focus_bounds_shape` (sphere or cuboid) |
| Moving it from code | Set the `Transform` while the user is not moving it; `LookToTrigger` animates to a view direction | Set `target_yaw`, `target_pitch`, `target_radius`, `target_focus` and it animates; `force_update` |
| egui | Your input plugin has to skip pointers over egui | `bevy_egui` cargo feature does it when an input starts, from egui's answers in that frame and the one before: right for a mouse, which hovers first; a finger that lands on an egui window still drives the camera (Volume 3, Chapter 4, measured) |
| Touch, measured on the same scripts (Volume 3, Chapter 4) | Volume 3's plugin: a 6 px slop, taps, a pan that keeps the grabbed point under the fingers, a pinch by the fingers' ratio | no slop or taps; orbit by the window's size (a full turn per width); pan at 95 percent of the fingers at 45 degrees; pinch by pixels, not by ratio; exact limits; the finger left after a pinch orbits |
| Only in the built-in one | Panning keeps the grabbed point under the pointer; zoom toward the pointer; orbit about the point under the pointer; momentum and smoothing; smooth perspective/orthographic switch; `f64` maths that work with floating origins such as `big_space`; dolly zoom; independent skybox; uses `bevy_picking`, so touch, pen and viewports work once you map them | — |

### 11.3 What the cube simulator uses

The cube simulator (`~/dev_pos/cube-exploration`, crate `cube-sim`, Bevy 0.19.1) uses
`bevy_panorbit_camera` 0.35 for a turntable view of a small device:

- `scene.rs` spawns `PanOrbitCamera` with `focus`, `radius: Some(0.32)`,
  `yaw: Some(-0.55)`, `pitch: Some(0.3)`, `zoom_lower_limit: 0.12` and
  `zoom_upper_limit: Some(1.0)`.
- `examples/screenshot.rs` sets `camera.yaw` in `PostStartup` to render a chosen view.
- The web build (trunk) relies on one-finger orbit and pinch zoom on phones
  (`docs/simulator.md`).
- Picking on the device drives the simulator's own interaction; a drag of more than
  6 px cancels it so the camera can orbit instead (`input.rs`).
- `docs/architecture.md` and `docs/roadmap.md` wait for `bevy_panorbit_camera` and
  `bevy_egui` to support 0.20 before upgrading. **Both are now released:** `bevy_egui`
  0.43.1 and, since 20 October, `bevy_panorbit_camera` 0.36.0. Its port, PR #148 from a
  contributor, opened on the evening of 19 October, was merged by the maintainer at
  08:22 UTC on 20 October and released two minutes later. The release changes the
  crate's dependencies and its calls into egui, no API the simulator uses, so the
  simulator's upgrade is its own migration to Bevy 0.20 plus the version bumps.

### 11.4 What switching to the built-in camera would take

1. **An input plugin, including touch.** Volume 1's `ch20_support/pan_orbit_input.rs`
   (140 lines) covers the mouse. Touch would add gesture tracking from `Touches`:
   one finger orbits, two fingers pinch to zoom and move to pan. This is the largest
   part of the work.
2. **A fixed pivot.** Without it, orbiting pivots around the point clicked on the
   device's surface, not its center. Pass the device's center (converted to view
   space) as the anchor to `start_orbit` and `start_zoom`.
3. **Zoom limits in a different unit.** For a perspective camera, the size of one
   pixel at distance *d* is `2·d·tan(fov/2) / viewport_height_px`. The radius limits
   0.12 and 1.0 therefore turn into pixel-size limits that depend on the window
   height. On the web, where the canvas follows its parent's size, the effective
   radius limits would change with the browser window.
4. **No pitch limits.** `OrbitConstraint::Fixed` prevents flipping over the top, but
   not looking up from below the desk.
5. **Screenshot views from code.** Compute the `Transform` from yaw, pitch and radius
   around the focus yourself, and set `last_anchor_depth` to the radius so the next
   motion starts at the right depth.

### 11.5 Recommendation

- **For the cube simulator:** keep `bevy_panorbit_camera` and upgrade to 0.36.0,
  released for 0.20 on 20 October. A turntable around one object is exactly its model,
  and it already handles touch on the web. Two findings of Volume 3, Chapter 4 matter
  for its web build on phones: the pinch zooms by pixels, not by the fingers' ratio,
  and a finger that lands on an egui window over the view still turns the camera;
  check both on a phone. If the crate falls behind a later Bevy release, steps 1–5
  above are the migration path; the touch gestures are the expensive part.
- **For the books:** Volume 3, Chapter 4 compares the two camera models, including
  touch input for the built-in one, and closes a gap Volume 1 leaves open (its input
  plugin is mouse-only). In Volume 1, Appendix E should not say the built-in camera
  replaces `bevy_panorbit_camera` "for most uses" (Section 12).
- **Written on 16 October:** Volume 3's `ch04-cameras` crate supplies each of steps
  1–5 above (`CameraInputPlugin`, `OrbitPivot`, `DistanceLimits`, `PitchLimits`,
  `set_view`), which makes the cube simulator's migration smaller if
  `bevy_panorbit_camera` stays behind; it still lacks yaw limits and focus bounds, and
  its touch input is tested with scripted touches only (Appendix C).
- **Written on 20 October,** at the crate's 0.36.0 release: the chapter puts the same
  bench under the crate (`ch04_turntable`, with a `--demo`) and plays its scripts
  through the crate's touch input (`ch04_turntable_trace`, `tests/turntable.rs`); the
  differences are 11.2's rows "egui" and "Touch, measured" (Appendix C).

## 12. Notes for Volume 1

The repository stays private until the three volumes are finished, so Volume 1 is no
longer frozen: its text is revised with Volumes 2 and 3 in mind (Appendix C, last
entry). Applied on 15 October 2026:

- **The series.** The preface introduces the three volumes and the edition (Bevy
  0.20); the Part IV introduction, Chapter 27 (new section "Where the twin goes
  next"), Chapter 28 (new section "Beyond this volume") and Appendix G point to
  Volumes 2 and 3; the preface and Appendix A describe the volume directories; the
  outline is titled for Volume 1.
- **Forward references** where Volume 1 stops at a hand-built version (Section 3's
  table): Chapters 1, 9, 11 to 17, 19, 20, 22, 23 and 26, and Appendix E. Volume 2's
  chapters are named by number; Volume 3's only by volume, because more of its
  chapters depend on crates that may miss the cutoff. Check every reference at each
  cutoff: `grep -rn 'Volume [23]' volume-1/book/src`.
- **Appendix E.** The camera sentence now names only `bevy_editor_cam` as upstreamed
  and presents `bevy_panorbit_camera` as a separate crate (Section 11); hot-patching
  (Bevy's `hotpatching` feature, checked in the 0.20 sources) replaces
  `bevy_simple_subsecond_system`; new sections on data files, loading and saving, and
  on devices and protocols; `egui_dock`, `egui_tiles`, `egui-snarl`, `bevy_vello` and
  `bevy_enhanced_input` added; a rule on containing each dependency in its own crate.
  Appendix C's matching row names `bevy_editor_cam`.
- **Chapter 23 and `egui-tools`:** `bevy_egui` 0.43.1, the final release. The crate
  builds with `-D warnings`, its three programs run, and the screenshots are
  unchanged.

Still open:

- **Appendix E, version table:** refreshed on 15 October 2026 from a new survey that
  matched Appendix A (Appendix C), with `leafwing-input-manager` 0.22.0 and
  `bevy_replicon` 0.45.2 added a day later: 12 of its 23 entries support 0.20. It now
  also lists `bevy_enhanced_input`, `bevy_common_assets`, `bevy_asset_loader` and
  `moonshine-save` (Appendix A.2). **Refreshed again on 20 October**, at Avian's 0.8
  release: a snapshot of that day, 15 of 23 entries on 0.20 (`bevy-inspector-egui`
  0.38.0, `bevy_mod_debugdump` 0.17.0 and Avian 0.8.0 added), 3 of the 6 still on 0.19
  or older with a port PR (lightyear, `bevy_framepace`, `bevy_mod_openxr`), and
  `egui_plot` at 0.38.0 on egui 0.37, with the advice to use 0.37.0 and a sentence on
  egui crates' version numbers. Chapter 23 (text, pitfall, the `egui-tools` manifest's
  comment) warns that `cargo add egui_plot` now picks 0.38. **Refreshed on 22
  October**: lightyear 0.31.0 on 0.20, so 16 of 23 entries, and 2 of the 5 still behind
  with a port PR (`bevy_framepace`, `bevy_mod_openxr`); the networking paragraph says
  that lightyear replicates through Replicon and that Volume 3 chose Replicon with
  renet2. Refresh it again at Volume 2's cutoff.
- **Chapter 20:** the input plugin is mouse-only; touch is mentioned in a sentence,
  which now points to Volume 3. No change needed.
- **Chapter 17, remote protocol** (from Volume 3, Chapter 6, on 19 October): a BRP
  batch over HTTP is answered one request per frame, not as a transaction; a port
  that is taken fails silently; the render world's port 15703 has no setter, so two
  windowed BRP apps on one machine collide without an error. **Applied on 23 October**
  (Appendix C): "When requests run" says a batch normally takes a frame per request,
  the render port's paragraph says it has no setter, and the pitfalls name the render
  port and "A batch as a transaction". The taken port was already a pitfall.
- **The twin's executors (Chapter 27)**, found by Volume 2, Chapter 20 on 25 October:
  Volume 1's `twin-core` switches only `FixedUpdate` to the single-threaded executor,
  and Bevy's own `signal_message_update_system` in `FixedPostUpdate` then runs on the
  multithreaded executor at every fixed step. In version 2 that was 43 % of a headless
  run's main thread, and switching all five fixed schedules made it more than twice as
  fast. Volume 1's code was left as it is (decision 7). Since decision 7 was narrowed
  (21 November), switching the other four schedules would be allowed, since it changes
  speed, not results; whether to do it, and whether Chapter 27's text, or Chapter 12's
  on performance, should mention it, is the author's call.
- **The twin's code (Chapter 27)** changes only in style and tests, not in behaviour
  (decision 7, narrowed on 21 November). The version Volume 2's twin starts from is
  tagged `volume-1-twin` (16 October; a local tag until the repository is pushed).

## 13. Open decisions

Decisions 1 to 9, 11 to 32 and 34 to 44 are made (Section 2). Still open: 10 and 33.

- **10. Further scope** (from decision 6): XR (`bevy_mod_openxr`, PR #212, reported
  working on SteamVR) as a chapter of Volume 3, and agent behaviors with state
  machines or behavior trees (`bevior_tree`, on 0.20 since 15 October; `seldom_state`
  and `bevy_behave`, behind on versions) as a chapter of Volume 2, next to vehicles and
  routing.
- **33. Volume 4** (from decision 32, 23 October): real-time ray tracing, DLSS described
  without running it (no RTX machine), the asset pipeline, walkthroughs, spatial audio,
  XR (decision 10 would move there), training simulators and synthetic camera data. Its
  Bevy version, the "no game examples" rule, the assets and XR are questions D3, D4, D6
  and D7 of [`realistic-rendering-proposal.md`](realistic-rendering-proposal.md), with
  its outline in Section 8.2.

---

## Appendix A. Survey data

Last surveyed on 22 October 2026 with Appendix B's method (Appendix C): every crate's
release on crates.io, and GitHub for the crates without a 0.20 release. The releases
were checked again on 25 and 26 October. A.3's download
counts are from 15 October.

### A.1 The crates in Volume 1's Appendix E, plus the camera crates

| Crate | Newest release | Date | Targets | 0.20 work on GitHub |
|---|---|---|---|---|
| `bevy_egui` | 0.43.2 | 2026-12-11 | Bevy 0.20 | released (0.43.2 updates textures in place, #507; the lock files on 0.43.2 since 2026-12-23); a Dependabot PR for egui 0.37 (#508, 2026-10-19) was closed unmerged on 2026-12-07 and replaced by one for egui 0.38 (#517); main on egui 0.36 |
| `bevy-inspector-egui` | 0.38.0 | 2026-10-17 | Bevy 0.20 | released (on `bevy_egui` 0.43, egui 0.36) |
| `egui_plot` | 0.39.0 | 2026-12-01 | egui 0.38 | 0.37.0 (2026-08-05) is the one for egui 0.36, which matches `bevy_egui` 0.43; 0.38.0 (2026-10-19) is on egui 0.37 |
| `avian2d` / `avian3d` | 0.8.0 | 2026-10-20 | Bevy 0.20 | released: the merged port (#1084, commit `1070759b`) plus seven PRs, contact clustering (#1089) reverted before the release (#1091); the 0.8 milestone keeps four open items, #958 and #817 among them; issue #1082 still open |
| `bevy_rapier2d` / `bevy_rapier3d` | 0.37.0 | 2026-10-10 | Bevy 0.20 | released |
| `big_space` | 0.14.0-rc.0 | 2026-10-08 | Bevy 0.20.0-rc.2 | draft PR #83 and branch `bevy-0.20` |
| `bevy_rand` | 0.16.0 | 2026-10-09 | Bevy 0.20 | released |
| `leafwing-input-manager` | 0.22.0 | 2026-10-15 | Bevy 0.20 | released |
| `bevy_prototype_lyon` | 0.18.0 | 2026-11-10 | Bevy 0.20 | released: the owner's #300, merged the same day; Volume 3, Chapter 8 on it since 2026-11-12 |
| `bevy_vector_shapes` | 0.14.0 | 2026-10-12 | Bevy 0.20 | released |
| `bevy_mod_outline` | 0.14.0 | 2026-11-07 | Bevy 0.20.1 | released: the owner's port, #81, merged that morning, after 0.13.1 (2026-11-06, two fixes for 0.19); Volume 3, Chapter 10's outlines on it since 2026-11-12 |
| `bevy_obj` | 0.20.0 | 2026-10-25 | Bevy 0.20 | released: on issue #39 (2026-10-20) the maintainer offered to merge a port and release it; a contributor's PR #40 was merged and released on 2026-10-25 (21:10 and 21:13 UTC), the source of 0.19.0 with new version numbers |
| `bevy_stl` | 0.18.0 | 2026-01-16 | Bevy 0.18 | main tracks Bevy's git main from January |
| `bevy_tokio_tasks` | 0.20.0 | 2026-10-09 | Bevy 0.20 | released |
| `bevy_replicon` | 0.45.11 | 2026-12-06 | Bevy 0.20 | released; 0.45.3 and 0.45.4 on 2026-10-25, a change-collection speed-up and a fix, taken on 2026-10-29 with Bevy 0.20.1 (the book was on 0.45.2); 0.45.5, fixes for disabled clients, which the book does not disable, compatible and not taken; 0.45.6, a faster change collection and deprioritized mutations kept on insertion or removal (Chapter 15 sets no priorities), compatible and not taken; 0.45.7 and 0.45.8 (to 2026-11-24), and 0.45.9 to 0.45.11 (to 2026-12-06), compatible, all taken with the lock update of 2026-12-23 (transports in A.2; `bevy_replicon_renet` 0.21.0 released 2026-10-31) |
| `lightyear` | 0.31.0 | 2026-10-21 | Bevy 0.20 | released: the owner's #1804 (merged 2026-10-21 04:18 UTC, release #1805 at 04:35); the draft #1779 was closed. Replicates through `bevy_replicon` 0.45.2 (since 0.30, which used 0.44.1); Avian 0.8 through `lightyear_avian3d`; depends on `aeronet_io` 0.22.0-rc.1 |
| `bevy_ratatui` | 0.14.0 | 2026-12-08 | Bevy 0.20 | released; 0.14.0 breaks the API (plugin groups `TerminalPlugins` and `WindowedPlugins`, a backend-neutral `RatatuiContext`, Bevy input forwarded by default); Volume 2 on 0.14.0 since 2026-12-23 (Chapter 15 rewritten for it) |
| `bevy_mod_scripting` | 0.24.0 | 2026-11-12 | Bevy 0.20 | released; 0.24.0 removes the Rhai backend (#640), adds Rune, and rewrites the bindings; Volume 2, Chapter 4 and `twin2-control` on it since 2026-11-18 (decision 44) |
| `bevy_framepace` | 0.23.0 | 2026-11-05 | Bevy 0.20 | released, from a contributor's #81 |
| `bevy_mod_debugdump` | 0.17.0 | 2026-10-17 | Bevy 0.20 | released |
| `bevy_mod_openxr` | 0.6.0 | 2026-06-20 | Bevy 0.19 | PR #212 (a user reports it working on SteamVR, 2026-10-14) |
| `bevy_panorbit_camera` | 0.36.0 | 2026-10-20 | Bevy 0.20 (+ `bevy_egui` 0.43, optional) | released: PR #148 from a contributor (opened 2026-10-19), merged by the maintainer on 2026-10-20 at 08:22 UTC, released at 08:24; versions and egui calls only, the API of 0.35.1 |
| `bevy_editor_cam` | 0.10.6 | 2026-11-10 | Bevy 0.19 | upstreamed into Bevy 0.20; 0.10.x are still for Bevy 0.19 |
| `bevy_infinite_grid` | 0.18.0 | 2026-01-16 | Bevy 0.18 | upstreamed into `bevy_dev_tools` |

### A.2 Other candidates

Grouped by the Bevy (or egui) version their newest release depends on.

| Crate | Newest release | Date | Targets |
|---|---|---|---|
| `avian_rerecast` | 0.7.1 | 2026-11-13 | Bevy 0.20, Avian 0.8 |
| `bevior_tree` | 0.12.0 | 2026-10-15 | Bevy 0.20 |
| `bevy_asset_loader` | 0.28.1 | 2026-10-13 | Bevy 0.20 |
| `bevy_brp_extras` | 0.24.1 | 2026-12-19 | Bevy 0.20.1 (the book on 0.24.1 since 2026-12-23, 0.23.0 before) |
| `bevy_brp_mcp` | 0.24.1 | 2026-12-19 | Bevy 0.20.1 |
| `bevy_common_assets` | 0.18.0 | 2026-10-09 | Bevy 0.20 |
| `bevy_console` | 0.19.0 | 2026-10-10 | Bevy 0.20 |
| `bevy_defer` | 0.19.0 | 2026-10-09 | Bevy 0.20 |
| `bevy_ecs_tilemap` | 0.20.0 | 2026-10-21 | Bevy 0.20 |
| `bevy_enhanced_input` | 0.27.2 | 2026-10-26 | Bevy 0.20 |
| `bevy_flair` | 0.9.0 | 2026-10-14 | Bevy 0.20 |
| `bevy_fluent` | 0.16.0 | 2026-10-26 | Bevy 0.20 (`fluent` 0.16.1, so `fluent-bundle` 0.15) |
| `bevy_gaussian_splatting` | 9.0.1 | 2026-11-28 | Bevy 0.20 |
| `bevy_hanabi` | 0.20.0 | 2026-11-01 | Bevy 0.20 |
| `bevy_http_client` | 0.12.0 | 2026-10-09 | Bevy 0.20 |
| `bevy_hui` | 0.8.0 | 2026-10-11 | Bevy 0.20 |
| `bevy_landmass` | 0.13.0 | 2026-10-27 | Bevy 0.20 |
| `bevy_mqtt` | 0.11.0 | 2026-10-09 | Bevy 0.20 |
| `bevy_persistent` | 0.12.0 | 2026-10-24 | Bevy 0.20 |
| `bevy_pkv` | 0.17.0 | 2026-10-23 | Bevy 0.20 |
| `bevy_prng` | 0.16.0 | 2026-10-09 | Bevy 0.20 |
| `bevy_renet` | 6.0.0 | 2026-10-30 | Bevy 0.20 (`bevy_app`, `bevy_ecs`) |
| `bevy_replicon_example_backend` | 0.45.0 | 2026-10-11 | Bevy 0.20 ("intended only for examples") |
| `bevy_replicon_quinnet` | 0.23.0 | 2026-12-21 | Bevy 0.20, `bevy_replicon` 0.45 (`bevy_quinnet` 0.24 of the same day, which it re-exports; Volume 3, Chapter 15 on 0.23.0 since 2026-12-23, 0.22.1 before) |
| `bevy_replicon_renet` | 0.21.1 | 2026-12-01 | Bevy 0.20, `bevy_replicon` 0.45 |
| `bevy_replicon_renet2` | 1.0.2 | 2026-12-12 | Bevy 0.20, `bevy_replicon` 0.45 |
| `bevy_rerecast` | 0.6.1 | 2026-11-13 | Bevy 0.20 |
| `bevy_tweening` | 0.17.0 | 2026-11-01 | Bevy 0.20 |
| `landmass_rerecast` | 0.4.0 | 2026-10-27 | Bevy 0.20, `bevy_landmass` 0.13, `bevy_rerecast` 0.6 |
| `moonshine-kind` | 0.6.0 | 2026-10-10 | Bevy 0.20 |
| `moonshine-save` | 0.8.0 | 2026-10-11 | Bevy 0.20 |
| `aeronet` | 0.22.0 | 2026-10-29 | Bevy 0.20 |
| `aeronet_replicon` | 0.22.0 | 2026-10-29 | Bevy 0.20, `bevy_replicon` 0.45.4 |
| `egui_extras` | 0.38.1 | 2026-12-15 | egui 0.38 (0.36.2, from 2026-09-08, is the one for egui 0.36) |
| `egui-snarl` | 0.13.0 | 2026-11-26 | egui 0.37 (0.12.0, 2026-08-26, is the one for egui 0.36, which the book keeps) |
| `egui_dock` | 0.23.0 | 2026-12-02 | egui 0.38 (0.21.1, from 2026-08-06, is the one for egui 0.36; 0.22.0 is on egui 0.37) |
| `egui_table` | 0.12.0 | 2026-12-02 | egui 0.38 (0.10.0, from 2026-08-05, is the one for egui 0.36; 0.11.0 is on egui 0.37) |
| `egui_tiles` | 0.19.0 | 2026-12-02 | egui 0.38 (0.17.1, from 2026-08-18, is the one for egui 0.36; 0.18.0 is on egui 0.37) |
| `transform-gizmo-egui` | 0.11.0 | 2026-08-17 | egui 0.36 |
| `bevy_embedded_assets` | 0.17.0 | 2026-10-27 | Bevy 0.20 |
| `bevy_mod_mipmap_generator` | 0.3.0 | 2026-11-15 | Bevy 0.20 |
| `bevy_mod_reqwest` | 0.23.0 | 2026-11-14 | Bevy 0.20 |
| `bevy_serial` | 0.13.0 | 2026-11-13 | Bevy 0.20 |
| `bevy_lunex` | 0.7.0 | 2026-08-31 | Bevy 0.19 |
| `bevy_seedling` | 0.9.0 | 2026-11-24 | Bevy 0.20 |
| `bevy_slippy_tiles` | 0.13.0 | 2026-12-22 | Bevy 0.20 (the port merged on 2026-12-08, #19, released; 0.12.0 of 2026-08-17 was for Bevy 0.19); Volume 3, Chapter 11's tile section on it since 2026-12-23, with tiles fetched by the program (the crate's User-Agent is fixed) |
| `bevy_svg` | 0.20.0 | 2026-11-29 | Bevy 0.20 (out all the same, decision 42) |
| `bevy_trait_query` | 0.20.0 | 2026-11-24 | Bevy 0.20 |
| `bevy_vello` | 0.15.0 | 2026-12-07 | Bevy 0.20 (Vello 0.12); Volume 3, Chapter 9 since 7 December (decision 46) |
| `transform-gizmo-bevy` | 0.11.0 | 2026-08-17 | Bevy 0.19 |
| `vleue_navigator` | 0.17.0 | 2026-10-27 | Bevy 0.20, Avian 0.8; on `polyanya` 0.18 and `geo` 0.33, which cannot share a lock file with `bevy_landmass` 0.13 (`geo` 0.31) |
| `bevy-async-ecs` | 0.10.0 | 2026-01-14 | Bevy 0.18 |
| `bevy_behave` | 0.5.0 | 2026-02-06 | Bevy 0.18 (a contributor's port, #24, open since 2026-11-07) |
| `bevy_file_dialog` | 0.9.1 | 2026-02-04 | Bevy 0.18 |
| `bevy_matchbox` | 0.15.0 | 2026-10-29 | Bevy 0.19 |
| `bevy_points` | 0.10.0 | 2026-03-09 | Bevy 0.18 |
| `bevy_polyline` | 0.15.0 | 2026-12-09 | Bevy 0.19 |
| `bevy_scriptum` | 0.11.0 | 2026-03-07 | Bevy 0.18 |
| `haalka` | 0.7.1 | 2026-02-11 | Bevy 0.18 |
| `seldom_state` | 0.16.0 | 2026-04-02 | Bevy 0.18 |
| `bevy_cobweb_ui` | 0.22.2 | 2026-01-14 | Bevy 0.17 |
| `bevy_ratatui_camera` | 0.16.0 | 2025-11-17 | Bevy 0.17 |
| `bevy_save` | 2.0.1+4 | 2025-08-16 | Bevy 0.16 |
| `bevy_simple_subsecond_system` | 0.2.0 | 2025-06-02 | Bevy 0.16 |
| `bevy_spatial` | 0.11.0 | 2025-05-03 | Bevy 0.16 |
| `bevy_urdf` | 0.4.3 | 2025-09-02 | Bevy 0.16 |
| `bevy_webview_wry` | 0.5.0 | 2025-08-01 | Bevy 0.16 |
| `iyes_perf_ui` | 0.5.0 | 2025-05-20 | Bevy 0.16 |
| `big-brain` | 0.22.0 | 2024-11-30 | Bevy 0.15 |
| `bevy_remote_inspector` | 0.1.0 | 2024-12-02 | Bevy 0.15 |
| `oxidized_navigation` | 0.12.0 | 2024-12-25 | Bevy 0.15 |
| `bevy_mod_billboard` | 0.7.0 | 2024-07-10 | Bevy 0.14 |
| `egui_node_graph2` | 0.7.0 | 2024-11-03 | egui 0.29 |
| `bevy_plot` | 0.1.5 | 2022-02-19 | Bevy 0.6 |
| `rfd` | 0.18.0 | 2026-11-07 | no Bevy dependency (MSRV 1.92; Volume 3 on it since 2026-11-12) |

Unreleased 0.20 work on GitHub for crates in this table, as of 22 October:

- **Open PRs:** none. (`bevy_renet` #206, a port by Replicon's author, was merged by the
  owner on 30 October and released as 6.0.0 the same day, and `bevy_replicon_renet`
  0.21.0 followed on 31 October; `bevy_fluent` #61 was merged by a collaborator and
  released as 0.16.0 on 26 October; `bevy_pkv` #80 and #81 were merged and released as
  0.17.0 on 23 October; `bevy_persistent` #57 was merged and released as 0.12.0 on 24
  October, and #55 closed unmerged; `bevy_gaussian_splatting` #240, a contributor's port
  with new features, was merged on 24 October and released as 9.0.0 on 25 October.)
- **Merged, not released:** `bevy_svg` #63, a contributor's port (20 October), merged
  on 25 October with #62 (BSN support), then gradients (#65) and `PathDescriptor` in the
  prelude (#66) on 1 November; main on 0.20, not released. (`bevy_hanabi` #576 of 15
  October and the fixes of 24 October were released as 0.20.0 on 1 November; Volume 3,
  Chapter 12 uses the release since 2 November.)
- **Branches:** (`bevy_landmass`'s `bevy-0.20`, with PR #195, was merged and released as
  0.13.0 on 27 October); `bevy_lunex`'s main depends on 0.20.
- **Dependabot bumps only, not ports:** `vleue_navigator` #149, and #150 and #151 (Avian
  0.8, 26 October).
- **Nothing:** `bevy_slippy_tiles`, `seldom_state`, `bevy_behave`. (`bevy_vello` was
  released as 0.15.0 on 7 December, after 25 pull requests merged from 5 December;
  Volume 3, Chapter 9 uses it since the same day, decision 46.)

### A.3 Sensor and actuator crates

Surveyed on 15 October 2026 (Section 8.7); versions checked again on 22 October.
"Downloads" is crates.io's count for the last 90 days, on 15 October; "Bevy" is the Bevy
version the newest release depends on, or "—" for crates without a Bevy dependency.

| Crate | Newest release | Date | Downloads | Bevy |
|---|---|---|---|---|
| `bevy_serialport` | 0.13.0 | 2026-10-09 | 399 | 0.20 |
| `bevy_mqtt` | 0.11.0 | 2026-10-09 | 90 | 0.20 |
| `bevy_serial` | 0.13.0 | 2026-11-13 | 58 | 0.20 |
| `bevy_mod_osc` | 0.7.0 | 2026-09-15 | 169 | 0.19 |
| `bevy_event_bus` | 1.2.0 | 2026-07-05 | 39 | 0.19 |
| `bevy-sensor` | 0.8.2 | 2026-06-23 | 144 | 0.18 |
| `bevy-hid` | 0.1.3 | 2026-01-16 | 18 | 0.18 |
| `cu29` (Copper) | 1.4.0 | 2026-12-09 | 29,057 | 0.20.1 (`bevy_reflect`), with Avian 0.8; tag `v1.4.0` (`93bd785a`), whose history contains the Copper section's `838db1d2`; 1.3.4 (2026-11-29) was the last on 0.19 |
| `cu-bevymon` | 1.4.0 | 2026-12-09 | 194 | 0.20.1 |
| `serialport` | 4.10.1 | 2026-09-08 | 3,502,750 | — |
| `tokio-serial` | 5.5.0 | 2026-06-15 | 1,801,603 | — |
| `rumqttc` | 0.25.1 | 2025-11-21 | 2,165,937 | — |
| `rumqttd` | 0.20.0 | 2025-09-29 | 128,141 | — |
| `rust-mqtt` | 0.6.0 | 2026-09-22 | 23,268 | — |
| `minimq` | 0.13.6 | 2026-11-20 | 5,756 | — |
| `sparkplug-rs` | 0.5.1 | 2025-06-12 | 8,825 | — |
| `async-opcua` | 0.20.1 | 2026-12-21 | 178,471 | — (Volume 2 on 0.20.1 since 21 December, on 0.20.0 from 19 December; Volume 3's twin 0.1.0 keeps 0.19.0) |
| `opcua` | 0.12.0 | 2024-01-01 | 10,512 | — |
| `open62541` | 0.12.1 | 2026-10-22 | 136,382 | — |
| `tokio-modbus` | 0.17.0 | 2025-10-22 | 385,412 | — |
| `rmodbus` | 0.13.0 | 2026-11-02 | 37,772 | — |
| `esp-hal` | 1.3.0 | 2026-12-08 | 267,189 | — (the firmware on 1.3.0 since 15 December, with Espressif's toolchain 1.100.0.0, Appendix C) |
| `esp-rtos` | 0.5.0 | 2026-12-08 | 154,065 | — (for `esp-hal` 1.3; the firmware's since 15 December) |
| `esp-hal-embassy` (replaced by `esp-rtos`) | 0.9.1 | 2025-10-14 | 29,531 | — |
| `esp-generate` | 2.1.0 | 2026-12-22 | 4,757 | — (template on `esp-hal` 1.3, `trouble-host` 0.8 and `esp-log`, needs `espflash` 4.7.0 and Rust 1.100; Volume 2, Chapter 14 checked with it on 2026-12-23) |
| `esp-radio` | 1.0.0-rc.0 | 2026-12-10 | 134,971 | — (for `esp-hal` 1.3, Rust 1.100; the firmware's, pinned exactly, since 15 December) |
| `esp-idf-svc` (not used, decision 17) | 0.54.2 | 2026-11-26 | 78,556 | — |
| `esp-idf-hal` (not used, decision 17) | 0.48.0 | 2026-11-23 | 87,074 | — |
| `embassy-executor` | 0.10.0 | 2026-03-20 | 856,939 | — |
| `embassy-net` | 0.9.1 | 2026-04-16 | 191,764 | — |
| `embassy-sync` | 0.9.0 | 2026-12-07 | 2,010,891 | — |
| `embassy-time` | 0.5.2 | 2026-12-07 | 1,573,172 | — |
| `embassy-rp` (Pico; not used, decision 15) | 0.10.0 | 2026-03-20 | 97,033 | — |
| `trouble-host` | 0.8.0 | 2026-08-25 | 132,104 | — (the firmware on 0.8.0 since 2026-12-23, `=0.7.0` before) |
| `embedded-tls` | 0.19.0 | 2026-06-01 | 55,388 | — |
| `heapless` | 0.9.4 | 2026-11-18 | 50,071,687 | — |
| `espflash` | 4.7.0 | 2026-10-29 | 305,027 | — |
| `postcard` | 1.2.0 | 2026-11-21 | 56,476,861 | — (2.0.0-rc.5, a pre-release, 2026-12-13) |
| `gpiocdev` | 0.8.0 | 2025-11-19 | 346,167 | — |
| `linux-embedded-hal` | 0.5.0 | 2026-08-24 | 402,427 | — |
| `rppal` (archived) | 0.22.1 | 2024-12-11 | 295,076 | — |
| `socketcan` | 4.0.0 | 2026-09-05 | 2,375,931 | — |
| `ethercrab` | 0.7.1 | 2026-03-23 | 19,817 | — |
| `hidapi` | 2.6.7 | 2026-08-27 | 1,765,002 | — |
| `nusb` | 0.2.10 | 2026-12-22 | 742,796 | — |
| `btleplug` | 0.13.7 | 2026-12-20 | 741,227 | — (the lock on 0.13.7 since 2026-12-23, 0.13.5 before) |
| `zenoh` | 1.10.2 | 2026-10-28 | 1,473,777 | — |
| `r2r` | 0.9.7 | 2026-09-13 | 68,198 | — |
| `rclrs` | 0.8.0 | 2026-09-23 | 38,419 | — |
| `ros2-client` | 0.12.1 | 2026-10-26 | 80,831 | — (Volume 2, Chapter 18 on 0.12.1 since 2026-12-23, 0.11.1 before) |
| `mcap` | 0.26.0 | 2026-10-19 | 2,140,765 | — |
| `parquet` | 60.2.0 | 2026-11-21 | 20,298,514 | — |
| `rerun` | 0.47.0 | 2026-12-16 | 750,539 | — (0.41 and later need Rust 1.98; Volume 2, Chapter 17 on 0.47.0 since 23 December, on 0.43.1 from 12 November, decision 43) |
| `uom` | 0.38.0 | 2026-02-14 | 2,817,417 | — |
| `cargo-zigbuild` | 0.25.1 | 2026-12-19 | 2,139,399 | — |
| `cross` | 0.2.5 | 2023-02-04 | 341,322 | — |

## Appendix B. Method

- **Releases:** for each crate, the crates.io API (`/api/v1/crates/<name>`) gives the
  highest non-yanked version (`max_version`, which is not always the last one
  published: `parquet` 59.3.1 came a month after 60.0.0) and its date;
  `/api/v1/crates/<name>/<version>/dependencies` gives its normal dependencies. "Targets" is the requirement on `bevy` (or `bevy_app`,
  `bevy_ecs`, `bevy_render`), or on `egui` for egui crates.
- **Unreleased work:** for crates without a 0.20 release, the repository URL from
  crates.io, then with the GitHub CLI: the Bevy requirement in the default branch's
  `Cargo.toml` (and member crates where the workspace keeps it), open pull requests
  matching "0.20", and branch names containing `0.20` or `bevy-main`.
- **Bevy itself:** the 0.20.0 sources in the Cargo registry (0.20.1 since 29 October)
  (`bevy_camera_controller-0.20.0`, `bevy-0.20.0/_release-content/`), used for the
  camera comparison and to check which features are now built in.
- **Not checked:** API quality, documentation, licenses, or whether the crates' own
  examples run on 0.20. Do that per crate before committing to a chapter.
- **Refreshes:** the same method, plus, for every crate still without a 0.20 release:
  PRs in any state updated since the Bevy release whose title mentions Bevy (not only
  "0.20"), the Bevy requirement in member crates' `Cargo.toml` (Avian keeps it in
  `crates/avian3d/`), issues mentioning 0.20 and maintainer replies on them. These
  checks found open PRs that the 12 October pass missed (Appendix C).
- **Sensor and actuator crates (A.3):** crates.io searches for Bevy crates by keyword
  (serial, MQTT, OPC UA, Modbus, ROS, Zenoh, GPIO, CAN, OSC, HID, sensor, PLC, robot,
  Bluetooth, Arduino), plus the main Rust driver, firmware and protocol crates by
  name. For crates without a Bevy dependency, the download count of the last 90 days
  stands in for the Bevy target as a rough measure of use.
- **Crates the book stopped waiting for:** `bevy_vello` (decision 42, 12 November) was
  checked like a waiting crate until its release for Bevy 0.20 on 7 December, which the
  author answered with decision 46. It is now a crate the book uses (Volume 3, Chapter 9),
  checked like the others.

## Appendix C. Refresh log

### 23 December 2026: esp32sim 0.5.0, every dependency on its current release, Rust 1.100, reviewed for publishing

The author's request on 23 December, after esp32sim 0.5.0 was published at 11:44 UTC:
upgrade everything to the latest dependencies under Section 10's rules, review all code
and tests, and prepare the repository for publishing (its visibility stays the author's
to change), with an ESP32-S3 board on USB. Later the same day: Rust 1.100 as the
minimum, Volume 3, Chapter 11's map tiles on `bevy_slippy_tiles` 0.13, and the Wi-Fi
details for the MQTT run, given in chat and not stored.

- **esp32sim 0.5.0** (tag `v0.5.0`, `df873fe5`): the first release with #373, so
  `emu::Esp32s3::enable_fpu` is gone (decision 34). The emulated runs tell Chapter 14's
  and Chapter 19's story; with the firmware rebuilt on the day's lock the node is up at
  7171 µs (7117), the boot ROM and bootloader write 25 lines (33), and two runs print
  the same lines. `esp32sim-upstream.md` records the release.
- **Rust 1.100** in every workspace and in the firmware's logic crates (decision 43).
- **Requirements raised, then the locks updated** (Volume 1, Volume 2, the firmware,
  Volume 3, the twin; the preview and the twin's 0.1.0 export untouched): `rerun`
  0.47.0, `ros2-client` 0.12.1 (RustDDS 0.15.1), `bevy_ratatui` 0.14.0, esp32sim
  `v0.5.0`, `trouble-host` 0.8.0 (the firmware's `bt-hci` pin and dependency removed,
  `HostResources` without its controller parameter), `shlex` 2.0, `bevy_brp_extras`
  0.24.1, `usvg`/`resvg` 0.51.0 (fonts through a `FontResolver` of the book's own in
  Chapter 9 and `twin2-schematic`), `bevy_replicon_quinnet` 0.23.0.
- **Volume 2, Chapter 15 on `bevy_ratatui` 0.14:** `TerminalPlugins` without the key
  forwarding, `RatatuiContext` as a system parameter, the sections on the plugins, keys
  and leaving the terminal rewritten, the diagram redrawn; four tests added; reports,
  keys and exit codes as before.
- **Volume 3, Chapter 11, "Map tiles" written** (decision 47): `site_map.rs` (ground
  resolution, the Mercator stretch, a local origin, the tiles in view, `TileSource`,
  the cache's file names), `ch11_site_map` with a screenshot, eight tests (among them a
  request read on the loopback interface and the crate finding a tile under
  `cache_file`), `.gitignore` for the tile cache, Fira Mono copied from Chapter 9.
- **On the board** (the S3, USB JTAG for flashing, UART for the serial build's log):
  the serial build (134,624 bytes, "135 KB"; up at 133,968 µs with `espflash` 4.7.0's
  ESP-IDF 6.1 bootloader), the MQTT build on the author's network (544,688 bytes with
  credentials; the will 7.5 s after a reset, online at 7.3 s of node time, the first
  join `AuthenticationExpired` as before; credentials only in a scratch target, deleted),
  the BLE build with `trouble-host` 0.8 found by `ch14_ble_node`, and the cell's pins
  build refused by `ch19_serve_cell`. The cell's images grew by 1,008 bytes (116,752 in
  the loop, 119,616 with pins).
- **Chapter 17:** `cargo tree` counts 679 and 499 crates (plain `cargo tree`, each
  crate once); `ch17_rerun` prints the chapter's line; Rerun 0.47's `rrd verify`
  accepts the file and `mcap convert` imports all 14,822 messages as `McapMessage` blobs.
- **Chapter 15's Raspberry Pi 4 run stays as measured** (the author's decision, 23
  December: "keep for valid the previous Pi behaviours"): `--measure` there was built in
  `rust:1.99.1-bookworm` with `bevy_ratatui` 0.13; its byte counts do not depend on
  the crate, and the Pi was not on the network of the day. The container half was
  repeated with 0.14, built in `rust:1.100.1-bookworm` for arm64: the epidemic report is
  the Mac's to the byte, the sweep's tables too, `--measure` writes the same byte counts
  (2870, 285, at most 1185), and in a pseudo-terminal of 100 by 30 the dashboard draws,
  SIGTERM ends it with 130, and the terminal is restored before the report.
- **Chapter 18:** the DDS run against ROS 2 Lyrical repeated in Docker with
  `ros2-client` 0.12.1, built in `rust:1.100.1-bookworm`: `/twin`, both topics, the
  type hash `INVALID`, reliable with a history of one, 20 commands, 1500 joint states,
  none dropped.
- **Volume 3, Chapter 7 on `stl_io` 0.11.1** (the lock's, with both requirements raised
  to it): 0.11.1 checks the exact binary length before the first line, so a binary file
  whose header starts with `solid` and counts 10 triangles now reads, and
  `binary_files_whose_header_starts_with_solid` failed. The test now checks 20 and 10
  triangles against `stl_io` and the loader; an ASCII file with nothing after `solid`
  still fails in `stl_io`, so the loader's own length check stays. "Reading STL", the
  `bevy_stl` paragraph (still on 0.10, so still wrong there) and the pitfall rewritten.
- **Checks:** fmt clean in every workspace. Volume 1, 244 tests in 63 suites; the twin
  workspace, all its tests; Volume 2, all 35 packages and `twin2-protocols` with
  `serial`; Volume 3, all 14 packages. Clippy adds nothing new (Volume 2's three complex
  types, `twin2-physics`'s `follow.rs` and Chapter 10's `watch_parts` and panel, were
  there before); the manifest warnings for dependencies only examples use (Volume 1's `bevy`, `csv`,
  `ureq`, Volume 3 Chapter 6's `bevy_mod_debugdump`) were there before.
- **Outputs kept** (the baseline method): every program of the three volumes, 213 with
  the preview's, captured at `981c637` in a worktree and again on the day's code, text
  compared with digits masked and screenshots pixel for pixel, then the differing
  screenshots retaken on both. No output changed. The differences were timing columns,
  real-time event order (Chapters 13 and 16 of Volume 2; the book's Chapter 13 block
  matches the day's run), the baseline's load (Volume 2's `ch12_fleet` timed out in it,
  `ch18_ros2`'s twin heard 12 of 20 commands, `ch19_soft_plc`'s sweep timed out more
  often), Bevy's type ids, the asset path, the twin's unused-dependency warning (the
  line removed), screenshots that differ from run to run, and a window 909 rather than
  911 pixels high in the morning, the old code's too when retaken. One is the upgrade's:
  `ch09_symbol_sheet` differs in about 1,300 of 1,080,000 pixels across the symbols,
  resvg 0.51's drawing, against about 450 between two runs of the same code.
- **Retaken on a quiet machine:** Volume 3, Chapter 9's tank at 1024 pixels in 8.77 ms
  (10.36 under load; "9 ms, more than half a frame"); Chapter 15's lightyear replies
  before the change, 10 of 10 quiet and 6 under load, so "six to ten in every run"
  (the block's run of 8 kept); Volume 2, Chapter 14's `--emulated` session; Chapter 19's
  90 s against the emulated chip, the same grips and cycles to the hundredth, round
  trip 2.30 ms (median); and on the board (`twin2-cell-loop`, flashed over USB JTAG),
  the five minutes again: the same grips, packs and cycles to the hundredth, 13,729
  writes, round trip 1.14 ms (median). The board is left running that loop build.
- **Volume 2, Chapter 20's crate table** recounted the same way after the review's tests:
  `twin2-scenarios` 2,923 (was 2,732), `-control` 1,496 (1,497), `-signals` 3,685
  (3,382), `-io` 1,285 (1,129), `-protocols` 6,418 (6,231), `-recording` 3,241 (3,242),
  `-physics` 7,059 (7,007), `-viz` 2,355 (2,170), `-app` 6,258 (6,201); together 43,074
  lines and 355 tests (was 41,945 and 326). Volume 3's "Volume 2's 38,000" counts the
  0.1.0 export, which did not change.
- **Left open.** Not reviewed for want of time: Volume 2's Chapters 1 to 6 and 14, the
  firmware, `twin2-messages`, `-core`, `-control`, `-physics`, `-recording` and `-app`;
  Volume 3's Chapters 1 to 3. Found by the review and not fixed, being behaviour changes
  or edge cases outside the book's runs: in Volume 1, NaN or division by zero on empty or
  constant input (Chapters 10, 13, 23, 26, `twin-app --hours 0`), a sequence overflow in
  Chapter 13, panics on bad arguments (Chapter 17's parse, Chapter 24's `--frames 0`), a
  shared temporary folder in Chapter 16; in Volume 2, Chapter 9's reject count one too
  high after a jam, Chapter 8's travel of 4.20 against 4.26 m, Chapter 10's alarms in the
  same tick, Chapter 11's median by index, a duplicate `PlantReloaded`, the plant's
  capacity check, mixed clocks in `delivery.rs`, Chapter 16's gateway cable at 5.0 s (a
  race; 5.5 s proposed), its CAN 11-bit mask and latency growth, `soft_plc`'s frozen
  `PlcState`, `TagMap` with NaN, a negative backoff factor, the MQTT driver's shutdown
  without draining (a fix proposed, not applied), a second panic message after a panic in
  the terminal programs; in Volume 3, an `asin` of more than 1 in the camera, Chapter 12's
  residence mean counting 0 s, Chapter 15's clock showing "00:60.0", Chapter 9's empty
  outlines, Chapter 14's `--frames 0`. Docker keeps the images `ros:lyrical` and
  `ch18-builder` and the volumes `ch18-target`, `ch18-cargo-registry`, `ch18-cargo-git`.
- **Generated again:** the chapters, the READMEs' contents and the three PDFs.

### 21 December 2026: readiness checked a third time

The crates of Appendix A and the waiting chapters' repositories, checked at about 18:35
UTC on 21 December with Appendix B's method, since about 17:30 UTC (the last readiness
check): crates.io for the 155 rows of Appendix A, and commits, pull requests and issues
in the waiting repositories, esp32sim, `esp-hal`, `espflash` and `esp-generate`. No
crate has a new release, no waiting repository has a new commit, and nothing has become
ready: esp32sim's release pull request #510 and `esp-generate`'s #391 are still open
(no tag after `v0.4.0` and `v2.0.0`), `esp-hal` #7151 has no new reply, and Bevy's
#26306 is still at `1d8c5af`. Only open pull requests were updated (`esp-hal` #7148,
RMT's `transmit_iter`; `espflash` #1196, read-flash block sizes), neither for the book.
The plan is otherwise unchanged, and so is the repository.

### 21 December 2026: readiness checked again, `esp-generate` 2.1.0 prepared

The crates of Appendix A and the waiting chapters' repositories, checked again at about
17:30 UTC on 21 December with Appendix B's method, since about 10:18 UTC (the last
readiness check): crates.io for the 155 rows of Appendix A, and commits, pull requests
and issues in the waiting repositories, esp32sim, `esp-hal`, `espflash` and
`esp-generate`. No crate has a new release; nothing has become ready.

- **`esp-generate` 2.1.0 is being prepared:** release pull request #391 (21 December,
  open; only `esp-generate` is to be published). Its template moves to `esp-hal`
  ~1.3.0, `esp-rtos` 0.5.0, `esp-radio` 1.0.0-rc.0, `esp-bootloader-esp-idf` 0.7.0,
  `esp-backtrace` 0.21.0, `esp-alloc` 0.12.0 and `trouble-host` 0.8.0 (`bt-hci` no
  longer a direct dependency); projects log through `esp-log` instead of `esp-println`
  (on USB-Serial-JTAG where the chip has it), take the heap size from
  `esp_bootloader_esp_idf::RECLAIMED_MEMORY_SIZE`, and need Rust 1.100 and `espflash`
  4.7.0 (#385). Once it is released, these stop holding: Chapter 14's "Starting from
  `esp-generate`" (version 2.0.0 "writes the same project, but for the version in a
  comment"), "One tested combination" (the crates "which `esp-generate` 2.0.0
  predates") and the paragraph after it ("the template still selects 0.7, and the
  chapter keeps the template's combination"), and the firmware's `versions` comment.
  Whether the firmware then follows the new template (`trouble-host` 0.8, `esp-log`) is
  the author's call; the template's `main.rs` does not use Bluetooth, the option only
  adds the crates.
- **`trouble-host` 0.8 tried in the firmware (scratch copy of `firmware/` and
  `crates/twin2-messages`, `cargo +esp-1.100`):** `esp-radio` 1.0.0-rc.0 depends on
  `bt-hci` 0.9 and also on `bt-hci-transport` 0.1, whose `Transport` trait `bt-hci` 0.10
  and 0.11 use, so `trouble-host` 0.8 (on `bt-hci` 0.10) takes its `BleConnector`, as
  `esp-hal`'s own `bas_peripheral` example on main does. With `trouble-host` `=0.8.0`,
  the `bt-hci` pin and `ch14-node`'s `bt-hci` dependency removed, and the one change the
  chapter names (`HostResources<DefaultPacketPool, 1, 2>`, outside the included anchors),
  the Bluetooth build builds and clippy reports nothing. The lock: `trouble-host` 0.8.0,
  `trouble-host-macros` 0.6.0, and `bt-hci` 0.10.1 beside 0.9.0. Code 360,209 bytes
  (366,617 on 0.7). Not run on the board; a move would need Chapter 14's Bluetooth run
  again.
- **`esp-hal`:** #7020 merged (a universally administered Bluetooth MAC address,
  derived); not released, 1.3.0 still the newest. New issue #7151: awaiting an async
  peripheral from a `Priority2` `InterruptExecutor` hangs the core (ESP32, S3, C6).
  The firmware's scan executor runs at `Priority1` and awaits only a `Ticker`, so not
  this case; but in the replies bugadani proposes removing interrupt executors and
  bjoernQ tends to agree. Chapter 14's scan task depends on one (the Wi-Fi build's
  watchdog); watch for a pull request.
- **`espflash`:** #1165 (`esp-idf-part` 0.7), #1191, #1192 and #1193 (read-flash and
  monitor fixes) merged; #1194 (reset the chip after connecting in the interactive
  monitor, for #1175) and #1151 (`monitor --no-reset`) open; 4.7.0 still the newest.
- **Unchanged:** esp32sim (#510 open, no tag after `v0.4.0`), Bevy 0.20.1 and #26306 at
  `1d8c5af`, `bevy_vello`'s #264, Espressif's 1.100.0.0, and the other waiting
  repositories (Dependabot pull requests for `itertools` 0.16 in `bevy_egui` and
  `vleue_navigator`).
- **Changed in the plan:** nothing else. The repository is unchanged.

### 21 December 2026: Volume 2 on `async-opcua` 0.20.1

The author approved the move tried in the readiness check below ("yes, move to
async-opcua 0.20.1").

- **Moved:** `async-opcua` `0.20.1` in `volume-2/code/Cargo.toml`. With the requirement
  raised first, `cargo update -p async-opcua --precise 0.20.1` changes the versions and
  checksums of the nine `async-opcua` crates in the lock and nothing else (18 lines).
  The trial's lock, made with the requirement still at "0.20.0", had also re-picked 20
  range edges (reproduced in two fresh copies, one per requirement); it was not used.
  Volume 3's copy of the twin 0.1.0 keeps 0.19.0, as published.
- **Code:** unchanged.
- **Checks** (load average about 2 at the start): the tests of the six crates that
  depend on `async-opcua`, `ch13-protocols` or `twin2-protocols` pass with
  `--no-fail-fast` (36 test binaries); the encrypted test passed five times in a row;
  `ch13_opcua` printed Chapter 13's block exactly, twice. Clippy on `ch13-protocols`,
  `twin2-protocols` and `twin2-app` reports only `twin2-physics`'s older
  `type_complexity` warning. `cargo fmt --check` passes.
- **Text:** Chapter 13's version (line 61); Chapter 20's table is unchanged, since no code
  changed. `build_book.py check` and `md` for Volume 2.

### 21 December 2026: readiness checked, `async-opcua` 0.20.1 and esp32sim's main tried

The crates of Appendix A and the waiting chapters' repositories, checked at about 10:18
UTC on 21 December with Appendix B's method, since about 16:10 UTC on 19 December (the
last readiness check): crates.io for the 155 rows of Appendix A, and commits, pull
requests and issues in the waiting repositories, esp32sim, `esp-hal`, `espflash` and
`esp-generate`. A compatible release of a crate the book uses was tried, and esp32sim's
next release, prepared but not out, was tried from its main; nothing has become ready.

- **Released, used by the book, compatible, tried:** `async-opcua` 0.20.1 (21 December,
  08:35 UTC), fixes to 0.20.0 without API changes. Server: the monitored items of
  deleted and expired subscriptions are removed from its cache (#339; they stayed, so
  the server's memory grew with every client that left, and every value change looped
  over them); new monitored items enter the cache before the node managers are called,
  so a value set in between is no longer lost (#342, in place of #294); samplers use the
  tick's scheduled time (#336's fix, in #342), which concerns read callbacks, not the
  book's server, which pushes with `set_values`. Client: no history and no
  acknowledgement for a notification of a subscription it no longer holds (#340).
  `ExpandedNodeId` strings format and parse correctly (#341). Tried in a scratch copy of
  `volume-2/code` (`cargo update -p async-opcua --precise 0.20.1`): the tests of the six
  crates that depend on it (as on 19 December) pass with `--no-fail-fast`, the encrypted
  test passed five times in a row, and `ch13_opcua` printed Chapter 13's lines exactly,
  twice. The update moves the nine `async-opcua` crates and no other version, but with
  the workspace's requirement left at "0.20.0" cargo also re-picked 20 dependency edges
  that a range allows (`tempfile` on `getrandom` 0.3.4, not 0.4.3; `twox-hash` on
  `cfg-if` 0.1.10; `windows-sys` majors, Windows only); with the requirement raised
  first, the same update changes the nine crates alone (found during the move, next
  entry). Moving would change Chapter 13's version (line 61, "0.20.0") and the
  workspace's requirement. The author chose to move (see the next entry).
- **Released, used by the book, compatible, not taken:** `btleplug` 0.13.7 (20
  December): larger CoreBluetooth and WinRT event channels with a warning when a stream
  lags (#519), FIFO order for writes without response on macOS, connection and
  disconnection fixes (#565), BlueZ scans for LE only (#509). Chapter 14's Bluetooth
  run found its node and every point on 0.13.5; the lock keeps it, as with 0.13.6.
- **esp32sim's release 0.5.0 is being prepared:** main has 5 new commits (a block
  cache's victim slots, #503; main at `cbbc7a7b`), and joakimeriksson opened the release
  pull request #510 on 20 December: main plus the workspace version 0.5.0 and the docs
  (head `db21ef1f` on their fork), with the tag and the GitHub release to follow the
  merge. Not merged; no tag after `v0.4.0`. It would be the first release with #373
  (CPENABLE resets to 0xff, merged 23 November), so `enable_fpu` could go.
- **Tried from esp32sim's main, `enable_fpu` removed.** In a scratch copy of
  `volume-2/code`, the three crates at `rev = cbbc7a7b`, and in `emu/mod.rs` the two
  calls and the function with its doc comment removed (Chapter 14 does not show them: it
  includes only the `emulated_bench` anchor). `ch14-esp32` builds, clippy reports
  nothing, and `cargo test --release -p ch14-esp32` passes.
  - `ch14_emulated_node firmware/node.bin` prints the same lines twice. Against Chapter
    14's block: up at 7107 µs (7117); the first reading in frame `f3 85` at 17139 µs
    (`f9 85`, 17145 µs); parts 1, 2 and 4 reported 2 ms later (2.569, 8.411, 12.815 s;
    the node's own times unchanged); 32 boot lines (33). Printed beside each other, the
    boot logs differ in the boot ROM's `SPIWP:0xee` without the `configspi` line, the
    bootloader's "chip revision: v0.2" (was v0.0; the author's board is a v0.2) and two
    millisecond stamps.
  - `ch14_serial_node --emulated firmware/node.bin`: after the reset button the
    firmware boots again (up at 7107 µs both times), so CPENABLE is right after a reset
    too. Its numbers were not compared: another session's build held the load average
    at about 44.
  - Chapter 19's cell (`--serve --bare firmware/cell.bin`, `ch19_serve_cell` for 90 s,
    load average 30 to 89): the chapter's grips, parts and cycles to the hundredth;
    4,276 writes, round trip 2.15 ms median, but 10.23 ms at 99 % and 61.07 ms at most
    under that load.
  - **So, once 0.5.0 is tagged:** the tag in `volume-2/code/Cargo.toml` and the lock,
    `enable_fpu` removed, Chapter 14's paragraph on the release ("at the tag of its
    release 0.4.0", "0.4.0, of November, is the first release with them"), its two
    emulated blocks (the second and Chapter 19's run retaken on a quiet machine), and
    the plan's mentions of `enable_fpu`. Check the tag against `cbbc7a7b` first: the open
    pull requests #507 to #509 may be merged before it. Volume 3's copy of the twin
    0.1.0 keeps `f1b5c5d5`, as published.
- **Merged, not released, for the firmware:** `esp-hal` #7084 (touch fixes for the
  ESP32) and #7147 (the P4's PPA); nothing for the S3, 1.3.0 still the newest.
  `espflash` #1190 (the monitor's symbol table fallback skips mapping symbols and local
  labels); 4.7.0 still the newest, #1151 (`monitor --no-reset`) still open.
  `esp-generate`: no commits.
- **Not released:** `bevy_vello` 0.16.0's release pull request #264 still open, no
  commits. Copper's master: 12 commits (distributed replay, the Raft engine embedded in
  `cu-raft`), no release after 1.4.0. Avian: a new issue (#1123, `UnGraph`'s
  `edge_weights_mut` on a self-loop), no commits. Hanabi: no commits. `bevy_egui`: a
  Dependabot pull request for `itertools` 0.16 (#522), no commits.
- **Unchanged:** the other waiting repositories. Bevy's newest is 0.20.1, and #26306 is
  still open at `1d8c5af` with no review or milestone. `esp-generate` 2.0.0 and
  Espressif's 1.100.0.0 are unchanged.
- **Changed in the plan:** Appendix A (2 rows). The repository is unchanged.

### 19 December 2026: Volume 2 on `async-opcua` 0.20.0

The author approved the move tried in the readiness check below ("yes, move to
async-opcua 0.20").

- **Moved:** `async-opcua` `0.20.0` in `volume-2/code/Cargo.toml`; the lock file is the
  trial's (`cargo update -p async-opcua`: `rsa` 0.10, `x509-cert` 0.3, `der` 0.8,
  `sha2` 0.11 and their RustCrypto neighbours; `serde_yaml` replaced by `yaml_serde`).
  Volume 3's copy of the twin 0.1.0 keeps 0.19.0, as published.
- **A write no one may make answers `BadNotWritable`:** the server checks a variable's
  own access level before the user's (OPC UA Part 4), not `BadUserAccessDenied`.
  `twin2-app`'s test `an_opcua_client_finds_stations_and_belts_and_writes_the_drill`
  expects it for `saw.load`.
- **`wait_for_connection` returns when the session ends** (#279): `false` when the
  connection failed, where 0.19 waited until the event loop's own result came. In a
  `select!` beside the event loop, `_ = session.wait_for_connection()` then took a
  refused connection for an established one, which broke
  `an_encrypted_endpoint_trusts_a_client_once_its_certificate_is_moved` (an untrusted
  client "connected"). `OpcUaSource::connect` (`source.rs`) and the test's
  `connect_encrypted` now match `true = session.wait_for_connection()`, so a `false`
  disables that branch and the event loop's status is the error, as with 0.19.
  `ch13_opcua` and `twin2-app`'s test call it alone and fail one call later on a refused
  connection, as they did by hanging before; left as they are.
- **`trusted/` is no longer created:** 0.20 dropped `CertificateStore::ensure_pki_path`,
  which made `trusted/` and `rejected/` at start-up; `rejected/` now appears with the
  first rejected certificate and `trusted/` never, so moving a certificate there (as
  Chapter 13's Security section and the test do) failed with `NotFound`.
  `OpcUaServer::build` creates `pki_dir/trusted` itself (`create_dir_all`, a comment
  saying why), and `pki_dir`'s doc comment says who creates which directory.
- **Deferred samples keep their source timestamp** (#305): a change sooner than the
  sampling interval is still held to the next sampling instant, and a further change in
  that time still replaces it, but it no longer gets that instant as its source time.
  The server's comment on `min_sampling_interval_ms = 0.0` and the sentence in Chapter
  13 that explains it no longer say the timestamp is moved; the setting stays.
- **Checks:** the tests of every crate that depends on `async-opcua`, `ch13-protocols` or
  `twin2-protocols` (`ch13-protocols`, `ch14-esp32`, `ch19-commissioning`, `twin2-app`,
  `twin2-edge`, `twin2-protocols`) pass with `--no-fail-fast`; the encrypted test passed
  five times in a row. Clippy on the three OPC UA crates reports only `twin2-physics`'s
  older `type_complexity` warning (also in `ch10-spatial-queries`; Rust 1.100.1's clippy,
  not this move). `cargo fmt --check` passes. `ch13_opcua` twice: the book's lines but
  `write cell.heater := true -> BadNotWritable`.
- **Text:** Chapter 13 (the version twice, the heater's status in the output, `saw.load`
  in the list of names, the sentence on the sampling interval); Chapter 20's table
  (`twin2-protocols` 6,231 lines, was 6,226; together 41,945, was 41,940; tests
  unchanged). `build_book.py check` and `md` for Volume 2.
- **The protocol panel's screenshot was not retaken; it no longer matches the book with
  0.19 either, for two reasons found the same day (the author asked to look into it).**
  - **Frames at 120 Hz.** The harness advances the panel's clock by 1/60 s a frame
    (`fixed_frame_time`), and this Mac's built-in display now runs at 120 Hz (no
    external monitor attached), so frame 840 is 14 s on the panel's clock but about 7 s
    of real time; the machine and the three links run in real time, so the panel saw
    half the values (Modbus 504, the book 987) and the belt speed went bad over MQTT.
    With `tools/screenshot.py --realtime --frame 1680` the panel's clock is the wall
    clock (14.4 s at the capture): the counts match the book (MQTT 1,745, Modbus 1,008)
    and the belt speed is the same through every source, as the caption says.
  - **The oven over MQTT, a change of 16 October (`6b2d665`, "general review"), one day
    after the image (`6872582`).** `DeviceClock::map` used to take a device time earlier
    than the last one for a restart and drop its offset; the review made it keep the
    offset (out-of-order points are not restarts; `an_earlier_device_time_keeps_the_offset`).
    The machine's frozen oven reading, republished as uncertain at about 5.3 s, carries
    its measurement time from about 3 s: before the review it was re-dated to its
    arrival and accepted, so the panel showed the machine's frozen 170 °C dashed; now it
    keeps its time, is older than the simulation's last reading (the source switched at
    4 s), and `layer.rs` refuses it ("a late sample never replaces a newer one"). The
    panel's own oven then turns uncertain at about 5.5 s at the simulation's 55 °C, and
    bad over OPC UA as before. A scratch copy with the old `map` reproduced the book's
    image. Three real-time captures with today's code agree with each other.
  - **So Chapter 13's text after the screenshot ("Over MQTT it shows the machine's oven,
    near 170 °C ... the publisher forwarded the machine's own verdict") and the caption
    describe the behaviour before the review.** Offered three ways (rewrite the text to
    today's run; clear the reading when the panel switches sources; leave it open), the
    author chose "Rewrite text to today's run".
  - **Done:** the screenshot retaken with `--realtime --frame 1640` (t = 14.1 s; MQTT
    1,742, OPC UA 1,178, Modbus 987 values) and the caption and the paragraph after it
    rewritten: over MQTT the machine's frozen reading arrives with its verdict but is
    older than the panel's own, so the panel keeps its value and judges it by the same
    rules (uncertain from about 5.5 s, bad over OPC UA from about 8.5 s; "the timestamps
    alone were enough"); Modbus stamps answers on arrival, so the frozen 170 °C shows
    good. Of five real-time captures in this session, one was black and two had plots
    stuck at their first half-second (the window opens on the author's screen; a
    touch of the trackpad stops a plot following its data), so look at a capture
    before keeping it. Text elsewhere (the MQTT source's "verdict is passed on", the
    summary, Exercise 1) still holds. `build_book.py check` and `md` for Volume 2.

### 19 December 2026: readiness checked, `async-opcua` 0.20.0 tried

The crates of Appendix A and the waiting chapters' repositories, checked at about 16:10
UTC on 19 December with Appendix B's method, since about 16:45 UTC on 15 December (the
last readiness check): crates.io for the 155 rows of Appendix A, and commits, pull
requests and issues in the waiting repositories, esp32sim, `esp-hal`, `espflash` and
`esp-generate`. One crate the book uses has a breaking release; nothing else has become
ready.

- **Released, used by the book, newer, tried:** `async-opcua` 0.20.0 (19 December),
  five months after 0.19.0: security fixes (message size limits on both sides, the
  session nonce, the server certificate on the channel upgrade, user tokens over a
  `None` channel), subscription fixes (republishing, the event loop after a reconnect,
  the publishing interval), and RustCrypto's new major versions (`rsa` 0.10,
  `x509-cert` 0.3, `sha2` 0.11). Tried in a scratch copy of `volume-2/code`: the
  workspace builds with the version changed and nothing else, clippy reports nothing
  new, and `ch13_opcua` prints the book's lines but one (`BadNotWritable` for the
  heater, below). The trial's test run stopped at `twin2-app`'s first failure, so it
  missed the two failures in `twin2-protocols` that the move below found. The author
  chose to move (see the next entry).
- **Released, used by the book, newer, not taken:** `rerun` 0.47.0 (16 December; Rust
  1.98): its breaking changes are in custom Rust viewers (`ViewerControlService`, event
  callbacks), not in Chapter 17's calls; Chapter 17 stays on 0.43.1, as with 0.45 and
  0.46. `bevy_brp_extras` and `bevy_brp_mcp` 0.24.1 (19 December): `shutdown` no longer
  logs a call stack, and `bevy_brp_mcp` updates `serde_json` for RUSTSEC-2026-0649;
  Volume 3, Chapter 6 installs 0.23.0, whose `serde_json` was not checked against the
  advisory.
- **Released, not pinned by the book:** `cargo-zigbuild` 0.25.1 (19 December): one fix,
  `-u SYM` passed to Zig as `-Wl,-u,SYM` (#532); Chapter 16 names no version.
- **esp32sim:** about 30 commits on main (`493978b5`), no release after 0.4.0, so the
  workspace stays at `v0.4.0` with `enable_fpu`. The author's #505 (the S31's CLINT,
  whose MSIP raises CLIC ID 3; merged 19 December) closes #504 (`esp-hal` 1.3 firmware
  faulting at start-up on the S31), and the author's #506 (RMT's `MEM_RADDR_EX`, all
  of the S3's RMT RAM) was merged the same day; neither touches what the book runs
  today. Also merged: an x86-64 backend for the Xtensa JIT (#502), the ESP32-WROOM-32
  board (#500), the ESP32-C5 (#493), S3 GDMA data across SPI phases (#490). The S31
  builds of Chapter 14 were not tried in esp32sim's main. The author: the S31 is not
  important now; it will be in the near future, by which time esp32sim will have new
  releases to try it on.
- **Merged, not released, for the firmware:** `esp-hal` #7101 (17 December) removes
  `esp-println` and `esp-storage` from the repository; the firmware's `esp-println`
  0.19.0 stays on crates.io, but its next release will come from elsewhere. Backports to
  1.3.x still open (#7125 among them); `esp-hal` 1.3.0 is the newest. `espflash` merged
  #1129 (watchdogs disabled on connect over USB-Serial-JTAG, a running stub detected,
  `--non-interactive` picking the only known port, DTR released before the UART hard
  reset), #1144, #1149, #1168 and #1171 on 18 December; none is said to fix the failed
  flashing through the S3's CH343 UART port. 4.7.0 is still the newest; #1151
  (`monitor --no-reset`) still open.
- **Not released:** `bevy_vello` 0.16.0's release pull request #264 still open. Hanabi:
  pull requests #592 and #593, no commits. Avian: no commits. Copper's master: 22
  commits (drone swarm, `cu-raft`, Zenoh membership), no release after 1.4.0.
- **Unchanged:** the other waiting repositories. Bevy's newest is 0.20.1, and #26306 is
  still open at `1d8c5af` with no review or milestone. `esp-generate` 2.0.0 and
  Espressif's 1.100.0.0 are unchanged.
- **The board:** the author connected the S3 by its USB port
  (`/dev/cu.usbmodem21101`); nothing in this check needed it, and it was not flashed.
- **Changed in the plan:** Appendix A (5 rows).

### 15 December 2026: readiness checked again

The crates of Appendix A and the waiting chapters' repositories, checked again at about
16:45 UTC on 15 December with Appendix B's method, since about 23:05 UTC on 14 December
(the last readiness check): crates.io for the 155 rows of Appendix A, and commits, pull
requests and issues in the waiting repositories, `esp-hal`, `espflash` and
`esp-generate`. Nothing has become ready.

- **Released, not used by the book:** `egui_extras` 0.38.1 (15 December), on egui 0.38;
  the book's egui is 0.36.
- **Merged, not released, for the firmware:** `esp-hal` #7104 (15 December, closes
  #7089) gives the S3's `.rotext_dummy` section the `READONLY` type under GNU ld, so the
  linker no longer warns about a writable and executable segment. Once it ships in a
  release (it is on `main`, not backported to 1.3.x yet), the firmware's
  `-Wl,--no-warn-rwx-segments` in `.cargo/config.toml` and its comment can go.
  Backports to 1.3.x are open (#7100, the RTC timer read with one update write; #7108,
  the systimer alarm's overflow; #7109). `espflash` #1159 (15 December): with
  `--non-interactive` in the background or without a terminal, `monitor` reads no keys,
  which concerns scripted runs like this session's; not released (4.7.0 is the newest).
  `espflash` #1151 (`monitor --no-reset`) is open; it would let a monitor attach to the
  S3's USB port without resetting the chip.
- **Not released:** `bevy_vello` 0.16.0's release pull request #264 still open, no
  commits; esp32sim no commits, pull requests #490 and #505 (the S31's CLINT) open, no
  release after 0.4.0. Hanabi, Avian and Copper: new issues and pull requests, no
  commits.
- **Unchanged:** the other waiting repositories. Bevy's newest is 0.20.1, and #26306 is
  still open at `1d8c5af` with no review or milestone. `esp-generate` 2.0.0 and
  Espressif's 1.100.0.0 are unchanged.
- **Changed in the plan:** Appendix A (1 row).

### 15 December 2026: the firmware on `esp-hal` 1.3.0, the radio links on a board

The author approved the move of the readiness check below and connected the S3
(DevKitC-1, rev v0.2), first by its UART port, then by its USB port. Flashing through
the UART port (WCH CH343) failed as Chapter 14 says ("The bootloader returned an error"),
with the flash stub and without it, while `espflash board-info --no-stub` worked. The board
runs below went through the USB port alone, except the serial build's boot log, which
was read through UART once the author had both ports connected.

- **Moved:** `esp-hal` `~1.3.0`, `esp-rtos` 0.5.0, `esp-bootloader-esp-idf` 0.7.0,
  `esp-println` 0.19.0, `esp-backtrace` 0.21.0, `esp-alloc` 0.12.0, `esp-radio`
  `=1.0.0-rc.0`; Embassy, `trouble-host` 0.7 and `bt-hci` 0.9 unchanged. The lock file
  is the one the trial below resolved. Espressif's toolchain 1.100.0.0 (`espup install
  --toolchain-version 1.100.0.0` in the chapter and `rust-toolchain.toml`); the
  firmware workspace's `rust-version` 1.100; the logic crates and `twin2-messages` keep
  1.95, since the application's workspace builds them on 1.99.1. On this Mac the
  toolchain `esp` is still 1.98.1.0, which Volume 3's published copy of the twin 0.1.0
  needs, so the builds ran with `cargo +esp-1.100`.
- **Code:** the trial's changes (`UsbSerialJtag::new` with GPIO20 and GPIO19 and a
  `Config`, `read_async`, `esp_rtos::start(timer)`, a `flush_async` after every frame),
  and the first `flush` in the three `send_task`s removed (#6630 is in 1.3.0). All seven
  builds (the six, and the cell with pins) build without warnings and pass clippy;
  `cargo fmt` reflowed the `link_serial::start` calls.
- **Bug fixed, older than the move: the Bluetooth node could not be found.** Its
  advertisement held the flags and the name, not the service's UUID, although
  `advertise`'s comment said so. `ch14_ble_node` scans for the service, and macOS reports
  only peripherals that advertise it, so the scan found nothing. A scan without a filter
  saw "bench-1" with no services. `link_ble.rs` now advertises
  `CompleteServiceUuids128` (`SERVICE_UUID`, the service's UUID in little-endian byte
  order) before the name, 30 of 31 bytes, and the chapter says why.
- **Sizes** (espflash 4.1.0): serial node 133,264 bytes (133,680), with the interrupt
  executor 133,616 (3.24 %, "134 KB" in the text), Wi-Fi node 544,752, with the
  credentials and the interrupt executor 545,424 (565 KB in the text, now 545 KB), robot cell 115,744 in the loop (115,200) and
  118,608 with pins (120,032); static RAM (`.data` and `.bss`) 13,400 bytes, about 13 KB
  (14,996, "about 15 KB", on 1.2.2).
- **Emulated** (esp32sim v0.4.0): `cargo test --release -p ch14-esp32` passes with the
  new `node.bin`; `ch14_emulated_node` prints the same lines twice. Chapter 14's two
  blocks were replaced: the RC_FAST_CLK warning after every boot (explained in the text
  as the emulator's, and noted in Chapter 19), the boot at 7117 µs (was 7145; 7110
  before the interrupt executor), the first reading at 17145 µs (frame `f9 85`), and in the real-time session hundredths of a second (relay on at
  1.51, was 1.50; node time +3.517 s, was +3.513). Chapter 19's emulated cell, 90 s,
  load average about 3, twice: the chapter's grips, parts and cycles to the hundredth;
  4,276 and 4,277 writes, round trip 2.20 and 2.22 ms median, 3.50 and 3.44 ms at 99 %,
  7.28 and 4.40 ms at most. The second run replaced the chapter's (2.43, 3.53, 4.72), and
  its "2.43 ms" in the text became 2.22.
- **On the board, serial:** `ch14_serial_node --usb` against a board with nothing wired:
  readings arrive 10 ms after their stamp, and the relay commands are rejected (sensor
  fault). The flush after every frame works on silicon too. Chapter 14's draft for this
  run asks for the SHT40 and the relay wired, so it stays a draft. The flash block's
  size is the new one (133,616/8,323,072 bytes, 1.61%, with the interrupt executor). Its boot log was taken again
  later with both ports connected (flashed through USB, reset and read through UART),
  twice alike: the same lines, the app loaded at 140 ms (was 141) and the node up at
  156,949 µs (was 156,931); with the interrupt executor, twice alike again, 141 ms and
  157,020 µs, so "up 157 ms after the reset" holds. The board is left with that serial
  build.
- **On the board, Bluetooth LE:** after the fix, `ch14_ble_node` finds the node within
  a second, reads the `Hello` and gets every point once a second; with no sensor, the
  interlock says 3 and `ack 1: false`. Chapter 14's draft was replaced by that run, with
  a paragraph on the bare board; with the sensor wired, the command would be accepted
  (not seen). The BLE build logs "up at 243207 us" and no RC_FAST_CLK warning, so the
  warning is esp32sim's alone.
- **On the board, Chapter 19's cell:** the `loop` build in the loop for 5 minutes,
  twice, prints the chapter's lines to the hundredth (grips, parts, cycles). The link:
  13,724 and 13,728 writes, round trip 1.29 and 1.19 ms median, 2.26 and 2.25 ms at 99
  %, 18.57 and 4.90 ms at most (the chapter had 13,719, 1.01, 2.26 and 4.45). The
  second run replaced the chapter's line; its point stands, since the simulated logic
  answered in 1.37 ms. A run between the two without resetting the board stopped at
  6.6 s "with a part waiting", the controller state the chapter warns about, and does
  not count. The build with pins is refused as the chapter shows.
- **The MQTT firmware had never run on a board; fixed with option (a).** On the
  board, the node was reset by its watchdog (`TG1WDT_SYS_RST`) about once a second,
  before Wi-Fi came up, with `esp-hal` 1.3.0 and, built from `HEAD` in a scratch copy
  with `esp` 1.98.1.0, with 1.2.2 alike (25 resets in 25 s). The saved PCs were in the
  Wi-Fi supplicant's SHA-1 (`hmac_sha1_vector`, `SHA1Transform`): turning the WPA2
  passphrase into its key (PBKDF2, 4,096 rounds of HMAC-SHA1) takes the CPU for over
  half a second, at a thread priority above the main task, which ran Embassy's
  executor and the scan task that feeds the 500 ms watchdog. Of the three fixes offered
  ((a) the scan task on `esp-rtos`'s interrupt executor, keeping 500 ms; (b) arming the
  watchdog later or a longer timeout; (c) a precomputed key), the author chose (a):
  "Run the scan task at a higher priority, keep 500 ms".
  - **Code:** in `ch14-node` and `twin2-node`, a `static SCAN_EXECUTOR:
    StaticCell<InterruptExecutor<2>>` on `FROM_CPU_INTR2` (`esp-hal` reserves
    `FROM_CPU_INTR0` and `1` for its inter-processor calls), started at
    `Priority::Priority1` last in `main`, which spawns the scan task on it and then
    sleeps. `twin2-cell` has no radio and is unchanged. All builds (the seven, and
    `twin2-node`'s MQTT build) pass clippy without warnings; `cargo fmt --check` passes.
  - **On the board:** the MQTT build with the author's network compiled in (built in a
    scratch target folder, deleted afterwards; the repository's dep-info files hold only
    one-letter placeholders) ran for 45 s with no reset, and again for the chapter's
    capture: the first attempt to join ends `AuthenticationExpired` on every boot, the
    retry connects, and Mosquitto 2.1.4 receives eight messages a second. The Bluetooth
    build with the interrupt executor works as before (a new capture replaced the
    chapter's block: readings at 9.250 and 9.252 s, interlock 3, `ack 1: false`).
  - **The 7-second silence after connecting**, seen with the 10 s watchdog, came back
    twice in two runs while `espflash monitor` (4.1.0) read the chip's USB port, and in
    none of three runs with a passive reader on that port or none at all, so it is put
    down to the monitor on the Mac, not the node. Not in the chapter; worth a look if a
    reader reports it with `cargo run`, which monitors through that port.
  - **Text:** Chapter 14's MQTT draft is replaced by the board run (`mosquitto_sub -F
    '%t %x'`: the previous boot's will, `online`, the `Hello` shortened, the readings
    decoded byte by byte; the readings stamped 0.3 and 1.3 s that waited in the outbox
    while the node got online; the node's log with the network's name and the access
    point's address left out). A paragraph after `main` explains the interrupt executor
    and the board's resets; the scan task's paragraph and "Without a board" say what the
    watchdog is left for and that the resets showed only on the board.
- **The S31** (no board; upstream Rust 1.100, `riscv32imafc-unknown-none-elf`, chip
  feature `esp32s31`): the MQTT and Bluetooth LE builds compile, the serial builds once
  they name the S31's USB pins, GPIO34 (D+) and GPIO33 (D-). Chapter 14's note and
  Section 2.1 say so; `esp-radio`'s release candidate offers Bluetooth on it.
- **Text:** Chapter 14 (toolchain, the S31 note, "One tested combination", the note on
  `esp-rtos` 0.5, sizes, the paragraph on the first zero and the flush, the advertising,
  the emulated blocks, the BLE run, the summary's "release candidate"); Chapter 19
  (sizes, the warning, the emulated run); Chapter 20's table (`twin2-node` 838 lines, was
  809; `twin2-cell` 1,060, was 1,046; together 41,940, was 41,897). `build_book.py check` and `md`
  for Volume 2. `planning/esp32sim-upstream.md` keeps its 1.2.2 history.
- **Unused workspace dependencies removed:** the default Rust here is now 1.100.1,
  whose cargo warned about three unused workspace dependencies in
  `volume-2/code/Cargo.toml` on every `cargo run` there: `anyhow` (used by no crate),
  `bevy_tokio_tasks` and `heapless` (their crates declare their own). At the author's
  request the three lines were removed; `cargo check --workspace --all-targets` passes
  without warnings and the lock file is unchanged. The book's output blocks show the
  programs' output, not cargo's, so no text changes.
- **On this Mac:** Mosquitto 2.1.4 installed with Homebrew (run by hand for the test, not
  as a service, and stopped); the target `riscv32imafc-unknown-none-elf` added to the
  1.100 toolchain.

### 15 December 2026: readiness checked

The crates of Appendix A and the waiting chapters' repositories, checked again at about
23:05 UTC on 14 December with Appendix B's method: crates.io for the 155 rows of
Appendix A, and for the crates without a 0.20 release, commits, pull requests and issues
since 08:30 UTC on 10 December (the last readiness check). Also checked: Bevy's releases
and pull request #26306, esp32sim, `esp-hal`, `esp-radio`, `espflash`, `esp-generate`
and Espressif's Rust toolchain.

- **Ready to retry, tried outside the repository, waiting for the board: `esp-hal` 1.3.0
  with `esp-radio` 1.0.0-rc.0 (10 December).** The release the 10 December entry waited
  for: `esp-radio` 1.0.0-rc.0 requires `esp-hal` `~1.3.0` and Rust 1.100 (1.0.0-beta.2
  is yanked). The trial copied the firmware workspace and `twin2-messages` to a scratch
  folder and moved them to `esp-hal` 1.3.0, `esp-rtos` 0.5.0, `esp-bootloader-esp-idf`
  0.7.0, `esp-println` 0.19.0, `esp-backtrace` 0.21.0, `esp-alloc` 0.12.0 and
  `esp-radio` `=1.0.0-rc.0`, on Espressif's toolchain 1.100.0.0. Embassy, `trouble-host`
  0.7 and `bt-hci` 0.9 stay (`esp-radio` asks for `bt-hci` `^0.9`).
  - **Builds:** all six builds (Chapter 14's serial, MQTT and Bluetooth LE nodes, the
    twin's serial and MQTT nodes, the robot cell's controller) build and link without
    warnings. The radio links needed no change. The serial links needed four, in the three
    `link_serial.rs` files: `UsbSerialJtag::new(usb, GPIO20, GPIO19, Config::default())`,
    which returns a `Result`; `read_async` instead of `read` (the driver's inherent `read`
    is now blocking and shadows `embedded-io-async`'s; a read can fail in its type,
    never in fact, so `let ... else { continue }`); `flush_async` instead of `flush`; and
    a `flush_async` after every frame (next item). `esp_rtos::start` takes the timer
    alone, in the three `main.rs` files.
  - **The whole seconds of 10 December came from the firmware, not from esp32sim.**
    `esp-hal` 1.2.2's `write_async` set `WR_DONE` after every 64-byte chunk, so each frame
    left at once. In 1.3.0 a write only fills the controller's buffer, and `flush_async`
    sends it, as `embedded-io`'s `Write` allows. `send_task` never flushed after a frame,
    so the frames waited until the buffer filled. A chip would do the same, because the
    controller sends a packet on `WR_DONE` or on a full buffer. With a flush after every
    frame, `ch14_emulated_node` on esp32sim v0.4.0 prints the chapter's lines, with three
    differences: a new warning line before "up at", the boot at 7112 µs (was 7145), and
    the first reading at 17143 µs (was 17178), with its frame's bytes. The 33 boot lines
    are unchanged. esp32sim's main (`09d66784`, with the author's #480, TIMG `USE_XTAL`,
    merged 10 December) gives the same lines with 32 boot lines and the boot at 7102 µs.
    The book's current image prints the chapter's lines on main too, so #480 changes
    nothing for this firmware.
  - **The warning:** "Ignoring out-of-range RC_FAST_CLK frequency: 38400375 Hz". `esp-hal`
    1.3's clock tree calibrates RC_FAST_CLK (17.5 MHz nominal, 8.75 to 26.25 MHz
    accepted) against the crystal. esp32sim's answer is out of range, so `esp-hal` keeps
    the nominal value. It is harmless, but it would appear in Chapter 14's and 19's
    emulated logs after every boot. It is a model gap in esp32sim, with no issue there;
    reporting it is the author's call. Whether a board prints it is not checked.
  - **Other runs:** `ch14_serial_node --emulated` tells the chapter's session, the
    chip's own reset included. The differences are the warning after each boot, the boot
    at 7112 and 7113 µs, and hundredths of a second in a real-time run. The robot cell's
    controller (feature `loop`, merged image) in the loop with `ch19_serve_cell --node-at
    pty:... --minutes 1.5` gives the chapter's grips, packed parts and cycle times to the
    hundredth. It made 4,275 writes (4,277 in the chapter), with a round trip of 2.06 ms
    median, 3.20 ms at 99 % and 4.43 ms at most (2.43, 3.53 and 4.72 in the chapter). The
    load average was 13 to 45 (other sessions' `xelatex` and esp32sim runs), so these
    are not measurements.
  - **`esp-hal` #6587's fix (#6630) is in 1.3.0.** Without the `flush` at the start of
    `send_task` the run is the same, the boot at 7110 µs, so that workaround and its
    paragraph in Chapter 14 can go with the move. Until then, the paragraph's "after
    1.2.2, the release this firmware uses" still holds.
  - **Sizes** (espflash 4.1.0): serial node 133,376 bytes (133,680 in the chapter),
    Wi-Fi node 544,752 (565 KB), robot cell in the loop 115,840 (115,200).
  - **Not tried:** the radio links and anything on the board. No board was on USB, and
    the 10 December entry asked for a run on the board. A move would change: the
    firmware's toolchain (`espup install --toolchain-version 1.100.0.0`) and `rust-version`
    (1.95 to 1.100; `twin2-messages` can keep 1.95); Chapter 14's listings, its note on
    `esp-rtos` 0.4, the `versions` anchor's comment, the emulated outputs, the sizes and
    the `flush` paragraph; and Chapter 19's sizes and runs. Volume 3's copy of the Volume
    2 twin 0.1.0 stays as published. The repository is unchanged.
- **Released, used by the book, compatible, not taken:** `bevy_egui` 0.43.2 (11
  December; textures updated in place, #507), `bevy_replicon_quinnet` 0.22.1 and
  `bevy_quinnet` 0.23.1 (12 December; connection fixes), `bevy_replicon_renet2` 1.0.2
  (12 December), `btleplug` 0.13.6 (14 December; CoreBluetooth leaks fixed, among them a
  thread for every `Manager::adapters()` call).
- **Released, used by the book, newer, not taken:** `rerun` 0.46.0 and 0.46.1 (10 and
  11 December; Rust 1.98). Its breaking changes are in gRPC ports, dataframe queries,
  Rerun DB and the Python API, and none touches the calls of Chapter 17's example.
  Chapter 17 stays on 0.43.1; moving is the author's call, as with 0.45.0 on 10
  December. `cargo-zigbuild` 0.25.0 (13 December): fixes (Zig's signals, an old ARM
  header workaround skipped on new Zig, `+toolchain` honored); Chapter 16 names no
  version.
- **Pre-releases, not taken:** `postcard` 2.0.0-rc.3 and rc.5 (13 December).
- **Not released:** `bevy_vello`: release pull request #264 is now for 0.16.0, with
  diagnostics renamed to metrics (#269, breaking) and the performance work (#266, #267
  merged); #271 (rendering on Vello GPU) open. Chapter 9 stays on 0.15.0.
  `bevy_slippy_tiles`: nothing since the merge of 8 December, 0.12.0 still the newest;
  Volume 3, Chapter 11's slippy-tiles half still waits (the author's call, as on 10
  December). esp32sim: 37 commits on main (`09d66784`), among them #480, which closed the
  author's #479; new open issue #504 (the S31 with `esp-hal` 1.3); no release after
  0.4.0, so the workspace stays at `v0.4.0` with `enable_fpu`. Hanabi: 4 commits (a sort
  pass's debug group, bound textures in property bind groups, public gradient
  functions, lints). Copper's master: 21 commits toward 1.5 (messages to future
  CopperLists), no release. Avian: pull requests #1118 (`f64` transforms far from the
  origin) and #1120, no commits. renet: issue #207 (security of the reference
  implementation), no commits. egui-snarl: pull request #109 (egui 0.38), from a
  contributor.
- **Unchanged:** `bevy_obj`, `bevy_stl`, lyon, `bevy_svg`, `bevy_mod_outline`,
  `big_space`, `vleue_navigator`, `bevy_mod_openxr`, `bevy_framepace`, `seldom_state`,
  `bevy_behave`, `egui_dock`, `ros2-client`. Bevy's newest is 0.20.1, and #26306 is still
  open at `1d8c5af` with no review or milestone, so Volume 3, Chapter 14 stays as it is.
  `espflash` 4.7.0, `esp-generate` 2.0.0 and Espressif's 1.100.0.0 are unchanged.
- **Changed in the plan:** Appendix A (9 rows).

### 10 December 2026: Volume 2, Chapter 18's Copper section on Copper 1.4.0

The author approved building and running Copper 1.4.0 after the readiness check below,
and the section moved from Copper's default branch at `838db1d2` to the tag `v1.4.0`
(`93bd785a`, 9 December; Bevy 0.20.1, Avian 0.8.0), as decision 45 foresaw. Commands
run in a checkout of Copper's repository at the tag, with its target directory in a
scratch folder; nothing in the book's workspaces depends on Copper, and no lock file
changed.

- **Measured** on the Apple M4 Pro, load average 2 to 10 (the builds' tail), the display
  kept awake (`caffeinate -d -u -w`):
  - Builds from cold: release `balancebot-bevymon` 3 min 3 s, the `debug-optimized` log
    reader and resimulation 2 min 9 s, debug `balancebot-bevymon` 57 s; the scratch
    target directory reached about 8 GB after the first build, and the checkout 41 GB
    with all of them (release and debug `balancebot-sim` too). The build-time
    critical-update check (`cu29_derive`'s `critical_updates.rs`, #1786) asked Copper's
    server once (cache in `~/Library/Caches/copper/critical-updates/1.4.0/`) and found
    no notice.
  - The scene's three assets downloaded again in about a minute (Copper now uses its own
    `cu-asset-cache`, which prints one "Downloading" line per file and no progress bar).
  - Release build of `balancebot-bevymon`, 30 s: 1,879 CopperLists at 64.23 Hz,
    simulated time 0.44 to 29.78 s, total time 29.238 s, 19 keyframes, 357,777 bytes
    used (29 November: 1,863, 64.26 Hz, 28.976 s, 354,803 bytes). A second run gave
    1,870 CopperLists at 64.21 Hz.
  - Debug build: a first run of the fresh binary recorded only 842 CopperLists (4.81 to
    17.95 s); the second, which the chapter uses, 1,264 (7.44 to 27.17 s; 29 November:
    1,209, 7.375 to 26.25 s). Its text log begins with two "PIDTask config loaded" lines
    at 0 ns (left out of the chapter's listing, as before), then the three lines the
    chapter shows, now at 7.438 s.
  - Resimulation of the release run: all 1,879 CopperLists identical in payloads and
    times of validity (the chapter's `jq` and `diff`, run as printed); processing times
    differ in 7,515 of 11,274 messages, still two thirds.
  - `balpos_pid`'s `kp` 0.015 to 0.03: the balance controller's and the merger's outputs
    differ in 1,541 of 1,879 CopperLists; the 338 equal ones all read 3,072 counts, the
    first of them CopperList 0; no sensor reading changed.
  - The fifth exercise: `railpos_pid`'s `kd` 0.8 to 0 changes the merged power in 672 of
    1,879 resimulated CopperLists (29 November: 665 of 1,863); the closed-loop simulation
    lets the cart wander from −190 to 550 ticks (−0.095 to 0.275 m) and the rod fall to
    998 counts, the same extremes as on 29 November; with the original file −38 to 3
    ticks and 3,070 to 3,075 counts, as before. `copperconfig.ron` was restored after
    each change (`git status` clean).
  - A message type in `cnx` that does not match the task's output is still a compile
    error (E0277 naming `merge_pids`, now with E0609 instead of E0308).
- **Findings:**
  - A run stopped by `kill -INT` from a script did not stop: started in the background
    by a non-interactive bash, the program kept running until it was killed, and its log
    kept the temporary end marker, which the log reader refuses ("its writer has not
    closed it cleanly"). With job control on (`set -m`), the same signal reached Bevy's
    Ctrl-C handler, the program exited with status 0 and the log closed. Why the
    background job's interrupt was lost was not investigated further.
  - The console monitor (`cu_consolemon`, the README's plain `cargo run`) records
    without a terminal: started from a script, release and debug builds of
    `balancebot-sim` wrote 1,796 and 1,012 CopperLists and closed their logs; the monitor
    drew nothing (its output was only the escape sequences that restore a terminal).
    The 29 November finding ("recorded no CopperList without a terminal", a log with the
    temporary end marker) may have had the cause above; at `838db1d2` it is not known.
    The chapter's sentence and its pitfall said otherwise and were corrected.
  - `copper-project/extra-examples` still does not exist; the example is in `examples/`
    at the tag.
- **Text** (Chapter 18): the status note removed, as Chapter 12's was when it was
  complete; the section's note replaced by a sentence in its introduction (a checkout
  at release 1.4.0, nothing in the chapter's crate depends on Copper); `cu29` 1.3 on
  `bevy_reflect` 0.19 and 1.4 on 0.20; `git checkout v1.4.0`; a paragraph on the
  build-time critical-update check; the console monitor without a terminal; the numbers
  above in the text, the `fsck` listing, the text log and the summary; the pitfall on the
  console monitor replaced by one on killing a Copper program instead of stopping it.
  The pitfall on simulated time under load ("12 simulated seconds", 29 November, at
  `838db1d2`) was not rerun.
- **Capstone:** Chapter 20 checked. No `twin2-*` crate changed. Its status note, "No
  piece needs a crate that might miss a Bevy release" (Copper's release came two months
  after Bevy's) and "When you cannot afford to follow Bevy" (no longer a "missing
  section") updated. Also Volume 2's preface and README, which no longer name unreleased
  code.
- **Checks:** `build_book.py check --volume 2` (21 files, no errors); `md --volume 2`
  regenerated exactly the edited chapters; `readme`.
- **Changed in the plan:** Sections 1, 2 (decision 45, now moot), 8.7, 10 and 10.2.

### 10 December 2026: readiness checked

The crates of Appendix A and the waiting chapters' repositories, checked again at about
08:30 UTC with Appendix B's method: crates.io for the 155 rows of Appendix A, and for the
crates without a 0.20 release, commits, pull requests and issues since 13:20 UTC on 7
December (the last readiness check). Also checked: Bevy's releases and pull request
#26306, esp32sim, esp-hal, `xtensa-lx-rt`, `espflash`, `esp-generate` and Espressif's
Rust toolchain.

- **Ready, done the same day after the author's approval (entry above): Copper 1.4.0 (9
  December).** `cu29` and
  `cu-bevymon` 1.4.0 are on Bevy 0.20.1 and Avian 0.8.0 (`rust-version` 1.98), tagged
  `v1.4.0` (`93bd785a`); the section's commit `838db1d2` is in its history, 25 commits
  back, and `cu_rp_balancebot` is still in `examples/` (`copper-project/extra-examples`
  still does not exist). Decision 45 moves Volume 2, Chapter 18's Copper section to this
  release. In the example, only the scene's download changed: `cu-asset-cache` replaces
  `cached-path` (`world/mod.rs`, 116 lines fewer), so the first run's progress lines
  differ; `default_callback`, `run_copper_callback`, the resimulation's callback and
  `copperconfig.ron`, which the chapter quotes, are unchanged. New in the release and
  relevant to the runs: generated applications handle an interrupt during startup
  (#1784), two fixes in the unified log (#1776, #1777), and a check at build time that
  fetches a "critical update" notice for the version from Copper's server
  (`cu29_derive`'s `critical_updates.rs`, #1786; off with the feature
  `disable-critical-update-checks`), which the chapter should mention. The release
  build waited for the author: the approval of 29 November was for that run, and
  building and running Copper's code again meant the notice's fetch and the 140 MB of
  scene assets.
- **esp-hal 1.3.0 (8 December), tried, not taken.** With it came `esp-rtos` 0.5.0,
  `esp-bootloader-esp-idf` 0.7.0, `esp-println` 0.19.0, `esp-backtrace` 0.21.0,
  `esp-alloc` 0.12.0, `esp-sync` 0.4.0 and `xtensa-lx-rt` 0.24.0, the release the retry
  of 1.2.3 waited for. Three things keep the firmware on 1.2.2:
  - `esp-radio` has no release for it: 1.0.0-beta.2 requires `esp-hal` `~1.2.0`, and
    1.0.0-rc.0 on 1.3 is in an open release pull request (#7076, 9 December). The mqtt
    and ble links cannot build until it is published.
  - esp-hal 1.3.0 needs Rust 1.100: Espressif's toolchain 1.100.0.0 (installed here as
    `esp-1.100`), and the firmware's and `twin2-messages`' `rust-version` 1.95 would
    become 1.100.
  - Chapter 14's code changes. A trial outside the repository built only Chapter 14's
    serial node, with the radio links removed. `esp_rtos::start` takes the timer alone
    (no `FROM_CPU_INTR0`). `UsbSerialJtag::new` takes the D+ and D- pins (GPIO20 and
    GPIO19 on the S3) and a `Config`, and returns a `Result`. The driver's new inherent
    `read`, `write` and `flush` are blocking and shadow `embedded-io-async`'s, so the
    listed `receive_task` and `send_task` need `read_async` and `flush_async`, and a
    read can now fail. With those changes it built and linked on `esp` 1.100.0.0,
    and its image (espflash 4.1.0) boots in esp32sim v0.4.0: `xtensa-lx-rt` 0.24
    ended the stop at boot of 26 November. The run is not the book's, though. It logs a
    warning ("Ignoring out-of-range RC_FAST_CLK frequency: 38400375 Hz"), and the node's
    messages come out only at whole seconds after boot (`relay on` at 2.007 s, not
    1.501; the first `interlock: sensor fault` at 1.007, not 0.009). The node's own
    times (the barrier settled at 2.557, 8.399, 11.691 and 12.803 s), the 4 parts and
    the 33 boot lines are unchanged. Not investigated further. It looks like a model
    gap in esp32sim, near the author's #479/#480 (TIMG `USE_XTAL`, open), but it is not
    the same symptom. Retry when `esp-radio` 1.0.0-rc.0 is out, on esp32sim's main and
    on the board.
- **For the author: `bevy_slippy_tiles`' port to Bevy 0.20 is merged** (#19, from a
  contributor, merged 8 December, `8be084b3`), but not released; 0.12.0 is still on
  Bevy 0.19. Volume 3, Chapter 11's slippy-tiles half of the map tiles and
  `ch11_site_map` wait for a release; writing them on the branch, as the Copper section
  was, is the author's call (Section 10 allows it while drafting).
- **Released, used by the book, newer, not taken:** `bevy_ratatui` 0.14.0 (8 December,
  Bevy 0.20) breaks most of the API Volume 2, Chapter 15 shows: the backend is chosen
  by plugin group (`TerminalPlugins`, `WindowedPlugins`) and drawn through a
  backend-neutral `RatatuiContext`, Bevy's keyboard input is forwarded by default
  (`TerminalMousePlugin` opts into the mouse), the terminal session is the context and
  persists (`suspend`, `resume`), a backend feature is required, and the windowed backend
  draws on the GPU through `bevy_terminal_ratatui` instead of `soft_ratatui`. Moving
  means rewriting Chapter 15's listings, `twin2-app`'s and `ch16-raspberry-pi`'s
  dashboards; left for the author. Chapter 18's remark that `cu_bevymon` uses "the
  Ratatui of Chapter 15" still holds.
- **Released, in no chapter:** `bevy_polyline` 0.15.0 (9 December), on Bevy 0.19.
- **Not released:** `bevy_vello` 0.15.1 (release pull request #264, open), with
  performance work (#260 merged; #266, #267 open) and opt-in interleaving of Vello with
  Bevy's UI (#265, open); Chapter 9 stays on 0.15.0. esp32sim: 73 commits on main
  (`dbd421ae`), among them the author's #478 (UART_REG_UPDATE, which `esp-hal`'s
  `Uart::new` waits for) and #482, and new open issues #479, #483 and #486; no release
  after 0.4.0, so the workspace stays at `v0.4.0` with `enable_fpu`. Avian: issue #1119
  (voxel colliders), no commits. Copper's master: 10 commits (GStreamer reconnect,
  log-stats).
- **Unchanged:** `bevy_obj`, `bevy_stl`, lyon, `bevy_svg`, `bevy_mod_outline`,
  `big_space`, `vleue_navigator`, Hanabi, `bevy_mod_openxr`, `bevy_framepace`,
  `seldom_state`, `bevy_behave`, `bevy_egui` (still egui 0.36), `egui_dock`,
  `egui-snarl`, renet, `ros2-client`. Bevy's newest is 0.20.1, and #26306 is still open
  at `1d8c5af` with no review or milestone, so Volume 3, Chapter 14 stays as it is.
  `espflash` 4.7.0, `esp-generate` 2.0.0 and Espressif's 1.100.0.0 are unchanged.
- **Changed in the plan:** Appendix A (7 rows).

### 7 December 2026: decision 46, Volume 3, Chapter 9 with Vello beside the meshes

The author's decision, after the readiness check below found `bevy_vello` 0.15.0 on Bevy
0.20: add Vello to Chapter 9 and keep the schematic. The chapter keeps its mesh road, and
*Vello, when it comes* became *Vello beside the meshes*, a section with running programs;
the twin's schematic, its code and Volume 2 are unchanged. Recorded as decision 46
(Section 2), with notes in Sections 1, 2.1 (decision 3), 5.1, 6.2, 9.5, 10, 10.1, 10.2 and
Appendices A and B. Before deciding, a trial outside the repository drew the chapter's
symbols with `VelloSvg2d` and timed them; the author chose from its results.

- **Code** (`ch09-symbols`, 947 new lines): `bevy_vello` 0.15.0 with the features `svg`
  and `text` (Vello 0.12.1, `vello_svg` 0.12.0, which brings usvg 0.48.1 beside the
  chapter's 0.50; both use fontdb 0.24, so `BookFonts` serves both). Module `vello`: an
  asset of its own, `VelloSymbol`, with a loader that parses with the book's font
  (`bevy_vello`'s loader parses with `usvg::Options::default()`, an empty font database,
  and the inspection symbol's "QC" vanishes) and reports what `vello_svg` leaves out
  (filters, masks, embedded images; patterns drawn as a red box); an `Inked` `RenderSink`
  that draws every paint in one ink, keeping its opacity; `VelloSymbol2d`, which gives an
  entity a `VelloSvg2d` from one `VelloSvg` per symbol and ink, made again when the file
  changes; and `vello_label`, with the font loaded through the asset server
  (`VelloFont::new` registers nothing with parley, and its labels draw nothing). Three
  `.svg` loaders now coexist, one per asset type.
- **Programs.** `ch09_vello_sheet` (window): the six symbols as meshes, through
  `bevy_vello`'s loader and through the chapter's (the Wash in red ink), and the framed
  cell at 4x: a blue mesh square at `z` = 5 covers the mesh saw and lies under the Vello
  saw, and the Vello label is as sharp as the outline label; screenshot
  `ch09_vello_sheet.png`. `ch09_vello_costs` (headless, 9 s): offscreen at 1280 x 720
  with 4x MSAA and a GPU wait per frame, 120 frames after 60 of warm-up; three runs on a
  quiet machine agreed within 0.15 ms (0.25 ms for 1,000 Vello labels). Run 1: nothing
  1.33 ms; 100, 1,000 and 5,000 symbols 1.41, 1.48 and 2.00 ms as meshes, 2.20, 2.74 and
  6.23 ms by Vello; 100 and 1,000 labels 1.50 and 2.33 ms as outlines, 2.44 and 6.37 ms by
  Vello. Vello costs about 0.9 ms a frame plus 0.8 µs per symbol (meshes about 0.1 µs)
  and 4.4 µs per label, laid out every frame. A `VelloScene2d` per entity, copied to the
  render world every frame, took 10.3 ms at 5,000 symbols, hence the shared `VelloSvg`.
- **What the sources showed.** 0.15 renders each `VelloView` camera's drawings into a
  texture of its viewport, between `Core2dSystems::MainPass` and `EarlyPostProcess`:
  above every mesh of that camera whatever its `z`, sorted by `z` among themselves.
  Bevy content in front needs a later camera or UI. `VelloSvg2d` gets an `Aabb`, and
  picking tests it. On Linux the `text` feature links fontconfig (parley's `system`
  fonts through fontique), so CI installs `libfontconfig1-dev` and the chapter says so.
- **Tests:** four new (`tests/vello.rs`): the book's font keeps one more path in the
  inspection symbol; the tank reports only its filter; an ink keeps the paint's opacity;
  two entities in one ink share a scene and a new ink makes a second. All 17 of the
  crate's tests pass; clippy with `-D warnings` and rustfmt are clean.
- **Text.** Chapter 9: the opening, the learning goals, the table of the three ways (Vello:
  "most; not filters, masks or patterns", "drawn over its camera's meshes"), Parts that
  move, Layers, Which to use, the resvg section, When not to use, five pitfalls, the
  summary and two exercises (parts for Vello through `begin_group`/`end_group`, a frame in
  front through a later camera); the new section has seven parts, ending with why the
  schematic keeps meshes (layering, turning parts, picking, cost). Prose from 6,056 to
  7,947 words. Also: Volume 3's preface, README and Chapter 8; Volume 1's Appendix E;
  Chapter 16's section on what waited (the capstone, checked with the chapter: its code
  is unchanged, and the schematic paragraph now says that Vello came 25 days after the
  piece was built and why it is not used there). Chapters of Volumes 1 and 3 rebuilt.
- **Checks:** `build_book.py check` (74 files, 0 errors); `run_examples.py --volume 3
  --only ch09 --package ch09-symbols --tests` (6 passed); `cargo check --workspace
  --all-targets` for Volume 3. CI's Linux step installs `libfontconfig1-dev`.
- **Not done:** nothing committed.

### 7 December 2026: readiness checked

The crates of Appendix A and the waiting chapters' repositories, checked again at about
13:20 UTC with Appendix B's method: crates.io for the 155 rows of Appendix A, and for the
crates without a 0.20 release, commits, pull requests and issues since 18:09 UTC on 29
November (the last readiness check). Also checked: Bevy's releases and pull request
#26306, esp32sim, esp-hal, `xtensa-lx-rt`, `espflash`, `esp-generate` and Espressif's
Rust toolchain.

- **Nothing new became ready to write. For the author to decide: `bevy_vello` 0.15.0
  (7 December, 06:29 UTC) is on Bevy 0.20**, Vello 0.12, `vello_svg` 0.12, `velato` 0.13
  and parley 0.11, with Rust 1.97.1 as its minimum. After no commit since 21 August, one
  maintainer merged 25 pull requests from 5 to 7 December, among them the port (#252,
  closing #251). What it changes against Chapter 9's "Vello, when it comes", which
  describes 0.14.0: each camera with `VelloView` composites its own Vello content into a
  texture of its viewport (#246, closing #170), drawn over the sprites and meshes of that
  camera's 2D pass, so Bevy content in front of Vello needs a later camera (the
  `layered_cube` example puts a 3D mesh between two Vello layers); the chapter's
  "one canvas", a full-window quad at one place in the 2D order, no longer holds as
  written. Also new: Bevy images and live camera targets drawn in Vello scenes (#247,
  #248), Vello components in `bsn!` (#253), `NoAutoAabb` honored (#241), rendering
  without Bevy's UI renderer (#242), world text kept on its anchor under scale and
  rotation (#257). Decision 42 makes this a decision, not a chapter that became ready:
  whether to reconsider Chapter 9, the schematic's symbols and annotations, and decision
  3. Nothing in the book was changed; the first paragraph of Chapter 9's Vello section
  ("Its last release, 0.14.0 … is on Bevy 0.19") is out of date whatever the decision.
- **Copper 1.4.0-rc.2, a pre-release with the port, not taken.** `cu29` 1.4.0-rc.1 (29
  November) and rc.2 (5 December) and `cu-bevymon` 1.4.0-rc.2 (6 December) are published
  from the branch `release/1.4` (no tag on GitHub), on Bevy 0.20.1 and Avian 0.8.0, with
  `rust-version` 1.98 and `cu_rp_balancebot` in `examples/`. `cu29` 1.3.4 (29 November)
  is still on Bevy 0.19. Decision 45 moves Volume 2, Chapter 18's Copper section to a
  release with the port; a pre-release is not one, and moving from `838db1d2` to the
  branch's head (`e8290230`) would trade one commit for another, so the section stays and
  moves when 1.4.0 is released (two candidates in a week suggest soon). Master is now
  1.5.0-dev (#1748): log writeback and pressure monitoring (#1772), typed updates in
  teleoperation (#1766), an uncapped Bevy flight simulator (#1760).
- **egui 0.38 (1 December), and its crates:** `egui_plot` 0.39.0 and `egui_extras` 0.38.0
  (1 December), `egui_dock` 0.23.0, `egui_table` 0.12.0 and `egui_tiles` 0.19.0 (2
  December). `bevy_egui` is still on egui 0.36; Dependabot's pull request for 0.37 (#508)
  was closed unmerged on 7 December and replaced by one for 0.38 (#517). Volume 3 keeps
  the releases for egui 0.36; the workspace's comments ("0.38 needs egui 0.37" and the
  like) still hold.
- **Released, used by the book, newer, not taken:** `rerun` 0.45.0 (3 December; Rust
  1.98, within decision 43's 1.99.1): a transforms view and rulers in the 2D view; its
  breaking changes (recursive clears deprecated, SDK APIs deprecated in 0.37 or earlier
  removed, component mappings with several sources, no play state in a blueprint's time
  panel) touch nothing Chapter 17's example calls (`RecordingStreamBuilder::save`,
  `Scalars`, `TextLog`). Moving would change the chapter's "0.43 here" and the viewer
  readers install; left for the author. `bevy_brp_extras` and `bevy_brp_mcp` 0.24.0 (1
  December): Bevy 0.20.1 required, modifier keys on `click_mouse` and `drag_mouse`, no
  OS cursor warp from simulated moves, and `drag_mouse` reaching its start a frame before
  the press. Volume 3, Chapter 6 lists those methods but its programs do not drag;
  Chapter 6 and `twin2-studio` stay on 0.23.0.
- **Released, used by the book, compatible, not taken:** `bevy_replicon` 0.45.9 to
  0.45.11 (to 6 December); `embassy-time` 0.5.2 (7 December; the firmware's lock file
  stays, so its images are unchanged).
- **Released, in no chapter:** `bevy_replicon_renet` 0.21.1; `embassy-sync` 0.9.0 (7
  December; the firmware is on 0.8.0, through `esp-rtos` too); `postcard` 2.0.0-rc.2 (29
  November), a pre-release.
- **esp32sim: no release.** About 60 commits on main: device models (VL6180X, ADXL345,
  TMP102 and MAX30205, INA226, the ILI9486 and ILI9488 panels and more), a raw ATT
  bridge for Bluetooth LE (#455) with a Web Bluetooth demo (#457), boards in another
  process over a socket (#453), and the author's #450 (the virtual access point checks
  WPA2 message 2's MIC) and #452 (the S31's SPI1 takes the ROM's DIO and QIO flash
  reads). CPENABLE's fix (#373) is still only on main, so the workspace stays at
  `v0.4.0` with `enable_fpu`.
- **esp-hal: no release after 1.2.3**, and `xtensa-lx-rt` is still at 0.23.0, so the
  retry of 1.2.3 still waits. Espressif's newest toolchain is still 1.100.0.0; `espflash`
  4.7.0, `esp-generate` 2.0.0.
- **Activity, not released:** Avian #1117 (merged 30 November) fixes a 0.8 regression in
  which the broad phase skipped pairs of colliders neither of which belongs to a rigid
  body; the sensors and walls whose collisions the books read meet parts, which are rigid
  bodies, so no output should change, but Volume 2's physics chapters are worth a run
  when a release has it. Avian #1118 (open): `f64` positions far from the origin. Hanabi #590
  (open) seeds new particles by their index in the frame's spawn, not by buffer slot,
  so that a fixed `prng_seed` gives the same particles on every run; if released, Volume
  3, Chapter 12's particle images would change once and then stop varying between runs.
  Also Hanabi #586, #588 and #589; `bevy_behave` #17 closed unmerged; `ros2-client` #86
  updated, #88 still open.
- **Unchanged:** `bevy_obj`, `bevy_stl`, lyon, `bevy_svg`, `bevy_mod_outline`,
  `big_space`, `bevy_slippy_tiles`, `vleue_navigator`, `bevy_mod_openxr`,
  `bevy_framepace`, `seldom_state`, `egui-snarl`, renet. Bevy's newest is 0.20.1, and
  #26306 is still open at `1d8c5af` with no review or milestone (no update since 25
  October), so Volume 3, Chapter 14 stays as it is.
- **Changed in the plan:** Appendix A (18 rows), the status rows of Volume 2, Chapter 18
  and Volume 3, Chapter 9.

### 30 November 2026: a second idiomatic-Rust pass over the three volumes

Asked for by the author on 29 November, while the `async-executor` check (the entry
below) was running: more idiomatic Rust, planned so as not to collide with it. The pass
was made in a separate git worktree at the last commit (`c51123e`), one volume per
review, the three in parallel, and applied to the working tree only after
the check's captures, so that those captures ran on unchanged code; the patch (157
files) applied without conflict next to the uncommitted Copper section. The firmware and
the twin's 0.1.0 export were not touched. Decision 7 holds for Volume 1: style and text,
no behavior.

- **Parameter structs instead of long parameter lists.** Systems with many parameters
  now take `#[derive(SystemParam)]` structs, destructured on the function's first line so
  that the printed bodies read as before: 7 in Volume 1 (`PartRecords` in `twin-core`,
  `LayoutTree`, `RawMouseInput`, `ScreenView`, `CachedPipelines`, `Notifier`,
  `Inspected`), 16 in Volume 2 (among them `PlantFileEvents` in Chapter 1 and
  `twin2-scenarios`, `StepSettings` and `DebugLayers` in Chapter 7, `JamState`, and
  `Watched` and `Lookout` in `twin2-physics`), 18 in Volume 3 (among them `CameraInput`
  in Chapter 4 and `twin2-viz-extras`, `Footprints`, `MeshBackend` and `ScriptTargets` in
  Chapter 10, `CommandedLine` in Chapter 15). Plain functions got structs too:
  `twin2-physics::sensing::ahead` takes a `BoxPose` (size, center, rotation),
  `ch22_pick_3d`'s `spawn_machine` a `MachineSpec`, and `twin2-workbench::menu_bar` a
  `MenuState`, the pass's one change to a library's public API (*decisions-in-the-loop*
  uses `twin2-commands`, not the workbench). Long query types got names: 3 type aliases
  in Volume 1, 8 in Volume 2, 17 in Volume 3. Of the 23 `too_many_arguments` and 20
  `type_complexity` allowances (some attributes allow both), none and 4 remain; the four
  are on systems the book prints (Volume 3's `hover`, `build_outline_text`,
  `apply_denoiser`, `rays_for_hall`), where a struct would change the listing more than
  it helps.
- **The right collection.** `VecDeque` for the queues kept in `Vec`s: Volume 2's
  `ch16_panel_bench` trend, and the frames still to print in `ch15_sweep_monitor` and in
  `twin2-headless`'s dashboard; Volume 3's `ch06_console` key queue and Chapter 6's belts. On a
  belt, `pop_front_if` through `Mut<Belt>` would have marked the component changed on
  every check, so the belt keeps `front()` and `pop_front()`, which touch it only when a
  part leaves.
- **Lossless conversions and method paths.** `f64::from` and its kin instead of `as`
  (10 lines in Volume 1, 12 in Volume 2, 54 in Volume 3); method paths instead of
  closures (`Name::to_string`, `Children::len`); `map_or`, `map_or_else`, `is_some_and`
  and `let ... else` where they fit; `StatusCode::is_good` in the OPC UA source; float
  literals in Volume 1's `ch20_heat_surface` cut to the digits an `f32` keeps (the same
  values).
- **Text changed:** a sentence introducing each new parameter struct of a printed
  system: Volume 1, Chapters 15, 20, 22, 25, 26 and 27; Volume 2, Chapters 1, 7 and 10;
  Volume 3, Chapters 4 and 10. Printed listings changed in Volume 1's Chapters 15, 20,
  22 and 24–28, Volume 2's Chapters 1, 4, 5, 7, 10, 12, 13, 15, 17 and 18, and Volume
  3's Chapters 1, 2, 4–6, 9–12, 15 and 16.
- **Left as they are:** clippy's default lints still report 15 `type_complexity`
  warnings (11 in Volume 1, 3 in Volume 2, 1 in Volume 3), every one on a printed
  system; of the extra lints the pass ran, closures that would need long paths or new
  imports, the wildcard arms of `twin2-protocols`' message matches and the
  `single_match_else` rewrites, which read worse; the `large_enum_variant` allowances on
  `no_std` messages.
- **Checks:** every program of the three volumes captured again on the refactored code
  and compared with the capture of the same day on unchanged code (the entry below):
  Volume 1, 42 of 54 the same; Volume 2, 55 of 85; Volume 3, 35 of 71. Every other
  difference is of a kind that two runs of unchanged code show too: timings, frame
  numbers and the column widths that follow them, the order of asynchronous lines, the
  real-time protocol and network logs, `ch19_soft_plc`'s rows, particles and the
  ray-traced views. Against the book's committed screenshots, the refactored programs'
  match as often as the two earlier captures' did (Volume 2: 10 of 16 pixel for pixel,
  as after the update; Volume 3: 14 of 28, against 14 and 16), with `ch04_turntable`
  back in mid-orbit (below). `cargo test` in the 47 packages the
  pass touched: 1,048 tests (179, 469 and 400), all passing, the emulated ESP32 test
  included. `cargo fmt --check` in the five workspaces; `build_book.py check` and `all`
  for the three volumes.
- **For the author:** Cargo 1.100 reports three workspace dependencies of Volume 2 as
  unused (`anyhow`, `bevy_tokio_tasks`, `heapless`); the manifest is printed, so they
  stay until the author decides. The `ch04_turntable` race of the entry below showed
  again: the same code missed the script's start in one capture and caught it in the
  next.

### 30 November 2026: `async-executor` 1.14.1 in the lock files

The update that the readiness check of 29 November proposed (below), approved by the
author the same day, with one exception: the twin's 0.1.0 export keeps its lock file as
released. `cargo update -p async-executor` moved 1.14.0 to 1.14.1 in five lock files,
those of Volumes 1, 2 and 3 and of Volume 3's `twin` and `preview` workspaces; each
changed by that version and its checksum, and no other package moved.
`volume-3/code/twin/volume-2-twin-0.1.0/Cargo.lock` still pins 1.14.0, and none of the
export's 522 files changed. No chapter names the version.

- **Method:** the output baseline of the 21 November reviews, rebuilt: every program of
  the three volumes captured on the old lock files (Volume 2 from 18:21 UTC on
  29 November, then Volumes 1 and 3), the lock files updated, every program captured
  again and compared with the first capture, text byte for byte and screenshots pixel
  for pixel; then `cargo test` in every package. Debug information was off
  (`CARGO_PROFILE_DEV_DEBUG=0`): with it, Volume 2's builds alone take about 250 GB.
- **Volume 1:** of 54 programs, 41 print the same; the 13 others differ in wall times,
  frame counts, log stamps, `ch16_csv_dataset`'s load order and `ch22_pick_3d`'s
  screenshot, the noise of the 21 November entry. The tests of all 8 packages pass.
- **Volume 2:** of 85 programs, 51 print the same; the 34 others differ in timing
  columns, the real-time protocol logs (Chapters 13, 14, 16, 18 and 19) and live values
  in panels. Three screenshots of the first capture were black, taken while other builds
  loaded the machine; the second capture's copies match the book's committed
  screenshots (two pixel for pixel, `ch12_mobile_robots` within 399 bytes). Two of the
  second capture failed the same way and were taken again on the same code. The tests
  of all 32 packages pass, the emulated ESP32 test included.
- **Volume 3:** of 71 programs, 33 print the same; the 38 others differ in timing
  columns, frame numbers, log stamps, the asset `TypeId`s in `ch07_bevy_obj`'s expected
  error (they change with any rebuild of the dependency graph), the order of two
  asynchronous loads in `ch07_custom_loader`, Chapter 15's real-time networking, and
  screenshots: particles, the ray-traced views, two black ones in the first capture
  (`ch12_cleanroom` and `ch12_cylinder_flow`, whose second copies are close to the
  book's), and `ch04_turntable` (below). The tests of all 21 packages pass.
- **For the author:** `ch04_turntable --demo` and `ch04_touch_orbit --demo` start their
  touch scripts only if the 3D view has been placed at frame 10 exactly (`*frame ==
  START && let Some(rect) = view.rect`). When the first egui pass comes late, the script
  never starts; the second capture's `ch04_turntable` shows the camera at Home at frame
  245, not in mid-orbit as the book's screenshot does. Starting at the first frame from
  10 at which the view is placed would remove the race; neither function is printed.
  Not changed, since it changes what the demos do.

### 29 November 2026: Volume 2, Chapter 18's Copper section

The author approved building and running Copper's code (the readiness check below asked).
The section is written on Copper's default branch at `838db1d2` (29 November, 17:12 UTC;
Bevy 0.20.1, Avian 0.8.0), as decision 1 and Section 10 allow while drafting. As the
sketch planned, it walks through Copper's own example, `cu_rp_balancebot`, with commands
run in a checkout of Copper's repository: nothing in the book's workspaces depends on
Copper, and no lock file changed.

- **Written** (about 2,240 words of prose, 2,790 with listings): the task graph in RON
  and the runtime `copper_runtime` generates from it; the three task traits and
  `merge_pids`' `process` (payloads as `Option`, the time of validity); CopperLists,
  keyframes (`Freezable`), interned text logs, monitors, and `Reflect` as the reason
  Copper follows Bevy's releases; the balance bot in Bevy with `cu_bevymon` (Ratatui into
  a texture); simulation mode (`SimStep`, `SimOverride`), with Bevy owning the clock (a
  mock clock set to `Time<Physics>`) and the schedule (one iteration per `FixedUpdate`);
  the log reader; resimulation, compared with the recording through `jq` and `diff`, and
  a what-if with a changed gain, open loop; a table of Chapter 11's, Chapter 17's and
  Copper's replays; Copper's Zenoh and ROS 2 bridges. Also: the chapter's header note,
  introduction and goals, two "when not to use" items, three pitfalls, two summary items
  and a fifth exercise (the ROS 2 exercise is now the sixth); the preface, Volume 2's
  README and the capstone's note.
- **Measured** on the Apple M4 Pro, with the output capture of the entry above paused
  (SIGSTOP) during the timed runs:
  - The scene's assets, 140 MB from Copper's server on the first run (`balancebot.glb`
    22.9 MB, `skybox.ktx2` 67.1 MB, `diffuse_map.ktx2` 50.3 MB), in 47 s.
  - Release build of `balancebot-bevymon`, 30 s: 1,863 CopperLists at 64.26 Hz,
    simulated time 0.45 to 29.55 s (real time), 19 keyframes, 354,803 bytes used. Debug
    build: 1,209 CopperLists, the first at 7.375 s of simulated time (the scene loads
    slowly), the last at 26.25 s. Under the capture's builds (load average 200 to 300)
    the release build recorded 0.55 to 12.09 s and the debug build 7.5 s of iterations
    in 30 s; the chapter says only that simulated time falls behind on a busy machine.
  - Resimulation of the release run: all 1,863 CopperLists identical in payloads and
    times of validity (481 of 481 for an earlier debug run); the processing times differ
    in 7,451 of 11,178 messages.
  - `balpos_pid`'s `kp` 0.015 to 0.03, through a `copperconfig.ron` in the working
    directory: `balpos_pid`'s and `merge_pids`' outputs differ in 1,532 of 1,863
    CopperLists; the 331 equal ones all read 3,072 counts, the setpoint.
  - The fifth exercise, checked: `railpos_pid`'s `kd` 0.8 to 0 changes the merged power
    in 665 of 1,863 resimulated CopperLists, while the closed-loop simulation lets the
    cart wander from −0.095 to 0.275 m and the rod fall (down to 998 counts), against
    −0.019 to 0.002 m and 3,070 to 3,075 counts with the original file.
  - A message type in `cnx` that does not match the task's output is a compile error at
    `#[copper_runtime]` (E0277, naming the task, and E0308).
  - Debug build of the simulation from cold, 1 min 19 s, in a scratch target directory
    that reached 33 GB with the debug, release and `debug-optimized` builds.
- **Findings:**
  - The README's plain `cargo run` (console monitor, `cu_consolemon`) recorded no
    CopperList when started without a terminal (the window closed and the process had to
    be killed) or under `script`'s pseudo-terminal (the log kept a temporary end marker).
    The `bevymon` build has no such problem. Not investigated further, not reported.
  - Release builds of the example write no text log (`debug!` is compiled out); the
    resimulation's `debug-optimized` profile keeps it.
  - The runtime reads `copperconfig.ron` from the working directory when it is there,
    and the copy compiled into the binary otherwise (`build_config_load_stmt` in
    `cu29_derive`), so task configurations change without a rebuild.
  - `cu-zenoh-sink` is deprecated in favor of `cu-zenoh-bridge`. `cu-ros2-bridge`'s type
    hashes for `JointState` and `Twist` (a table from the Jazzy IDL) equal the chapter's.
  - Copper's README and `cu_bevymon`'s link the balance bot to
    `copper-project/extra-examples`, which does not exist (404 on 29 November); the
    example is still in the main repository. If it moves before a release, the section's
    commands change.
- **Not done:** `cu-ros2-bridge` against ROS 2 (Copper's CI runs it against Lyrical); a
  screenshot of the split view (`tools/screenshot.py` needs the book's `screenshots`
  feature, which Copper's binary does not have); the browser build (`just web`, Trunk).
- **Decided the same day (decision 45):** asked whether Section 10's rule should drop
  the section at the January cutoff if no Copper release has the port, the author chose
  to keep it on its commit, since the book depends on nothing of Copper's. The chapter's
  notes and the preface say so.
- **Book sources:** the chapters in `book/chapters/` are generated from `book/src/` by
  `build_book.py md`. The 26 November entry's change to Volume 3, Chapter 3 had been made
  in the generated file only; it is now in `volume-3/book/src/03-node-graphs.md` too,
  and `md` for Volumes 2 and 3 regenerates exactly the edited chapters.
- **Changed in the plan:** Sections 1, 8.7, 10 and 10.2.

### 29 November 2026: readiness checked

The crates of Appendix A and the waiting chapters' repositories, checked again at about
18:09 UTC with Appendix B's method: crates.io for the 155 rows of Appendix A, and for the
crates without a 0.20 release, commits, pull requests and issues since 12:52 UTC on 26
November (the last readiness check). Also checked: Bevy's releases and pull request
#26306, esp32sim, esp-hal, `xtensa-lx-rt`, `espflash`, `esp-generate` and Espressif's
Rust toolchain.

- **Nothing new became ready. Volume 2, Chapter 18's Copper section, ready since 26
  November, was not written yet**: it needed Copper's balance-bot example built and run
  from Copper's repository, which waited for the author's go-ahead; given the same day,
  the section followed (the entry above). Copper's master moved 20 commits past the port's merge (`cdfb08ec`), to
  `838db1d2` (29 November, 17:12 UTC): typed teleoperation channels on the telemetry
  link, a latching dead-man example, a proposed clock synchronization, fixes to the
  unified log. It is still on Bevy 0.20.1 and Avian 0.8.0 (`rust-version` 1.98). No
  release: `cu29` 1.3.3 and `cu-bevymon` 1.3.0 are still the newest.
- **`async-executor` 1.14.0 is yanked, and every lock file of the book has it.** 1.14.0
  (15 February) brought a use-after-free when a `Waker` fires during `Executor::drop`
  (its issue #163); 1.14.1 (2 November) reverts the change behind it (#164), and 1.14.0
  was yanked. Bevy reaches it through `bevy_tasks`. The lock files of Volumes 1, 2 and 3,
  of Volume 3's `preview` and `twin` workspaces, and of the twin's 0.1.0 export pin
  1.14.0. A committed lock file still builds with a yanked version; a fresh resolution
  takes 1.14.1. Found through `bevy_gaussian_splatting` 9.0.1, which moved to 1.14.1
  for this reason; Appendix A has no row for it. Updated on 30 November in every lock
  file but the export's, with every program's output checked (that day's entry).
- **`bevy_svg` 0.20.0 (29 November, Bevy 0.20)**, with the port merged in October (#63),
  gradients (#65) and the origin baked into the mesh (#67). Decision 42 keeps it out
  (Section 5.4): Volume 3, Chapter 9's loader does what it does. Sections 2.1, 5.1 and
  5.4 now give the release.
- **Released, used by the book, compatible, not taken:** `bevy_gaussian_splatting` 9.0.1
  (28 November): the radix sort's reset in its shader fixed (#241, an `atomicStore`)
  and the new `async-executor`; Volume 3, Chapter 13 keeps 9.0.0.
- **Released, in no chapter:** `esp-idf-svc` 0.54.2 (decision 17); `postcard`
  2.0.0-rc.1 (27 November), a pre-release; the book stays on 1.x.
- **esp32sim: no release.** 17 commits on main (devices stacked on a board, the BMP280 in
  sleep mode, the author's #396, an ESP32-S31 GPIO fix; the author's #392, the S31's
  timer groups, is open). CPENABLE's fix (#373) is still only on main, so the workspace
  stays at `v0.4.0` with `enable_fpu`.
- **esp-hal: no release after 1.2.3.** `xtensa-lx-rt` is still at 0.23.0, so the retry of
  1.2.3 (26 November) still waits. Espressif's newest toolchain is still 1.100.0.0;
  `espflash` 4.7.0, `esp-generate` 2.0.0.
- **Activity, not released:** `ros2-client` #88 (open: announce REP-2016 type hashes on
  DDS endpoints, which would change Chapter 18's note that the type hash shows as
  `INVALID` over DDS) and #86; Avian #1115 (no panic when a collider built by a
  constructor is despawned in the frame it is built; Volume 3, Chapter 7 never does
  that) and #1116 (`move_and_slide`, which no chapter uses); `egui-snarl` #106 (egui
  0.37, a contributor's); renet: five issues on `renetcode`'s packet handling, opened by
  one reporter on 29 November and closed by the maintainer an hour later, without a
  comment or a commit.
- **Unchanged:** `bevy_obj`, `bevy_stl`, lyon, Vello (no commit since 21 August),
  `bevy_mod_outline`, `big_space`, `bevy_slippy_tiles`, `vleue_navigator`, Hanabi,
  `bevy_mod_openxr`, `bevy_framepace`, `seldom_state`, `bevy_behave`, `bevy_egui`,
  `egui_dock`. Bevy's newest is 0.20.1, and #26306 is still open at `1d8c5af` with no
  review or milestone, so Volume 3, Chapter 14 stays as it is.
- **Changed in the plan:** Appendix A (four rows), Sections 2.1, 5.1 and 5.4 (`bevy_svg`).

### 26 November 2026: readiness checked

The crates of Appendix A and the waiting chapters' repositories, checked again at about
12:52 UTC with Appendix B's method: crates.io for the 155 rows of Appendix A, and for the
crates without a 0.20 release, commits, pull requests and issues since 12:40 UTC on 21
November (the last readiness check). Also checked: Bevy's releases and pull request
#26306, esp32sim's releases and pull requests, esp-hal, `espflash`, `esp-generate` and
Espressif's Rust toolchain.

- **Ready: Volume 2, Chapter 18's Copper section.** Copper's pull request #1711 ("Port
  the workspace to Bevy 0.20 and Avian 0.8", by its maintainer) was merged on 25
  November at 19:54 UTC (`cdfb08ec`, still master's head at the check). It moves the
  workspace to Bevy 0.20.1 and Avian 0.8.0, including `cu_rp_balancebot`'s simulation
  (its drag events) and `cu_bevymon`. No release has it (`cu29` 1.3.3 of 19 November
  is on Bevy 0.19). Decision 1 allows a git dependency on a merged port while drafting,
  as Volume 2's physics chapters had on Avian's and Volume 3, Chapter 12 on Hanabi's; the
  section can be written now and moved to the release once there is one.
- **esp-hal 1.2.3 (26 November), not taken.** It backports #6497 ("Fix Xtensa startup
  code depending on `global_asm!` order") as #6943, whose changelog says ESP32-S3 binaries
  now link with the rustc 1.99 Xtensa toolchain, the reason the firmware stays on `esp`
  1.98.1.0 (decision 43). Tried in a scratch build: with 1.2.3, all six firmware builds
  (`ch14-node` serial, MQTT and BLE, `twin2-node`, `twin2-cell` with `pins` and `loop`)
  link without warnings on `esp` 1.100.0.0. But the images do not run: with esp32sim
  0.4.0, `ch14_emulated_node` on the new `node.bin` and the `--bare` run of the new
  `cell.bin` print the boot ROM's and bootloader's lines and then stop with `the chip
  stopped: Simcall(1073742467)`, a `simcall` executed at 0x40000383 in ROM, so the
  application jumps astray at startup. The same happens with esp-hal 1.2.3 on `esp`
  1.98.1.0, so it is the crate, not the compiler. The backport's other half, the fix to
  `Reset` in `xtensa-lx-rt`, is not released (its newest is 0.23.0 of 24 August), and
  1.2.3 changed only esp-hal in the lock file. Not tried on the board (not attached).
  The firmware's lock file was put back to 1.2.2; the firmware, its images and outputs
  are unchanged, and `rust-toolchain.toml`'s comment still holds. Retry when
  `xtensa-lx-rt` has a release with the fix.
- **esp32sim: CPENABLE fixed on main, not released.** Pull request #373 was merged on 23
  November (`2bc98adc`) and closed #349; esp32sim's newest release is still 0.4.0, so the
  workspace stays at `v0.4.0` and `emu::Esp32s3::enable_fpu` stays until a release has the
  fix. Main is busy (about 100 commits: Wi-Fi station and host forwarding on the S3,
  USB-OTG and SDMMC on the S3, scripted-run options `--exit-on` and `--timeout`); issue
  #387 offers an AI-written fork's features.
- **Released, egui 0.37, not usable yet:** `egui-snarl` 0.13.0 (26 November, egui 0.37).
  `bevy_egui` is still on egui 0.36, so the workspace keeps 0.12.0; its comment and Volume
  3, Chapters 2 and 3 now say that 0.13 needs egui 0.37 (Section 5.1 too). All six egui
  crates of Volume 3 now have a newest release for egui 0.37.
- **Released, used by the book, compatible, not taken:** `bevy_replicon` 0.45.7 and
  0.45.8 (to 24 November); `postcard` 1.2.0 (21 November; both lock files stay on 1.1.3,
  so the firmware images are unchanged).
- **Released, in no chapter:** `bevy_seedling` 0.9.0 and `bevy_trait_query` 0.20.0 (24
  November, Bevy 0.20); `parquet` 60.2.0; `esp-idf-svc` 0.54.1 and `esp-idf-hal` 0.48.0
  (decision 17).
- **Vello: old pull requests closed, no 0.20 work.** A maintainer closed six old pull
  requests on 23 November (#211 to #224); master's last commit is still of 21 August, and
  the workspace is on Bevy 0.19. Nothing for the author to reconsider (decision 42).
- **Activity, not released:** Avian pull request #1114 (stale contact pairs after a
  collider is reparented; the books never reparent colliders); Hanabi #586 and #588;
  `bevy_mod_openxr` #212 (Bevy 0.20 and `openxrs` 0.22, open since 9 October, updated 24
  November, not merged); `bevy_mod_outline` #84 (FXAA and SMAA with `multi_threaded`);
  `bevy_svg` #67; `bevy_egui` issue #516.
- **Unchanged:** `bevy_obj`, `bevy_stl`, lyon, `big_space`, `bevy_slippy_tiles`,
  `vleue_navigator`, `bevy_framepace`, `seldom_state`, `bevy_behave`, `egui_dock`, renet,
  `ros2-client`. Bevy's newest is 0.20.1, and #26306 is open at `1d8c5af` with no review or
  milestone (no update since 25 October), so Volume 3, Chapter 14 stays as it is.
  `espflash` 4.7.0, `esp-generate` 2.0.0; Espressif's newest toolchain is still 1.100.0.0.
- **Changed in the plan:** Appendix A (the rows above), Section 5.1 (`egui-snarl`), the
  status row of Volume 2, Chapter 18.

### 22 November 2026: example-only libraries as dev-dependencies

The author asked to move the libraries only examples use to `[dev-dependencies]`.
Cargo's `unused_dependencies` lint names only some of them (it flagged `arrow` and
`parquet` in Chapter 17, not `bevy_egui` and `egui_plot` beside them), so the list
came from the sources: a normal, non-optional dependency that no file in `src/`
(library and binaries) names and an example or test does. 57 moved, in 17 manifests:
Volume 2's Chapters 1, 4–7, 10, 13–19 (with Chapter 17's Rerun crate) and Volume 3's
Chapters 3, 8 and 11. Chapter 5's and the Rerun crate's programs use nothing their
libraries do, so their printed `crates` listings now open with `[dev-dependencies]`.

- **Printed listings:** where a moved crate was printed, the listing keeps it under a
  `[dev-dependencies]` header inside the anchor (Volume 2, Chapters 1, 5, 13, 17, 18;
  Volume 3, Chapters 3 and 8), and the unprinted normal dependencies moved above the
  anchor. Chapter 6's listing lost `twin2-io` (and its comment's mention); Chapter 16's
  `slim_bevy` listing lost the dashboard crates, which now sit, with their comment, in
  an unprinted `[dev-dependencies]` section. Text: Chapter 1's and Chapter 5's
  sentences introducing the listings say why.
- **Left as they are:** Volume 1's examples package (it holds only examples, and
  Chapter 28 counts its tree of normal dependencies, 420 packages); `sim-testing`'s
  `rand` and `chacha20`, listed for feature unification with the examples package, as
  its comment says; Volume 3, Chapter 6's `bevy_mod_debugdump`, an optional dependency
  of the `dev-tools` feature whose cost the chapter measures (dev-dependencies cannot be
  optional, and every example build would compile it, the operator build included).
- **Unchanged figures:** default `cargo tree` includes dev-dependencies, so Chapter 16's
  22 `bevy` crates and Chapter 17's crate counts stay; the lock files did not change.
- **Checks:** every affected package's library and binaries build without the moved
  crates (`--lib --bins`), its tests pass, clippy reports no unused dependency for it;
  the programs of the 16 affected chapters print what the baselines printed (timing
  noise aside); `build_book.py check` and `all` for Volumes 2 and 3.

### 22 November 2026: Volume 3's code reviewed for idiomatic Rust, and tests added

The same review as Volumes 1 and 2 (the entries below), asked for by the author after
them: idiomatic Rust and tests, every program's output and screenshot unchanged.

- **Scope:** Volume 3's three workspaces: `code` (14 chapter crates), `code/twin` (six
  `twin2-*` crates) and `code/preview` (Chapter 14). The exported release
  `twin/volume-2-twin-0.1.0/` was not touched; library crates kept their public APIs,
  `twin2-commands` (used by path from *decisions-in-the-loop*) changed only in tests.
- **Method:** two baselines of all 71 programs (the capture script now exports the
  twin's release first and passes `--workspace` to the screenshot tool), then seven
  reviews in parallel (Chapters 1–3; 4–6; 7–9 with `twin2-schematic`; 10–12; 13 with
  the preview; 15 with `twin2-net`, `-commands` and `-studio`; `twin2-viz-extras` and
  `-workbench`).
- **Idioms applied** (most outside the anchors): `Self`; `f64::from`, `u32::from`,
  `usize::from` for lossless casts (Chapters 4, 13, 15); `split_once` (Chapter 6);
  `as_chunks` instead of `chunks_exact` (Chapter 7's `part`, 13 lines to 7); a
  needless clone dropped (Chapters 8, 14); a `mut` closure parameter and imported
  constants (Chapter 9); `enumerate` instead of index loops (Chapter 12's `plan_view`);
  a let chain in Chapter 14's `usable`; duplicated helpers merged (the workbench's
  camera fit, the studio's option parsing, `clock_text`, `CellCounts::add`); doc
  comments on undocumented public items. Measured programs are unchanged.
- **Bugs found and fixed** (none reaches a program's output): a saved layout with no
  view left never fell back as intended, in Chapter 2's workbench and the twin's,
  because egui_dock 0.21's `filter_map_tabs` keeps an emptied main surface as a tree of
  empty nodes, so `Tree::is_empty` is false; the check is now `num_tabs() > 0` (one
  printed line in Chapter 2, whose comment and prose said the surface was removed: both
  corrected). In the twin the workbench started with an empty dock; in Chapter 2 the
  views were added to the empty tree instead of at their usual places. And
  `encode_user_data` (Chapter 15 and `twin2-net`) cut a name of more than 254 bytes in
  the middle of a character, which the server then refused; it now cuts at
  `floor_char_boundary` (one printed line in Chapter 15). Each has a test that fails
  without the fix.
- **Text changed:** Chapter 1's file table (`tests/cell.rs`), Chapter 2's sentences on
  `filter_map_tabs` and on `tests/layout.rs`, Chapter 3's on `tests/runtime.rs`;
  Chapter 16's table of lines (every twin crate recounted the way the chapter counts)
  and "16,469 lines and 94 tests" (was 15,087 and 34). Printed listings changed, by the
  idioms and fixes above, in Chapters 2, 4, 6–15.
- **Tests:** `#[test]` functions went from 224 to 439 in the three workspaces, the twin's
  from 34 to 94; `cargo test` runs 438, all passing, in 21 packages. They cover the
  egui tools' simulations, layouts, files and translations, graph compilation and
  runtime, gesture recognizers and view limits, shortcuts and the rebinding dialog,
  console commands and BRP methods, the STL and OBJ loaders, schematic scripting and
  strokes, SVG symbols and labels, selection by click and box, epidemics and floor plans,
  the cleanroom solver (pinning the numbers Chapter 12 prints), RK4 and colormaps, sun
  position, refraction and Horn registration, MetalFX modes and frame statistics, the
  multi-user authority, desk and relay, roles and commands, identities, the studio's
  console lines and options, and the workbench's actions and layouts. Chapter 6's
  `ch06_remote_driver` has `test = true`, so its three tests run under `cargo test`.
- **Checks:** all 71 programs captured again and compared with both baselines: every
  count and simulated number identical; the remaining differences are timing columns,
  frame numbers (`ch06_remote_driver`, `ch02_bevy_fluent`, which the chapter says
  varies), log stamps, Chapter 15's real-time networking, and screenshots within the
  baselines' variation (particles, the ray-traced views by at most 15 and 29 levels,
  timing text in panels; `ch13_plant_materials` "close", at most 2 levels, also seen on
  unchanged code). `cargo fmt --check` in the three workspaces; clippy per package, 12
  warnings, all `type_complexity` and `too_many_arguments` on systems; the preview still
  builds without a warning; `build_book.py check` (74 files) and `all` for Volume 3.
- **For the author:** library dependencies only examples use, which Cargo reports as
  unused (`egui_plot` in ch03, `bevy_vector_shapes` in ch08, `bevy_egui` in ch11,
  `bevy_mod_debugdump` in ch06): moving them to dev-dependencies would change printed
  manifests. `RealtimeCamera`'s hand-written `Default` in Chapter 14 could be derived;
  it was kept because the listing shows the defaults.

### 21 November 2026: Volume 2's code reviewed for idiomatic Rust, and tests added

The same review as Volume 1's (the entry below), asked for by the author right after it:
idiomatic Rust and tests, every program's output and screenshot unchanged.

- **Scope:** the 32 crates of `volume-2/code`. The firmware (`code/firmware/`) was left
  out: it builds only with Espressif's pinned toolchain, and its committed images feed
  Chapters 14's and 19's emulated outputs. Library crates kept their public APIs (other
  crates and the text use them); Volume 3's exported release `volume-2-twin-0.1.0`,
  which Volume 3 and *decisions-in-the-loop* build on, is untouched.
- **Method:** two baselines of all 85 programs (the second run's black screenshots, from
  a sleeping display, were taken again; the capture now keeps the display awake with
  `caffeinate -d -u`), then eight reviews in parallel over disjoint slices (Chapters
  1–4, 5–9, 10–13, 14–17, 18–19 with `twin2-core`, `-messages` and `-edge`; physics,
  scenarios and control; protocols, I/O and signals; app, view and recording).
- **Idioms applied** (most outside the anchors): `Self`; `f64::from` for lossless casts;
  `if`/`else` for `match` on a `bool` (Chapters 9, 17, 13's `twin2-app`); one function
  for three copies of a closure (Chapter 18's `robot_config`); `chunk_by` runs instead of
  index loops in the signal plots (Chapter 6's `plot`, Chapter 14's panel, `twin2-viz`);
  `VecDeque::pop_front_if` (Chapter 17's reader); the `entry` API (Chapter 17's
  `spawn_replay`); `Default` derives; `Display` instead of helper functions; `&str` for
  `&String`; a derived `Clone` for a hand-written one; duplicated helpers merged
  (`has_loaded_context`, `place_name`, `station_name`, `hour_rows`, `strip_prefixes`);
  named fields for tuple structs; doc comments on undocumented public items.
  `twin2-app` and `twin2-headless` report a bad option with a message and status 2
  instead of panicking, like Volume 1's twin. Measured code (Chapter 4's rule cost,
  Chapter 7's clocks, Chapter 10's comparisons, Chapter 12's fleet, Chapter 16's bench,
  Chapter 19's soft PLC) is unchanged.
- **Bugs found and fixed** (none reaches a program's output): a boxed replay reader
  (`Box<dyn ReplayReader>`) did not forward `failure`, so `twin2-app --replay-signals`
  never said why a damaged recording stopped early, as Chapter 17 says it does;
  `CanAddress::parse` accepted anything after the byte order (`can:0x181:0:u8:be:junk`;
  Chapter 16's listing keeps its length); the message for a recording file without an
  extension put "without an extension" in backticks; a Rune rule's budget message
  reached the rule log with a trailing newline (`BevyError`'s `Display`), in
  `twin2-control` and Chapter 4's host (one printed line). Each has a test.
- **Text changed:** Chapter 5's test run (9 tests) and its sentence; Chapter 20's table
  of lines (every twin crate recounted the way the chapter counts, the firmware rows
  unchanged), "41,897 lines and 326 tests" (was 38,376 and 186; the counts had been left
  for the revision after the cutoff on 18 November) and "about 42,000"; Volume 3, Chapter
  16 now ties its "about 38,000 lines" to the release `volume-2-twin-0.1.0` it builds on.
  Printed listings changed, by the idioms above, in Chapters 1, 3–6, 9, 13 and 16–18.
- **Tests:** `#[test]` functions in the crates went from 289 to 586, the twin's from 186
  to 326; `cargo test` runs 591, all passing (9 ignored, as before), in the 35 packages
  of the workspace's metadata (with the firmware's logic crates). `twin2-viz`, `ch07`, `ch08` and `ch09` had none. They cover
  parsers and their refusals, migrations, the structure hash, statistics, the rule hosts'
  budgets and sandboxes, the built-in rules, the sorter's and SCARA cell's state machines,
  kinematics and trapezoid profiles, A* routing, reservations and deadlocks, the signal
  layer (quantization, freezing, faults, deadbands, replay), Modbus and OPC UA mappings,
  the wire format shared with the firmware, MCAP write and read, CDR attachments, the
  TCP cable proxy, option parsing, and the committed node image booting in esp32sim
  (skipped without the ROM). Tests in example files run under plain `cargo test`:
  `test = true` for Chapter 5's two and Chapter 6's one example (as Chapter 15 already
  did), and a `tests/sparkplug.rs` that includes Chapter 13's example modules.
- **Checks:** all 85 programs captured again and compared with both baselines: every
  simulated number identical (the remaining differences are wall times, cost columns,
  real-time logs and the `.rrd` size of `ch17_rerun`, which varies between unchanged
  runs by about 1 KiB); every screenshot within the baselines' variation
  (`ch06_signal_panel` differed once, then twice matched pixel for pixel). `cargo test`
  for all 35 packages (`ch14-esp32` in release); clippy per package, 13 warnings, all
  `type_complexity` and `too_many_arguments` on systems; `cargo fmt --check`;
  `build_book.py check` (74 files) and `all` for Volumes 2 and 3. Chapter 16's Linux-only
  code was checked by cross-compiling it for `aarch64-unknown-linux-gnu`.
- **For the author:** `ch19_soft_plc`'s 100 ms row without a hold is not reproducible
  (it finished in one baseline, stopped at 24.5 s in the other and at 8.9 s in a third
  run), while Chapter 19 prints "stopped at 54.2 s"; the chapter's argument rests on the
  rows with a hold. `twin2_messages::topics::parse` relies on reserved names never being
  node or point names (as its docs require). Cargo reports `bevy_asset_loader` (ch01),
  `sparkplug-rs` and `twin2-app` (ch13) and `ros2-client` (ch18) as unused library
  dependencies, used only by examples: moving them to dev-dependencies would change
  printed manifests. Printed lines over 88 columns remain inside `select!` bodies in
  `twin2-protocols` (rustfmt does not format them). `let _ = writeln!` in `twin2-app`'s
  reports and the panicking option parsers of `twin2-calibrate` and `twin2-compare` were
  left.

### 21 November 2026: Volume 1's code reviewed for idiomatic Rust, and tests added

The author asked for a review of all of Volume 1's code for idiomatic Rust, with tests
where appropriate, the twin included (decision 7 narrowed: style and tests, never
behaviour), and every program's output and screenshot unchanged.

- **Method:** a baseline of all 54 programs' outputs and screenshots, taken twice to
  learn the run-to-run noise (wall times, frame counts, log stamps, the load order in
  `ch16_csv_dataset`, the screenshots of `ch18_scatter_2d` and `ch22_pick_3d`, and the
  place of one line in `appendix_b_cheat_sheet`, which moves between unchanged runs);
  clippy, default and pedantic; then five reviews in parallel over disjoint slices
  (Chapters 1–9 and Appendix B; 10–14 with `ecs-standalone` and `sim-testing`; 15–20;
  21, 22 and 24 with `egui-tools`; 25, 26, 28, `slim-headless` and the twin).
- **Idioms applied** (most outside the anchors): `Self` in constructors and impls;
  `f64::from`/`f32::from`/`u32::from` for lossless casts; method paths for closures
  (`map_or("?", Name::as_str)`, `flat_map(LinesOut::iter)`, `map_or(0, Children::len)`);
  `sort_by_key` without an allocation per comparison, `sort_by_cached_key` where the key
  clones; `is_multiple_of`; `Time::toggle()` for pause/unpause (Chapters 19 and 20;
  Chapter 9 lists it); `&Path` for `&PathBuf`; `try_take().expect` for
  `.ok().expect`; a redundant `collect` removed (Chapter 10's `report`);
  `any_just_pressed`; `clone_from`; format strings over 88 columns split with `\`
  (same output); a compile-time check that Chapter 25's `STEPS_PER_FRAME` is even; doc
  comments on `sim-testing`'s and `twin-core`'s public items; `#[must_use]` on
  `PartSerials::new_part`. `twin-app`'s option parsing returns errors (`Args::parse`)
  and exits with status 2 and a message instead of panicking; its report uses `?` over
  `fmt::Result` instead of thirteen `let _ = writeln!`. Chapter 12's measured code and
  Chapter 13's threads and channels are unchanged. The six over-precise literals of
  Chapter 20's viridis table were shortened by one review and restored: the values are
  the same `f32`s, and the printed table keeps its aligned, as-published digits.
- **Printed listings changed** in Chapters 1, 3, 5, 7–10, 13–17, 19, 20, 23, 27, 28 and
  Appendix B, by those tokens; no prose named them. Text changed: Chapter 14's test run
  (11 app-level tests, a sentence on the three not shown); Chapter 27's test runs (10
  unit and 9 integration tests, "about 17 seconds") and the list of what the unit tests
  check. No crate, module, public type, system or resource was renamed, and no anchor
  added or removed.
- **Tests:** 30 tests before, 206 now, all passing: 147 in the example files, `twin-core`
  19, `sim-testing` 20, `egui-tools` 6, `twin-viz` 4, `twin-app` 4, `ecs-standalone` 3,
  `slim-headless` 3. They cover pure logic (controllers, ODEs and RK4, the heat step,
  the colormaps, ring buffers and axis steps, spatial grids, statistics, CSV parsing,
  the node editor's evaluation and cycles, geometric algebra, the wire format) and, with
  `World`/`App` and `run_system_once`, systems (alarms, power-grid faults and restoration,
  states, change detection, scene loading and snapshots, BRP methods, the twin's
  breakdowns, alarm log and speed control). All sit after the last anchor, so no listing
  grew. Example tests run only with `cargo test --examples`: `run_examples.py --tests`
  now runs that for Volume 1's examples package, and so does CI.
- **Volume 2:** Chapter 20 now says that the line counts of Volume 1's twin (1,355, 933,
  2,656) are the tag's, and that Volume 1's code has since changed only in style and
  tests, not in behaviour (it now has 1,523, 993 and 466 lines).
- **Checks:** all 54 programs captured again and compared with both baselines: every
  text output identical but for the known timing lines (the twin's 478 good parts, 18
  scrapped, 15 failures unchanged), every screenshot pixel-identical or equal to one of
  the baselines; `cargo test` for all eight packages; clippy 30 warnings before, 22 after
  (the remaining ones `type_complexity` and `too_many_arguments` on systems), none in the
  new test code (`--examples -- --test`); `cargo fmt --check`; `build_book.py check`
  (74 files) and `all` for Volumes 1 and 2.
- **For the author:** `sim-testing`'s first part has a lead time one fixed step short of
  the sum of its cycle times (4.984 s for 5 s), because `started_at` is read after that
  step's clock has advanced; the new test allows one step. Possible further changes the
  reviews left because they would lengthen printed listings: `#[must_use]` on
  `egui-tools`' `ga` functions, a `Bivector::from_dual` for Chapter 23's normalize
  button, a shared pause helper in `twin-viz`, `write!` for `+= &format!`. The executor
  switch of Section 12 is now allowed by decision 7.

### 21 November 2026: readiness checked

The crates of Appendix A and the waiting chapters' repositories, checked again at about
12:40 UTC with Appendix B's method: crates.io for the 155 rows of Appendix A, and for the
crates without a 0.20 release, commits, pull requests and issues since 18:45 UTC on 18
November (the last readiness check). Also checked: Bevy's releases and pull request
#26306, esp32sim's releases, pull requests and #349, esp-hal, `espflash`, `esp-generate`
and Espressif's Rust toolchain.

- **Result: no waiting chapter or section became ready.** Copper released 1.3.3 and
  1.2.8 (19 November) and its master is busy (managed runners, telemetry), but the
  workspace still requires Bevy 0.19 and no pull request mentions Bevy 0.20;
  `big_space`, `bevy_slippy_tiles`, `bevy_stl` and Vello (no push since 21 August) are
  unchanged. Bevy's newest is 0.20.1, and #26306 is open at `1d8c5af` with no review or
  milestone (no update since 25 October), so Volume 3, Chapter 14 stays as it is.
- **esp32sim: a fix for CPENABLE is proposed.** Pull request #373 (frozenprocess, 20
  November, "Fixes #349") changes the reset value of `cpenable` in
  `xtensa-lx7/src/state.rs` from 0 to 0xff, the value the author's S3 reads (#280, item
  5). It is open, with no review. When it is merged and released, `emu::Esp32s3::enable_fpu`
  and its mentions in Volume 2, Chapter 14 and this plan can go (the workspace stays at
  `v0.4.0` until then). #349 itself has no reply.
- **Released, used by the book, text corrected:** `minimq` 0.13.6 (20 November) adds
  MQTT 3.1.1 sessions, chosen per session with `ConfigBuilder::protocol`; MQTT 5 stays
  the default. It also counts QoS 2 publications against the in-flight limit until
  `PUBCOMP`, respects the broker's send quota during reconnect replay, applies the
  broker's keepalive override and rejects incoming packet identifier 0. The node
  firmware publishes plain and retained publications with a will and never touches QoS 2
  or the protocol choice, so the firmware, its images and the chapter's outputs stay on
  0.13.5 (both lock files). But "both speak MQTT 5 only" was no longer true of the newest
  `minimq`: Volume 2, Chapter 14 now says the node speaks MQTT 5 with either client, that
  `rust-mqtt` implements no older version, and that `minimq` can speak 3.1.1 since
  0.13.6; Chapter 13's reason for MQTT 5 throughout now reads "Chapter 14's ESP32 clients
  speak MQTT 5"; Sections 8.6 and 8.7 likewise.
- **Released, egui 0.37, not usable yet:** `egui_dock` 0.22.0 (20 November; egui 0.37,
  closing #354 and five old pull requests). `bevy_egui` 0.43 is still on egui 0.36 (#512
  for 0.37 open), so the workspace keeps 0.21.1, and its requirement already excludes
  0.22. A fresh `cargo add egui_dock` now brings a second egui, so all five egui crates
  of Volume 3, Chapter 2's workbench have a newest release that `bevy_egui` cannot use:
  the chapter's two version passages and the workspace comment now say so (Section 5.1
  too). The twin workspace pins `egui_dock` 0.21.1 without a comment, unchanged.
- **Released, used by the book, compatible, not taken:** `bevy_replicon` 0.45.6 (19
  November; faster change collection, and deprioritized mutations no longer lost on an
  insertion or removal; Chapter 15 sets no priorities).
- **Released, in no chapter:** `cu29` 1.3.3 (Bevy 0.19, see above).
- **Activity, not released:** Avian: issues #1109 and #1111 (a reparented collider's mass
  properties and contacts), pull request #1110; the books give colliders their parent at
  spawn and never reparent them (`ch09_joint_lab` spawns a body under a `ChildOf`), so
  nothing in them is affected; issue #1113 (precision with `parry_f64`, not used). Hanabi
  pull request #588 (a debug group in the sort pass). `ros2-client` pull requests #84 and
  #85 (waiting for a match, skipping unmatched publishes), not merged.
- **Unchanged:** `bevy_obj`, lyon, `bevy_svg`, `bevy_mod_outline`, `vleue_navigator`,
  `bevy_mod_openxr`, `bevy_framepace`, `seldom_state`, `bevy_behave`, `bevy_egui`,
  `egui-snarl`, renet. esp-hal's newest is still 1.2.2, so Chapter 14's `flush` stays;
  `espflash` 4.7.0, `esp-generate` 2.0.0; Espressif's newest toolchain is still
  1.100.0.0.
- **Changed in the plan:** Appendix A.1, A.2 and A.3 (the rows above), Sections 5.1, 8.6
  and 8.7.

### 18 November 2026: Volume 2, Chapter 4 and the twin on `bevy_mod_scripting` 0.24, with Rune (decision 44)

The author chose, after the readiness check below, to move to 0.24.0 and compare Lua
with Rune instead of Rhai, and asked to stop the eighteen orphaned `yes` processes,
which was done first (the load average fell from about 500 to under 50).

- **Manifests and lock:** `bevy_mod_scripting` 0.23.0 → 0.24.0 in the workspace,
  `ch04-scripting` and `twin2-control`, the feature `rhai` → `rune`. The lock file:
  Rhai 1.24.0 and its dependencies out; `rune` 0.14.2 (and its own crates, `musli`,
  `syntree`, `codespan-reporting`), `mlua` 0.11.6 → 0.12.2, `lua-src` 551.0.2 (Lua
  5.4.8 → 5.4.9), all `bevy_mod_scripting_*` 0.24.0. Apart from Rhai, every API both
  hosts use kept its name.
- **The hosts** (`ch04-scripting/src/host.rs`, `twin2-control/src/host.rs`):
  `rhai_for_rules` → `rune_for_rules`, which keeps the plugin's defaults: Rune's default
  modules have no files, processes, clock or random numbers (only printing); the
  builtins (`import_namespace`, `export_namespace`, `register_callback`, `catch`,
  `state`) are compiled into every context and cannot be removed, but the `bms`
  namespace has `world` only when `ScriptFunctionsPlugin` is added, which the hosts do
  not (checked: `import_namespace("bms").world` fails under the rule host with "the
  namespace has no member `world`"). Rune's instruction budget is the calling thread's,
  so each Rune call runs in `budget::with(1_000_000, …)`; its halt ("Halted for
  unexpected reason `limited`") is reported as Lua's ("the rule used up its budget of
  a million instructions"). `short_message` turns Rune's diagnostics (`error: …`,
  `┌─ path:line:column`, the code line) into one line: `line N: message`, then the code in parentheses. Lua's
  configuration is unchanged: its default context initializer now sets only the
  builtins, and the host's replaces it, so a rule sees none of them.
- **Rule files:** Chapter 4's five `.rhai` rules and `tests/endless.rhai`, the twin's four
  (`twin2-app/assets/rules`) and the three of `twin2-control`'s tests are `.rn` files
  (`pub fn`, floats as `150.0`); the plants `line1-rules`, `line1-scripted` and
  `line1-wear` name them; `twin2-core`'s `RuleRef` accepts `.rn` and `.lua`. New:
  `tests/broken.rn` (a compile error) and `tools/speed_up.rn`. `tools/speed_up.lua` reaches
  the world through `import_namespace("bms").world`, and reads query results as lists
  (0.24's #635 and #652). `ch04_world_access` runs both tool files, as tool and as rule.
- **Checked on 0.24, for the text:** Rune refuses a float compared with an integer at
  run time ("Unsupported binary operation `PARTIAL_CMP`"); an unknown function is a
  compile error (the save is refused); an unknown method a run-time error naming a hash;
  a function without `pub` is not found (the call returns nothing); a missing field is
  "Missing index by static string slot `0`", with line and code. A file that fails its
  first load is still not revived by a corrected save, in either language. Short type
  names in tool scripts still fail. The message outline of "Calling a rule"
  (`callback_labels!`, `ScriptCallbackMessage::with_response`, `event_handler` in
  `FixedUpdate`) was run again: the response arrives in the same step. The pipeline's
  budget is now a number of loading steps (`tick_budget`, none by default), not 16 ms.
  Lua states are seeded with 0. Cross-compiling a test program with `mlua` (vendored
  Lua 5.4) and Rune with `cargo zigbuild` for `aarch64-unknown-linux-gnu`: it ran in an
  arm64 `debian:trixie-slim` container (Docker).
- **Outputs:** `ch04_dispatch_rules` and `ch04_maintenance` print the book's numbers;
  the typo row fails on every call, as before, now without strict settings, with
  Rune's message. `ch04_rule_cost` (three runs, load average 25 to 52): Lua 1.32, 2.69
  and 8.23 µs for 1, 4 and 16 waiting parts (0.23: 1.81, 4.14, 13.38), Rune 1.51, 3.34
  and 10.45, the service question 1.06 and 1.16; the year 1.03 s built in, 1.24 Lua,
  1.25 Rune, all 170,085 questions and 97.22 %. (Run as a bare binary outside `cargo
  run`, the rule files are not found and every call falls back: the first two
  measurements of the day were discarded for that.) `twin2-headless --plant
  line1-rules` gives the book's KPIs and calls, with new names and hashes;
  `line1-scripted` gives `line1`'s KPIs and 1,734 calls; ten days, three runs each in
  turn: `line1` 13.2, 13.1, 13.3 s, `line1-scripted` 13.1, 13.3, 13.2 s (the book had 19.6
  to 23.5 s on a busy machine). `ch04_live_rules`'s screenshot was taken again: the
  same run, Rune's names and refusal. The twin's alarm for a broken rule: "line 3:
  Missing index by static string slot `0` (`parts[0].priority`)".
- **Text changed:** Volume 2, Chapter 4 throughout (the crate's family and features,
  Lua 5.4.9, the plugin group, the pipeline's budget, Rune's contexts, the value table,
  `edd.rn`, both tool scripts and the program's output, "The narrowest door" with
  `rune_for_rules` and the budget, determinism, the cost section, failures and the typo
  row, reloads, error messages, "Lua or Rune" with a new table, the twin's report,
  alarm and cost table, the release history, pitfalls, summary, exercises 2 and 4);
  Chapter 20 (two mentions, and its note says the release 0.1.0 keeps Rhai); the
  diagrams `ch04-plant-control` and `ch20-architecture`; decision 44; Sections 1, 5.1,
  10.2 and 13; Appendix A.
- **Not changed:** the tag `volume-2-twin-0.1.0` and Volume 3's copy of it (Rhai, 0.23),
  which `decisions-in-the-loop` builds by path, so neither is affected; Volume 1's
  Appendix E (a snapshot, refreshed at Volume 2's cutoff, still says "Lua/Rhai,
  0.23.0"); Chapter 20's line counts (`twin2-control` now 1,208 lines, 1,179 at the
  tag), left for the revision after the cutoff, as on 12 November.
- **Checks:** `cargo test` for `ch04-scripting`, `twin2-control`, `twin2-core`,
  `twin2-scenarios` and `twin2-app`, all passed; `run_examples.py --volume 2 --only`
  `ch04` and `twin2` (10 programs); clippy on the four touched crates, no new warnings;
  `cargo fmt --check`; `build_book.py check` (74 files) and `all --volume 2`.

### 18 November 2026: esp32sim 0.4.0, and quinnet 0.22 in Volume 3, Chapter 15

Two releases from the readiness check below, taken.

- **esp32sim 0.4.0** (15 November, tag `v0.4.0` at `357b0e54`, 404 commits after
  `f1b5c5d5`, which it contains): the three dependencies of Volume 2's workspace now name
  `tag = "v0.4.0"` instead of the commit; `Cargo.lock` changes the five esp32sim crates
  only (0.3.0 → 0.4.0), no other crate. CPENABLE still resets to 0 in 0.4.0
  (`xtensa-lx7/src/state.rs`), so `emu::Esp32s3::enable_fpu` stays.
- **Runs** (the images of 25 October, ROM ELFs 20241011): `ch14_emulated_node
  firmware/node.bin` and the `--bare` runs of `node.bin` and `cell.bin` print the same
  lines before and after the move, byte for byte. `ch14_serial_node --emulated` prints
  the same events, but the boot after the reset button now says `up at 7146 us` (the book
  had 7218): esp32sim's #323, in 0.4.0, restarts CCOUNT on a CPU reset, so the second boot
  counts like the first (7145 µs), as the chip does. The chapter's block is the new run;
  its other differences are a run's (stamps within 10 ms, 26.76 °C against 26.75).
  Chapter 19's emulated 90 s (`ch14_emulated_node --serve --bare firmware/cell.bin` with
  `ch19_serve_cell --node-at pty:…`): the book's grips and packed counts at 30, 60 and 90
  s and in the whole run (18 and 16), cycles 5.50, 4.27 and 4.41 s (the book 5.51, 4.50
  and 4.23) and 4.83 s overall (4.82); round trip 2.29 ms (median), 3.67 ms (99 %), but
  28.47 ms at most, at a load average of 500 (eighteen orphaned `yes` processes since 14
  November, and other sessions' builds). The chapter keeps its numbers, which vary by
  run.
- **`bevy_replicon_quinnet` 0.22.0** (16 November, with `bevy_quinnet` 0.23.0): fixes
  issue #7, a direct `bevy_quinnet` dependency with default features switching on
  `recv_channels`, after which the backend received nothing (`bevy_quinnet` 0.23 removes
  the feature; the backend sets `disable_recv_channels`), and re-exports `bevy_quinnet`.
  `ch15-multi-user` drops its direct `bevy_quinnet` dependency and the comment on its
  features, imports quinnet's types through `bevy_replicon_quinnet::bevy_quinnet`, and
  adds `..Default::default()` to the two `…Defaultables` literals, which now always
  have `recv_channels_cfg`. The lock file changes those two crates only. Chapter 15's
  pitfall "Features turned on by a direct dependency" is removed: the trap is gone. The
  crate listing the chapter includes is the manifest's `crates` anchor, now four lines
  shorter.
- **Chapter 15's trial** (`ch15_stack_trial`), same load: quinnet's column within 3 % of
  the book's (1455 against 1419 bytes/s down at speed 1, 21 packets against 20), the
  same connection, mapping and replies. Lightyear's moved further (59.0 updates a second
  at speed 10, the text says 52 to 57 over several runs), the load's doing, so the
  book's table stays. Its five library tests and the two integration tests pass.
- **Text changed:** Volume 2, Chapter 14 (the release instead of "one commit", the
  `--emulated` block); Volume 3, Chapter 15 (the pitfall; the manifest by include);
  decision 34; Section 10.2; Appendix A; `esp32sim-upstream.md`.
- **Capstones:** Volume 2's Chapter 20 names neither esp32sim nor the boot times;
  Volume 3's Chapter 16 does not mention quinnet. Nothing to change.
- **Checks:** `cargo test --release -p ch14-esp32` (3), `cargo test -p ch15-multi-user`
  (7); clippy on both crates, no code warnings (the four "unused dependency" manifest
  warnings of `ch14-esp32` were there before); `cargo fmt --check` in both workspaces;
  `build_book.py check` (74 files, no errors) and `all` for Volumes 2 and 3.
- **Not done:** the compatible patch releases of the check (below); new images with a
  newer `espflash` (the chapter's outputs are from 4.1.0's bootloader).

### 18 November 2026: readiness checked

The crates of Appendix A and the waiting chapters' repositories, checked again at about
18:45 UTC with Appendix B's method: crates.io for the 155 rows of Appendix A, and for the
crates without a 0.20 release, commits, pull requests and issues since 12:45 UTC on 12
November (the last readiness check). Also checked: Bevy's releases and pull request
#26306, esp32sim's releases, main and #349, esp-hal, `espflash`, `esp-generate` and
Espressif's Rust toolchain.

- **Result: no waiting chapter or section became ready.** Copper (master busy, but no
  Bevy 0.20 work; `cu-bevymon` still 1.3.0 on 0.19), `big_space` (#83 still a draft; two
  contributors' pull requests, #85 and #86, not about 0.20), `bevy_slippy_tiles`,
  `bevy_stl` and Vello (no push since 21 August) are unchanged. Bevy's newest is 0.20.1,
  and #26306 is open at `1d8c5af` with no review or milestone, so Volume 3, Chapter 14
  stays as it is.
- **esp32sim 0.4.0** (15 November): the first release after 0.3.0, and it contains
  `f1b5c5d5` and every fix the book needed; the workspace moved to it (the entry above).
  CPENABLE still resets to 0 in it, and #349 has no reply. The S31 is in it as a draft
  chip with the ESP-Mosaico board.
- **A decision for the author: `bevy_mod_scripting` 0.24.0** (12 November, still Bevy
  0.20). It removes the Rhai backend (#640, merged 19 October: the crate, `.rhai` scripts,
  `Language::Rhai`) and adds a Rune backend (Rune 0.14) behind the feature `rune`;
  `bevy_mod_scripting_rhai` stays at 0.23.0. Besides, more than twenty breaking changes:
  hand-written bindings in place of the generated ones, namespaces in place of script
  globals, query results as plain lists, merged attach and detach messages,
  deterministic callback order, mlua 0.12. Volume 2, Chapter 4 compares Lua and Rhai
  throughout (57 mentions, its cost table, the typo row, "Lua or Rhai"), and the twin's
  rules are Rhai files (`twin2-control`, `twin2-scenarios`, Chapter 20). 0.23.0 still
  works on Bevy 0.20, so nothing is broken; the options are to stay on 0.23.0, to move to
  0.24 with Lua and Rune, or to move with Lua alone. The author chose Lua and Rune the
  same day (decision 44, the entry above).
- **Released, used by the book, taken:** `bevy_replicon_quinnet` 0.22.0 (the entry
  above).
- **Released, used by the book, compatible, not taken:** `rerun` 0.43.2 (13 November;
  Safari rendering and a static `AnnotationContext`, neither in Chapter 17);
  `bevy_replicon_renet2` 1.0.1 (15 November; quinn 0.11.12 and the disconnect reason of
  a client's manual disconnect, which Chapter 15 does not print); `bevy_rerecast` 0.6.1
  and `avian_rerecast` 0.7.1 (13 November; region truncation and panics in Recast's
  steps, which may change Volume 2, Chapter 12's navigation mesh: worth a run when the
  chapter is next touched); `heapless` 0.9.4 (today).
- **Released, in no chapter:** `bevy_serial` 0.13.0 (Bevy 0.20), `bevy_mod_reqwest`
  0.23.0 (Bevy 0.20), `bevy_mod_mipmap_generator` 0.3.0 (Bevy 0.20).
- **Activity, not released:** Avian: issues #1105, #1107 and #1108 (joint bases given in
  global space, a collider's angular inertia from a mass), none in an API the books use;
  #1106. `bevy_egui` #515 (rfd 0.18) and #512 (egui 0.37) open. `egui_dock` #354 (egui
  0.37). `bevy_svg` issue #68 ("Update to latest bevy"). Hanabi issue #587 (ribbons'
  memory after a pause); #586 still open. renet issue #207 (security of the reference
  implementation).
- **Unchanged:** `bevy_obj`, lyon, `bevy_mod_outline`, `vleue_navigator`,
  `bevy_mod_openxr`, `bevy_framepace`, `seldom_state`, `bevy_behave` (#24 open),
  `egui-snarl`, `ros2-client`. esp-hal's newest is still 1.2.2, so Chapter 14's `flush`
  stays; `espflash` 4.7.0, `esp-generate` 2.0.0; Espressif's newest toolchain is still
  1.100.0.0, which cannot link the firmware (12 November).
- **Changed in the plan:** Appendix A.1, A.2 and A.3 (the rows above), Sections 5.4 and
  10.2, decision 34.

### 12 November 2026: Rust 1.99.1 as the minimum (decision 43)

The author asked to move the minimum Rust version of all volumes to 1.99.1 and to take
whatever that unlocks, dependencies or code; later the same day, that the embedded parts
may keep a different requirement.

- **Manifests:** `rust-version` 1.97.1 → 1.99.1 in the five desktop workspaces (Volume 1,
  Volume 2, Volume 3, the twin and the preview). The firmware's workspace and its three
  logic crates keep 1.95, and `twin2-messages`, which every firmware image builds by
  path, now declares 1.95 instead of inheriting the workspace's (each with a comment).
  The lock files are unchanged except Volume 2's (Rerun, below).
- **The firmware's toolchain:** Espressif's 1.100.0.0 (10 November), installed here as
  `esp-1.100`, cannot link any of the six builds (`ch14-node` serial, MQTT and BLE,
  `twin2-node`, `twin2-cell` with `pins` and `loop`): the same "dangerous relocation:
  l32r: literal placed after use" in `.rwtext` as 1.99.0.0. No issue about it in
  `esp-hal`, `esp-rs/rust` or `rust-build`, and no `esp-hal` release after 1.2.2. With the
  pinned 1.98.1.0 all six build without warnings after the change. The board was
  attached (`/dev/cu.usbmodem1101`, the same S3), but `espflash` could not connect,
  twice; since the firmware's code did not change, the board run was left out.
- **Dependencies unlocked:** `cargo update --dry-run --verbose` in all six workspaces,
  before and after the move. The only entry held back by a Rust version was `rerun`
  (0.41 and later need 1.98). The other pending updates, 75 to 125 per workspace, are
  identical before and after: ordinary compatible releases, not taken here.
- **Rerun 0.43.1** (Volume 2, Chapter 17): `ch17-rerun` 0.40.0 → 0.43.1, `cargo update -p
  rerun --precise 0.43.1`: every `re_*` crate 0.43.1, Rerun's Arrow 58.4.0 → 58.4.1,
  `rerun-tonic-web-wasm-client` 0.8.3, a vendored `protoc` and
  `rustls-platform-verifier`. No code change. `ch17_rerun`: 14,461 samples, 6 signals,
  4 events, 417 and 418 KiB in two runs (418 and 419 before). `cargo tree -e normal`: 684
  crates (682), `ch17-recording` 488; Rerun's Arrow is still 58. The cold build
  (`cargo build -p ch17-rerun --examples --timings`, empty target directory) took 6 min
  15 s and 3,940 s of CPU (5 min 58 s and 4,212 s on 22 October), 12 GB, but another
  session's build pushed the load average to 160 before it ended, so the chapter keeps
  "six minutes". Rerun 0.43.1's command line (`rerun-sdk` in a scratch environment):
  `rrd verify` accepts `cell.rrd`; `mcap convert cell.mcap` gives `McapMessage` data on
  the `message_log_time` and `message_publish_time` timelines (14,834 rows, 11 entity
  paths), as the chapter says. Its claim about ROS 2 and protobuf messages was not
  checked again, and the viewer window was not run.
- **Code unlocked:** from the release notes of 1.98.0, 1.99.0 and 1.99.1,
  `str::strip_circumfix` (1.98) in three parsers: `twin2-core`'s `every_hours`, the
  route of `ch05_order_feed`'s MES (both with the same results as before, the
  overlapping case included), and `twin2-signals`' `Quality::from_str`, which now
  requires exactly one closing parenthesis (`trim_end_matches(')')` accepted none or
  several). No chapter shows them. Clippy on all five workspaces with `rust-version`
  1.97.1 and 1.99.1: the only difference is `incompatible_msrv` on those four calls, so
  no MSRV-gated suggestion is left. Nothing else fits: no `then_some(()).ok_or` for
  `bool::ok_or`; Cargo 1.99's `default-features = false` on an inherited dependency does
  not make Chapter 16's slim Bevy unnecessary, since the workspace's features are still
  inherited.
- **Text changed:** the top-level README; Volume 1's Appendix A (the course needs 1.99.1,
  Bevy 0.20.1 alone 1.97.1) and outline; the PDFs' colophon (`tools/pdf_build.py`);
  Volume 2, Chapter 14 (1.100.0.0 fails too, and why the firmware's `rust-version` is
  older), Chapter 16 (Cargo 1.99 is the oldest the book supports) and Chapter 17
  (Rerun 0.43, the file's size, the crate count); the firmware's `rust-toolchain.toml`
  and `Cargo.toml` comments; decision 43, decision 14's effect, Appendix A's `rerun`
  row; `esp32sim-upstream.md`.
- **The twin's release and the companion books:** the tag `volume-2-twin-0.1.0` keeps
  `rust-version` 1.97.1 and the old parsers, and Volume 3's twin workspace (now 1.99.1)
  builds it unchanged, so no new tag. `decisions-in-the-loop` uses the `twin2-*` crates
  by path and its trials declare `rust-version` 1.99, now below theirs: Cargo 1.99.0
  would refuse them. Not changed there.
- **Capstone:** Chapter 20 names no Rust or Rerun version. Its crate table gives
  `twin2-core` 5,196 lines; the committed crate already had 5,198, and this change takes
  one off (5,197): left for the revision after the cutoff.
- **Checks:** `cargo test` for `twin2-messages` (9), `twin2-signals` (21), `twin2-core`
  (37) and `ch17-recording` (2), all passed; `ch05-async` and `ch17-rerun` build (no
  tests). `run_examples.py --volume 2 --only` `ch04`, `ch05`, `ch06` and `ch17`: 19
  passed; the order feed prints the chapter's lines. Clippy: no warnings in the touched
  crates (the others' style warnings are unchanged). `cargo fmt --check` in the five
  workspaces; `build_book.py check` (74 files, no errors) and `all` (three PDFs).
- **Not done:** the compatible lock updates above; the board run.

### 12 November 2026: the twin's schematic, without Vello

Built the same day as Chapter 9 (decision 42), in a new crate of the twin's workspace,
`twin2-schematic` (2,330 lines with its example and five tests), behind a feature
`schematic` that the engineering tool leaves off, so that Chapter 16's measured build and
its screenshots are unchanged.

- **The design point Chapter 8 left open.** Volume 2's `twin2-viz` gives every station a
  transform at its footprint in the hall (`place_stations`) and every belt and part 3D
  meshes and transforms (`decorate_conveyors`, `decorate_part`), so the 2D drawing cannot
  live on the model's entities: each drawing is its own entity, `DrawingOf(model)`, with
  `Drawings` on the model (`linked_spawn`); a changed `Placement` redraws the line. 40
  units to the meter, x along the hall, y = -z.
- **Drawing:** bodies of the footprint tinted through their materials (twin2-viz-extras'
  `status_color`), frames rebuilt on selection, names and "67.3 % busy" labels as outline
  text (rebuilt at most once a second of wall time, only when the text changes), belts
  with arrowheads, hit areas and `capacity` slots whose fill is rebuilt only when
  `load.len()` changes, a "7.00 m" dimension per belt, symbols from the view
  configuration's new `[symbols]`, monochrome, ink or red while down, parts turning half
  a turn per second of real time while working. Not drawn: parts on the belts, sensors.
- **Camera and picking:** layer 3, `Camera2d` at order 1 (the egui camera moved from 1
  to 2), `MsaaWriteback::Always` and a transparent clear, since viewport cameras share
  the window's textures and only the first clears them: without writeback the schematic's
  pass replaced the 3D view (at order 1) or the 3D view's replaced the schematic (at -1),
  both seen in screenshots; Chapter 9's two 2D cameras did not show it. A paper mesh of
  its own. `MeshPickingSettings { require_markers: true }` with `MeshPickingCamera` and
  `Pickable` markers, so the 3D meshes, picked by colliders (Chapter 10), are not picked
  twice. One gate (`PointerGate`) for both views; `drag_box` in `twin2-viz-extras` now
  starts only inside the 3D viewport, since a Shift drag in the schematic cleared the
  selection.
- **Workbench and studio:** `View::Schematic` (with the feature), "Schematic" /
  "Anlagenschema", `SchematicTab` and `fit_schematic_camera` as for the scene,
  `starting_layout(role)` puts the tab beside Trends and Commands (Restore and Reset use
  it; `default_layout`, included in Chapter 2, is unchanged); the round-trip test's
  example of an unknown view became "SiteMap", and two tests were added (one per build).
  `twin2-studio` gets `schematic = ["twin2-workbench/schematic"]`; `studio_app` is
  unchanged, the workbench adds the plugin.
- **Program and tests:** `twin2_schematic` (window, `--demo`, `--select`,
  `--warmup-hours`): line 1 at 03:30, the Saw blocked with four parts, the Mill down, the
  Wash selected by a scripted click counted from the frame its drawing exists (counting
  from start-up missed it when loading ran long). Tests: every station and belt drawn,
  only the blade and fan parts; a status change recolors without a new mesh; a belt's
  load rebuilds only its slots; every station type's symbol loads with no approximation;
  a click on a symbol selects its station (pointer events bubble only if `Window` is a
  registered component, so the test registers it in its `MinimalPlugins` world).
  Screenshots: `ch09_twin_schematic.png` (the program) and `ch16_schematic_tab.png` (the
  studio built with `schematic,screenshots`, run with a fresh layout file, at frame 300).
- **Text changed:** Chapter 9's twin section (written), Chapter 8's twin section (the
  relationship instead of shapes on the model's entities, with `rebuild`), Chapter 2 (a
  sentence on viewport cameras sharing textures), Chapter 16 (the note, six crates and
  15,087 lines with 34 tests, the replacement table and the crate table, whose chapter
  numbers still predated decision 40's renumbering and now follow it, the selection
  section with the studio's screenshot, what waiting cost, what it leaves out), the
  preface and README.
- **Checks:** `cargo test` for `twin2-schematic` (5), `twin2-workbench` with and without
  the feature (7 each), `twin2-studio` with and without, `twin2-viz-extras`; clippy
  `-D warnings` for all of them with and without the feature; `cargo fmt --check`;
  `run_examples.py --volume 3 --package twin2-schematic --tests` (window and tests pass);
  `build_book.py check`.

### 12 November 2026: decision 42, Volume 3, Chapter 9 without Vello

The author's direction: `bevy_vello` shows no sign of work toward Bevy 0.20 (last push 21
August, 0.14.0 on Bevy 0.19 and Vello 0.9; checked again at 14:14 UTC: no commit, pull
request or branch for 0.20), so write the parts that waited for it as if Vello will not be
available before publishing, and keep notes that they are reconsidered if a compatible
release comes. Recorded as decision 42 (Section 2), with the notes in Sections 1, 2.1
(decision 3), 5.1, 5.4, 6.2, 9.5, 9.7, 10, 10.1, 10.2 and Appendix B.

- **Chapter 9 became *Symbols and Annotations*** (`09-symbols-and-annotations.md`; the
  sketch `09-vector-scenes-with-vello.md` is gone), written in full: 6,056 words of
  prose with its twin section. Crate `ch09-symbols` (2,204 lines with programs and tests): `svg` (an asset
  loader of its own over `usvg` 0.50.0, released 11 November, without default features
  and with the book's font, Fira Mono, compiled in; lyon's tessellator through
  `bevy_prototype_lyon`'s `tess`; groups named `part-*` become parts centered on their
  bounding box; dashes cut by tiny-skia's `Path::dash`; gradients drawn as the average of
  their stops, filters, clip paths, masks, blend modes and images reported;
  `monochrome`; `Symbol` spawns the meshes with a material each and again on
  `AssetEvent::Modified`), `text` (`OutlineText`: a one-line SVG document laid out by
  usvg and tessellated; `SharpText`: `Text2d` at the font size times a power-of-two zoom
  level, scaled down), `annotate` (dimension lines, leaders, a UI legend, a scale bar),
  `raster` (`resvg` 0.50.0 into a straight-alpha image, `RasterSymbol`). Six symbols drawn
  for the book (saw, mill, drill, wash, inspect, and a tank with two gradients and a drop
  shadow).
- **What the sources showed.** Bevy 0.20's `update_text2d_layout` takes the scale factor
  from `Camera::target_scaling_factor`, never the projection, so `Text2d` blurs under a
  zoomed camera; `FontAtlasKey` includes the font size's bits, so every size is an atlas
  of its own. usvg keeps every `<g>` with its `id`, converts paint servers to user
  coordinates, and applies font variations only from `font-variation-settings` (Mona
  Sans' variable font would come out ExtraLight, hence Fira Mono). `bevy_vello` 0.14.0
  renders every scene, sorted by `z` among themselves, into one image drawn by a single
  `Mesh2d` quad with `VelloCanvasMaterial`, and picks by `Aabb`: decision 3's layering
  question has its answer, and Vello's drawings could not have interleaved with lyon's
  one by one.
- **Programs.** `ch09_symbol_costs` (headless): at tolerance 0.02 the symbols have 179
  to 724 vertices and tessellate in 8 to 27 µs, parse in 10 to 20 µs; resvg at 64, 256
  and 1024 pixels takes 0.04 to 0.19, 0.20 to 2.2 and 2.3 to 34 ms (the tank's blur) and
  16, 256 and 4,096 KiB; outline labels of 4, 20 and 39 characters cost 143, 1,028 and
  2,171 vertices and 0.03, 0.19 and 0.68 ms. `ch09_symbol_sheet` (window): two cameras on
  one world, the right one at 4x (`ZoomTarget`): the mesh saw crisp, the 64-pixel image
  and `Text2d` blurred, `SharpText` and outlines sharp; at 1x the three labels look alike.
  `ch09_annotated_line` (window, `--demo`): Chapter 8's line with monochrome symbols
  (red while down), the saw's blade and the washer's fan turning while running,
  dimensions in meters at 50 units to the meter, two leaders, legend and scale bar; the
  demo's click on the washer's symbol bubbles up and selects the Wash. Hot reloading
  checked by hand (`Reloaded symbols/saw.svg`, twice).
- **Tests** (six): a named group becomes a part around its pivot; gradients and filters
  are reported; monochrome symbols are white; text in a symbol becomes outlines (one path
  more than without the font); outline labels grow and anchor left; a symbol entity gets
  its meshes as children.
- **Text changed:** Chapter 8 (its opening, goals, the table of five ways, "Shapes and
  symbols: a division of labor", the twin section, when not to use lyon); Chapter 16 (the
  note, the replacement table, the selection section, what waiting cost; the schematic is
  not built yet); Part II's introduction, the preface, the volume's README; Volume 1's
  Appendix E, whose sentence on Volume 3's schematic named Vello (Volume 1 rebuilt).
- **The twin's schematic** followed the same day (the entry above).
- **Checks:** `run_examples.py --volume 3 --only ch09 --package ch09-symbols --tests`
  (three programs, six tests, pass); `cargo clippy -D warnings` clean (one
  `type_complexity` allowed); `cargo fmt --check`; `build_book.py check`.

### 12 November 2026: Volume 3, Chapter 8, shapes as entities

Written in full, two days after `bevy_prototype_lyon` 0.18.0, with `bevy_vector_shapes`
0.14.0 (12 October): crate `ch08-shapes` (`src/line.rs`, a scripted line of five
stations, four conveyors, a rework loop and five light barriers; `src/schematic.rs`, the
line as lyon shapes on the model's own entities), three programs and four tests. 4,426
words.

- **What the sketch's open questions found, in the 0.18.0 source.** `ShapeBuilder::with(&g)
  .fill(..).stroke(..).build()` returns `Shape` (path, `Option<Fill>`, `Option<Stroke>`),
  which requires `Mesh2d`, `MeshMaterial2d<ColorMaterial>` (one shared white material,
  a `uuid_handle`), `Transform` and `Visibility`. `ShapePlugin`'s one system,
  `mesh_shapes_system` in `PostUpdate` (set `BuildShapes`, after transform propagation,
  before asset events), tessellates every `Changed<Shape>` and replaces its `Mesh2d`
  with a new mesh, the fill's and stroke's colors as vertex colors. So **a recolor
  through the `Shape` re-tessellates**, and Bevy's `ColorMaterial` multiplies its color by
  the vertex colors, so a white shape with a material of its own recolors without it.
  Mesh picking's ray cast filter includes `Mesh2d`: lyon's shapes are pickable with
  `MeshPickingPlugin`, which a scripted click confirmed. Strokes have no width in
  pixels: the chapter re-tessellates on zoom (`StrokeWidths::Pixels`). `ColorMaterial`
  blends by default, so every shape is in the transparent 2D phase, sorted by `z`. A
  hidden shape is not picked (`RayCastVisibility::VisibleInView`), so the conveyors' hit
  areas are transparent strokes 18 px wide. `bevy_vector_shapes` has no picking at all
  (its own instanced pipeline); `ShapeCommands` spawns entity-backed shapes;
  `ThicknessType::Pixels` exists; its arcs run clockwise from up, Bevy's gizmo arcs
  counterclockwise from +Y.
- **Programs.** `ch08_line_schematic` (window, `--demo`: a scripted click selects the
  Wash, the pointer rests on the rework loop 6 px beside its line, inside the hit area;
  the panel counts shapes tessellated per frame: 40 at the start, then 0 or 1).
  `ch08_gauges` (window): five gauges, buffer bars and an alarm ring with the painter,
  the same with gizmos. `ch08_tessellation` (headless): vertices, triangles and time at
  tolerances 1, 0.1 and 0.01 (circle r 100: 24, 76, 236 vertices; the station: 50, 98,
  266; a Bézier stroke: 40, 124, 382; 0.9 to 19.8 µs), and a thousand stations
  recolored every frame: 0.05 ms quiet, 3.88 ms through `Shape` (3.8 µs a station, 2,000
  meshes alive, the old ones freed a frame later), 0.05 ms through materials (repeated:
  3.81 and 3.90 ms).
- **Tests:** a shape is a `Mesh2d` with 98 vertices (32 fill, 66 stroke) in vertex
  colors; a material recolor keeps the mesh, a shape recolor makes a new one; a
  `SlotRow` is six closed subpaths; the schematic is on the model's entities, a queue
  change tessellates one shape, a selection rebuilds the frame and its removal too.
- **Not built: the twin's schematic.** The chapter's twin section describes
  `twin2-schematic` from this chapter's design and says it waits: decision 3 asks how
  Vello layers with Bevy's 2D content before the schematic is designed around both, and
  the lyon-only fallback is the January review's to choose (decision 29). A workbench tab
  for it would also need a new `View` and a second camera fitted like the scene's.
- **Text changed:** Chapter 8 (no more sketch note), Chapter 10's "2D views" (no longer
  "planned"); the preface's status; the volume's README; Chapter 16 (the note,
  the replacement table, the selection section, the waits with lyon's 33 days, what it
  leaves out), as its rule asks.
- **Checks:** `run_examples.py --volume 3 --tests` for `ch08-shapes` (three programs, four
  tests, pass); `cargo clippy -D warnings` clean for the crate (one `type_complexity`
  allowed, as in the twin); `cargo fmt --check`; `build_book.py check`.

### 12 November 2026: Volume 3, Chapter 10's outlines, and the twin's

`bevy_mod_outline` 0.14.0 (7 November) made the outline section possible, the last part
of the chapter. The chapter is now written in full: 8,340 words (the author said on 12
November that chapters may run longer where the material calls for it).

- **The crate, from its 0.14.0 source:** `OutlinePlugin::EXTRUDE_VERTEX` or
  `::JUMP_FLOOD` (a default method is required since 0.13); `OutlineVolume` (`visible`,
  `width` in logical pixels, `colour`), `OutlineStencil` (`Always`, `IfVolume`, `Never`;
  an offset), `OutlineMode` (`ExtrudeFlat`, `ExtrudeReal`, `FloodFlat`),
  `GlobalOutlineMode`, `InheritOutline`, `PropagateOutline` (observers mark later
  children too), `StopPropagateOutline`, `OutlineRenderLayers` (falling back to the
  entity's `RenderLayers`). Outlines are drawn after tone mapping, before FXAA and SMAA,
  with a depth buffer of their own; only stencils hide them. Extrusion pushes vertices in
  clip space along `ATTRIBUTE_OUTLINE_NORMAL`, or the normals without it;
  `generate_outline_normals` groups vertices by exact position and sums their normals
  weighted by the corner's angle. Flat modes put a machine's parts on its plane, so one
  outline goes around the union; jump flood groups items by plane, width and color, with
  `trailing_zeros(next_pow2(px/2 + 1)) + 1` passes over the screen-space bounds (six for
  16 logical px at a scale of 2).
- **Code:** `ch10-selection` gains `bevy_mod_outline` (default features), module
  `outlines` (`outline_of` by `Highlight::strongest`: hover 2 px, selection 4 px, alarm
  5 px; outline, stencil and propagation on `Add<Machine>`; outline normals on
  `CadModelSpawned`, once per shared mesh; `apply_outlines`), `HoverStyle::Outline` (T
  now cycles box, tint, outline; `--outlines`), and the selection boxes stay off with
  outlines. `ch10_select_cell` adds `OutlinePlugin::EXTRUDE_VERTEX` and generates
  outline normals for `--detail`'s housing. New `ch10_outline_modes` (window, `--width`,
  `--no-stencils`, `--along`): the machine three times, extruded along its own normals,
  along generated outline normals, and by jump flood. New `tests/outlines.rs` (three).
- **What the runs showed:** at 3 px the three are alike; at 16 px extrusion along the
  mesh's normals breaks at every edge and leaves pieces beside the stack light, the
  generated normals close it but run thinner along the roof's edge, jump flood is even
  with rounded corners. The cable slot in the housing's back wall gets an outline of its
  own. Without stencils each machine is a solid silhouette. Along the row, a nearer
  machine hides the outline of the one behind. A scratch trial (not kept) with
  `IfVolume` and only the far machine outlined drew its outline across the middle one.
- **The twin:** `twin2-viz-extras` gains the feature `outlines` (default in the crate,
  off in the twin workspace's dependency, as `particles`), module `outlines`
  (`StationOutlinesPlugin`: the same rule, outline normals for every mesh below a station,
  boxes and lamps included), and in `highlight` a `Level`, `Highlight::strongest` and a
  resource `HighlightStyle` that turns `draw_frames` off. `twin2_view -- --outlines`;
  `twin2-studio` gets a feature `outlines`, off by default, so the measured build and
  Chapter 16's screenshots are unchanged; `studio_app` adds a plugin `Outlines`, as it
  does `Flows`. New `tests/outlines.rs` in `twin2-viz-extras` (two: the rule, and on line
  1's models every mesh below a station gets outline normals and only the selected Mill
  shows an outline). Screenshots of `twin2_view --outlines` in both looks (not in the
  book): the warm start's unacknowledged alarms on the Saw and the Mill make the
  selected Mill's outline red, the precedence at work; Chapter 10 says so. The linker's
  `__eh_frame` warning now appears for `twin2_view` too (harmless). Public API
  additions only; decisions-in-the-loop does not depend on these crates yet.
- **Text changed:** Chapter 10 (no more partial note; the opening, the goals, the outline
  section with five subsections and three screenshots, the walkthrough, the twin section,
  when not to use, two pitfalls, the summary); Chapter 16 (the outlines' row and wait,
  thirty days, the selection section, the crate table and totals: 12,583 lines and 27
  tests; the piece-by-piece table keeps 26 October's counts until the revision); the
  preface and README.
- **Checks:** `run_examples.py --volume 3 --tests` for `ch10-selection`, `twin2-viz-extras`
  and `twin2-studio` (all pass); clippy `-D warnings` for `twin2-viz-extras` with and
  without its features and for `twin2-studio` with and without `outlines`; `cargo fmt
  --check` in both workspaces; `build_book.py check`.

### 12 November 2026: rfd 0.18, and Chapter 12's particle budget on a quiet machine

- **`rfd` 0.18.0** in `ch02-workbench` and `twin2-workbench` (was 0.17.2): no API change
  for the book's calls, and on macOS the fix for `set_directory` ignored next to
  `set_file_name`, which the twin's "Save Scenario As" uses. The lock files changed in
  `rfd` and one new `objc2-uniform-type-identifiers` 0.3.2. Chapter 2 includes the
  manifest, so its listing shows 0.18.0. Tests pass (Chapter 2's six, the workbench's
  six) and Chapter 2's programs run.
- **`ch12_particle_budget`**, left on 2 November for an idle machine, ran five times at
  load averages of 4 to 11 (another session's build had just ended): 1 million particles
  at 7.24 to 7.30 ms (the book 7.18), 2 million at 12.56 to 12.71 (12.25), 4 million at
  24.40 to 24.92 (23.62), the run 9.2 to 9.8 s (9.1); one run had a disturbed level (10.18
  ms at 1 million). Chapter 12's table is now the fourth run, on the release, and "each
  million adds about 5.5 ms" became 5.8; "somewhat under 3 million" in 16.7 ms still
  holds.

### 12 November 2026: readiness checked

The crates of the chapters not yet written, and of the written chapters that wait for a
release or run on a fallback or a pinned commit, were checked again at about 12:45 UTC
with Appendix B's method: crates.io for the 153 crates of Appendix A, and for the
crates without a 0.20 release, commits, pull requests and issues since 15:45 UTC on 2
November (the last readiness check). Also checked: Bevy's releases and pull request
#26306, esp32sim's main (CPENABLE) and issues, esp-hal's releases, `espflash` and
`esp-generate`.

- **Result: one chapter and one section are ready, with their twin pieces.**
  `bevy_prototype_lyon` 0.18.0 (10 November, 15:01 UTC; the owner's #300, "Upgrade to
  Bevy 0.20", merged the same day, on Bevy ^0.20.0) is lyon's release for Bevy 0.20:
  Volume 3, Chapter 8 can be written, with the lyon half of the twin's schematic.
  `bevy_mod_outline` 0.14.0 (7 November, 10:55 UTC; the owner's port #81, merged that
  morning, on Bevy ^0.20.1, after 0.13.1 of 6 November with two fixes for 0.19) is the
  outlines' release: Chapter 10's outline section, `ch10_outline_modes`, and the twin's
  outlines can be written. Chapter 9 still waits for Vello. The work follows in the
  entries above.
- **Released, used by the book:** `rfd` 0.18.0 (7 November): no API change for the
  book's calls, MSRV 1.92, and on macOS a fix for dialogs that ignored `set_directory`
  when `set_file_name` was set too, as the twin's "Save Scenario As" sets both; taken
  (the entry above). `rerun` 0.42.0 (4 November), 0.43.0 and 0.43.1 (11 November): like
  0.41.0, they need Rust 1.98, above Volume 2's `rust-version` 1.97.1, so Chapter 17
  stays on 0.40.0. `cargo-zigbuild` 0.24.1 (4 November): Volume 2, Chapter 16 names no
  version.
- **Released, in no chapter:** `bevy_framepace` 0.23.0 (5 November, Bevy 0.20, a
  contributor's #81); Volume 1's Appendix E, a snapshot, is refreshed at Volume 2's
  cutoff. `bevy_editor_cam` 0.10.6 (10 November), still on Bevy 0.19 (upstreamed into
  Bevy 0.20).
- **Copper:** `cu29` 1.3.2 (8 November) and 1.2.6, but `cu-bevymon` is still 1.3.0 on
  Bevy 0.19, and master has no 0.20 work, so Volume 2, Chapter 18's Copper section still
  waits.
- **Hanabi:** a contributor opened #586 on 4 November, "Fix PropertyBindGroupKey not
  including bound textures": it adds the bound images' `AssetId`s to the key, which
  fixes the first half of the second finding of
  [`hanabi-upstream.md`](hanabi-upstream.md) (two effects with one layout draw each
  other's images), found independently. The second half, an image replaced by one of
  another size and never rebound, keeps its id and is not fixed by it. Not merged, no
  review. The draft there now says so; whether to file the rest, or to comment on #586,
  is the author's call. Main has no commit after 0.20.0.
- **esp32sim:** main moved from `9fdeb323` to `a57c5e0a` (esptool through the ROM's
  UART download mode for the S3, C3, C6, classic ESP32 and P4; CCOUNT restarted on a CPU
  reset, #323; new boards; BLE and NAT work for the web page). CPENABLE still resets to 0
  (`xtensa-lx7/src/state.rs`), so `enable_fpu` stays. Another user opened #349 on 9
  November, "esp32s3 (and esp32) CPENABLE should not reset to 0", with an esp-rtos
  firmware that faults in an interrupt handler's `rur.fcr`: item 5 of #280 is tracked
  upstream again, without the author's doing, and there is no reply yet. No release
  after 0.3.0, so the workspace stays at `f1b5c5d5`; the S31 bring-up (#320) is still
  open.
- **Activity, not released:** `bevy_behave` #24 (a contributor's port to Bevy 0.20, 7
  November, with issue #23). `bevy_svg` #67 open. Avian merged #1101 (CCD skips disabled
  colliders), not released; new issues #1100 to #1104, none about what the books use.
  `bevy_egui` issues #513 and #514; #512 still open. Copper: design pull requests, a
  dependency fix.
- **Unchanged:** `bevy_obj`, `bevy_stl`, Vello (no push since 21 August), `big_space`
  (#83), `bevy_slippy_tiles`, `vleue_navigator`, `bevy_mod_openxr`, `seldom_state`,
  `egui_dock`, `egui-snarl`, renet, `ros2-client`. Bevy's newest release is 0.20.1, and
  #26306 is open at `1d8c5af`, with no review, milestone or update since 25 October, so
  Volume 3, Chapter 14 stays as it is. esp-hal's newest is 1.2.2, so Chapter 14's
  `flush` stays; `espflash` 4.7.0 and `esp-generate` 2.0.0, as on 2 November.
- **Changed in the plan:** Appendix A.1, A.2 and A.3 (the rows above), Sections 1, 5.1,
  5.2, 10, 10.1 and 10.2.

### 2 November 2026: Hanabi's release, Chapter 12 on it, and the twin's particles

`bevy_hanabi` 0.20.0 was released on 1 November (18:11 UTC): one commit on main,
`738b353d`, after `d277555d`, the commit Volume 3, Chapter 12 had pinned since 25
October.

- **What the release changes for the book:** nothing in code. The commit sets the
  version and the changelog's date, updates the README's links and fixes documentation
  links in `src/graph/expr.rs`, `src/lib.rs` and `src/modifier/kill.rs`; the package on
  crates.io has the pin's `src` but for those doc comments, shaders included. Both of
  the chapter's own findings are in the release, unchanged (the swizzle in
  `src/graph/expr.rs`, `PropertyBindGroupKey` without images); the drafts in
  [`hanabi-upstream.md`](hanabi-upstream.md) now name 0.20.0, at the same line numbers,
  and are still not filed.
- **Code:** `ch12-flow-particles` depends on `bevy_hanabi = "0.20.0"` (feature `2d`),
  with a shorter manifest comment; `Cargo.lock` changed in that package's entry only,
  with the same dependencies.
- **Runs:** the 11 tests pass; `ch12_cleanroom_report` prints the chapter's lines but
  the solver's time (148 ms, the book 147); `run_examples.py --package
  ch12-flow-particles --tests` passes all five. The streaklines screenshot is the
  book's to the pixel (nothing random in it); the cylinder's flow and its Euler steps
  differ from the book's in 1.1 % of pixels, the clean room in 7.0 % (a channel off by
  more than 8 of 255, a measure other than 25 October's; random particles), with the
  same panel but for the solver's time and "GPU effects: 4 of 4 ready". The book's
  images stay. `ch12_particle_budget` ran twice while other sessions' builds and a
  training program kept the machine busy (load averages to 80, the GPU 86 to 97 %
  utilized): 1 million particles at 11.35 ms a frame (the book 7.18), 4 million at
  40.70 ms (23.62), the run 19.1 s (9.1). Not comparable; since the release's shaders
  and code are the pin's, the chapter's table stays, and the run is to be repeated on an
  idle machine.
- **Text changed:** Chapter 12 ("Hanabi at the pinned commit" became "Hanabi 0.20";
  the modifier catalog, the twin section and two pitfalls lost "at the pinned commit";
  the summary's last item; the fifth exercise); the preface and the volume's README.
- **The twin's particles** (Section 9.7), the piece that waited for the release: module
  `flows` of `twin2-viz-extras` (386 lines), behind a feature `particles`. It is a
  default feature of the crate, so that its example runs as printed; the twin
  workspace's dependency turns it off, and `twin2-studio` passes it on with a
  `particles` of its own, off by default, so the build Chapter 16 measures is unchanged
  (`cargo tree`: no Hanabi). The view configuration got `[flows]` by station type: a
  kind, a point of the model file, and the station's signals by suffix. Line 1's view
  has coolant at the Mill, 10 mm below the spindle and 0.22 m above the table, scaled by
  `mill.spindle_speed`, and vapor from the Wash station's stack, scaled by
  `wash.tank_temp` between 25 and 60 °C. Two effect assets, one instance per station as
  a child of its look; a driver that sets the spawn rate, the start speed and `active`
  from the readings, in steps of 5 %, and stops a flow whose reading is missing or not
  good; Hanabi's clock at the inverse of the line's speed, since the twin speeds up the
  virtual clock that Hanabi's runs on; and a label, "Flows: illustrative, not computed",
  with the effects' status. The label is on the 3D view's camera (`UiTargetCamera`), so
  that in `twin2-studio` it is in the scene tab: on the default UI camera, the
  workbench's, the dock covered it. `models::standing_offset` now places both the
  models and the flows. New: `examples/twin2_flows.rs` (`--at STATION`) and
  `tests/flows.rs` (three tests: the view file, the strength rule, and a headless
  simulated hour in which the coolant runs exactly while `mill.busy` reads true; the
  app adds Hanabi's assets and clock, not its plugin, which needs a GPU). Chapter 7
  includes the view file's new `view` anchor, so its listing is unchanged.
- **Runs:** the crate's seven tests pass. Screenshots of `twin2_flows` at the Mill (the
  engineering look) and at the Wash (the presentation) show the jet and the plume and
  "2 of 2 effects ready"; `twin2-studio --features particles` runs, with the vapor in
  the scene tab and the label in its corner. Clippy is clean for
  `twin2-viz-extras` (all targets) and `twin2-studio --features particles`, and so is
  `cargo fmt --check`. The linker warns once, for `twin2_flows` only (`__eh_frame
  section too large`, compact unwind tables), which is harmless; `twin2_view` does not
  get it.
- **Text changed:** Chapter 12's twin section (the piece as built, with the view file's
  flows, `strength` and `wall_clock`); Chapter 16 (the note, the replacement table, "two
  pieces wait", the waits with Hanabi's 24 days, the rule on optional pieces, what it
  leaves out), as decision 39 asks; Chapter 7's include.
- **Changed in the plan:** Sections 1, 5.2, 9.7, 10, 10.1 and 10.2, Appendix A.2.
- **Checks:** `run_examples.py --volume 3 --tests` for `ch12-flow-particles`,
  `twin2-viz-extras` and `twin2-studio` (14 programs and test suites, all pass);
  `cargo fmt --check` in the twin workspace; `build_book.py check` (74 files) and `all`
  for Volumes 2 and 3; Chapter 7's generated file is unchanged.

### 2 November 2026: readiness checked

The crates of the chapters not yet written, and of the written chapters that wait for a
release or run on a fallback or a pinned commit, were checked again at about 15:45 UTC
with Appendix B's method: crates.io for the 149 rows of Appendix A, and for the crates
without a 0.20 release, commits, pull requests and issues since 13:00 UTC on 30 October
(the last readiness check). Also checked: Bevy's releases and pull request #26306,
esp32sim's main (CPENABLE), esp-hal's releases, `espflash` and `esp-generate`.

- **Result: one chapter is ready, and one twin piece.** `bevy_hanabi` 0.20.0 (1
  November) is Hanabi's release for Bevy 0.20: Volume 3, Chapter 12 moved off its
  pinned commit, and the twin's particles, which waited for it, were built (the entry
  above). Nothing else became ready to write.
- **Released:** `bevy_renet` 6.0.0 (30 October; #206, a port by Replicon's author,
  merged by the owner) and `bevy_replicon_renet` 0.21.0 (31 October), for Bevy 0.20;
  the book uses renet2 (decision 4), so nothing moves, and Section 5.1 no longer says
  that `bevy_replicon_renet` waits. `bevy_replicon` 0.45.5 (31 October): fixes for
  disabled clients, which neither Chapter 15 nor `twin2-net` has; compatible and not
  taken, as `aeronet` 0.22.0 on 30 October. `bevy_tweening` 0.17.0 (1 November, Bevy
  0.20; Section 5.3, in no chapter). `rmodbus` 0.13.0 (2 November, 00:46 UTC): a
  server's broadcast units default to `[0]` instead of `[0, 255]`, with
  `ModbusFrame::with_broadcast_units`; its features are 0.12.2's, so Volume 2, Chapter
  13's sentence on it holds, and now names 0.13.
- **`bevy_mod_outline`:** its owner opened "Port to Bevy 0.20" (#81) on 31 October, from
  a branch `bevy-0.20`: version 0.14.0 on Bevy 0.20.1, 24 files, not a draft, mergeable,
  no review; master took a fix of `target_format_code` (#82, after #79) the same night.
  An open pull request is not enough (Section 10), so Chapter 10's outline section
  still waits. Its two notes, the capstone's paragraph on outlines and Sections 1, 5.1,
  10.1 and 10.2 say so now; the capstone's "no work since July" was no longer true.
- **Activity, not released:** `bevy_svg` merged gradients (#65) and `PathDescriptor` in
  the prelude (#66) on 1 November and has #67 open; still 0.19 on crates.io.
  `bevy_vello` #224 (default features), no 0.20 work. `bevy_egui` #512 (egui 0.37 and
  text input) and #511, both a contributor's; two old pull requests closed. Copper
  merged #1489 and a Dependabot bump, nothing for Bevy 0.20. esp32sim's main moved from
  `66eb9704` to `9fdeb323` (merges of #278 to #338: the classic ESP32's camera and
  timers, GP-SPI DMA, the C3's Wi-Fi MAC, a hostfwd option); CPENABLE still resets to
  0 (`xtensa-lx7/src/state.rs`), so `enable_fpu` stays; no release after 0.3.0, and the
  workspace stays at `f1b5c5d5`. An S31 bring-up is proposed there (issue #319, pull
  request #320, open), of interest once the book moves to the S31.
- **Unchanged:** `bevy_obj`, `bevy_stl`, lyon, `big_space` (#83), `bevy_slippy_tiles`,
  `vleue_navigator`, `bevy_mod_openxr`, `bevy_framepace`, `seldom_state`,
  `bevy_behave`, `egui_dock`, `egui-snarl`, `ros2-client`, Avian. Bevy's newest
  release is 0.20.1, and #26306 is open at `1d8c5af`, with no review, milestone or
  update since 25 October, so Volume 3, Chapter 14 stays as it is. esp-hal's newest is
  1.2.2, so Chapter 14's `flush` stays (#6587 is fixed on main by #6630, not
  released); `espflash` 4.7.0 and `esp-generate` 2.0.0, as on 30 October.
- **Changed in the plan:** Appendix A.1, A.2 and A.3 (the rows of the crates above),
  Sections 1, 5.1 and 5.2.

### 30 October 2026: readiness checked

The crates of the chapters not yet written, and of the written chapters that wait for a
release or run on a fallback or a pinned commit, were checked again between about 13:00
and 14:00 UTC with Appendix B's method: crates.io for the 155 crates of Appendix A, and
for those without a 0.20 release, commits, pull requests and issues since 07:35 UTC on
27 October (the last readiness check; the entry below compared only the crates the code
uses). Also checked: Bevy's releases and pull request #26306, esp32sim #280 and
esp-rs/esp-hal#6587.

- **Result: nothing became ready to write.** `vleue_navigator` 0.17.0 would have made
  Volume 2, Chapter 12's "vleue_navigator, read from its source" a program, as
  `bevy_obj` and `bevy_fluent` did for their sections, but it cannot join Volume 2's
  workspace (below). Chapter 14 changed in five places: two upstream fixes, a new
  `esp-generate`, and stale image sizes.
- **Released:** `vleue_navigator` 0.17.0 (27 October, 23:58 UTC) for Bevy 0.20 and
  Avian 0.8: 0.16.0's source with the dependencies moved (#149 to #152) and one fix, a
  mesh in `NavMeshUpdateMode::Direct` rebuilt when it moves (#148); the chapter's
  description of it still holds. `aeronet` and `aeronet_replicon` 0.22.0 (29 October,
  22:04 UTC), the latter on `bevy_replicon` 0.45.4; lightyear 0.31.0 requires
  `aeronet_io` ^0.22.0-rc.1, so Volume 3's lock file could take 0.22.0: compatible and
  not taken, and Chapter 15's "a release candidate of `aeronet_io`" stays true of its
  lock file. `bevy_embedded_assets` 0.17.0 (27 October, Bevy 0.20; named only in Volume
  1's Appendix E, a snapshot). `bevy_matchbox` 0.15.0 (29 October, still Bevy 0.19).
  `esp-generate` 2.0.0 (27 October) and `espflash` 4.7.0 (29 October), both in Chapter
  14.
- **`vleue_navigator` and landmass in one lock file:** `vleue_navigator` 0.17.0 (with
  `avian3d`) as a development dependency of `ch12-vehicles` does not resolve.
  `polyanya` 0.18 requires `geo` ^0.33.1, which pins `i_overlay` to 4.5; `landmass`
  0.9.3, through `bevy_landmass` 0.13.0, requires `geo` ^0.31, which pins it to 4.0,
  and no `geo` 0.31 or 0.32 release relaxes that. Cargo keeps one semver-compatible
  version of a crate per lock file, so no crate of Volume 2's workspace can have both.
  landmass's main is still on `geo` 0.31 (Dependabot's #177, for 0.32, open since
  January, would not help). The manifest change was reverted, and the chapter's section
  says why it stays described from the source. A program next to landmass would need a
  workspace of its own, as Volume 3's twin and preview have (decisions 38 and 40): the
  author's call.
- **Chapter 14, the S31:** `espflash` 4.7.0 bundles the S31 bootloader built for 64 KB
  MMU pages (#1093, merged on 20 October), the same file as that pull request's even
  after #1099 rebuilt every bootloader from ESP-IDF 6.1. So the note on the S31 says
  that 4.7.0 has the fix, and Section 2.1 that flashing needs it. No S31 was at hand to
  try it.
- **Chapter 14, the S3's bootloader:** 4.7.0 also rebuilt the S3's. The chapter's
  outputs come from 4.1.0, this Mac's `espflash`, whose bootloader is ESP-IDF
  v5.4.1-426 (4.6.0's is v6.1-beta1-497, 4.7.0's v6.1-829). The serial firmware's
  merged image from 4.1.0 prints the chapter's `ch14_emulated_node` block line for line.
  From 4.7.0 it boots and runs as well, but the node is up at 7192 µs instead of 7145,
  the sensor-fault frame says 17224 µs instead of 17178, part 4 is reported at 12.815 s
  instead of 12.813, and the boot ROM and bootloader print 26 lines instead of 33.
  Chapter 14 never says how to install `espflash` or which version made its outputs, so
  a reader who installs it today gets these lines, not the book's. Left for the author.
  Chapter 19's emulated runs were not tried with 4.7.0.
- **Chapter 14, `esp-generate`:** 2.0.0 changed how templates are written, not what they
  produce: the chapter's command (`--headless -o esp32s3 -o unstable-hal -o embassy -o
  log -o esp-backtrace`) writes the same project as 1.4.0, but for the version in a
  comment in `main.rs`. A sentence after the paragraph on 1.4.0 says so.
- **Chapter 14, esp-rs/esp-hal#6587:** fixed by #6630, merged on 29 October (15:53 UTC)
  by a maintainer, after 1.2.2, the release the firmware pins; no release has the fix
  yet, so the `flush` stays, and the chapter's parenthesis says so. Drop the
  workaround's mention once the firmware moves to a release with it.
- **Chapter 14, the image sizes:** the serial firmware is 133,680 bytes, not 133,392.
  The `node.bin` of 25 October differs from today's build only in 38 bytes of the app
  descriptor (its build time), so the figure has been stale since then at least,
  probably since the `flush` went in on 23 October. Both `App/part. size` lines now
  come from `espflash save-image`, with `--flash-size 8mb` for the board's partition
  (1.61 %).
- **esp32sim:** a maintainer closed #280 on 27 October at 10:21 UTC ("Everything seems
  resolved here"), but its item 5 is not upstream: the core still resets CPENABLE to 0
  (`xtensa-lx7/src/state.rs` on main, at `66eb9704`), so `emu::Esp32s3::enable_fpu`
  stays, and no upstream issue tracks it any more. Answering on #280 or opening an issue
  for CPENABLE alone is the author's call. Main merged the classic ESP32's timer-group
  interrupt lines (#314), its v3.0 silicon revision (#322), LL Privacy for the virtual
  BLE controller (#300) and roadmap milestones (#307); no release after 0.3.0, and the
  workspace stays at `f1b5c5d5`.
- **Activity, not released:** `bevy_egui` #510 (egui 0.37, a contributor's, opened on 30
  October); `egui_dock` issue #352
  (egui 0.37). Copper merged #1553 and #1555 (the logger fixes) and has #1556 open,
  nothing for Bevy 0.20. `ros2-client`: CI and formatting. Avian: issue #1098 (invalid
  contact manifolds between a sphere and a triangle mesh), no reply.
- **Unchanged:** `bevy_obj`, `bevy_stl`, lyon (now `rparrett/bevy_prototype_lyon`, no
  0.20 branch), Vello, `bevy_svg` (its port merged, not released), `bevy_mod_outline`,
  `big_space` (#83), `bevy_slippy_tiles`, `bevy_hanabi` (main at `d277555d`),
  `bevy_mod_openxr`, `bevy_framepace`, `seldom_state`, `bevy_behave`, `egui-snarl`,
  `bevy_renet`. Bevy's newest release is 0.20.1, and #26306 is open at `1d8c5af`, with
  no review, milestone or update since 25 October, so Volume 3, Chapter 14 stays as it
  is.
- **Changed in the plan:** Appendix A.2 and A.3 (seven rows), Sections 2.1, 5, 10 and
  10.2. **Checks:** `build_book.py check` on Chapters 12 and 14, and `all --volume 2`.

### 29 October 2026: Bevy 0.20.1, and the used crates' new releases

At the author's request, the three volumes moved to Bevy 0.20.1, released on 28 October,
and every crate the code uses directly (the direct dependencies of the five workspaces,
from `cargo metadata`) was compared with its newest release on crates.io.

- **What 0.20.1 changes:** nine changes since 0.20.0: `ruzstd` 0.9 (#25753),
  `bevy_utils`'s `serde` without default features (#26108), a shader size in
  `UninitBufferVec` with `scalar-math` (#26090), `ReflectDefault` for `Option<T>`
  (#26050), orphaned entity ids in the ancestor traversal of
  `StaticTransformOptimizations` (#25419), `par_iter_many_unique` in O(n) (#26135),
  wgsl-analyzer metadata (#26254), a clippy allow in `bsn` (#26204) and fog volumes near
  the camera (#25336). The book uses none of them (Chapter 17's zstd is MCAP's), and no
  output changed because of it: Volume 2's entity ids (Chapters 3 and 8) are the same to
  the last line, and so are Volume 1, Chapter 28's dependency counts (57, 111, 405, 420).
- **Manifests and lock files:** every `bevy` and `bevy_ecs` requirement says `0.20.1`:
  Volume 1's workspace, `ecs-standalone` and `slim-headless`; Volume 2's workspace,
  `ch16-raspberry-pi` and ten `twin2-*` crates; Volume 3's workspace; the twin workspace,
  `twin2-net` and `twin2-commands`. `cargo update -p bevy` moved the `=0.20.1` family
  and `ruzstd` 0.9.1. Unchanged: the preview workspace (Bevy from #26306), the firmware
  (no Bevy), the export, and the crates whose own version is 0.20.0 (`bevy_obj`,
  `bevy_ecs_tilemap`, `bevy-tokio-tasks`, `rumqttd`, `esp-backtrace`). The tag
  `volume-2-twin-0.1.0` keeps `^0.20.0`, which the twin workspace's lock resolves to
  0.20.1, so no new tag.
- **Compatible releases, taken:** `bevy_enhanced_input` 0.27.2 (Volume 3, Chapter 5 and
  `twin2-workbench`; the initialization panic of 27 October's entry), `bevy_replicon`
  0.45.4 (Chapter 15 and `twin2-net`), `zenoh` 1.10.2 (Volume 2, Chapter 18), `parquet`
  and `arrow` 60.1.0 (Chapter 17), `tokio` 1.54 (1.54.1); in the lock files also `ron`
  0.12.3, `serde_json` 1.0.154, `ureq` 3.5.0, `uuid` 1.29.0, `atoi` 3.1.1, `rustls`
  0.23.46 and `webpki-roots` 1.0.11. Volume 2's resolver is still limited to Rust 1.95 by
  the firmware logic crates' `rust-version`.
- **Not taken:** `rerun` 0.41.0 (28 October) needs Rust 1.98, above Volume 2's
  `rust-version` 1.97.1, and Chapter 17 has readers install the matching viewer (0.40);
  it is still on `arrow` ^58.3. `ros2-client` 0.12.1 (26 October): Chapter 18 stays on
  0.11.1. The egui 0.37 family (`egui_plot` 0.38, `egui_tiles` 0.18, `egui_table` 0.11,
  `egui_extras` and `egui_kittest` 0.37): `bevy_egui` 0.43.1 is on egui 0.36, and the
  0.43.2 on its main since 25 October is not published. `fluent` 0.17 and
  `fluent-langneg` 0.14: `bevy_fluent` 0.16 is on `fluent` 0.16.1. `shlex` 2.0.1:
  `bevy_console` 0.19 requires ^1.3, and Volume 3, Chapter 6 splits lines as the console
  does. `mlua` 0.12.2: reached only through `bevy_mod_scripting` 0.23, which is on 0.11.
  The firmware's `trouble-host` 0.8.0 and `bt-hci` 0.11.0: pinned exactly with
  `esp-radio` 1.0.0-beta.1.
- **Chapter 15's entity ids moved:** Replicon 0.45.4's server plugin registers six
  observers where 0.45.2 registered four, and observers are entities, so every entity of
  `ch15_mirror` is two higher on both sides (the line is `90v0` on the server, `88v0` on
  the client), on every run. Its three output blocks are re-captured from one run.
- **Text:** Volume 1's preface, Chapter 1 (0.20 in its patch release 0.20.1), Chapter 3's
  panic path and Chapter 17's `rpc.discover` version (both re-captured), Chapter 10's note
  on `bevy_state` (0.20.1's source is the same), the manifests in Chapter 28 and Appendix
  D, Appendix G's links (docs.rs and the v0.20.1 examples, both checked), `OUTLINE.md`;
  Volume 2, Chapter 18 (`zenoh` 1.10.2), and Chapters 16 and 17 through their included
  manifests; Volume 3, Chapter 14 (three places and the workspaces diagram) and Chapter
  15 (`bevy_replicon` 0.45.4, the ids); `tools/AUTHORING.md`'s paths and links, and the
  colophon in `tools/pdf_build.py`. Volume 1's Appendix E stays the snapshot of 22
  October, and Volume 2, Chapter 5's panic path names `bevy-tokio-tasks`, which did not
  change.
- **Checks:** `run_examples.py --tests`, volume by volume with `CARGO_INCREMENTAL=0`:
  Volume 1, 61 passed (19 min); Volume 2, 117 (1 h 36 min); Volume 3, 80 with the twin
  and the preview (1 h 19 min); none failed. No warning from the course's code; the
  packages that depend on `bevy_mod_scripting` show Cargo's future-incompatibility notice
  for `proc-macro-error2` 2.0.1 (under `mlua_derive` 0.11), which this update did not
  bring and `-D warnings` does not turn into an error. Quoted outputs against fresh runs:
  Volume 1, Chapters 3, 15, 17 and 28; Volume 2, Chapters 3, 8, 17, 18 and 20; Volume 3,
  Chapters 5, 15 and 16: the same except wall times and, in Chapter 18's Zenoh run,
  millisecond timings, the port and sampled positions, which the chapter says vary.
  Chapter 20's `twin2-compare modes` (26 minutes) gives the same figures, intervals and
  verdicts; physical runs took 203 s against 198. `build_book.py md`, `readme` and
  `check` (74 files, no errors).
- **Chapter 15's trials against the committed build:** the committed workspace (Bevy
  0.20.0, Replicon 0.45.2, the old lock), built in the scratch folder, run alternately
  with the new one, three times each on an idle machine. `ch15_stack_trial`: lightyear at
  speed 10 replicated 46.2 to 50.8 times a second with the old build and 47.2 to 49.4
  with the new; Replicon's bytes were the same; lightyear's replies before the change
  were 5 to 7 of 10 with the old build, 5 to 10 with the new. The update changes none of
  it, but neither build reproduces the chapter's "52 to 57 updates a second over several
  runs" and "eight to ten in every run" today (the figures of 22 October's entry on
  decision 4); left for the author. The line server's demo moves by 0.1 s from run to
  run in both builds, and the new one also gives the chapter's times.
- **Upstream, unchanged:** `bevy_hanabi` (main at `d277555d`, no 0.20 release), esp32sim
  (0.3.0), #26306 (open at `1d8c5af`).
- **Changed in the plan:** Appendix A.1 (`bevy_replicon`), A.3 (`zenoh`, `parquet`,
  `rerun`) and B.

### 27 October 2026: the Pi 4 on trixie, Chapters 15 and 16 again

For decision 41 the author chose an in-place upgrade of the Pi 4 over a fresh card, and
asked for Raspberry Pi Connect and password-free `sudo` afterwards.

- **The upgrade:** Raspberry Pi supports only a clean install; an engineer's forum post
  ("Upgrading a bookworm image to trixie", forums.raspberrypi.com, topic 392376, 2
  October 2025) gives the steps, run as a transient systemd service with a log, so that
  a dropped SSH session could not stop it: bookworm brought up to date, the sources
  changed to trixie, `raspberrypi-ui-mods` purged, the post's `full-upgrade` (1,360
  upgraded, 427 new, 294 removed, 1,588 MB), then `rpd-wayland-all rpd-x-all`. That
  last step stopped at a conffile prompt with no terminal
  (`/etc/xdg/autostart/xcompmgr.desktop`, written by the bookworm image's script, now
  in `rpd-x-core`; the package's version starts `/usr/bin/cmstart`, the old one a
  bookworm `raspi-config` script): `dpkg --configure -a --force-confnew`, after which
  `dpkg --audit` was clean. One transient `systemctl` error (`libcrypto.so.3`) during
  the OpenSSL switch, without consequence. About 50 minutes in all. Before it,
  `/etc`, `/boot/firmware`, the home directory and the package list were copied to
  the Mac (the session's scratch folder).
- **After the reboot** (the first boot took several minutes, the next 16.6 s): Debian
  13.7, kernel 6.18.50, glibc 2.41, Mesa 26.2.2, no failed units, Wi-Fi, SSH, the
  labwc desktop with autologin, I²C and SPI still on. Password-free `sudo` needed no
  repair: `raspberrypi-sys-mods` moves `010_pi-nopasswd` aside while it unpacks and
  back when it configures, which is why `sudo` asked for a password mid-upgrade.
  The 6.12.96 kernel and a few packages remain for `apt autoremove`.
- **Raspberry Pi Connect:** `rpi-connect` 2.14.0 came with the bookworm image and was
  already signed in to a Raspberry Pi ID; `rpi-connect on`, and lingering for `ludic`,
  so that the remote shell does not need a desktop login. `rpi-connect doctor`: all
  checks pass, screen sharing and the remote shell allowed.
- **Chapter 15:** `--measure` again, ten runs (half with `ssh -tt`): 2.23 to 2.32 ms per
  day, 0.60 ms per frame, the same as on bookworm; a run a minute after boot, still
  busy, was 2.40 and 0.63 and is left out. The chapter's output block and its sentence
  now say trixie; the binary is still the one built in `rust:1.99.1-bookworm`.
- **Chapter 16:** the I²C messages are unchanged (`EIO: I/O error`, `No such file or
  directory (os error 2)`), and so is `ch16_can` without a HAT; on `vcan0` the values
  are the same and the median 45 us. Kernel 6.18 reports `GPIO2` and `GPIO3` as used,
  with I²C on, with an empty consumer, which `--list` printed as `used by `; it now
  prints `used` (anchor `list_lines`, which the chapter shows). The `--list` part of
  the GPIO box is filled: "Lines by name" shows the output and a paragraph, and the box
  keeps the wired parts. The panel benchmark on the headless output: Panel2d 16.5 ms
  (0/300 late) as before, Scene3d 31 and 54 ms in two runs, still not for the box.
- **Checks:** `cargo fmt --check`; clippy on `ch16-raspberry-pi --examples` in the arm64
  container (none); `build_book.py check` (74 files, no errors) and `all --volume 2`.
  Chapter 20 is unchanged.
- **Afterwards, the Pi dropped off the Wi-Fi** (no ping, no SSH, Connect refused) until
  the author power-cycled it, about 20 minutes after the upgrade's reboot. The cause is
  unknown: trixie's `raspberrypi-sys-mods` keeps the journal in RAM
  (`40-rpi-volatile-storage.conf`, `Storage=volatile`), so that boot's logs were lost.
  The Pi now keeps them (`/etc/systemd/journald.conf.d/50-persistent-storage.conf`,
  `SystemMaxUse=200M`), and Wi-Fi power saving, which the driver had on, is off for the
  FRITZ!Box connection (`802-11-wireless.powersave 2`), a common cause of a Pi falling
  off the Wi-Fi. Chapter 16's paragraph on SD cards said that keeping logs in RAM is an
  option; on trixie it is the default, and the paragraph now says so and what it costs.
- **Changed in the plan:** Section 10.2's rows for Chapters 15 and 16.

### 27 October 2026: decision 41, the Pi examples on a Pi 4 with trixie

After the Pi 4 runs of Chapters 15 and 16, the author decided that a Pi 4 is enough:
the Raspberry Pi examples run on a Pi 4 with Raspberry Pi OS trixie, and no Pi 5 is
needed (decision 41, Section 2).

- **Text changed:** Volume 2, Chapter 16's four Draft boxes ask for a Pi 4 with trixie:
  the Pi 5 dropped from the GPIO and I²C box, the panel benchmark's (two pairs of
  lines instead of four) and the edge twin's; the CAN box names the Pi 4. The chapter's
  comparisons with the Pi 5 (RP1, VideoCore VII, PCIe, the module parameter of both pin
  controllers) stay, since readers may have either board. Chapter 15 says bookworm,
  where it was measured; it is measured again once the Pi runs trixie.
- **Not yet:** the author's Pi 4 still runs bookworm (Raspberry Pi OS of 19 November
  2024); how it gets trixie is the author's choice.
- **Checks:** `build_book.py check` and `all --volume 2`. Chapter 20 names no Pi model
  and is unchanged.
- **Changed in the plan:** Section 2 (decision 41, its note under 15, the introduction),
  Section 10.2's rows for Chapters 15 and 16.

### 27 October 2026: Volume 2, Chapter 16 on the Pi 4, without new hardware

After Chapter 15's measurement, the author asked for what can be done for Chapter 16's
four Draft boxes without new hardware, on the same Pi 4 (bookworm, nothing on its pins,
no monitor). The boxes themselves stay open.

- **Builds:** the chapter's own commands, `cargo zigbuild --release --target
  aarch64-unknown-linux-gnu.2.36`: the five slim examples in 25 s, `ch16_panel_bench`
  (`--features panel`) in 1 min 40 s, `twin2-edge` with `twin2-sim-node` in 1 min 12 s.
  Each printed the linker warning the chapter calls harmless. On the Pi, `ldd` lists
  only the C library and `libm` for all eight, as the chapter says of the panel. Copied
  with the `deploy` files of both crates to `~/bevy-book/ch16/`.
- **I²C and SPI on:** `raspi-config nonint do_i2c 0` and `do_spi 0` (the two `dtparam`
  lines uncommented, `i2c-dev` in `/etc/modules`; the old file kept as
  `config.txt.before-i2c-spi`), then a reboot (SSH back after 25 s): `/dev/i2c-1`,
  `/dev/spidev0.0` and `0.1`.
- **`ch16_gpio --list`:** `gpiochip0 [pinctrl-bcm2711]: 58 lines`, `17 GPIO17 input`,
  `27 GPIO27 input`; after SPI, GPIO7 and GPIO8 `used by spi0 CS1` and `CS0`. Raspberry
  Pi OS's `gpiochip4` link exists on the Pi 4 too; gpiocdev lists the chip once.
  `STATUS_LED_G_CLK` (16 characters) overflows the name column of 14; not changed, since
  widening it changes the VM's output in the chapter.
- **`ch16_i2c_sensor` with nothing on the bus** printed
  `I2c(I2CError { err: Errno(5) })`: `real` formatted `sht4x`'s error, which has no
  `Display`, with `{:?}`. Now its I²C variant is shown with the HAL error's `Display`:
  `/dev/i2c-1: EIO: I/O error`; a missing bus stays `No such file or directory (os error
  2)`. The listing (anchor `real`) and the chapter's sentence after the simulated run
  changed.
- **`ch16_can`:** without a HAT, `cannot open can0: No such device (os error 19)`, as in
  the VM. On `vcan0` with `--simulate-drive --for 3`, the VM's values line for line, 33
  frames, and from the kernel's stamp to the program a median of 14 us (the emulated VM:
  1646 us). `vcan0` and the module removed afterwards.
- **`ch16_panel_bench`, not for the box:** labwc runs a headless output (`NOOP-1`,
  1920x1080) without a monitor, and the program ran there through Xwayland. Adapter
  `V3D 4.2.14.0`, driver V3DV Mesa 24.2.8; Bevy disables SSAO
  (`max_storage_textures_per_shader_stage`) and environment-map generation (no compute).
  800x480, two runs: Panel2d 16.44 and 16.45 ms (61 fps, 0/300 late), Scene3d 24.99
  and 25.33 ms (39 to 40 fps, 126 and 134/300 late). 1920x1080: Panel2d 85 ms (12 fps),
  Scene3d 63 ms in one run and 164 ms in another, every frame late; a third run passed
  90 s and was stopped. A virtual output is no display, so the box still needs the
  Touch Display and HDMI.
- **Not done:** everything that needs wiring, a Pi 5, real displays, a CAN HAT, the S3
  at a station or a shift; Mosquitto is not installed (bookworm has 2.0.11, the
  chapter's text 2.0.21 on trixie), pending the author's choice of system.
- **Checks:** `cargo fmt --check`; clippy on `ch16-raspberry-pi --examples` in an arm64
  `rust:1.99.1-bookworm` container (none); `ch16_i2c_sensor --simulated` on the Mac;
  `build_book.py check` (74 files, no errors) and `all --volume 2`. Chapter 20 does not
  use the example and is unchanged.
- **Changed in the plan:** Section 10.2's row for Chapter 16.

### 27 October 2026: Volume 2, Chapter 15's measurement on a Raspberry Pi 4

The author asked whether a Pi 4 could replace the Pi 5 that Chapter 15's Draft box asked
for, and gave access to one on the local Wi-Fi.

- **Why a Pi 4 does:** `--measure` needs no GPU, GPIO or Pi 5 hardware. It runs the
  epidemic without rendering and draws into a byte counter at a fixed 88x26, so the
  byte counts are the same on every machine and only the times change; the Pi 4, the
  slower board, is the stricter case for the drawing budget. Chapter 16's boxes still
  ask for both boards, since the GPIO (RP1) and the GPU differ.
- **The board:** Raspberry Pi 4 Model B Rev 1.5, 4 GB, 1.8 GHz (`ondemand` governor),
  64-bit Raspberry Pi OS bookworm (kernel 6.12.109, glibc 2.36); 30 to 37 °C during the
  runs, never throttled.
- **The build:** the dev profile in `rust:1.99.1-bookworm` on the Mac's Docker (arm64,
  native), `cargo build --locked -p ch15-terminal --example ch15_epidemic_dashboard`,
  3 min 12 s. Bevy's default features need `libasound2-dev`, `libudev-dev`,
  `libwayland-dev` and `libxkbcommon-dev` (the first try stopped at `wayland-client`);
  the Pi has the four runtime libraries. The binary is 2.2 GB with debug info and 117 MB
  after `strip --strip-debug`, which leaves the code as it is; copied to `~/bevy-book/`
  on the Pi. The build's target dir is the Docker volume `ch15-pi4-target` (9.9 GB;
  `ch15-pi4-registry` and `ch15-pi4-git` add 0.5 GB).
- **Results:** ten runs over SSH, five with `ssh -tt` and five without a
  pseudo-terminal: 2.23 to 2.33 ms per day, 0.60 or 0.61 ms per frame, 6.0 ms per
  second at 10 Hz (0.60 % of one core); the runs without a pseudo-terminal were at most
  2 % faster. The byte counts are the laptop's (2870, then 285, at most 1185). The
  laptop the same day, five runs: 0.26 to 0.29 ms per day and 0.07 ms per frame, the
  chapter's numbers.
- **Not done:** a run in a terminal on the Pi itself (no screen or keyboard from here;
  the measurement never writes to the terminal, so it gives the same numbers), and the
  live dashboard over SSH in a real terminal emulator (resizing, the kitty query at
  startup), which the box did not ask for.
- **Text changed:** Volume 2, Chapter 15, the end of "Over SSH and on a Raspberry Pi":
  the Pi 4's output and a paragraph on it; the Draft box removed. Chapter 20 cites
  nothing of it and is unchanged.
- **Checks:** `build_book.py check` (74 files, no errors) and `all --volume 2`.
- **Changed in the plan:** Sections 1 and 10.2 (Chapter 15 ready; three Volume 2
  chapters with Draft boxes).

### 27 October 2026: Volume 2, Chapter 12, mobile robots on a navigation mesh

`bevy_landmass` 0.13.0 was released for Bevy 0.20 on 27 October (00:25 UTC), with
`landmass_rerecast` 0.4.0, a few hours after the Recast crates (`rerecast` 0.5.0 on 26
October, 07:58 UTC; `bevy_rerecast` 0.6.0 and `avian_rerecast` 0.7.0, 15:41 UTC), all
ported and published by `landmass`'s author (#195 merged; rerecast #63 and #70). So
Chapter 12's free-navigation section, a sketch since 22 October, was written, as
Section 10 planned. `vleue_navigator` still has no 0.20 release and is described from
its 0.16.0 source, as the sketch's short comparison.

- **Code** (`ch12-vehicles`): `bevy_rerecast` 0.6.0 (without default features),
  `avian_rerecast` 0.7.0, `bevy_landmass` 0.13.0 and `landmass_rerecast` 0.4.0 as the
  crate's own dependencies; 26 packages added to the lock file, none moved, among them
  `glam` 0.29 and 0.30 next to Bevy's 0.33 (`dodgy_2d` and `landmass` keep their own).
  New `src/amr.rs`: Recast's settings, the request and rebuild with `Obstacle`s,
  the archipelago and agents, `steer` from landmass's desired velocity to the AGVs'
  drive, stops with 15 s at each, pallets, and `finish_builds` for headless runs. In
  `src/hall.rs`, `BLOCKS` (two blocks of shelving inside the loop, which only the
  robots' hall has) and `at`; `hall_amr` in `src/lib.rs`. `ch12_navmesh` (headless):
  the mesh with and without a pallet, AMR1's round trip three ways, two robots for an
  hour. `ch12_mobile_robots` (window, `--pallet`): the mesh, paths and targets drawn
  with `bevy_landmass`'s debug gizmos, a camera steeper than the AGVs' (the blocks hid
  the top aisle); screenshot `ch12_mobile_robots.png`. `tests/mobile_robots.rs`, five
  tests. The twin is unchanged: the robots stay in the chapter's crate.
- **Measured** (M4 Pro): the hall's mesh 39 polygons and 73 vertices, built in 10 to 12
  ms on a thread (44 and 79 with the pallet); AMR1 from P1 to D4 in 28.2 s, back in
  30.9 s; with the pallet from the start 0.2 s and 0.3 s later (0.5 m further), dropped
  on the way 0.4 s later; no field slowed or stopped it for the pallet. Two robots for
  an hour: 79 and 78 stops, 30.6 and 31.3 s a leg; a step 110 to 140 µs (four AGVs in
  the fleet study: 101). A pallet the mesh is not told about: the scanner stops the
  robot 0.24 m before it, and landmass, still reporting `Moving`, steers it into the
  pallet for ever.
- **Found** (nothing reported upstream; the author's call): Recast's defaults are for
  people (climb 0.9 m, with which a pallet does not change the mesh; radius 0.3 m).
  Recast rasterizes surfaces: the closed blocks gave 10 unreachable polygons, 5 on the
  floor inside them and 5 on top (49 instead of 39), now marked no floor by an area
  volume each; clipping the mesh's box below the blocks' tops, tried first, makes the
  clipped columns floor. `landmass_rerecast` removes Recast's mesh from
  `Assets<Navmesh>` once converted, so the counts are taken on `NavmeshReady`. A build
  takes about 10 ms on a thread, in which a headless loop ran about a hundred steps on
  the old mesh, so the headless programs wait for each build. Avian 0.8 sets a new
  collider's `Position` in an on-add hook, so the request needs no physics step first
  (a first version waited for one).
- **Text:** the chapter is complete. The status note removed; the introduction, the
  learning goals and the table of the two kinds; a new section, "Mobile robots on a
  navigation mesh", after "Putting it together" (the sketch stood before "Seeing
  obstacles"; the robots use the scanner and answer `ch12_track_agvs --pallet`), with
  "The hall as Recast sees it", "Building the mesh, and building it again", "Steering a
  differential drive", "A pallet in the robots' way" and "vleue_navigator, read from
  its source"; "When not to use vehicles as bodies", five pitfalls, the summary and a
  sixth exercise (a robot that sees). About 7,630 words of prose (the section 1,870),
  over the 7,000 of `tools/AUTHORING.md`. Also Volume 2's preface and README (Chapters
  1–17 and 19 written).
- **Capstone:** Chapter 20 checked. No `twin2-*` crate changed, so its crate table,
  measurements and walkthrough stand, and the tag `volume-2-twin-0.1.0` needs no
  successor. Its status note, "No piece needs a crate that might miss a Bevy release"
  and "When you cannot afford to follow Bevy" now name only Chapter 18's Copper as
  missing, and Chapter 12's robots as staying in the chapter's crate.
- **Checks:** `run_examples.py --volume 2 --package ch12-vehicles --tests` (5 programs
  and the tests pass); `cargo fmt --check`; `cargo clippy --all-targets` finds nothing
  in `ch12-vehicles` (four older warnings in `twin2-physics`); `build_book.py check`
  and `all --volume 2`.

### 27 October 2026: Volume 3, Chapter 2, bevy_fluent next to the chapter's loader

`bevy_fluent` 0.16.0 was released for Bevy 0.20 on 26 October (12:53 UTC, by a
collaborator, three minutes after merging a contributor's port, #61, open since 12
October), so Chapter 2's localization section, written on 16 October with the fallback
(`fluent-bundle` through a small asset loader), was tried on it, as Section 10 planned.
The trial kept the loader; `bevy_fluent` runs next to it, as `bevy_obj` does in Chapter 7.

- **Code:** `bevy_fluent = "0.16.0"`, `fluent = "0.16.1"` and `fluent_content = "0.0.5"`
  as development dependencies of `ch02-workbench` (the library does not use them), and
  a manifest next to each translation file (`assets/i18n/en/workbench.ftl.ron`,
  `de/workbench.ftl.ron`). `ch02_bevy_fluent` (headless): the translation folder through
  `FluentPlugin` and `LocalizationBuilder` next to the chapter's `Localization`; the
  languages each picks for `de-CH`, `de`, `fr` and `en-XA`, the same German messages, a
  missing message, and requests written as strings. `tests/bevy_fluent.rs`, six tests
  (22 in the crate).
- **Found** (not reported upstream; the author's call): `fluent` 0.16.2, on
  `fluent-bundle` 0.16, is yanked (fluent-rs #384: breaking changes in a patch release;
  0.17.0 replaced it), so `bevy_fluent`'s `fluent = "0.16.0"` resolves to 0.16.1, on
  `fluent-bundle` 0.15.3: a second Fluent in the build (and `fluent-syntax` 0.11.1 next
  to 0.12.0), with its own `FluentArgs`. The bundles are built by the loader and handed
  out behind an `Arc`: isolation marks always on, no transform (no pseudo-localization),
  and no way to make a bundle from a string. A manifest joins its file names to its path
  without the asset source: one loaded from `memory://` read its `.ftl` from the assets
  folder, so no language can be compiled in. `fluent_content`'s string requests split at
  the first dot anywhere (`alarm-high?value=21.5&…` finds nothing; with German decimal
  commas it works). A second `ftl` loader registered after `FluentPlugin` (the
  chapter's) takes the manifests' untyped loads, and `BundleAssetLoader` panics on an
  `unwrap` (`bundle.rs:84`); Bevy catches it and fails the folder. Bevy's `load_folder`
  fails the folder when one file fails: a manifest naming a missing file leaves no text
  in any language, English included. Tests document the last three. Works: `Filtering`
  negotiation (`de-CH` gives `de`, `en`; `de-AT` comes before `de`), hot reloading (an
  edited `.ftl` reloads its resource and every bundle naming it about 0.3 s later; the
  `Localization` must be rebuilt on `AssetEvent::<BundleAsset>::Modified`), and lenient
  parsing of a broken message.
- **Measured:** `bevy_fluent`'s text after 14 to 26 frames of `MinimalPlugins` in three
  headless runs; the chapter's English from the first frame.
- **Decision:** the workbench keeps its loader. `bevy_fluent` would save twenty lines and
  add manifests and regional chains, but cost text in the first frame,
  pseudo-localization, the choice about isolation marks and a failure confined to its
  language, and bring a second Fluent.
- **Text:** Chapter 2's learning goals, the opening of "Fluent without bevy_fluent", a
  new subsection "bevy_fluent next to the loader", a pitfall (no text in any language)
  and a summary bullet; about 8,640 words of prose (7,520 before). Also the preface and
  the README.
- **Capstone:** Chapter 16 checked. The Chapter 2 row of the replacement table and "What
  waiting cost"'s localization bullet now say that the release came after the tool was
  built (eighteen days) and that the tool keeps `fluent-bundle`. `twin2-workbench`
  changed only in a module comment; it has no `bevy_fluent`, so its crate table,
  measurements and walkthrough are unchanged.
- **Checks:** `run_examples.py --volume 3 --package ch02-workbench --tests` (5 programs
  and the tests pass); `cargo fmt --check` in both workspaces; `cargo clippy` finds
  nothing in the new files (the crate's two older warnings, in `scene.rs` and
  `ch02_workbench/menu.rs`, are from before); `build_book.py check` and
  `all --volume 3`.

### 27 October 2026: readiness checked

The crates of the chapters not yet written, and of the written chapters that wait for a
release or run on a fallback or a pinned commit, were checked again at about 07:35 UTC
with Appendix B's method: crates.io for the 152 crates of Appendix A, and for those
without a 0.20 release, commits, pull requests and issues since 11:50 UTC on 26 October.
Also checked: Bevy's pull request #26306, esp32sim #280 and esp-rs/esp-hal#6587.

- **Result: two sections are ready.** `bevy_landmass` 0.13.0 for Volume 2, Chapter 12's
  free navigation, and `bevy_fluent` 0.16.0 for Volume 3, Chapter 2's localization (the
  two entries above). No other chapter changes, and no other written chapter can leave
  its fallback.
- **Released:** `bevy_fluent` 0.16.0 (26 October, 12:53 UTC; a contributor's port, #61,
  merged by a collaborator at 12:50); `bevy_landmass` 0.13.0 and `landmass_rerecast`
  0.4.0 (27 October, 00:25 UTC; #195 merged by the author), on the Recast crates of the
  day before, `rerecast` 0.5.0, `bevy_rerecast` 0.6.0 and `avian_rerecast` 0.7.0 (Avian
  0.8), which were not in Appendix A and are now. Also, compatible and not taken:
  `bevy_enhanced_input` 0.27.2 (26 October, 16:59 UTC: a panic in
  `EnhancedInputPlugin`'s initialization fixed); Volume 3's lock file keeps 0.27.0,
  whose programs run.
- **Activity, not released:** `vleue_navigator`: Dependabot moves to Avian 0.8 (#150,
  #151), main still on Bevy 0.19. `bevy_svg` #65 (gradients) opened. Copper: #1553 and
  #1555 (logger fixes, for issue #1554), master still on Bevy 0.19.1. esp32sim merged
  #258 (an S3 receive DMA restarted at its descriptor base), PSRAM for the classic ESP32
  (#246), BLE scans (#286) and ESP32-P4 boards (#291 to #293), with nothing for
  CPENABLE and no release after 0.3.0.
- **Unchanged:** `bevy_stl`, lyon, Vello, `bevy_mod_outline`, `big_space` (#83),
  `bevy_slippy_tiles`, `bevy_hanabi` (main at `d277555d`), `bevy_mod_openxr` (#212),
  `bevy_framepace` (#81), `seldom_state`, `bevy_behave`, `egui_dock`, `egui-snarl`,
  `bevy_renet` (#206), `bevy_egui`, `ros2-client`, Avian (0.8.0). Bevy is still 0.20.0,
  and #26306 is open at `1d8c5af`, with no review or milestone and no update since 25
  October, so Volume 3, Chapter 14 stays as it is. esp-rs/esp-hal#6587 and esp32sim
  #280 have no reply.
- **Changed in the plan:** Appendix A.1 and A.2 (four crates added), Sections 1, 5.2,
  6.1, 6.2, 9.5 and 10. At the author's request, Section 10.2 was rewritten as the
  status of every chapter on 27 October: ready, or waiting, for what, and what happens
  if it does not come (Volume 2: 18 of 20 ready; Volume 3: 9 of 16).

### 26 October 2026: Volume 3, Chapter 7, bevy_obj next to the chapter's loader

`bevy_obj` 0.20.0 was released on 25 October (the next entry), so Chapter 7's section on
the two mesh crates, written on 19 October from their source, became a program, as
Section 10.1 planned. `bevy_stl` has no release and stays described from its source.

- **Code:** `bevy_obj = "0.20.0"` as a development dependency of
  `ch07-engineering-geometry` (the library does not use it). `ch07_bevy_obj`
  (headless): the fixture as a `Mesh` and as a `WorldAsset` from `bevy_obj`, from a
  `memory://` copy of the samples without their `.meta` files, and as a `CadModel` from
  the chapter's loader; vertices, bounds, labels, materials, and the widest angle between
  a vertex normal and the face of a triangle using it. `ch07_obj_normals` (window,
  1440×600): the fixture with `bevy_obj`'s smooth and flat normals, in frame entities,
  and from the chapter's loader; screenshot `ch07_obj_normals.png`. `tests/bevy_obj.rs`,
  two tests (18 in the crate).
- **Measured:** `bevy_obj` keeps the file's millimeters as meters and Z up, makes 108
  vertices (one per `v` line; the file has no normals or texture coordinates) and smooths
  normals across every edge: up to 54.7 degrees from the faces at the base plate's
  corners, 72.5 on the V-blocks, 48.3 at the pins' rims. With `prefer_flat_normals`, 576
  vertices (three per triangle) and 0 degrees. The chapter's loader: 260 vertices, 0
  degrees on the flat parts, 15.0 on the pins. Labels `#Mesh0` to `#Mesh5` and
  `#Material0` to `#Material2`, the materials numbered in a hash set's order (here the
  file's); `Kd`, `Pr` and `Pm` read as the chapter's loader reads them.
- **Found in Bevy 0.20** (main unchanged on 26 October; no issue found): a typed load
  whose `.meta` file names a loader of another asset type logs two errors ("Expected
  TypeId…", "Requested handle of type …") and leaves the handle in `LoadState::Loading`
  for ever. The early return for `RequestedHandleTypeMismatch` in `load_internal` sends
  no `Failed` event, while a labeled sub-asset's mismatch does. A test documents it, and
  the chapter has a pitfall. Not reported upstream: the author decided so the same day,
  since Bevy's AI policy forbids issues and pull requests written with AI and requires
  disclosing any AI help. **In `bevy_obj`
  0.20.0:** the source of 0.19.0 with new version numbers; its README still shows
  `Scene` and `SceneRoot`, Bevy 0.19's names (0.20's `Scene` is the BSN trait); not
  reported.
- **Text:** Chapter 7's introduction, learning goals, the section (now with
  "bevy_obj next to the chapter's loader" and "bevy_stl, read from its source", and the
  table's `bevy_obj` column at 0.20.0), the pitfalls (one new: a load that never
  finishes) and the summary; about 7,060 words of prose. Also the preface, the README
  and Chapter 16.
- **Capstone:** Chapter 16 checked. Only "What waiting cost" named the crates, and now
  says that `bevy_obj` came after the tool was built and that the tool keeps Chapter 7's
  loaders; `twin2-viz-extras` is unchanged, so its crate table, measurements and
  walkthrough are too.
- **Checks:** `run_examples.py --volume 3 --package ch07-engineering-geometry --tests`
  (7 programs and the tests pass); `cargo fmt --check`; `cargo clippy` finds nothing in
  the new files (the crate's older files have six warnings, and `-D warnings` stops at
  two in `ch04-cameras`, all from before); `build_book.py check` and `all --volume 3`.
- **Not changed:** Volume 1's Appendix E, a snapshot of 22 October, refreshed at Volume
  2's cutoff (Section 12); the twin.

### 26 October 2026: readiness checked

The crates of the chapters not yet written, and of the written chapters that wait for a
release or run on a fallback or a pinned commit, were checked again at about 11:50 UTC
with Appendix B's method: crates.io for the 152 crates of Appendix A, and for those
without a 0.20 release, commits, pull requests and issues since 12:40 UTC on 25 October.
Also checked: Bevy's pull request #26306, esp32sim and esp-rs/esp-hal#6587.

- **Result: one section is ready.** `bevy_obj` 0.20.0 was released for Bevy 0.20, so
  Volume 3, Chapter 7's section on it became a program (the entry above). No other
  chapter changes, and no other written chapter can leave its fallback.
- **Released:** `bevy_obj` 0.20.0 (25 October, 21:13 UTC, by its owner), from #40, a
  contributor's port opened on the maintainer's offer in issue #39 and merged at 21:10
  UTC (`1047dbff`); its source is 0.19.0's with new version numbers. Also, compatible
  with the workspaces' requirements and not taken (the lock files keep 0.45.2 and
  0.27.0, so no number in the book moves): `bevy_replicon` 0.45.3 and 0.45.4 (25
  October, 22:50 and 23:12 UTC; untouched archetypes skipped when collecting changes,
  an out-of-bounds read in `BufFlavor` fixed) and `bevy_enhanced_input` 0.27.1 (20:50
  UTC; the `Cooldown` condition deprecated, which the book does not use). `ros2-client`
  0.12.1 (26 October, 08:41 UTC; 0.12.0 of 22 October was tagged, not published):
  parameters on both backends, RustDDS 0.15.0. Volume 2, Chapter 18 requires 0.11.1,
  which excludes 0.12; it stays there (not tried).
- **Merged, not released:** `bevy_svg` #63, the contributor's port to Bevy 0.20 (25
  October, 15:20 UTC, `527faccb`), and #62 (BSN support, 15:47 UTC). It is only Volume
  3, Chapter 9's fallback, and Chapter 9 waits for `bevy_vello` and the January review
  (decision 29); the sketch's status and Section 10's tables now say merged.
- **Activity, not released:** `bevy_egui` #509 (alpha premultiplication) closed
  unmerged; Copper #1518 (iceoryx2 0.10) closed, master still on Bevy 0.19.1.
- **Unchanged:** `bevy_fluent` (#61), `bevy_stl`, lyon, Vello, `bevy_mod_outline`,
  `big_space` (#83), `bevy_slippy_tiles`, `vleue_navigator`, `bevy_landmass` (#195),
  `bevy_hanabi` (main at `d277555d`), `bevy_mod_openxr` (#212), `bevy_framepace` (#81),
  `seldom_state`, `bevy_behave`, `egui_dock`, `egui-snarl`, `bevy_renet` (#206), Avian
  (0.8.0, no commit since). Bevy is still 0.20.0, and #26306 is open at `1d8c5af`, with
  no review or milestone, so Volume 3, Chapter 14 stays as it is. esp-rs/esp-hal#6587
  and esp32sim #280 have no reply; esp32sim's main moved (CI, classic ESP32 models,
  Windows paths in `objdump`) with nothing for the S3 or CPENABLE, and no release after
  0.3.0.
- **Changed in the plan:** Appendix A.1, A.2 and A.3, Sections 1, 5.1, 10, 10.1 and
  10.2.

### 26 October 2026: Volume 3, Chapter 14, a preview of real-time ray tracing

After the MetalFX trial (the next entry), the author asked for a chapter in Volume 3 that
shows, as a preview in this edition, how realistic views will probably look on Apple
Silicon once Bevy 0.21 is out: a new Chapter 14, rendering both Bevy's Solari demo room
and Chapter 13's hall, with no length rule (decision 40). This entry uses the new
numbers; the entries below keep those of their time.

- **Renumbering.** Multi-User Tools became Chapter 15 and the capstone Chapter 16: the
  files (`15-multi-user-tools.md`, `16-capstone-...`; the generated ones rebuilt), the
  crate `ch14-multi-user` as `ch15-multi-user` with its six examples, the figures
  `ch15-session`, `ch15-stacks`, `ch16-architecture`, `ch16-commands` and the screenshots
  `ch15_*` and `ch16_*`; 68 prose references in Volume 3's chapters, its README and the
  code comments of `ch15-multi-user` and the twin (four of them by hand, which a nearby
  "Volume 2" had hidden from the script), three in Volume 2 (Chapters 11 and 20),
  `tools/AUTHORING.md`, `.gitignore`, and 43 edits in this plan's sections (not in this
  appendix, nor in `review-2026-10-16.md`). Volume 2's own Chapters 14 and 15 were left
  alone, line by line.
- **The workspace** `volume-3/code/preview/`: Bevy from git at `1d8c5af` (pull request
  #26306), `metalfx_wgpu` at `128d0c1` through `Cargo.lock`, the chapters' Bevy features
  without `dev`, `metal_fx` only for Apple targets; the crate `ch14-ray-tracing-preview`
  compiles Chapter 13's `hall`, `looks`, `photo`, `sky` and `sun` from their files
  (`#[path]`), unchanged and without a warning, and adds `denoise` (quality modes, MetalFX's
  limits, `usable`), `realtime` (`RealtimeCamera`, `RealtimePlugin`, the denoiser applied
  and removed at run time), `hall_rays` (rect lights for Solari, panels out of the scene
  for rays), `room` (Bevy's demo room), `measure` (offscreen timing) and `controls`. Three
  programs, `ch14_solari_room` and `ch14_hall_realtime` (windows) and `ch14_measure`
  (offscreen; `--all` runs 30 configurations in child processes); seven tests.
  First build from scratch, with Bevy's repository fetched: 3 min 25 s, 9.5 GB.
- **Measured** on the M4 Pro, offscreen with a wait for the GPU: MetalFX at the output's
  size costs about 8 ms per million output pixels (hall at 1920×1080: 16.7 ms without a
  denoiser, 34.5 ms with it); `Balanced` costs what the raw image costs (14.0 ms); with
  ReSTIR, `Balanced` matches the path tracer's brightness (whole image 169.4 against
  169.8, sunlit floor 239.5 against 240.0) at 16.8 ms. Chapter 13's photo mode on this
  Bevy gives the same still as on 0.20 (19.4 ms per sample at 1280×720, 18.3 ms on 0.20).
- **Found:** `Performance` mode panics in the pull request at sizes one above a multiple
  of 3 and below about 3,000 pixels (2560×1440, 1600, 1366, 1024); the crate guards with
  `denoise::usable`, a test documents it, and it is not reported upstream (the author's
  call). Bevy's free camera uses D and M, which the first controls also used; they are
  1, 2 and R. `tools/screenshot.py` scales captures to 1600 pixels both up and down
  (`sips -Z`), which keeps all screenshots of the series at one width; its help says
  "downscale".
- **Text changed elsewhere:** Volume 3's preface (Part II's range and description, the
  status), Part II's introduction, `SUMMARY.md`, the README (Chapter 14, the third
  workspace), the capstone ("what the capstone leaves out"), `tools/volumes.py`,
  `tools/AUTHORING.md`, `tools/screenshot.py`'s help; `realistic-rendering-proposal.md`
  (header, Section 9.1, step 5). In this plan: Sections 1, 2 (decision 40 and its
  effects), 6.2, 10, 10.1 and 10.2.
- **Not done:** the twin gets no real-time look (it stays on Bevy 0.20); CI does not build
  the preview (Linux, and the workspace is not `volume-N/code/`).

### 26 October 2026: MetalFX ray reconstruction tried

Asked whether Bevy 0.21 brings much better realistic rendering on Apple Silicon, I
found that `realistic-rendering-proposal.md` was out of date: it said no denoiser for
Solari was in progress besides DLSS, but Bevy PR #26306 (MetalFX ray reconstruction,
with issue #26307) was opened on 25 October. The author asked for the correction and a
trial on the M4 Pro.

- **Trial** (the proposal's Section 5.2): the PR's `solari` example at `1d8c5af` in a
  scratch crate outside the repository (3 min 20 s, 16 GB of target directory). It
  works: the real-time image is clean. At native resolution the denoiser costs about
  7 ms at 720p and 16 ms at 1080p, more than Solari itself; `Balanced` mode (half
  resolution per axis) costs what noisy Solari costs and is nearly as sharp. One panic
  in `Performance` mode at sizes such as 2560×1440, not reported upstream.
- **Unchanged:** Volume 3, Chapter 13 says that Bevy's only denoiser for Solari is DLSS
  ray reconstruction, which is still true of 0.20, the version it targets. Decisions D3
  to D7 stay open; D3's proposal and Section 9.1 now name the PR.
- **Changed:** `realistic-rendering-proposal.md` (header, Sections 1, 3.2, 3.3, 4, 5.2,
  8.5, 9, 9.1, 10 and Appendix A) and six images in `rendering-trial/`.

### 26 October 2026: Volume 3, Chapter 15, preliminary

Asked whether a preliminary version of Volume 3's capstone was possible, the author chose
to write it now with what exists (decision 39): the chapter from the five built crates,
with the recording timeline and the measurements built, and the pieces whose crates are
missing marked as waiting; the author added that capstones may be substantially longer
than other chapters (Chapter 15 has about 8,700 words with its listings). Chapter 15
replaces its sketch of 15 October. Begun on the evening of 25 October.

- **The recording view** (new, `twin2-workbench/src/timeline.rs`, 576 lines; `View::Recording`,
  added at the end of the enum, so earlier layouts still load). The sketch's plan, a
  timeline played through the replay source "so the other tabs show the replayed line",
  was dropped: a recording holds signals, not the model, so only the signals tab would
  follow it, and a replay source would replace the live twin's own readings. The view
  reads the MCAP file instead, as Volume 2, Chapter 17's replay panel does: marks for the
  rising edges of the stations' `fault` and `maintenance` sensors and for signals whose
  quality turned bad; the stations as their sensors saw them at the cursor (`station_at`);
  a click selects the station in the live twin. Two findings: the tag map keeps no line
  order (the stations follow the live line's, once it exists, which may be after the
  recording opened) and belts carry signals too (stations are what has a `busy` sensor).
  Moves: forward by less than ten minutes, the samples in between; otherwise
  `state_at`. Opened from the File menu (`FileRequest::OpenRecording`, `rfd`), or with
  `--recording FILE.mcap [--recording-at SECONDS]`, as a `FileChosen` message; the view
  comes to the front (`Reveal`). English and German texts. The default layouts are
  unchanged (Chapter 2 includes them).
- **What a jump costs** (`twin2_timeline`, seed 7, 8 h): 96,955 samples of 55 signals in
  481 chunks, 3,048 KiB; opened in 11 ms; a jump 1.0 ms at the start and 3.9 ms at hour
  7, growing with the chunks before the target (a probe found rarely changing signals the
  cheapest, not the dearest, as first guessed); a minute in 60 one-second steps 2.2 ms;
  reading from the start to the last breakdown 96,562 samples in 41 ms. Seeking back
  costs what seeking forward does, as long as the file has its index.
- **A test** (`twin2-studio/tests/timeline.rs`): every breakdown of a recorded four-hour
  run is a mark at a station shown down, and a jump and 300 one-second steps land on the
  same state.
- **Code also changed:** `twin2-studio`'s window assembly moved from `main.rs` into
  `window.rs` (`studio_app`), so that the frame-time program measures the binary's app;
  `twin2-studio-headless` records with `--record-signals` (Volume 2's `add_signal_files`
  and `finish_signal_files`) and, with `--serve`, prints who joins and leaves and every
  command the authority logs (the server has no log plugin, so `twin2-net`'s `info!`
  was invisible); `WorkbenchAction::OpenRecording` and a File menu entry; the
  workbench's `status_color` crate-visible; `twin2-recording` a dependency of the
  workbench and a dev-dependency of the studio; `.gitignore` (`night.mcap`).
- **Programs:** `twin2_timeline` (headless) and `twin2_frame_time` (build-only: it needs
  the display awake and prints the machine's numbers).
- **First builds** (one at a time, each into an empty target directory, the studio's in a
  scratch folder): dev, Volume 2's `twin2-app` 309 s and 682 units, `twin2-studio` 324 s
  and 742; release (Cargo's default profile), 210 s and 218 s; release binaries 228 MB
  and 247 MB, stripped 142 MB and 153 MB. The first timed build of the studio was
  stopped and redone, since the code was being edited while it ran.
- **Crates** (`cargo tree -e normal`, macOS): 634 in Volume 2's window, 689 in the tool;
  56 only in the tool (the inspector, `bevy_enhanced_input`, Replicon with renet2 and
  netcode's cryptography, `egui_dock`, `egui_table`, `egui_extras`, Fluent, `rfd`, `clap`,
  `stl_io`, `tobj`, the five crates), `fsevent-sys` only in Volume 2's.
- **Frame time** (`twin2_frame_time`, the main app from `First` to `Last`, 1,200 frames
  after 300, vsync on, 60 frames per second for all): Volume 2's interface 1.76 ms, the
  tool's engineering look 2.04 ms, its presentation look 1.71 ms (repeated runs within
  0.1 ms). Turning vsync off from
  a startup system did not work reliably on macOS (the present mode changed after the
  surface existed: some runs uncapped, some at 60), so the program measures the main
  app's time instead of the frame interval.
- **Lines per piece** (Volume 2's `twin2-viz` against this volume's): inspector 164 and
  242; dashboard, alarms and signal panel 767 and 2,186; camera input 116 and 634; keys 52
  and 638; selection 50 (and the boxes) against models, colliders and channels, 1,680.
  The five crates: 11,434 lines, 22 tests.
- **The walkthrough's runs:** the night (`twin2-studio-headless --seed 7 --hours 8
  --record-signals night.mcap`), whose CSV `cmp` finds equal to Volume 2's
  `twin2-headless` with the same seed, and whose report `diff` finds equal; the morning:
  `--serve --speed 60`, Erin's window as an engineer with the recording at the night's
  last breakdown (`--recording-at 28681.5`: a jump takes the samples before the cursor,
  and 28681 landed on the Drill's fault sample), Vera's as a viewer, and four BRP calls
  (the server's user acknowledged the Saw's cleared alarm; its pause was refused until it
  took control). Screenshots `ch15_recording.png` and `ch15_viewer.png`; a client's
  trends start when it joins. The KPIs of `twin/status` early in a run show a line OEE
  above 1 (Volume 2's arithmetic in the first minutes); the chapter shows no status
  from then.
- **Text:** Volume 3, Chapter 15 (new; figures `ch15-architecture` and `ch15-commands`),
  Chapter 2 (its section on the twin: the recording view and the File menu), the
  preface (the workbench's chapters, the status; Gaussian splatting left the list of
  waiting crates) and the README.
- **Checks:** `cargo test` for the five crates (22 tests pass); `cargo clippy
  --all-targets -D warnings` with and without `dev-tools`; `cargo fmt --check`;
  `run_examples.py --volume 3` for `twin2-studio`, `twin2-workbench` and
  `twin2-viz-extras` (6 passed); `build_book.py check` and `all --volume 3`.
- **Changed in the plan:** Sections 1, 2 (decision 39), 9.7, 10 (the rule "Chapter 15
  follows the chapters"), 10.1, 10.2 and 13.

### 25 October 2026: Volume 3's twin pieces

Asked what could be done after Chapter 20's preliminary version, the author had the tag
set (it was not yet) and chose how Volume 3 reaches it: a checkout of the tag and a
workspace of its own (decision 38). The twin pieces of Volume 3's written chapters were
then built in one pass on the tag (Section 10.1, step 10).

- **The tag** `volume-2-twin-0.1.0` is on `73606ea`, the commit that holds Chapter 20's
  preliminary version: lightweight and local, like `volume-1-twin`; neither is on GitHub.
- **The workspace** `volume-3/code/twin/` names its release in its manifest
  (`[workspace.metadata.twin2] release`); `tools/twin_release.py` (new) exports the tag's
  `volume-2/code/` (4 MB) into a folder of that name, with a stamp of the commit, and
  `--check` compares. The path dependencies in `[workspace.dependencies]` point into it.
  Cargo makes a path dependency inside a workspace's folder a member of that workspace,
  which inherits that workspace's dependencies, so the export is `exclude`d. `Cargo.lock`
  started as Volume 2's at the tag, so the shared dependencies keep Volume 2's tested
  versions. `tools/volumes.py` lists a volume's workspaces; `run_examples.py` finds
  programs and tests in both, exports the release first, and `--tests` now honours
  `--package`; `screenshot.py` takes `--workspace`; `.gitignore` ignores the export and
  the batch run's CSV.
- **Five crates, 10,339 lines, 21 tests.** `twin2-commands` (1,062 lines, 7 tests; new):
  `TwinCommand`, roles and `LineControl` on the line entity, the check, the authority's
  `execute` (an exclusive system applies received requests; BRP calls it directly),
  `StationAlarm` (raised on `StationFailed`, kept until repaired and acknowledged), the
  desk, and `LocalCommandsPlugin`, whose local user holds control in a standalone twin.
  `twin2-viz-extras` (3,984, 4): Chapter 4's camera input and gate, which also blocks
  picking through a backend of its own; Chapter 7's loaders with triangle-mesh colliders,
  a view configuration (`views/line1.view.toml`) and five station models of line 1 made
  by `twin2_make_models` (STL and OBJ, mm, Z up); Chapter 10's highlight, selection and
  alarm marker, with `SelectedStation` kept in step; Chapter 13's two looks on layers 1
  and 2 with the sun from the view configuration; the example `twin2_view`.
  `twin2-workbench` (3,164, 6): the dock with eight views, a layout per role, scenarios
  and the alarm export through `rfd`, English and German compiled in, the read-only
  inspector, Chapter 5's shortcut table on `bevy_enhanced_input`, menus and run controls
  shaped by the role. `twin2-studio` (1,328, 3): `twin2-studio` (the window; `--connect`
  joins a server) and `twin2-studio-headless` (a batch run, or `--serve` with BRP and
  operators on port 5720), the command lines of the console and `twin/command`, and
  `DevToolsPlugin` (`dev-tools`). `twin2-net` (801, 1): replication rules with
  reflection-based functions for Volume 2's types, identities from connect tokens, the
  server's routing, the client's desk, view clock and snapshots.
- **Volume 2's twin needed no change:** every piece builds on the release as tagged.
- **Run for run:** `twin2-studio-headless --seed 7 --hours 8` writes `twin2-headless`'s
  hourly CSV byte for byte (`cmp`, against Volume 2's binary built from its working tree,
  which equals the tag) and the same report; a test does the same in one process for
  seeds 7 and 42, with and without the command layer.
- **The physical mode untouched:** four simulated minutes with and without the models'
  colliders give every part's position bit for bit; with the colliders in Avian's default
  layer, the same test fails (parts 9, 11 and 12 move).
- **A session:** a server and two clients in one process over localhost (0.32 s): the
  viewer's pause is refused ("Viewer may not pause"), the operator takes control and
  pauses, the viewer's replica stops, and the log names the three senders. By hand: a
  `twin2-studio` window joined `twin2-studio-headless --serve` as a viewer, and BRP's
  `twin/command` and `twin/status` answered `curl` (a cycle time applied, an unknown
  station refused, a pause applied while the server's user held control).
- **Findings:** bevy_egui's pointer capture (default feature `picking`) blocks picking
  wherever the dock is, which is everywhere; the workbench turns it off, and the scene's
  gate decides. `bevy_brp_extras` needs the input and window plugins: its systems fail in
  a headless app. With Avian's `collider-from-mesh` on in a build, Avian reads mesh asset
  events, so a headless twin in that build needs `Mesh` assets. The workbench's egui pass
  runs while the plant loads, when `line_state` panics. egui's menu bar takes its whole
  row. Volume 2's release cannot switch plants while it runs, so the File menu has none.
  The alarm texts stay English: they are the model's.
- **Not built:** Chapter 12's particles (Hanabi's pinned commit), the outlines and the
  schematic (their crates), the path-traced still (the photo mode's camera and plugins
  come before the app is built) and the scanned hall, Chapter 5's rebinding dialog,
  Chapter 6's schedule graphs, the command log in Volume 2's recording, signals on
  clients, Chapter 15's recording timeline, web clients, and the optional pieces of
  Chapters 3 and 11.
- **Runs:** `run_examples.py --volume 3` for the five packages with `--tests`: 9 passed
  (four programs, the five crates' tests). Screenshots, not in the book: the extras'
  example in both looks, the studio in English as an engineer and in German as an
  operator, and a viewer's window joined to a headless server.
- **Text changed:** Volume 3, Chapters 1, 2, 4, 5, 6, 7, 10, 13 and 14 (their sections
  on the twin, each with a listing from `code/twin/`), Chapter 12 (the particles wait),
  the preface (the pieces, the status, the code's layout and how to run the tool), the
  README and the chapters' workspace manifest's comment; `tools/AUTHORING.md`.
- **Checks:** `cargo clippy -D warnings` for the five crates with and without
  `dev-tools`, `cargo fmt --check` in the twin workspace, the export compared with the
  tag's tree (`diff -r`, equal), `build_book.py check` and `all --volume 3`.
- **Changed in the plan:** Sections 1, 2 (decision 38), 9.7, 10, 10.1, 10.2 and 13.

### 25 October 2026: Volume 2, Chapter 20, preliminary

The author decided to write the capstone before the January cutoff (decision 35) and
to tag the twin for Volume 3 (decision 36), as proposed, and asked that the capstone be
checked whenever a Volume 2 chapter changes (Section 10, "Chapter 20 follows the
chapters"). Chapter 20 replaces its sketch of 15 October.

- **The profile.** An eight-hour shift of line 1 took 0.96 s on the idle M4 Pro (dev
  profile); the "about 2 s" of the sketch was load. `sample` on a 200-hour run put 43 %
  of the main thread in Bevy's multithreaded executor: `twin2-core` switched only
  `FixedUpdate` to the single-threaded one, and `bevy_time` adds
  `signal_message_update_system` to `FixedPostUpdate` (gizmo groups add systems to
  `FixedFirst` and `FixedLast` in a window). The core now switches all five fixed
  schedules (anchor `fixed_executors`): 0.43 s, the same report, every `twin2-core` test
  and the golden recording unchanged. A second profile: signal layer 41 % (its simulation
  source 22 %), `ask_service` 21 % (90 % of it `world.query` per tick, `line_clock`
  included), `transfer_parts` 10 %; left as Exercise 1. Chapter 2's comment and sentence
  "four of them are empty" were wrong (Bevy's system is in `FixedPostUpdate`) and are
  corrected. Volume 1's `twin-core` has the same setting (Section 12).
- **`twin2-compare`** (new binary of `twin2-app`, feature `physics`), with
  `src/compare.rs` (replications of the complete twin as `twin2-headless` builds them,
  Chapter 2's `measure` with a window, `pairs_needed`) and `src/stats.rs` (Chapter 2's
  statistics, copied without anchors, so that no twin crate depends on a chapter crate);
  `tests/compare.rs` (4 tests). `versions`: the complete twin from its files against
  Volume 1's runs of Chapter 2's CSV file. `modes`: discrete against physical, paired by
  seed, a pilot of 8 pairs, physical runs in turn.
- **`versions` result:** the complete twin gives, for all 20 pilot seeds, exactly the
  hourly rows of `twin2-core` alone; the comparison is Chapter 2's, number for number
  (269 replications per model; throughput +0.34, 90 % CI (-0.22, +0.89), margin 1.09;
  lead time -0.05 (-0.14, +0.04), margin 0.48; WIP +0.07 (-0.03, +0.17), margin 0.44;
  equivalent). The 269 replications of version 2 take 13.9 s on worker threads.
- **`modes` result:** line 1, eight pairs (seeds 1 to 8), equivalent on all three
  figures (Section 9.4); throughput +0.25 parts/h (+0.19, +0.31), lead time -0.04 min,
  WIP +0.08; Little's law balances in both modes (L 8.82 and 8.83, lambda W 8.75); no
  pair has the same hourly rows. Physical replications 194 to 205 s each, in turn.
- **`line1-fine`** (new plant): line 1 with `step_s = 1/64`. Its discrete mode gives, for
  seeds 1 and 2, the physical mode's hourly CSV byte for byte (`cmp`), and `twin2-compare
  modes --plant line1-fine --pilot 3` gives +0.00 on every figure; two of the three pairs
  have the same hourly rows to the CSV's two decimals, and seed 3 differs in one cell (the
  average lead time after 7 h, 10.63 against 10.64 min; every count and the final report
  equal). On line 1 the transport moves the results by less than the CSV's rounding; the
  half-second tick moves them by a quarter of a second per cycle at the bottleneck, about
  0.45 % of its throughput.
- **The margins between the modes** are the versions' (2 %, 5 %, 5 %), fixed in the
  program before its first run; proposed, and accepted by the author the same day
  (decision 37), as was the tag's name (decision 36).
- **Code also changed:** anchors `assemble` (`twin2-app/src/main.rs`), `identity`,
  `run_pairs`, `differences`, `same_rows` (`twin2-compare.rs`), `figures`, `run_twin`,
  `pairs_needed` (`compare.rs`), `same_rows_test`, and `line_entity` (nested in
  `twin2-core/src/model.rs`'s `line_relationship`); `twin2-app`'s manifest (the binary),
  library and option documentation. Of the other crates only `twin2-core` (the
  executors), `twin2-viz` (the hall view below) and `ch02-randomness` (a comment)
  changed.
- **Text:** Volume 2, Chapter 20 (new; the figure `ch20-architecture`), Chapter 2 (the
  executor sentence), Chapter 8 (its listing of the window's physical mode shows the
  `hall` view, and a sentence names it), the preface's status and the volume's README; Volume 3's README and
  preface name the tag; `tools/AUTHORING.md` (Volume 3 depends on the tag).
- **Speed, measured** (idle M4 Pro, dev profile, line 1, seed 42): Volume 1's twin an
  eight-hour shift in 0.64 s (its debug build made for this), version 2 0.42 s (0.96 s
  before the fix), `line1-fine` an hour in 1.67 s, the physical mode an hour in 21.4 s.
- **The walkthrough's runs:** a month (720 h, 38 s, saved), forty branches of the next
  shift from it on `line1-wear` and `line1-rules` (the service rule: the same mean, 441
  against 442, a narrower spread, 1.8 failures fewer), the physical hour with an obstacle
  (Chapter 10's output, 176x real time), and OpenPLC Runtime 4 with Chapter 19's program
  driving the cell of `line1-commissioning` through `twin2-headless --serve` for three
  minutes (3,484 writes per actuator, 35 good parts); the runtime was stopped again after.
- **`--view hall`** (new): `PhysicalViewStart::Hall` in `twin2-viz` and the option in
  `twin2-app`, a view above the stations, the robot cell and the vehicles' track, framed
  once the cell and, on a line with vehicles, the track exist. Its screenshot
  `ch20_twin_hall.png` (`line1-agv`, frame 600, speed 1); two closer framings were
  discarded.
- **The tag** `volume-2-twin-0.1.0` is set by the author on the commit that holds this
  work (commits are the author's); it is lightweight, like `volume-1-twin`, and local
  until the repository is pushed.
- **Checks:** `cargo test` for `twin2-core`, `twin2-app`, `twin2-viz`,
  `twin2-physics`, `twin2-scenarios`, `twin2-control`, `twin2-edge` and `ch02-randomness`
  (all pass, the golden recording too); clippy shows no warning in the changed code (the
  known `type_complexity` ones in `twin2-physics` and `twin2-viz`'s `scene3d.rs`
  remain); `cargo fmt --check`; `run_examples.py --volume 2 --package twin2-app` (4
  passed); `build_book.py check` (73 files, no errors) and `all` for Volumes 2 and 3.
- **Changed in the plan:** Sections 1, 2 (decisions 35 to 37), 9.4, 9.6, 9.7, 10
  (the rule "Chapter 20 follows the chapters"), 10.1, 10.2 (and a note on the Draft
  boxes of Chapters 13 to 16), 12 and 13.

### 25 October 2026: Volume 3, Chapter 13's scanned hall

`bevy_gaussian_splatting` 9.0.0 was released for Bevy 0.20 at 00:23 UTC (the readiness
check below), and the chapter's last section was written the same day in
`ch13-realistic-views`, which completes the chapter: two modules, three programs,
twelve tests.

- **The scan is a stand-in.** The plan asked for a scan with a license that allows
  shipping it with the book; there is none of a real plant, so `capture.rs` makes one:
  flat Gaussians on every surface of the chapter's hall (0.93 million at 6 cm), the line,
  pallets, a rack, an office, cable trays, six checkerboard targets and one floater per
  hundred, moved into a frame of its own (3.65 m per unit, up axis -y, tilted 0.8°,
  turned 37.2°). The programs treat it as a file; the text says what it cannot show.
- **Code:** `register.rs` (a similarity transform from reference points: Horn's
  quaternion, Umeyama's scale, a Jacobi eigensolver; residuals and leave-one-out);
  `capture.rs` (the stand-in, `transform_gaussians`, `crop`, the hall and station
  boxes); `hall::spawn_line_and_luminaires` (new: the line without the building);
  `ch13_register` (headless), `ch13_scanned_hall` (window; `--spacing`, `--no-crop`,
  `--no-meshes`; keys C, S, M) and `ch13_splat_costs` (headless, offscreen);
  `tests/register.rs` (7) and `tests/capture.rs` (5). The crate takes the dependency
  without default features: PLY, the `flexbuffers` codec, `planar`, `buffer_storage`,
  `sh3`, the three sorts, `file_asset` (33 new packages in `Cargo.lock`).
- **Findings in 9.0.0:** it builds on stable Rust (1.99.1 here) and draws on Metal. It
  fails to compile without a `.gcloud` codec ("no gcloud io enabled"), even if no such
  file is read. A camera without `GaussianCamera` draws no splats and logs nothing; the
  README's example has none. Splats are drawn in `Transparent3d`, depth-tested against
  the meshes, without depth writes, and the entity's `Transform`, scale included,
  applies to the covariances too. Their colors ignore `Exposure` (the crate never reads
  it). The CPU sorts run only after the camera's position changed, and at most every
  `SortConfig::period_ms`, which starts at 1,000 ms and never shrinks (its update,
  `max(period, period * 4 / 5, 4 * sort time)`, has a middle term that does nothing); the
  radix sort runs every frame. The loaders take `.ply`, `.gcloud`, `.sog`, `.ssog` and
  glTF scenes, not SPZ, which the plan's list named from the README, where it is
  unchecked. One Gaussian is 240 bytes with `sh3`.
- **Measured** (Apple M4 Pro, 1280 x 720 offscreen, the camera walking): drawing about
  9 ms per million Gaussians on top of the line's 2 ms; the radix sort doubles it (21.8
  ms at 1 million, 71.2 ms at 3.9 million); the rayon sort's mean is the unsorted one
  (11.8 and 33.4 ms), with spikes of 28.5 and 100.4 ms. Registration on six targets
  picked with a 1.5 cm error: RMS 1.4 cm, scale off by 0.047 %, the far corner by 1.4 cm;
  one target 30 cm off: residual 0.21 m, left out 0.29 m, the others at most 0.15 m; a
  mirrored scan fits the four floor targets with an RMS of 1.4 cm, upside down, and all
  six with 1.50 m. Exposure: at EV 9 the twin's housing renders at 0.50 and the scan's
  at 0.70; the program uses EV 7.5 (0.68 and 0.70).
- **Runs:** all nine of the chapter's programs through `run_examples.py` (exit 0, the
  windows' screenshots taken); `ch13_plant_materials` and `ch13_two_views` give the
  book's screenshots pixel for pixel with the new dependency in the build. New
  screenshots: `ch13_scanned_hall.png` and `ch13_scanned_hall_scan_only.png`.
- **Text changed:** Volume 3, Chapter 13 ("The scanned hall" in six parts; the
  introduction without its note, a learning goal, the twin's piece, "When not to use",
  five pitfalls, a summary point, exercises 6 and 7); the preface and the volume's
  README.
- **Checks:** `cargo test -p ch13-realistic-views` (all 23 pass), clippy with `-D
  warnings` on it, `cargo fmt --check` in Volume 3's workspace; `build_book.py check`
  for both volumes (no errors) and `all --volume 3`.
- **Not done:** a real scan, a PLY file loaded from disk (the loading is described, not
  run), SOG, the `3d`-only feature set, wasm, another GPU; the twin piece waits for the
  tagged twin, like the others.
- **Open, the author's:** whether to put a real scan in the stand-in's place (the plant's
  permission and a license to ship it), and whether to report the README's missing
  `GaussianCamera` and the sort period upstream.
- **Changed in the plan:** Sections 1, 2 (decision 32's notes), 5.2, 10, 10.1 and 10.2,
  Appendix A.2 and A.3.

### 25 October 2026: Hanabi's fixes, and Chapter 12 on them

`bevy_hanabi`'s maintainer merged eight pull requests on main on 24 October, between
15:54 and 22:50 UTC; main is at `d277555d`, still `0.20.0-dev`, with no release and
nothing said about one.

- **Merged:** #583 (fixes #582: an effect whose material image is not on the GPU is
  skipped), #579 (fixes #577), #580 (fixes #578; the shader generator now reports a
  parent attribute that the parent does not store), #581 (the five follow-ups to the
  port), #571 (`Modifier::attributes` returns a `Cow`), #572, #584 and #585 (all
  examples merged into one `demo`, closing #501). #577, #578 and #582 are closed.
- **Checked at `d277555d`,** with the test program of 22 October in its scratch clone:
  two effects with the same texture slots still draw one effect's image, and an image
  replaced by one of another size is still not rebound, so both findings stand
  (`PropertyBindGroupKey` still holds no images); the swizzle, now at
  `src/graph/expr.rs:1199`, is unchanged. A missing image no longer quits the app (only
  the asset server's "Path not found"), an image filled 2 s later is drawn from then
  on, and `CompiledParticleEffect::is_ready()` is true in both cases. The two drafted
  reports, updated with the new line numbers, are now in
  [`hanabi-upstream.md`](hanabi-upstream.md); they are not filed.
- **Code:** `ch12-flow-particles` pins `d277555d` (in `Cargo.lock`, that line only),
  with its manifest comment changed. Nothing the crate uses changed: the modifiers are
  the same, and `Modifier::attributes`' new signature concerns custom modifiers.
- **Runs,** at `77630ff1` first and then at `d277555d`: the 11 tests pass at both, the
  swizzle test included; `ch12_cleanroom_report` prints the same lines but the solver's
  times; `ch12_particle_budget` stays within its run-to-run spread (1 million particles:
  7.16 and 7.26 ms at the old commit, 7.87 ms at the new; a first run at the old commit,
  with the machine busy, gave 17.07 ms); both windows' screenshots differ from the book's
  by the same 0.8 % and 5.3 % of pixels at both commits (random particles). The first
  window run of the clean room at the new commit came out black, a covered window; the
  rerun was normal, its four effects ready.
- **Text changed:** Volume 3, Chapter 12 ("Hanabi at the pinned commit": the later
  commit and the three fixes; the effect-status check; the pitfall on missing
  textures); the preface and the volume's README.
- **Checks:** `cargo fmt --check`; `build_book.py check`. Clippy with `-D warnings`
  fails on six `excessive_precision` lints in `colormap.rs`, at both commits and
  unrelated to Hanabi: the viridis coefficients, the same table as Volume 1's printed
  listing in `ch20_heat_surface.rs`. Not changed.
- **Changed in the plan:** Sections 1, 5.2, 10, 10.1 and 10.2, Appendix A.2.

### 25 October 2026: readiness checked

The crates of the chapters not yet written, and of the written chapters that wait for a
release or run on a fallback or a pinned commit, were checked again at about 12:40 UTC
with Appendix B's method: crates.io for every crate of Appendix A, and for those without
a 0.20 release, commits, pull requests and issues since 09:35 UTC on 24 October.
`bevy_hanabi` is in the entry above.

- **Result: one section is ready.** `bevy_gaussian_splatting` 9.0.0 was released for
  Bevy 0.20, so Volume 3, Chapter 13's scanned hall can be written (the first entry of
  this day). No
  other chapter changes, and no other written chapter can leave its fallback.
- **Released:** `bevy_gaussian_splatting` 9.0.0 (25 October, 00:23 UTC, by its owner):
  #240, the contributor's port, approved and merged on 24 October at 18:00 UTC
  (`4ac2e40a`), then two release commits (`fd7c2a9b`, `e3676187`). It requires `bevy`
  ^0.20.0 without default features, `wgpu` ^30, `bevy_args` 5 and `bevy_interleave`
  0.11, and `rust-version` 1.97.1; its default features no longer include
  `nightly_generic_alias`, so they build on stable Rust. No GitHub tag or release for it.
  Also `nusb` 0.2.9 (24 October) and `open62541` 0.12.1 (22 October), no Bevy
  dependency and nothing in the book affected.
- **Activity, not released:** `bevy_egui` merged #507 (12:14 UTC) and bumped its main to
  0.43.2 (12:24 UTC), still on egui 0.36; not on crates.io yet. Both volumes pin 0.43.1,
  and 0.43.2 would be a compatible update. `egui_dock` #354, a contributor's move to
  egui 0.37 (25 October, CI passing, no review). `egui-snarl` #107 closed and #108
  opened, neither about egui 0.37. Avian has three new pull requests (#1095 to #1097)
  and no commit since 0.8.0. Copper's design branch moved; its master is still on Bevy
  0.19.1.
- **Unchanged:** `bevy_fluent` (#61), `bevy_obj`, `bevy_stl`, lyon, Vello, `bevy_svg`
  (#63), `bevy_mod_outline`, `big_space` (#83, #84), `bevy_slippy_tiles`,
  `vleue_navigator`, `bevy_landmass` (#195), `bevy_mod_openxr` (#212), `bevy_framepace`
  (#81), `seldom_state`, `bevy_behave`, `egui_plot`, `bevy_renet` (#206). Bevy is still
  0.20.0, Avian 0.8.0, `esp-hal` 1.2.2, `espflash` 4.6.0; esp-rs/esp-hal#6587 has no
  reply. Nothing new on esp32sim after the comment of 12:28 UTC.
- **Changed in the plan:** Appendix A.2 and A.3.

### 25 October 2026: esp32sim's fixes upstream

The author reported #281 merged. `joakimeriksson` merged #282 (the I²C fix, by
`aljamund`) on 24 October, 21:31 UTC, and #281 on 25 October, 08:19 UTC; upstream `main`
is at `f1b5c5d5`, the merge of #281. No release includes them yet (`v0.3.0` is older).

- **Checked:** every fix in `volume-2/code/vendor/esp32sim/` is in `f1b5c5d5`, compared
  file by file: SYSTIMER, the timer groups (with the comment of 24 October) and the S3's
  radio byte access from #281, the I²C `SR.resp_rec` from #282 (the same expression, its
  own comment and test). The other differences are newer upstream work (the ESP32-P4
  series, nearby Wi-Fi networks). CPENABLE (item 5 of #280) is not in `main`: the core
  still resets it to 0, so `emu::Esp32s3::enable_fpu` stays.
- **Code:** the three esp32sim dependencies at `rev = "f1b5c5d5…"`; the `[patch]`
  section, `exclude = ["vendor"]` and `volume-2/code/vendor/esp32sim/` (66 files)
  removed; `Cargo.lock` changes the five esp32sim sources only. `ch14-esp32`'s manifest
  comment no longer names `[patch]`. `emu::Emulated` gets `#[allow(clippy::
  large_enum_variant)]`, as `ch16-raspberry-pi` and `twin2-protocols` do: clippy with
  `-D warnings` already failed on it at `edc5106` (a 384-byte gap), unrelated to the move.
- **Runs, images rebuilt** (`cargo +esp-1.98`, `node.bin` and `cell.bin`):
  `ch14_emulated_node firmware/node.bin` prints the book's block unchanged, line for line;
  `ch14_serial_node --emulated` the same events, boot times (7145 and 7218 µs) and
  readings, its real-time stamps within 10 ms; Chapter 19's emulated 90 s the book's grip,
  pack and cycle lines to the hundredth, round trip 2.49 ms (median), 3.43 ms (99 %),
  3.84 ms at most (the book's 2.43, 3.53 and 4.72 ms vary by run).
- **Text changed:** Volume 2, Chapter 14 ("The firmware in an emulator": the fixes are
  upstream, no patched copies); decision 34; `planning/esp32sim-upstream.md` (merged).
- **Checks:** `cargo test -p ch14-esp32`, clippy with `-D warnings` on it, `cargo fmt
  --check` in both workspaces; `build_book.py check` and `all --volume 2`.
- **Upstream:** issue #280 stays open, since neither pull request closes it and item 5 is
  not in `main`. A comment there saying what was merged was posted with the author's
  approval at 12:28 UTC (`esp32sim-upstream.md`).

### 24 October 2026: the cell's controller on the board for five minutes

The author connected the ESP32-S3 again in the morning (native USB only, now
`/dev/cu.usbmodem212401`, the same board, MAC 74:4d:bd:71:44:9c). Chapter 19's Draft box
asked for a five-minute run with the board in the loop, the cell's cycle and the link's
round trip, and for the `pins` build to be refused; no program measured the round trip,
and the box named `twin2-headless`, whose report has no cell cycle.

- **The round trip:** `node::hil::RoundTrips` (new, in `twin2-protocols`) notes when
  each input `Write` leaves and when the node's `Ack` with its `seq` comes back; writes
  skipped by a later `Ack`, or in flight when a session ends, count as unanswered. Three
  calls in `NodeInTheLoop::run`, so the chapter's listing changed; a unit test.
  `twin2-app::in_the_loop` keeps the handle as `CellNodeRoundTrips`, and
  `ch19_serve_cell` prints it at the end, and, with a node, the `cell-node` link's state
  changes with their reason, so a refused node now says why (noted as "not changed" on
  23 October).
- **The board, `loop` build, five minutes** (`ch19_serve_cell --node-at usb --minutes
  5`): the first 90 s print the book's lines to the hundredth, as on 23 October; the whole
  run 65 grips, 64 packed, cycle 4.52 s (3.89 to 8.12); 13,719 writes, round trip 1.01 ms
  (median), 2.26 ms (99 %), 4.45 ms at most, none unanswered. For comparison, 90 s each:
  the simulated logic (`--node`) 1.37, 2.43 and 2.62 ms; the emulated chip (`pty:`) 2.43,
  3.53 and 4.72 ms, with the book's lines unchanged. The firmware takes its messages every
  2 ms, so the median is mostly the wait for its next scan.
- **The `pins` build** is refused at `check_hello`: "link cell-node: Connecting -> Lost:
  cell-ctl reads `inputs` from its pins: it is wired to a real cell, not to the twin, and
  stays out of the loop", and the cell never moves. No bench is needed for that check.
  The board was flashed back to `twin2-cell`, feature `loop`.
- **Image sizes:** the chapter's `App/part. size` line was older than the `flush` fix of
  23 October: 115,200/4,128,768 bytes, 2.79% (was 114,912, 2.78%); the `pins` build is
  120,032 bytes (was 119,744).
- **Text changed:** Volume 2, Chapter 19 ("The twin's side": a sentence after the `run`
  listing, the sizes, the emulated block's last line, the five-minute run, the round
  trips, the refusal; the Draft box removed).
- **Checks:** `cargo test -p twin2-protocols --features serial`, `-p ch19-commissioning
  -p twin2-app` (all pass); clippy shows no warnings in the three changed crates (the
  known `type_complexity` ones in `twin2-physics` and `twin2-viz` remain); `cargo fmt
  --check`; the `loop` and `pins` firmware builds without warnings; `build_book.py check`
  (73 files, no errors) and `all --volume 2`.
- **Not done:** Chapter 14's three Draft boxes (SHT40 and relay wired, Wi-Fi credentials
  and a broker, Bluetooth).

### 24 October 2026: readiness checked

The crates of the chapters not yet written, and of the written chapters that wait for a
release or run on a fallback or a pinned commit, were checked again at 09:35 UTC with
Appendix B's method: crates.io for 76 crates, and for those without a 0.20 release,
commits, pull requests and issues since 18:00 UTC on 23 October.

- **Result: no change for any chapter.** No crate a chapter waits for released anything,
  and no port was merged. No written chapter can leave its fallback or its pinned commit.
- **Released:** `bevy_persistent` 0.12.0 (24 October, 01:14 UTC), for Bevy 0.20, from #57
  (merged at 00:42); the older #55 was closed unmerged. No chapter uses it (Section 5.3);
  its row in Appendix A.2 moved to the 0.20 group.
- **Activity, not released:** `bevy_gaussian_splatting` #240 got its owner's review
  (23 October, 19:28 UTC: two fixes asked, a headless example that waits for ever on
  clouds made with `Assets::add`, and `rust-version` 1.95.0 where the dependencies need
  1.97.1), and the contributor pushed both at 05:50 today (`fb00c2a5`); its CI waits for
  approval. Still the closest of the open ports to a merge, for Volume 3, Chapter 13's
  scanned hall. `bevy_behave` #20, an unrelated pull request, got a commit porting to
  Bevy 0.20; its main is still on 0.19. `egui-snarl` #106 (egui 0.37) got a commit, still
  blocked on `egui-probe` and `egui-scale`. Copper has a new design branch and no 0.20
  work.
- **Unchanged:** `bevy_fluent` (#61), `bevy_obj`, `bevy_stl`, `bevy_hanabi` (main at
  `77630ff1`), `big_space` (#83, #84), `bevy_slippy_tiles`, `bevy_mod_outline`, lyon,
  Vello, `bevy_svg` (#63), `vleue_navigator`, `bevy_landmass` (#195), `cu29`,
  `bevy_mod_openxr` (#212), `bevy_framepace` (#81), `seldom_state`, `bevy_egui` (0.43.1,
  egui 0.36), `egui_dock`, `egui_plot`. Bevy is still 0.20.0, Avian 0.8.0, `esp-hal`
  1.2.2, `espflash` 4.6.0; esp-rs/esp-hal#6587 has no reply.
- **esp32sim:** #281 was reviewed at 07:47 UTC by a collaborator, verdict "merge", with
  two points that do not block it and item 5 of #280 taken over. With the author's
  approval, a comment-only commit (`e308655f`), a line on the C6's clock source in the
  description and a reply were published at 09:55 UTC (`esp32sim-upstream.md`). A first-time contributor opened #282 (23
  October, 22:18 UTC) with the I²C `SR.resp_rec` fix, item 3 of #280, measured on a C3,
  reviewed "merge" too: the book's own pull request for it is no longer needed.
- **Changed in the plan:** Appendix A.2.

### 23 October 2026: the first frame on the S3's USB port

The author connected the ESP32-S3 again in the evening and said that its original
firmware is not needed: book firmware may be flashed onto it (the backup stays in
`~/esp32-backups`). It ran Chapter 14's serial firmware (`bench-1`); it was left with
`twin2-cell`, feature `loop`. A probe on the native USB port (`Describe`, then the frames
decoded) found two bugs that hide each other.

- **The lost zero.** After a reset, the port holds the tail of the bootloader's text
  (`I (99) esp_image: segment 2: paddr=… size=`, up to 64 bytes), and the node's boot
  `Hello` follows it without the zero that `send_task` writes first: one garbled frame,
  dropped. Cause: `esp-hal` 1.2.2's `UsbSerialJtagTx::write_async`
  (`usb/usb_serial_jtag.rs`, the same on main) writes a chunk into the IN FIFO before
  checking `SERIAL_IN_EP_DATA_FREE` and waits only afterwards, so a byte written while
  the bootloader's text fills the FIFO is lost without an error; the blocking `write`
  has the same order. Reported as esp-rs/esp-hal#6587 the same evening, with the
  author's approval, after a minimal reproducer showed it on 1.2.2 and on `main`
  (`planning/esp32sim-upstream.md`); Chapter 14 names the issue. Fix in the three firmwares
  (`ch14-node`, `twin2-node`, `twin2-cell`): `tx.flush().await` before the zero. On the
  board, three resets each: the bootloader's text, then the zero, then a clean boot
  `Hello` (uptime 0.15 s), then the answer to `Describe` (0.96 to 0.97 s).
- **Two `Hello`s on connect** (the race noted on 23 October in `esp32sim-upstream.md`):
  with the zero delivered, a host that opens the port after the boot gets the boot's
  `Hello` and the answer to `Describe`. `NodeInTheLoop` took the first and ended the
  session at the second ("the node restarted"), then connected again. Fix: a `Hello`
  whose `uptime_us` is not lower than the last one's is the same boot
  (`Connection::uptime_us`). New tests `tests/hil.rs` in `twin2-protocols` (feature
  `serial`, Unix), with a node played on a pseudo-terminal: one session for a node that
  boots while the twin connects (two sessions before the fix), two for a node that
  restarts. Chapter 14's `SerialNode` and `MqttNode` still take a second `Hello` as a
  restart; that only resets the device clock, which the next reading sets again, and the
  chapter now says so.
- **macOS hides the second `Hello` from the twin:** `serialport` 4.10.1 calls
  `tcflush(TCIOFLUSH)` while opening a port on macOS only (`posix/tty.rs`), which drops
  what the board held. With both fixes, `ch19_serve_cell --node-at usb` right after a
  reset received only the answer to `Describe` (uptime 2.46 s). On Linux (a Raspberry
  Pi gateway) nothing is dropped, and the race would have cost a session on every first
  connection after a boot.
- **Outputs:** Chapter 14's emulated runs move by 5 to 6 µs from the flush ("up at 7140
  us" is now 7145, the first reading 17178 µs, one byte of its frame, and 7212 → 7218
  after the reset); the old source reproduces the old numbers, so nothing else moved.
  The `--emulated` block was replaced by a new run (its temperatures differ by run:
  26.75 °C today with the old image too, against 23.66 °C in the book). Chapter 19's
  emulated 90 s and the board's 90 s, both with the fixes, print the book's lines
  unchanged (18 grips, 16 packed, cycle 4.82 s).
- **The probe:** an empty `Describe` frame is `01 01 00`. `ch19_serve_cell` with a node
  that `check_hello` refuses (here `bench-1`) prints nothing about it: the link retries,
  and the cell stops with "arm sent to ?". Not changed.
- **This Mac's toolchains:** `esp` is Espressif's 1.95.0.0; the pinned 1.98.1.0 is
  installed as `esp-1.98`, so firmware builds here need `cargo +esp-1.98`. `espflash` on
  the PATH is 4.1.0. A plain `cargo build` failed with "rustc 1.95.0-nightly is not
  supported", and a pipe ending in `tail` let the flash step run anyway, with the 16:55
  build of the same source: no harm, and noted for scripts (`set -o pipefail`).
- **Checks:** `cargo test -p twin2-protocols --features serial` (all pass; `hil` five
  times in a row), `-p ch19-commissioning -p twin2-app` (21 passed); clippy without
  warnings; `cargo fmt --check` in both workspaces; the six firmware builds (`ch14-node`
  serial, MQTT and BLE, `twin2-node`, `twin2-cell` with `pins` and `loop`) without
  warnings; `build_book.py check` (73 files, no errors) and `all --volume 2`.
- **Not done:** Chapter 19's Draft box: no program measures "the link's round trip" it
  asks for, and its second half needs a bench with switches and LEDs. Chapter 14's Draft
  boxes need the SHT40 and relay wired, Wi-Fi credentials, or Bluetooth.
- **Text changed:** Volume 2, Chapter 14 ("Frames on a serial line", two output blocks)
  and Chapter 19 ("The twin's side").

### 23 October 2026: readiness checked in the evening

The crates of the chapters not yet written, and of the written chapters that wait for a
release or run on a fallback or a pinned commit, were checked again at 18:23 UTC with
Appendix B's method: crates.io for 37 crates, and for those without a 0.20 release,
commits, pull requests and issues since 11:00 UTC.

- **Result: no change.** No crate a chapter waits for released anything, and no port was
  merged. No written chapter can leave its fallback or its pinned commit.
- **Releases:** none since the morning. `bevy_fluent` (0.15.0), `bevy_obj` (0.19.0),
  `bevy_stl` (0.18.0), `bevy_hanabi` (0.19.0), `big_space` (0.14.0-rc.0),
  `bevy_slippy_tiles`, `bevy_mod_outline`, `bevy_prototype_lyon`, `bevy_vello`,
  `bevy_svg`, `bevy_gaussian_splatting`, `vleue_navigator`, `bevy_landmass`, `cu29`
  (1.3.1), `bevy_mod_openxr`, `bevy_egui` (0.43.1), `egui_dock`, `egui-snarl`,
  `bevy_framepace`, `seldom_state` and `bevy_behave` are where this morning's entry left
  them. Bevy is still 0.20.0, Avian 0.8.0, `esp-hal` 1.2.2, `espflash` 4.6.0.
- **Activity, not for 0.20:** Copper merged documentation and CI changes (#1551, #1552)
  and is still on Bevy 0.19.1; `bevy_gaussian_splatting` #240 got one commit ("fix wgpu
  version error") and is still open; Avian closed #876 (a solver panic at high speeds)
  after its reporters confirmed that 0.8 fixes it, with no commit since 0.8.0.
- **esp32sim:** PR #281's checks ran and pass (`test`, `native-aarch64`); no review or
  comment yet on it or on #280. Upstream `main` moved to `a6e0b60e` (#270, nearby Wi-Fi
  networks), which also touches `esp32s3/src/bus.rs` and its tests. Merged locally onto
  it, the branch is clean: clippy with `-D warnings`, and 1,056 tests pass, 0 fail (with
  the ROMs of esp-rom-elfs 20241011, which `tools/fetch-rom-elfs.sh` calls byte-identical
  to 20260528's). The PR needs no update.
- **Changed in the plan:** nothing beyond this entry.

### 23 October 2026: the ESP32-S3, and the firmware in an emulator

Decision 14 revised and decision 34 added (Section 2): the author's team builds on the
ESP32-S3 and plans to move to the RISC-V ESP32-S31, and esp32sim, an ESP32 emulator in
Rust, runs the book's firmware.

- **Firmware (`volume-2/code/firmware/`):** S3 only. The chip is set once, in the
  workspace's dependencies, as `esp-generate` 1.4.0 writes it for the S3; the target is
  `xtensa-esp32s3-none-elf` with `build-std`, the toolchain `esp` 1.98.1.0. Pins moved
  off the S3's strapping and USB pins: the barriers to GPIO4, the cell's inputs to
  GPIO4–12 and its outputs to GPIO13–16. Every build compiles without warnings;
  `--no-warn-rwx-segments` silences the linker's warning about `esp-hal`'s RAM code.
- **The S31:** with the pinned crates, the serial and MQTT builds compile for
  `riscv32imafc-unknown-none-elf` with stable Rust; `esp-radio` 1.0.0-beta.1 refuses
  Bluetooth on it, and `espflash` 4.6 builds it a bootloader that cannot map
  `esp-hal`'s images (fixed on its main branch, unreleased).
- **Toolchain:** `esp` 1.99.0.0 cannot link `esp-hal` 1.2 firmware, `esp-generate`'s
  template included ("dangerous relocation: l32r: literal placed after use" in
  `__pre_init`); 1.98.1.0 links it. Not yet reported upstream.
- **esp32sim** (`mikroverk/esp32sim` at `20117b08`): its S3 runs Chapter 14's node and
  Chapter 19's cell controller after six fixes, all for things ESP-IDF firmware never
  exercised: SYSTIMER's reset value and comparator bits, the timer groups' reset value,
  prescaler and immediate alarms, the I²C status bit `esp-hal` reads, and byte access to
  the radio's registers (`volume-2/code/vendor/esp32sim/`), plus the FPU enabled at
  power-on, in the book's code, to be checked on silicon. Its own tests pass with them.
  Upstream: issue mikroverk/esp32sim#280 (all items, the I²C bit as a question) and pull
  request #281 (SYSTIMER, timer groups, S3 bus), from the author's account; texts in
  `planning/esp32sim-upstream.md`. On a board, CPENABLE reads 0xff at the application's
  start, and the cell controller's 90 s run matches the emulated one.
- **Book code:** `ch14_esp32::emu` (the emulated chip, the chip on the simulated bench,
  an emulated node behind a pseudo-terminal), `ch14_emulated_node`, `ch14_serial_node
  --emulated`, `ch19_serve_cell --node-at LINK`; the bench's script moved to
  `ch14_esp32::story`. The emulated node tells `ch14_node_sim`'s story, the same on
  every run, and the emulated cell runs Chapter 19's 90 s as the simulated one does.
- **Text:** Volume 2's preface, Chapter 14 (the reference board, the toolchain, the
  S31, "Without a board"), Chapter 16 (TWAI on the S3), Chapter 19 (the binary in the
  loop without the chip).

### 23 October 2026: Volume 1's BRP pitfalls, and false jams on the fast line

Two leftovers that needed no crate: Section 12's open item on Volume 1, Chapter 17, and
the jams that the twin's watch reported on `line1-fast` (Volume 2, Chapter 12's entry:
"not from this chapter, not looked into").

- **Volume 1, Chapter 17,** checked against `bevy_remote` 0.20.0: `process_request_batch`
  (`http.rs`) awaits each request's answer before sending the next, and
  `process_remote_requests` drains the channel with `try_recv` in `RemoteLast`, so a
  batch *normally* takes a frame per request; `RemoteHttpPlugin` has `with_port` and
  `with_address` but no setter for `render_port`. "When requests run" says so for
  batches, the render port's paragraph says it cannot be changed, and the pitfalls gained
  the render port (under "The port is taken") and "A batch as a transaction".
- **The jams, reproduced headless:** `twin2-headless --plant line1-fast --physical
  --hours 1 --seed 42 --report --obstacle-at 9999` (an obstacle that never comes, so
  that the report lists the watch's alarms) printed eight jams after minute 50, "held by
  nothing ahead", seven of them 4.32 m before the stop: the entry spot. The alarm log
  keeps the last eight alarms only (`AlarmLog::CAPACITY`); there were more.
- **Cause, false jams:** a part kept its `AtRest` record from the last belt's queue. The
  watch skips parts that have arrived, so a part that moved up in a queue between two
  looks still has the record when its station takes it. Set onto the next belt at rest,
  in a tick in which the watch looks (one in sixteen), its rest counts as unexplained
  since the old time, more than a second ago: a jam at once. The next look sees it
  moving, so nothing else happened. On `line1` the belts run at 0.21 m/s, the watch
  sees every move up, and no part carries a record over: Chapter 10's quiet hour holds.
  On `line1-fast` (0.70 m/s) a move up takes less than a look's interval.
- **Fix:** `forget_the_last_belt` in `twin2-physics/src/watch.rs`, an observer on
  `Insert<OnBelt>` that removes `AtRest` and `Jammed`: a part set onto a belt starts
  with a clean record. New test `a_part_set_on_the_next_belt_is_not_jammed_by_its_last_queue`
  (`tests/watch.rs`, `line1-fast`'s cycles and belts without the cell, 20 minutes): six
  jams at Drill's entry before the fix, none after.
- **Cause, real stalls (not fixed):** with the fix, two hours of `line1-fast` still
  raise six jams, 0.18, 0.30 and 0.54 m before the stop: places 2, 3 and 5 of a queue.
  The part is asleep (`Sleeping`, sleep timer 0.5 s, no solver body), the part ahead was
  taken, and the queue moves again after 2.25 to 3.25 s. Avian 0.8 wakes an island when
  a touching contact stops generating constraints (`apply_contact_status_change` in
  `dynamics/solver/plugin.rs`), which is what Chapter 8 says ("removing a contact wakes
  the island behind it"), and removing a body from an island (`BodyIslandNode::on_remove`)
  wakes nothing; why the wake is sometimes missed was not found. The watch is right to
  report these, and Chapter 10's "the twin's parts never jam on their own" does not hold
  on `line1-fast`.
- **The fix changes results on the fast plants.** It changes no rule of the simulation,
  but removing the records moves parts between archetype tables at other moments, and
  Avian's iteration follows the tables (Chapter 11, "Order"). `line1-fast`'s first hour,
  seed 42, deterministic in two runs: 756 good parts before, 759 after (Inspect blocked
  36.6 and 36.4%). On `line1`, Chapter 10's obstacle run reproduces the book's output
  line for line.
- **Checks:** `cargo test -p twin2-physics` (all pass); `cargo fmt --check`; clippy shows
  the same four `type_complexity` warnings before and after (`delivery.rs`,
  `vehicles/follow.rs`, two in `watch.rs`); `build_book.py check` (73 files, no errors)
  and `all --volume 1`.
- **Not done, for the author to decide:** whether to also make a taken part wake the
  queue behind it (it changes the physics, and Chapter 8's statement), and then to
  refresh the outputs of the fast plants once: Chapter 11's calibration and
  `line1-fast-calibrated.line.toml`, Chapter 12's runs on `line1-agv` and
  `line1-fast-calibrated`, Chapter 19's on `line1-commissioning`; Chapter 10's text (the
  clean record, the fourth test). The scratch instrumentation was removed.
- **Changed in the plan:** Section 12.

### 23 October 2026: Volume 2, Chapter 18, up to its Copper section

The readiness check of the morning (next entry) left no chapter ready, but Chapter 18 was
ready to write up to Copper under Section 10's rule, section by section, as Chapter 12
was: `zenoh` and `ros2-client` do not depend on Bevy, and only Copper waits for Bevy
0.20. The Copper section stays in sketch form, with a note. No twin piece (decision 27).

- **Written:** robots as devices; Zenoh (keys, sessions and modes, its own runtime, the
  robot on the network); a Zenoh source for the signal layer, with the robot's
  liveliness token as the link and commands as queries whose replies acknowledge them;
  the application as a queryable, answered from a snapshot in `Publish`; the robot as an
  entity hierarchy, tinted by quality; ROS 2 in one section; talking to ROS 2 without
  installing it, through `ros2-client` on DDS and through Zenoh by hand (`rmw_zenoh`'s
  key, CDR, attachment and liveliness tokens); why messages do not arrive; `r2r` and
  `rclrs` as pointers; the twin as a ROS 2 node, tested against ROS 2 Lyrical; when not
  to use these, pitfalls, summary and five exercises. About 7,100 words of prose with
  the Copper sketch, two diagrams, one screenshot. The author asked to keep the length.
- **Code:** the crate `ch18-robots` with `zenoh` 1.10.1 (TCP only), `ros2-client`
  0.11.1 (features `dds` and `lyrical`), `cdr-encoding` 0.11.0, `twin2-io`,
  `twin2-signals` and `twin2-physics` (Chapter 9's kinematics and trapezoid, Chapter
  12's drive). Modules `arm` (the SCARA's controller and its postcard messages),
  `robot` (the controller behind a Zenoh peer, on a thread of its own), `source`
  (`ZenohSource`, a `twin2-io` driver; addresses `key#field` in the tag map), `server`
  (`StateServer`), `view` (the hierarchy), `ros` (message structs, `rmw_zenoh`'s wire
  format), `vehicle` (velocity commands with a watchdog), `twin` (the simulated robots of
  the ROS 2 programs). Programs `ch18_zenoh` (headless), `ch18_robot_view` (window),
  `ch18_ros2` (headless; `--external`) and `ch18_rmw_zenoh` (headless; `--router`);
  8 tests, two of them on messages and attachments captured from ROS 2 Lyrical, one on
  the Zenoh source against a robot in the same process.
- **Tested against ROS 2 Lyrical** (`ros:lyrical`, Ubuntu 26.04, with `rmw_zenoh_cpp`
  0.10.6 and the demo packages added): `ch18_rmw_zenoh` from the Mac through the
  container's router on port 7447; `ch18_ros2` built for Linux in `rust:1.99.1-bookworm`
  (6 min 51 s into an empty target volume) and run in a container on the same Docker
  network as a ROS 2 container on Fast DDS. Both ways: `ros2 node list` shows `/twin`,
  `ros2 topic echo` decodes its joint states (50.07 Hz by `ros2 topic hz` on Zenoh), and
  all 20 commands of `ros2 topic pub /cmd_vel` arrive.
- **Findings:**
  - A Zenoh client connected straight to a peer gets no `Delete` for the peer's
    liveliness token when the peer closes (none in 5 s); a peer subscriber gets it in
    1.8 ms. The source's session is a peer for that reason.
  - Zenoh runs six threads of its own (five pools) and panics on tokio's current-thread
    scheduler (`block_in_place`).
  - `rmw_zenoh` drops a sample without its 33-byte attachment ("Unable to obtain
    attachment").
  - `ros2-client` 0.11.1's Zenoh backend receives from C++ nodes, but publishes
    `JointState` and `Twist` under a placeholder hash (`RIHS01_000…`): a C++ subscriber
    never gets them, and `ros2 topic info` counts no publisher.
  - Over DDS, `ros2 node list --no-daemon` came back empty while the daemon listed
    `/twin`; the topic's type hash shows as `INVALID`; in one process, the commands of
    the first 0.8 s are lost to discovery (12 of 20 arrive), against 20 of 20 on Zenoh.
  - DDS discovery does not reach the Mac from Docker Desktop's containers.
  - Lyrical's default middleware is `rmw_fastrtps_cpp` (`ros2 doctor --report`); its demo
    talker publishes `example_interfaces/msg/String` on `/chatter`.
  - The hashes of `JointState` and `Twist` are the same in Jazzy, Kilted and Lyrical.
  - ROS 2's C++ serializer leaves garbage in CDR padding; the tests compare decoded values
    where a message has padding.
  - `ros2 topic pub --once` waits for a matching subscription and hangs when only raw
    Zenoh subscribers listen.
  - A robot that restarts runs at its default speed again; the device source resends the
    confirmed 50 percent after the reconnection, not the refused 150 percent.
- **Checks:** `run_examples.py --volume 2 --package ch18-robots --tests`: the four
  programs pass, and of the tests of the volume's 32 crates, 30 passed and 2 failed,
  `ch19-commissioning` and `twin2-physics`, while a Linux build ran in Docker and other
  programs ran beside them; the run's details were not kept. Run alone afterwards, both pass
  (`cargo test -p twin2-physics`, `-p ch19-commissioning`). No warnings; `cargo fmt
  --check`; `build_book.py check` (73 files, no errors) and `all --volume 2`.
- **Not done:** the Copper section; the twin's optional piece (an exercise); RViz (the
  joint states were checked with `ros2 topic echo` only); `zenoh-bridge-ros2dds`, named
  but not tested; a URDF file (an exercise).
- **Left on the machine:** Docker images `ch18-ros2:lyrical` (1.6 GB) and `ch18-builder`
  (2.1 GB), `ros:jazzy-ros-base` and `ros:kilted-ros-base` (1.3 GB each), the volume
  `ch18-target` (14.3 GB, the Linux build) and the network `ros2net`.
- **Text changed elsewhere:** Volume 2's preface (status) and `volume-2/README.md`.
- **Changed in the plan:** Sections 1, 10 and 10.2.

### 23 October 2026: readiness checked

The crates of the chapters not yet written, and of the written chapters that wait for a
release or run on a fallback or a pinned commit, were checked again at 11:20 UTC with
Appendix B's method: crates.io for all of them, and for those without a 0.20 release,
commits, pull requests and issues since 17:00 UTC on 22 October.

- **Result: no change for any chapter.** No crate a chapter waits for released anything,
  and no port was merged. No written chapter can leave its fallback or its pinned commit.
- **Released:** `bevy_pkv` 0.17.0 (23 October, 01:04 UTC), for Bevy 0.20, from #80 and
  #81. No chapter uses it (Section 5.3); its row in Appendix A.2 moved to the 0.20 group.
- **Activity, not for 0.20:** Copper's master moved (#1543 to #1550, logging and runtime
  work) and is still on Bevy 0.19.1 and Avian 0.7, with no 0.20 PR; `big_space` #84 (the
  `CellCoord` fix) and `bevy_gaussian_splatting` #240 (a clippy fix on the evening of 22
  October) are still open; Avian has a new PR (#1073, a gravity component) and a comment
  on an old issue (#876), and no commit since 0.8.0.
- **Unchanged:** `bevy_fluent` (#61 not merged), `bevy_obj`, `bevy_stl`, `bevy_hanabi`
  (main at `77630ff1`, #582 without a fix), `bevy_slippy_tiles`, `bevy_mod_outline`, lyon,
  Vello, `bevy_svg`, `vleue_navigator`, `bevy_landmass` (draft #195), `bevy_mod_openxr`,
  `bevy_egui` (0.43.1, egui 0.36), `egui_dock`, `egui-snarl`. Bevy is still 0.20.0, Avian
  0.8.0.
- **Changed in the plan:** Appendix A.2.

### 23 October 2026: Volume 3, Chapter 13, up to its scans

The author accepted the proposal's split (decision 32: questions D1 and D2) and said that
no RTX machine is planned (D5). Chapter 13 became *Realistic Views* and was written the
same day, up to its section on scanned halls, in a new crate `ch13-realistic-views`
(Bevy with `area_light_luts`, `experimental_pbr_pcss`, `free_camera` and `bevy_solari`;
`wgpu` 30.0.1 without features, for the probe). The old sketch's content is the last
section, as a plan.

- **Programs:** `ch13_two_views` (window: the presentation and engineering looks of one
  world, on render layers 0 and 1, each camera rendering into an image),
  `ch13_sun_path` (headless: NOAA's solar position for Munich), `ch13_daylight` (headless
  render: six times of 21 June with a fixed and an automatic exposure, a contact sheet),
  `ch13_plant_materials` (window, and `--no-sky-light`), `ch13_view_costs` (headless
  render: frame times of nine steps) and `ch13_photo_mode` (headless render: Solari's
  path tracer, 6,000 samples, and `--raster`). 11 tests: the solar position against
  NREL's SPA example within 0.03 degrees and the solstice noon heights, the hall's two
  layers and its meshes ready for rays, the status reaching both looks, the adapter
  classification, mesh preparation, the quality levels.
- **Measured on the M4 Pro:** the solar position against NREL within 0.03 degrees;
  the presentation offscreen at 1280×720 costs 9.9 ms (Low) to 17.2 ms (High) against
  2.1 ms for the drawing, the 24 rect lights about 6.5 ms and bloom 6 to 7 ms (under
  1 ms in an earlier, windowed version of the bench, unexplained); the path tracer 6,000
  samples in 110 s, 18.3 ms per sample, offscreen. Windowed measurements were paced at
  60 Hz whenever the window was covered, so the bench and the photo mode render
  offscreen.
- **Bevy 0.20 bugs found, worked around, reports drafted and not filed:**
  - anisotropic materials render uniformly white under directional and point lights,
    Bevy's own anisotropy example material included (`specular_anisotropy` squares the
    already squared roughness, `ab = roughness * roughness`; not confirmed as the
    cause). The chapter uses isotropic steel;
  - `TemporalAntiAliasing` on a camera with a viewport smaller than the window draws the
    picture shifted (viewport at x = 800) or cropped (at x = 0). `ch13_two_views` renders
    into images instead;
  - an inactive camera with `AtmosphereEnvironmentMapLight` panics
    (`prepare_atmosphere_probe_bind_groups`, an `unwrap` of the atmosphere's uniforms);
  - `SolariPlugins` sets `DefaultOpaqueRendererMethod::deferred` for the whole app, and a
    camera without `DeferredPrepass` then panics in the prepass queue (`prepass/mod.rs`,
    line 1425). The photo mode adds `RaytracingScenePlugin` and `PathtracingPlugin` only.
- **Behaviors, not bugs, that the chapter documents:** the environment light's intensity
  is read on insertion; `AutoExposurePlugin` is not in `DefaultPlugins`; clustered decals
  are off on macOS; Solari takes one environment light from the first active camera; rect
  lights cast no shadows; the atmosphere's aerial perspective applies indoors; macOS paces
  a covered window at 60 Hz and can capture it black (two windowed runs of the photo mode
  came out black while the author used the Mac, which is why it renders offscreen now).
- **Text changed elsewhere:** Volume 3's preface (scope, status, Chapter 13 as the
  exception to the organizing idea), Part II's introduction, `SUMMARY.md`, the capstone
  sketch (Chapter 13's pieces), `volume-3/README.md` and the top-level README; Volume 1's
  preface, Chapter 18 (a forward reference to Volume 3) and Appendix D (the realism
  features); Volume 2, Chapter 20 (what Volume 3 adds). The old sketch file and its
  generated chapter are removed.
- **Not done:** the twin piece (waits for the tagged twin, Section 9.7); the scanned-hall
  section (waits for `bevy_gaussian_splatting`).
- **Changed in the plan:** Sections 1, 2 (decision 32 and its effects), 6.2, 9.7, 10,
  10.1, 10.2 and 13 (open decision 33); `realistic-rendering-proposal.md` (D1, D2 and D5
  decided, Section 9.1).

### 23 October 2026: realistic rendering, analyzed

The author asked whether high-quality, close to realistic rendering (Solari, DLSS)
belongs in Volume 3 or starts a Volume 4. The analysis, the trial and the proposal are
in [`realistic-rendering-proposal.md`](realistic-rendering-proposal.md), with the
trial's screenshots in `rendering-trial/`.

- **Read in the 0.20 sources:** `bevy_solari` (required GPU features, camera, mesh and
  material requirements, lights, limits), `bevy_anti_alias`'s DLSS module, `dlss_wgpu`
  6.0.0 (SDK, build and shipping), and `wgpu-hal` 30's ray-query support per backend.
  New in 0.20: Solari on Metal.
- **Trial on the M4 Pro:** Bevy's `solari` example in a scratch crate (2 min 51 s, 7.2
  GB of target directory, outside the repository). Real-time lighting 6.6 ms per frame
  at 1280×720, 9.8 ms with ReSTIR, too noisy to show without DLSS; the reference path
  tracer clean after 3,000 samples, about 20 s; the same scene on the rasterizer 4.7
  ms, clean but without bounced light. On M1 and M2 Macs Solari fails (#26131).
- **Surveyed:** the crates around realism, walkthroughs, audio, XR and synthetic data
  (`bevy-tnua` and `bevy_kira_audio` on 0.20, `bevy_mod_openxr` a PR, Skein an rc,
  `bevy_zeroverse` on 0.20). On Bevy's main, for 0.21: Solari's point, spot and rect
  lights and alpha-masked materials.
- **Not done:** DLSS (needs NVIDIA hardware); the twin's hall under either renderer
  (the proposal's next steps).
- **Changed in the plan:** Section 13 (open decision 32, made a decision later that day:
  the next entry).

### 22 October 2026: a clean build, Hanabi's material bind groups

With the target directories deleted (the disk had 776 GB free), the leftovers that needed
a clean build or a run were done, and the crates were checked once more.

- **Volume 2, Chapter 17's build time:** `cargo build -p ch17-rerun --examples` into an
  empty target directory, with `--timings`, took 5 min 58 s (4,212 s of CPU on 14 cores,
  Apple M4 Pro; VS Code held one core). The chapter now says six minutes, not four and a
  half. Bevy's crates were 45% of the CPU time (`bevy_pbr`, `bevy_ui` and
  `bevy_feathers` come with the twin's crates), the two Arrows 13%, Rerun's `re_*` crates
  8%. The target directory came to 12 GB. `cargo tree -e normal` still counts 682 crates
  for `ch17-rerun` and 488 for `ch17-recording`.
- **`bevy_hanabi` at `77630ff1`**, the two findings of Volume 3, Chapter 12 that were
  read in the source but not run, tried in a test program in a scratch clone (Hanabi's
  example setup, two effects of 8 x 8 images, one 2D texture slot):
  - two effects with the same texture slots and different images, a disc and a white
    square: both draw discs. The square alone draws squares. Since #560 the material's
    textures are in the `spawner@2` bind group, cached by `PropertyBindGroupKey` (property
    buffer, binding size, texture layout) without the images; 0.19.0 cached them by
    layout and image IDs. The same symptom as Hanabi's #167 of 2023;
  - the effect's image replaced at frame 60, same handle, by a 32 x 32 disc: still squares
    at frame 300. By an 8 x 8 disc: discs, as the chapter says. The image-change handling
    removes entries from a map that nothing fills since #560.

  None of the chapter's programs gives two effects different images, so none is
  affected. Reports for this and for the swizzle bug (`src/graph/expr.rs:1180`, an
  operand written without parentheses) are drafted, with the test program, and not filed.
- **Readiness:** no change since the evening's check. No release of any crate a chapter
  waits for; Hanabi's main still at `77630ff1`. `bevy_gaussian_splatting` #240 got a
  clippy fix (19:21 UTC) and is still blocked, with no review; `big_space` #84 fixes a
  `CellCoord` subtraction, not the port; Copper's new PRs (#1549, #1550) are not for
  0.20.
- **Checks:** `build_book.py check` (73 files, no errors) and `all` for Volumes 2 and 3.
- **Not done:** the programs and tests of the two volumes were not rerun from the empty
  target directories; nothing in the code changed, and every one passed earlier today.
  The twin's screenshots of Volume 2, Chapters 8 to 10, whose commands are not recorded.
- **Text changed:** Volume 2, Chapter 17 (the build time); Volume 3, Chapter 12 (the
  cached bind group, as run, the shared images, and a pitfall).
- **Changed in the plan:** Sections 10 and 10.2.

### 22 October 2026: Volume 2, Chapter 12, up to its navigation crate

Chapter 12 was ready to write with its fallback (Section 10): track-guided vehicles need
Avian 0.8 and `petgraph` 0.8.3, both released, and no navigation crate. It is written but
for its navigation-mesh section, under Section 10's rule; `vleue_navigator` and
`bevy_landmass` have no merged port. Written before the January cutoff, rather than at
it, so that Chapter 20 and the tagged twin need not wait for the cutoff to have their
vehicles.

- **Written:** two kinds of vehicle; the vehicle as a kinematic body (a differential
  drive with the limits of a data sheet, the body and its pose on the floor plan, line
  following with turns on the spot); routing on a graph (track nodes and segments as
  edge entities, a `petgraph` cache, A* on travel times, a closed aisle); traffic (zones,
  reserving a segment at a time or a block to the next waiting point, release, a
  deadlock in a corridor and a wait-for graph); seeing obstacles (Chapter 10's scanner on
  the vehicle, protective and warning fields); flat floors with `avian2d` and a fleet
  study; the windowed hall; the twin's tote carriers; when not to use vehicles as bodies,
  pitfalls, summary and five exercises. The navigation-mesh section stays in sketch
  form, with a note. About 5,700 words of prose, two diagrams, one screenshot.
- **Code:**
  - `twin2-physics::vehicles`: `drive`, `track`, `traffic`, `follow`, `fields`, `jobs`,
    and `body`, the Avian 3D adapter; everything but `body` works on the floor plan
    and knows nothing of Avian. A new collision layer, `FlowLayer::Vehicle`.
  - The twin's piece: `twin2-core::delivery` (`VehiclesConfig`, `ToteDock`,
    `DiscreteDelivery` and the discrete model), `twin2-physics::delivery`
    (`DeliveryPlugin`: a track laid from the packing belt's end, the fleet, jobs for full
    totes), the packers in `robot_cell` and the discrete cell packing into totes, the
    line file's `[vehicles]` table (`twin2-scenarios`), `tote_report` in the headless
    report, and the vehicles in the view (`twin2-viz::vehicles`). A new plant,
    `line1-agv`: the calibrated fast line with two vehicles.
  - The crate `ch12-vehicles`: the hall (`hall`), the corridor (`corridor`), the 2D
    adapter (`floor2d`); `ch12_drive`, `ch12_routes` and `ch12_fleet` (headless),
    `ch12_track_agvs` (window); 8 tests. `twin2-physics` has 6 unit tests in
    `tests/vehicles.rs` and 3 in `tests/delivery.rs`, `twin2-core` 3 in
    `tests/delivery.rs`.
- **Measured** (dev profile, Apple M4 Pro):
  - A blind kinematic vehicle pushed a 25 kg pallet 4.9 m and drove through a static
    wall; with its scanner it stopped 0.229 m before the pallet.
  - A route with a corner: stopped at the corner to the millimeter, turned 90° in 1.8 s,
    arrived after 18.2 s against 12.0 s at the speed limit. K1 to P1 in the hall: 67.9
    s against 47.0 s, 9.0 s of it turning.
  - The corridor: one segment at a time deadlocked after 8.1 s; blocks to the next
    waiting point let both arrive after 37.6 s, V2 waiting 17.2 s.
  - The fleet study, an hour at 72 totes: two vehicles delivered 46 (mean wait 674 s),
    three 68 (104 s), four 69 (53 s), five 70 (46 s). The hour with four in 2D and 3D:
    the same deliveries and waits, moving 74.27% against 74.29%, 93 against 101 µs per
    step.
  - The twin, `line1-agv`, seed 42, one hour: physical 757 good parts (756 without
    vehicles), Inspect blocked 36.5% (36.6%), a full tote waited 76.8 s, trips
    measured at 76.8 and 151.4 s; discrete with those trips 758 good, 36.6%, eight and a
    half times faster. With one vehicle: physical 623, Inspect blocked 46.2%, trips 72.3
    and 143.7 s; discrete with the two-vehicle trips 580.
- **Findings:**
  - Avian moves a kinematic body as told: it stops for nothing static or kinematic and
    pushes dynamic bodies. A kinematic body needs no `LockedAxes`.
  - Avian 0.8's `MoveAndSlide` slides along what it meets; a vehicle must stop. Its
    `cast_move` would serve as a bumper; the chapter uses the scanner.
  - `avian2d` and `avian3d` both add `bevy_transform_interpolation`'s plugins: in one
    app, the second panics ("plugin was already added in application") unless one
    `PhysicsInterpolationPlugin` is disabled; then both step their bodies (a test).
  - A controller that plans its stops with the whole service brake overshoots them by
    millimeters, because $\sqrt{2ad}$ falls faster near the stop than the drive can
    brake in a step; it plans with 80%.
  - A line follower's corrections of rounding errors rotate a standing vehicle (in 3D
    only: quaternions); only a turn on the spot rotates it now.
  - With Bevy's multithreaded executors, an empty headless hall cost about 220 µs a step;
    with the single-threaded one, 50 to 65 µs. The chapter's headless apps set it for
    every schedule.
  - A dispatcher that waits for idle vehicles to park sends them to the parking places
    and back; it now redirects them from the end of their reserved track.
  - Rust sums an empty list of `f64` to -0.0: the window's panel printed "-0 s".
  - The discrete mode's trip times depend on the fleet they were measured with.
  - In the twin's window at eight times real time, the jam watch reports jams at the
    infeed belts of `line1-fast` ("held by nothing ahead"), with or without vehicles:
    not from this chapter, not looked into.
- **Checks:** `run_examples.py --volume 2 --tests`: 108 passed, 0 failed (every
  program, windows included, and every crate's tests); no warnings; `cargo fmt --check`
  for the workspace; `build_book.py check` and `all --volume 2`.
- **Not done:** a screenshot of the twin with its vehicles (its views do not frame the
  track); the vehicles in the signal layer and VDA 5050; a scripted dispatch rule (an
  exercise).
- **Text changed:** Volume 2, Chapter 12 (partly written), the preface's status, and
  Chapter 20's sketch (its top note).
- **Changed in the plan:** Sections 1, 7.1, 9.5, 9.6, 10 and 10.2.

### 22 October 2026: the review's leftovers

The parts of the review of 16 October (`planning/review-2026-10-16.md`) that waited
for Avian's release or were found while fixing, and the leftovers of the Rerun refresh.
Each item of the review's section "Sketches, plan and repository" was checked against
the files of that day; those its line numbers point to in chapters written since, and
those already fixed in the plan, were left alone.

- **Layout statements:**
  - The README's tree gives `OUTLINE.md` and `examples/` to Volume 1 only, chapter crates
    to Volumes 2 and 3, and says no volume has sketches now. Its sketch example for a
    one-chapter PDF named Volume 3, Chapter 6, written on 19 October; it now names
    Chapter 13.
  - `tools/AUTHORING.md`: the layout block marks Volume 1's examples package; the
    builds section gives each workspace's `default-members` and covers Volume 3; the
    sentence on the tagged release is in the future tense, since no Volume 3 crate
    depends on Volume 2 yet.
  - `volume-1/book/OUTLINE.md` no longer points to `volume-3/sketches/`;
    `tools/SKETCHES.md` says Chapters 2, 4 and 5 of Volume 3 were written later on 16
    October, and spells out "Part II (Chapters 7–12) and Chapters 18–20"; Volume 1's
    preface no longer says Volumes 2 and 3 are laid out like it.
- **Sketches:**
  - "Ten crates" (Volume 2, Chapter 20; Volume 3, Chapter 15) is now twelve crates and
    the firmware's, the count of `twin2-*` crates in Volume 2's workspace.
  - Volume 2, Chapter 20: Volume 1's tag exists (`volume-1-twin`), and the top note no
    longer says `twin2-core` "can start now".
  - Volume 2, Chapter 12: VDA 5050 is a question for this chapter only; Chapter 13 is
    written without it.
  - Volume 3, Chapter 8: `twin2-viz` places stations and conveyors with `Added`
    systems, not observers (a loaded scenario's components arrive one at a time), and
    decorates parts with an observer; the sketch said observers for all.
  - Volume 3, Chapter 9: `bevy_svg` is no safe fallback while its port (#63) is open.
  - Volume 3, Chapter 13: the scanned hall goes in `twin2-viz-extras`, not
    `twin2-viz` (decision 30).
  - Volume 3, Chapter 15: the card names Chapter 3 as optional (decision 27) and
    Section 9.7; the binaries are `twin2-studio`'s, like Volume 2's `twin2-app` and
    `twin2-headless`; the open question on `TwinVizPlugins` is answered, as Section 9.7
    recorded on 22 October.
  - Reference forms: "Volume 1, Appendix E" in Volume 2, Chapter 5 and Volume 3,
    Chapter 7.
- **Found while fixing:**
  - Volume 3, Chapter 3: `compile` refuses a sensor whose period is not positive
    (zero, negative or NaN), which only a file can set, with "the period must be
    greater than zero"; a new test, `a_sensor_needs_a_period`. The chapter's sentence on
    the third check says so; the listing is included from the code.
  - `twin2-core`'s and `twin2-signals`' `stream_seed` assert in debug builds that an
    owner's name has no `/`, as Chapter 2's does, each with a test. No station name or
    tag in Volume 2's configurations has one (tags use `.`).
  - Volume 1, Chapter 26: with `desktop_app()`, mouse motion anywhere on screen wakes the
    focused viewer, since `reactive` reacts to device events and winit 0.30 delivers
    them to the focused app only (`DeviceEvents::WhenFocused`, its default; Bevy does not
    change it). The sentence on the frame counter said only a move over the window did.
- **Volume 2, Chapter 17:** `ch17_replay_panel`'s screenshot, retaken with
  `run_examples.py --screens`, is byte for byte the committed one.
- **Checks:** `ch03-node-graphs` 9 tests, `twin2-signals` and `twin2-core` all tests,
  no warnings, `cargo fmt --check` on the three crates; `run_examples.py --volume 3
  --only ch03` (2 passed) and `--volume 2 --only twin2` (4 passed); `build_book.py
  check` (73 files, no errors) and `build_book.py all` for the three volumes.
- **Disk:** the disk had 6 GB free, and 2 GB after these runs: Volume 2's
  `target/debug` was 560 GB (443 GB in `deps`, stale artifacts of earlier versions and
  feature sets), Volume 3's `target/` 217 GB. The two `incremental` folders (67 GB) were
  deleted; `deps` was left alone.
- **Not done:**
  - The first build of `ch17-rerun` was not timed again: it needs a clean target
    directory, and an idle machine.
  - The twin's screenshots of Volume 2, Chapters 8 to 10 (20 October, not done), and the
    review's editorial items (cross-cutting issues 2, 3, 6, 9 and 10).
- **Changed in the plan:** Section 10.2.

### 22 October 2026: readiness checked in the evening

The crates of the chapters not yet written, and of the written chapters that wait for a
release or run on a fallback or a pinned commit, were checked again in the evening
(about 17:30 UTC), with Appendix B's method: crates.io for all of them, and for those
without a 0.20 release, commits, pull requests and issues since the evening of 21
October.

- **Result: no change.** No crate a chapter waits for released anything, and no port
  was merged. Ready next: none in either volume. No written chapter can leave its
  fallback or its pinned commit yet.
- **Releases:** none. `bevy_fluent` (0.15.0), `bevy_obj` (0.19.0), `bevy_stl`
  (0.18.0), `bevy_hanabi` (0.19.0), `big_space` (0.14.0-rc.0), `bevy_slippy_tiles`,
  `bevy_mod_outline`, lyon, Vello, `bevy_svg`, `bevy_gaussian_splatting`,
  `vleue_navigator`, `bevy_landmass`, `cu29` (1.3.1, on `bevy_reflect_derive` 0.19),
  `bevy_mod_openxr`, `bevy_egui` (0.43.1, egui 0.36), `egui_dock`, `egui-snarl`,
  `bevy-persistent`, `bevy_pkv`, `bevy_framepace`, `bevy_renet`,
  `bevy_replicon_renet`, `aeronet` (0.22.0-rc.1), `seldom_state` and `bevy_behave` are
  where this morning's entry left them. Bevy is still 0.20.0, Avian 0.8.0.
- **`bevy_hanabi` #582**, a bug report against main at `77630ff1` (22 October, 16:45
  UTC, no fix yet): since #560, an effect's material textures are in its `spawner@2`
  bind group, and when a material image is not in `RenderAssets<GpuImage>`, the bind
  group is still created against the full layout. Bevy reports a validation error and
  quits, where 0.19 logged and skipped the draw. The report shows a missing file and
  guesses that an image still loading does the same. Checked on the pinned commit with
  a throwaway example in Chapter 12's crate (deleted after the run), the crate's
  `cylinder_effect` and its color map:
  - an image made with `images.add` (what the chapter does): drawn, ready at 5 s;
  - a PNG of 827 kB loaded through the asset server: drawn, three runs out of three;
  - a missing file: "Path not found", five validation errors ("Number of bindings in
    bind group descriptor (3) does not match the number of bindings defined in the
    bind group layout (5)"), then "Quitting the application due to Validation
    RenderError", with exit status 0;
  - an image whose handle is reserved at startup and filled 2 s later: the same, the
    app quitting about 1 s after start.

  Chapter 12's programs make both of their images in memory, so the bug does not touch
  them. The chapter now names #582 next to #577 and #578 and has a pitfall for it.
  #579, #580 and #581 are still open; Hanabi's main has no commit since `77630ff1`.
- **Other activity, not for 0.20:** `bevy_hanabi` #567 (a camera fix) closed as already
  merged; `bevy_svg` #64 (gradients) closed; Copper's master moved (#1526, #1539,
  #1540, #1542, #1544) but is still on Bevy 0.19.1 and Avian 0.7, with no 0.20 PR;
  `egui-snarl` #106 for egui 0.37 fails to resolve because it depends on two unmerged
  PRs of its own dependencies (`egui-probe` #34, `egui-scale` #8).
- **Unchanged:** `bevy_fluent` (#61 not merged), `bevy_obj` (no PR after the
  maintainer's offer in #39), `big_space` (draft #83), `bevy_landmass` (draft #195),
  `vleue_navigator`, `bevy_stl`, `bevy_slippy_tiles`, `bevy_mod_outline`, lyon, Vello,
  `bevy_gaussian_splatting` (#240), `bevy_mod_openxr`, `bevy_egui`, `egui_dock`. Avian
  has had no commit since 0.8.0.
- **Text changed:** Volume 3, Chapter 12 ("Hanabi at the pinned commit", and a pitfall).
- **Changed in the plan:** Sections 10 and 10.1, and Appendix A.

### 22 October 2026: Volume 2's refactorings 7 and 10

The last two of the twin's twelve refactorings (Section 9.3), which Chapter 20 needs and
every twin piece of Volume 3 relies on, were finished in the code.

- **Refactoring 10, line-wide state on the line entity:**
  - `LineKpis`, `KpiHistory`, `AlarmLog`, `PartSerials` and `SimSpeed` are components
    (`type_path = "twin"`), required by `ProductionLine`. `KpiHistory` and
    `PartSerials` went with the three the plan names, since the rebuild reset all four
    together and Volume 2, Chapter 3 had already named them.
  - A rebuild needs no resets: the new line brings fresh values, and keeps the old
    line's run state and speed. The core's systems read the line through `Single`; an
    observer or a system without a line is skipped.
  - `SimSpeed` is not saved. `TwinCorePlugin::speed` (`with_speed`) sets the first
    line's speed, where six programs inserted the resource before; a loaded line keeps
    the speed of the line it replaces.
  - Scenario format 2 (`twin2-scenarios`): the four are saved on the line, the header
    is the only resource; `line_state_onto_the_line`, the first migration, moves a
    format 1 file's resources onto the line entity. `line1-format2.scn.ron` is
    committed, saved by the ignored test, and a new test checks the migrated values.
  - Helpers for code that holds a `World`: `line_state`, `line_state_mut`, and
    `run_time_s`, which is zero before the first update, when there is no line yet;
    tests and batch loops that read the KPI resource before their first update use it.
- **Refactoring 7, the view split:** `TwinVizPlugins`, a plugin group of six:
  `TwinScenePlugin`, `TwinStationBoxesPlugin`, `TwinCameraPlugin`,
  `TwinSelectionPlugin`, `TwinPanelsPlugin` (the only one with UI, Feathers) and
  `TwinKeysPlugin`. A station's transform now stands at its footprint, unscaled; its
  box is a child (`StationBox`) that follows the station's size and `Pickable`, so
  that the physical view's `Pickable::IGNORE` on stations (Volume 2, Chapter 10)
  still takes the box out of mesh picking. Parts, labels and the selection box are
  placed from `Placement`.
- **Results unchanged:** `twin2-core`'s determinism and rebuild tests, the physical
  mode's determinism test, and Volume 2, Chapter 3's runs (179 good parts after a
  resumed third hour, the same 20 branches) give the same numbers.
- **Checks:** `run_examples.py --volume 2 --tests`: 102 passed, 1 failed, the window of
  `ch04_live_rules`, which caught a query conflict in the new `follow_stations` (two
  queries touching `Pickable`; `Without<Station>` on the boxes). After the fix the
  program and the other windows with the twin's view (`twin2-app`,
  `ch19_commissioning`) pass, and their screenshots match the book's, pixel for pixel
  but for one alarm's time stamp, which depends on when the file watcher sees a rule
  file. Every crate's tests pass, and nothing builds with warnings. `cargo fmt --check`
  passes for the whole workspace: the one line it had failed on since Chapter 19,
  `twin2-protocols/src/node/hil.rs:311`, an error message too long for 88 columns, is
  now wrapped (it is in Chapter 19's listing of `run`, regenerated).
- **Reruns for the text:** Chapter 3's save, resume and branch runs and its BRP session
  against `twin2-headless --serve`, now reporting format 2.
- **Text changed:** Volume 2, Chapters 1 (the rebuild), 3 (the twin's saved list, its
  format, the outputs of its runs, and the parenthesis on the twin's own move), 6 and 7
  (`TwinVizPlugins`, the line's `SimSpeed`), and the sketch of Chapter 20; Volume 3,
  Chapter 2 (the view split it relies on).
- **Not done:** a tag for the twin's release; it follows Chapter 20 (decision 30).
- **Changed in the plan:** Sections 1, 9.3, 9.6, 9.7, 10.1 and 10.2.

### 22 October 2026: Volume 3, Chapter 10, up to its outlines

Chapter 10 was ready to write with its fallback (Section 10), and it is written except
for its outline section, under Section 10's rule: `bevy_mod_outline` has no 0.20 work
(0.13.0 of 9 July is for Bevy 0.19; no 0.20 branch or pull request, no commit since).

- **Written:**
  - "What a highlight must do": four states, a channel each.
  - "A machine made of parts": the machine above its two models, `Hovered` for
    descendants, bubbling.
  - "Deriving the highlight": `Highlight` with its precedence (`strongest`), derived
    every frame with `set_if_neq`.
  - "Highlighting without outlines": status colors on each machine's own material, gizmo
    boxes with dashed hidden edges, a pulsing alarm marker, a tint.
  - "Selecting": click, toggle, window and crossing rectangles, one selection for
    several views.
  - "Mesh picking or collider picking", in six subsections, and the walkthrough, the
    twin's piece, when not to use them, pitfalls, summary and five exercises.

  The top note says what waits for `bevy_mod_outline` and that the outline section is
  dropped at the cutoff if the crate is still missing. About 6,000 words of prose.
- **Still planned:** "Outlines with bevy_mod_outline" (vertex extrusion and jump flood,
  outline normals on Chapter 7's split vertices, occlusion, composite objects, outlines
  as the shared channel) and `ch10_outline_modes`.
- **Code:** the crate `ch10-selection`, on Avian 0.8 (`3d`, `parry-f32`, `parallel`,
  `collider-from-mesh`, `bevy_picking`) and Chapter 7's crate; Chapter 4's for the
  camera (dev-dependency).
  - `ch10_select_cell` (window): six machines, each Chapter 7's housing and fixture,
    loaded from Chapter 7's assets; P switches the backend, T the hover style;
    `--detail K`, `--colliders`, and `--demo`, which drives the mouse's pointer with
    `PointerInput` messages and prints the backend's median cost on exit.
  - `ch10_pick_cost` (headless): 400 pointer rays by detail, by hall size, where hits
    land, and colliders with physics paused.
  - `TimedMeshPickingPlugin`: `MeshPickingPlugin`'s resource and system, with a clock
    around `update_hits`.
  - 6 tests, one diagram, one screenshot.
- **Measured** (dev profile, Apple M4 Pro):
  - Per ray, one housing: 3.5 µs through 560 triangles to 498 µs through 508,364
    (about 1 ns each); hull 0.66 to 4.7 µs; triangle-mesh collider 0.15 to 0.23 µs
    (built in 0.3 to 168 ms).
  - Halls of 1 to 1,000 light housings: 3.0 to 13.3 µs per mesh ray, 0.14 to 0.42 µs per
    collider ray.
  - Where hits land: on the housing, the hull is off by more than 1 mm on 165 of 199
    hits (median 387 mm, up to 418, the open front), with 12 false hits; the
    decomposition on 147 (median 390 mm); on the fixture, the hull up to 85 mm (filled
    V-grooves), the decomposition up to 6 mm. Triangle meshes are exact.
  - In the window, per frame: 35 to 42 µs by triangles (six runs), 3.8 and 4.3 µs by
    colliders; with `--detail 34`, 1,277 against 5.3 µs. A one-off probe: a `par_iter`
    over the cell's 43 mesh boxes took a median 47.5 µs, an `iter` 0.5 µs.
  - An update with 100 static colliders: about 15 µs more with physics running than
    paused (25 under load).
- **Findings:**
  - Avian adds a collider to its trees in an observer when it is inserted, so static
    colliders spawned while physics is paused are found. `transform_to_position` runs in
    `FixedPostUpdate` even while paused, but `update_moved_collider_aabbs` only in
    `PhysicsSchedule`: a collider moved while paused is found neither where it is nor
    where it was, until a step (a test pins it).
  - `PhysicsPickingDiagnostics::update_hits` is reset at the start of every physics
    step, which runs before `Update`; read it in `PreUpdate`, after the backend.
  - `Hovered` covers descendants and follows only the mouse pointer; it is immutable and
    inserted on change. `PointerClick` fires after a drag that ends where it began.
  - Changed in 0.20: `Aabb3d` and the other bounding volumes moved to `bevy_shape`
    (`bevy::shape`, also in the prelude).
  - `run_system_cached` refuses capturing closures; the measuring program uses
    `run_system_once_with`.
- **Not done:** an occlusion-aware box selection; hover for touch pointers (an exercise);
  the probe of the parallel pass is not part of the program (an exercise).
- **Text changed:** Volume 3: Chapter 10 (partly written), Chapter 15's sketch (its
  Chapter 10 row and selection bullet, and its top note, which still listed the
  inspector and a replication transport as unreleased), the preface and the README.
- **Changed in the plan:** Sections 1, 5.1, 7.2, 9.7, 10, 10.1 and 10.2.

### 22 October 2026: chapter status

A summary of what is missing, partly written and waiting, from the chapters' files and
the code, in a new Section 10.2. No crate was checked again; the crate states are those
of the readiness check below. In the code, refactorings 7 and 10 are still partly done
(`twin2-viz/src/lib.rs`, `twin2-core`'s `kpi.rs`, `events.rs` and `control.rs`), and the
repository has no tag for the twin's release yet.

- **Found:** the top note of Volume 3, Chapter 15's sketch still lists the inspector and
  a replication transport as not released; both are (17 and 21 October). Corrected with
  Chapter 10, the entry above.
- **Changed in the plan:** Sections 1 and 10.2.

### 22 October 2026: Volume 3, Chapter 11, up to its unreleased crates

`bevy_ecs_tilemap` 0.20.0 made the tilemap section ready, and the sections that need no
crate were written with it; the chapter is partly written, under Section 10's rule.

- **Written:**
  - "How f32 runs out".
  - "Three remedies": a local origin (`SiteOrigin`, an `f64` reference, east/north/up
    to Bevy's axes), double precision in the model, and the floating origin as an idea,
    with a hand-built integer cell and `f32` offset.
  - The Web Mercator arithmetic of map tiles (tile indices, meters per pixel, the
    1/cos φ stretch: 1.50 in Munich, 1.56 at 50° N, 1.68 in Hamburg).
  - "Grids as tile entities", in six subsections.
  - Putting it together, when not to use the crates, pitfalls, summary and five
    exercises.

  The top note says what waits for which crate and that a missing crate's section is
  dropped at the cutoff. About 5,900 words of written prose.
- **Still planned:**
  - `big_space` (0.14.0-rc.0 on Bevy's rc.2, draft #83 unchanged since 8 October).
  - Avian's `f64` next to it.
  - The `bevy_slippy_tiles` half of map tiles, with the program `ch11_site_map`.
  - The twin's piece.
- **Code:** the crate `ch11-maps-and-grids`, with `bevy_ecs_tilemap = "0.20.0"` in its
  own manifest (one Bevy, no duplicate egui or wgpu).
  - `ch11_precision` (headless): a vehicle at a UTM northing takes 5 distinct positions
    in 121 frames, 121 with a local origin. A gripper seen through `GlobalTransform` is
    53.254 mm off with UTM coordinates in transforms, 0 with a local origin, 12.210 µm
    with cells and offsets.
  - `ch11_cell_grid` (window): a 100 × 100 SIR epidemic (30,000 agents) and a warehouse
    floor of 675 tiles, 176 of them rack locations, both clickable, with an egui panel.
  - `ch11_tile_budget` (headless, offscreen, the method of Chapter 12's budget).
  - 11 tests, one diagram, one screenshot.
- **Findings on `bevy_ecs_tilemap` 0.20:**
  - `TilemapId` is a plain `Entity`, not a relationship. A tile that outlives its map and
    changes panics in the crate's extraction (`extract.rs`, `NotSpawned`; probed); make
    tiles children of the map.
  - `TilePos::from_world_pos` expects map space. The crate's `mouse_to_tile` example
    undoes `Transform` only, which is wrong under a parent; use the inverse of
    `GlobalTransform`.
  - Only changed tiles are extracted, and one changed tile rebuilds its chunk's mesh
    (64 × 64 tiles by default).
  - `TileColor` has no `PartialEq`, so `set_if_neq` does not apply.
  - The crate sets `COPY_SRC` on every map image in `Update`, every frame.
  - Tiles are not pickable by Bevy's picking.
  - The neighbor helpers stop at the map's edge.
  - `TilemapBundle` is a bundle, not required components.
- **Measured** (median of 60 frames, dev profile, Apple M4 Pro):
  - About 0.37 µs per changed tile per frame: a million changing tiles take 377 ms.
  - 1 % of a million tiles take 75.5 ms spread out and 17.3 ms in a band (chunk
    rebuilds).
  - A million static tiles take 7.8 ms.
  - A texture rewritten every frame takes 5.3 ms.
  - The epidemic changes 8,518 of 10,000 tiles on day 60.
- **Not done:**
  - Hexagonal maps are described from the source, not run.
  - Whether a saved map keeps its links (`TilemapId` may share the
    `Component::map_entities` gap of Avian's joints) was left out of the text.
  - The benchmark's other runs were disturbed by parallel builds; a rerun on a quiet
    machine the same afternoon reproduced the table within 2 %.
- **Changed in the plan:** Sections 7.2, 10 and 10.1.

### 22 October 2026: Volume 3, Chapter 14, and decision 4

Chapter 14 is written, on `bevy_replicon` 0.45.2 with `bevy_replicon_renet2` 1.0.0 and
`bevy_replicon_quinnet` 0.21.0, and on lightyear 0.31.0, released the day before; its
trial settled decision 4 (Section 2).

- **What was built:** the crate `ch14-multi-user`:
  - the line's model (`model.rs`) and its simulation, for the server only (`sim.rs`);
  - commands, roles, the pure `check` and the `AuthorityPlugin` (`commands.rs`), and the
    client's desk (`desk.rs`);
  - identities in netcode user data (`identity.rs`);
  - an adapter per stack (`net_replicon.rs` for both Replicon transports,
    `net_lightyear.rs`);
  - the client's view and operator panel (`view.rs`);
  - the chute, Avian on the server only (`chute.rs`), and the hand-written
    interpolation (`smooth.rs`);
  - the trials (`trial.rs`, `chute_trial.rs`), with a counting UDP relay (`relay.rs`).

  Six programs: `ch14_mirror`, `ch14_line_server` (`--demo`), `ch14_line_client`
  (window), `ch14_stack_trial`, `ch14_chute_trial` and `ch14_chute_view` (window). Two
  test files with seven tests, one of them a whole session over each netcode stack. Two
  diagrams and two screenshots. The prose is about 5,900 words.
- **The trial** (a viewer through the relay and an operator, the line at speed 1 and 10,
  five-second windows):
  - Updates per second at speed 10: Replicon 10, lightyear 52 to 57 over four runs.
    Lightyear's send interval is a timer in virtual time, and the line speeds up
    virtual time. Its payload was three to four times Replicon's (1,674 to 2,178 against
    506 to 546 bytes a second), the wire 1.6 to 1.9 times as much (5.8 to 6.6 against
    3.4 to 3.8 kB/s down).
  - Replies that arrived before the client's world showed their effect: Replicon 0 of
    10, lightyear 8 to 10 of 10 in every run. Replicon sends a server message with the
    replication of its tick (unless `make_message_independent`), and the client holds it
    until that tick's spawns, inserts, removals and despawns are applied; value changes
    are outside that guarantee but leave in the same send. Median round trip 38 to 53
    against 35 to 36 ms (a Replicon reply waits for the next 10 Hz tick).
  - Replicon's payload at speed 1 is about 180 bytes a second for the line in every
    stack. On the wire, down: renet2 3.1 kB/s (57 packets/s, about one per server frame),
    quinnet 1.4 kB/s (20 packets/s), lightyear 2.9 kB/s. Up: lightyear 2.0 kB/s, about
    three times renet2's (a ping every 100 ms for its time sync).
  - Entity mapping held in all three; the viewer's pause was rejected by both netcode
    stacks.
- **The chute** (Avian at 64 Hz, 10 Hz replication; fidelity measured at the delay that
  fits best):
  - Snapping: 83 % of moving frames frozen, 19 to 23 mm mean error.
  - Hand-written buffer at 1.2 ticks: 4 to 7.5 mm, 1 to 2 % of frames held.
  - Lightyear: 4.5 to 6 mm, none held, 135 to 145 ms behind.

  The buffer's first version set its clock from each new tick and swung between 4 and
  18 mm from run to run; a clock that runs in real time and moves a tenth of the way to
  each tick fixed that. At 1.5 ticks the held frames halved.
- **The choice (decision 4):** `bevy_replicon` with `bevy_replicon_renet2`.
  - The twin drives the replication tick.
  - Replies stay ordered with replication.
  - netcode tokens carry the role.
  - Interpolation is a buffer of about a hundred lines.
  - It adds fewer crates.

  Lightyear stays the comparison: prediction, input networking, a shared timeline.
  Quinnet stays the alternative where TLS is required, with an application login.
- **Findings:**
  - Lightyear 0.31 replicates through Replicon (since 0.30). The Replicon adapter's
    `replication_rules` function works unchanged under lightyear. Lightyear forwards only
    Replicon's three replication channels, so commands are lightyear messages.
  - Lightyear owns `Time<Fixed>` (`tick_duration`) and increments its tick in
    `FixedFirst`.
  - A lightyear `MessageReceiver` is cleared in `Last`, read or not. Systems must run
    after `MessageSystems::Receive` (and before `::Send`); the first, unordered version
    lost every message silently.
  - Replicon ticks in `FixedPostUpdate` by default. `tick_schedule: None` with
    `increment_tick.run_if(on_real_timer(...))` decouples replication from the line's
    speed.
  - `ClientReplicationStats` counts only if the resource is inserted.
  - `AuthMethod::Custom`: replication starts only when the server inserts
    `AuthorizedClient`. renet2 exposes user data through
    `NetcodeServerTransport::user_data(client_id)`; lightyear puts `TokenUserData` on the
    `ClientOf` entity. Both accept tokens with several server addresses (the trial's
    relay, then the server).
  - A direct `bevy_quinnet` dependency with default features switches on
    `recv_channels` for `bevy_replicon_quinnet`, whose client then drops every message
    with no error. The crate now matches the backend's features.
  - `bevy_replicon_renet2` needs `native_transport` for `NativeSocket`. renet2 also has
    WebTransport and WebSocket transports behind features (not tried).
  - Bevy 0.20 has no `Ease` for `Transform`, so lightyear's `linear_interpolate` does not
    apply.
  - Avian syncs `Transform` only for changed `Position` or `Rotation`.
  - Crates beyond Bevy (`cargo tree -e normal`): Replicon 7, with renet2 33, with
    quinnet 42, lightyear 58 with the chapter's features (no prediction), among them
    `aeronet_io` 0.22.0-rc.1.
  - Releases: Replicon 0.45.0 came 3 days after Bevy 0.20 (0.41.0, 5 days after 0.19).
    Lightyear 0.31.0 came 13 days after (0.27.0, 3 days after 0.19).
- **The screenshot tool and networked demos:** with `bevy_ci_testing` on, `MinimalPlugins`
  also contains `CiTestingPlugin`. A server running in the same process, or as a child
  that inherits `CI_TESTING_CONFIG`, read the screenshot script, sent itself `AppExit`
  at the configured frame, and renet2 disconnected every client on exit. Both demos now
  start their server as a child process without the variable (`local::ChildServer`);
  `tools/AUTHORING.md` notes it.
- **Text changed:**
  - Volume 3: Chapter 14 (written), Chapter 15's sketch (decision 4), the preface and
    the README.
  - Volume 1: Appendix E (lightyear's row, the snapshot date and counts, the networking
    paragraph).
- **Not done:**
  - `twin2-net` itself, which waits for the twin's tagged release like the other pieces.
  - An application login for quinnet.
  - Lightyear's interpolation with the line faster than real time.
  - A browser client over renet2's WebTransport or WebSocket sockets.
  - Per-client visibility (an exercise).
- **Changed in the plan:** the header, Sections 1, 2, 5.1, 7.2, 9.7, 10, 10.1, 12 and 13.

### 22 October 2026: Volume 2 on Rerun 0.40 and mcap 0.26

Crates without a Bevy dependency are used at their current releases (Section 10), and
both had a new one.

- **Versions:** the workspace's `mcap` 0.25.0 → 0.26.0; `ch17-rerun`'s `rerun` 0.38.1 →
  0.40.0 (0.39 was never published on crates.io).
- **Lockfile:**
  - mcap 0.26 moved to zstd 0.14, the version `parquet` uses, which removed a
    duplicate.
  - Every `re_*` crate is now 0.40.0.
  - One small new duplicate, `emath` 0.37 beside bevy_egui's 0.36.
  - Arrow stays at 58 for Rerun and 60 for `parquet`.
  - `ch17-rerun` 682 crates (680), `ch17-recording` 488 (490).
- **Code:** `twin2-recording/src/reader.rs` uses `starting_at` and `ending_before`, the
  new names of the time-range methods (the old ones are deprecated in 0.26, which also
  makes a crossed range an error, `McapError::EndBeforeStart`).
- **Outputs:** `mcap info` shows `mcap-rust/0.26.0` and 206.79 kB, and `mcap du`'s chunk
  bytes changed slightly (deterministic, zstd 0.14). The `mcap` command-line tool, 0.4.0
  of 16 October, deprecates `cat --json`: the chapter now uses `--format=ndjson
  --time-format=seconds` and says why. Every other output was unchanged, wall times
  aside. Volume 2, Chapter 14's `shadow.mcap` varied within the quoted values.
- **The Rerun 0.40 command line** (in a scratch environment) accepts the `.rrd` file,
  loads the `.mcap` file, and converts its 14,822 messages to `McapMessage` blobs on the
  two timelines, as the chapter says. The chapter now names `rerun-cli` and the matching
  version. The viewer window itself was not run.
- **Checks:**
  - `run_examples.py --volume 2 --only ch17 --tests`: 37 passed.
  - No warnings in the touched crates.
  - `cargo fmt --check` still fails only at `twin2-protocols/src/node/hil.rs:311`.
  - `build_book.py all --volume 2` regenerated the chapter and the PDF.
- **Not done:** the `ch17_replay_panel` screenshot (its data is unchanged), and the build
  time quoted in the chapter (this build ran under parallel load).

### 22 October 2026: readiness checked, two crates released

The crates of every chapter not yet written, and of the written chapters that wait for a
release, were checked again with Appendix B's method: all of Appendix A on crates.io,
and for crates without a 0.20 release, commits, pull requests and issues since 20
October.

- **Released for Bevy 0.20:**
  - **`lightyear` 0.31.0** (21 October 05:10 UTC). The owner's #1804, merged at 04:18;
    the draft #1779 was closed. It depends on `bevy_replicon` ^0.45.2 (since 0.30, then
    ^0.44.1), on Avian ^0.8 through `lightyear_avian3d`, `bevy_enhanced_input` ^0.27,
    `leafwing-input-manager` ^0.22 and `aeronet_io` 0.22.0-rc.1.
  - **`bevy_ecs_tilemap` 0.20.0** (21 October 14:05 UTC). The maintainer's #647; #646 and
    #643 were closed.
- **Released, not for 0.20:**
  - `cu29` 1.3.1 (21 October), a backport, still on `bevy_reflect_derive` 0.19.
    `cu-bevymon` 1.2.5 is a backport on 0.19. Copper's master is still on Bevy 0.19.1 and
    Avian 0.7, with no 0.20 PR or issue.
  - Without a Bevy dependency: `mcap` 0.26.0 (19 October), `rerun` 0.40.0 (21 October)
    and `cargo-zigbuild` 0.24.0 (21 October; Volume 2, Chapter 16 names no version).
- **New 0.20 work, not merged:**
  - `bevy_svg` #63, a contributor's port (20 October).
  - `bevy_gaussian_splatting` #240, a contributor's port with new features (20 October,
    blocked).
  - `bevy_hanabi` #581, five follow-ups to the port (20 October). Volume 3, Chapter 12
    uses none of what it changes: embedded shader paths, `.matched()`, `DebandDither` in
    examples, the module path of custom shaders.
  - `bevy_obj` issue #39: the maintainer offered to merge a port and release it if
    someone opens a PR.
- **Moved, not released:**
  - `bevy_fluent` #61: a collaborator called it ready on 20 October; not merged.
  - `bevy_egui`: still on egui 0.36 (#508 open).
  - `egui_dock`: its first egui 0.37 PR (#353) was closed automatically, from an
    unvouched contributor.
  - `egui-snarl`: #106 for egui 0.37 opened on 22 October, with a report that it
    fails to resolve.
  - `bevy-persistent`: #56 closed as a duplicate of #55.
- **Unchanged:** `vleue_navigator`, `bevy_landmass` (#195 draft), `big_space` (#83
  draft), lyon, Vello, `bevy_mod_outline`, `bevy_stl`, `bevy_slippy_tiles`, `bevy_renet`,
  `bevy_replicon_renet`, `aeronet`, `bevy_mod_openxr`, `bevy_framepace`, `bevy_pkv`.
  Avian has had no commits since 0.8.0, and Bevy is still 0.20.0.
- **Result:**
  - Ready: Volume 3, Chapter 14 (both candidates released; decision 4 could be
    settled by a trial) and Chapter 11's tilemap section.
  - Not ready: Volume 2, Chapters 12 and 18; Volume 3, Chapters 8, 9 and 13, and
    Chapter 11's `big_space` and map tile sections.
- **Changed in the plan:** the header, Sections 1, 2, 5.1, 5.2, 10, 10.1 and 13, and
  Appendix A.

### 20 October 2026: `bevy_panorbit_camera` 0.36

`bevy_panorbit_camera` 0.36.0 was released for Bevy 0.20 and `bevy_egui` 0.43 at 08:24
UTC, two minutes after its maintainer merged PR #148, the contributor's port opened on
the evening of 19 October. Volume 3, Chapter 4's comparison, a short section on the
0.35.1 API until then, became a full section with the planned program `ch04_turntable`.

- **What 0.36.0 changes** (both releases from crates.io, diffed): the Bevy and
  `bevy_egui` versions, the changelog and README, the egui calls in `src/egui.rs`
  (`egui_wants_pointer_input`, `egui_wants_keyboard_input`, `is_pointer_over_egui`, egui
  0.36's names) and its two egui examples. `lib.rs`, `input.rs`, `touch.rs` and
  `util.rs` are unchanged, so the chapter's description of the API stands.
- **Manifest:** `ch04-cameras` adds `bevy_panorbit_camera = { version = "0.36.0",
  features = ["bevy_egui"] }`, in the chapter's crate as Chapter 5 keeps its two input
  crates. The lockfile adds the crate only: no second Bevy or egui, and Bevy's features
  for the crate are the same as before (`cargo tree -e features`).
- **Code:** `src/turntable.rs` (the bench camera under the crate, with the same limits;
  `animate_to` and `jump_to`; `run_turntable`, the trace's scripts through the crate),
  `examples/ch04_turntable.rs` (windowed, the layout of `ch04_touch_orbit`, `--demo`,
  harness frame 245), `examples/ch04_turntable_trace.rs` (headless) and
  `tests/turntable.rs` (7 tests). Shared code changed without a change in behavior:
  `BenchPlugin` registers `CameraTap` itself, so that the bench runs without the input
  plugin; `begin_scene_view` takes the gate as optional; `SceneView::show_passive` is a
  view that does not sense the pointer; `touch_markers` moved from the touch orbit's
  `ui.rs` to `scene_view.rs`; `pivot_on_screen` is public. `ch04_gesture_trace` prints
  the chapter's table to the character, `run_examples.py --volume 3 --only ch04` passes
  all five programs, the crate's 28 tests pass, and nothing warns (clippy's three lints
  are in older code). The touch orbit's first screenshot, rendered again, is identical
  pixel for pixel, so neither of its screenshots was retaken.
- **Findings, from the trace's scripts** (a window of 1280 × 800 logical pixels, a
  45-degree view; each also in `tests/turntable.rs`):
  - No slop and no taps: the crate moves by the difference to the last frame's touches
    from a touch's second frame on, so the `Touch::delta()` trap does not affect it.
  - The orbit scales with the window: a full turn per width, half a turn per height.
    120 px turn the camera by 33.8 degrees, where the built-in camera turns by 30.9
    after the slop.
  - The pan converts with `fov / h` per pixel at the focus distance instead of
    `2 tan(fov/2) / h`: the bearing moves 95 px for 100.
  - The pinch counts pixels: each pixel of spread shrinks the radius by 0.3 percent.
    200 to 400 px and 400 to 600 px both end at 0.218 m, where the fingers' ratios ask
    for 0.200 and 0.267.
  - The limits hold exactly (0.120 m, 5.0 degrees); the built-in camera ended at
    0.115 m.
  - The finger left after a pinch orbits (35.9 degrees). Without the pitch limit, a
    300 px drag up ends at -41.7 degrees (67.5 degrees of turn, 300 / 800 × 180).
  - **egui:** the feature asks every context for `egui_wants_pointer_input()` or
    `egui_wants_keyboard_input()`, keeps this frame's and the last frame's answer
    (`EguiWantsFocus`), and lets an input start only when both are false; it does not
    ask again while the input runs. In the demo, a finger landed on the Views window's
    title at frame 226 with both answers false; egui wanted the pointer at frame 227,
    and the camera turned for the whole drag. The same frames in three runs. With a
    sensing 3D view (the touch orbit's `SceneView::show`), egui wants the pointer from
    the second frame of every press on the view, through the gesture, and the camera
    still moves, because the crate decided in the first; the example uses
    `show_passive`. The crate's systems and bevy_egui's pass (`EguiPostUpdateSet::EndPass`)
    both run in `PostUpdate`, with no order between them; the frames above did not vary,
    but nothing guarantees them.
- **Text changed:** Volume 3: Chapter 4 (introduction, a learning goal, the comparison
  table's version, the note on what was verified, "The turntable crate" rewritten with
  three subsections and a screenshot, "Choosing", two pitfalls, a summary line, Exercise
  3's hint), the README's status, and the capstone sketch's camera paragraph. Volume 1:
  no change; Chapter 20 and Appendix E name the crate without a version or a status.
- **Not done:** the cube simulator (`~/dev_pos/cube-exploration`) is another repository
  and is not upgraded (Section 11.5). The mouse through the crate's egui check was not
  run; the chapter's sentence on it comes from egui's source (a hovering pointer over
  a window is wanted). `ActiveCameraData` with `manual` set, the chapter's suggested way
  to gate the crate by the view's response, was not tried. Chapter 4's prose is now
  about 7,900 words, above the 4,000 to 7,000 of `tools/AUTHORING.md`.
- **Changed in the plan:** Sections 1, 5.1, 10 (the rules, Volume 3's table), 10.1 (the
  table, the order), 11.1, 11.2 (the header, the egui row, a new row of measured touch
  behavior), 11.3, 11.5 and Appendix A.

### 20 October 2026: Avian 0.8, and three egui releases

Avian 0.8.0 was released for Bevy 0.20 (01:17 UTC), and on 19 October `egui_plot`
0.38.0, `egui_tiles` 0.18.0 and `egui_table` 0.11.0 came out for egui 0.37. Volume 2's
Chapters 7 to 11 and 19 and Volume 3's Chapters 6 and 7 moved from the pinned commit to
the release. The egui releases change no manifest: `bevy_egui` is still on egui 0.36.

- **What 0.8.0 adds to `1070759b`:** seven PRs and the release commit (#1090): #1085
  (OBVHS 0.4, a new insertion algorithm for the collider trees), #1058 (swept CCD on
  Parry's `sweep_toi`; CCD now respects collision layers, and a moving triangle mesh,
  polyline, height field, segment, triangle or voxel shape is never swept), #1087,
  #1086, #1040, and #1089 (contact clustering) reverted by #1091. No API the chapters
  use changed; #958 and #817 are still open in the milestone (Section 7.3). Parry stays
  at 0.31.1, as in Avian's own lockfile; obvhs goes from 0.3.3 to 0.4.0.
- **Manifests:** Volume 2's workspace requires `avian3d = { version = "0.8.0",
  default-features = false }`. Volume 3's workspace now defines Avian as well, since
  two of its crates share it (its preface's rule); Chapters 6 and 7 take it from there
  with the same features as before (checked with `cargo tree -e features`). Both
  lockfiles change only in `avian3d`, its derive crate and `obvhs`.
- **Method:** before the switch, every program whose output Volume 2's Chapters 7 to 11
  and 19 quote was run at the pinned commit; it reproduced the text except for wall
  times and the two items under "found" below. After the switch the same programs, and
  Volume 3's `ch06_schedule_graphs` and `ch07_collider_costs`, were run again; every
  change was repeated, to tell a deterministic change from run-to-run variance, and
  timings were measured again on a quiet machine. Every crate builds without warnings
  (all targets, `enhanced-determinism` and the release build of `ch10_neighbors`
  included), and every test of both workspaces' Avian crates passes.
- **The same to the last digit** (wall times aside): `ch07_clock_lab` (the pause delay
  of issue #776 included), `ch07_twin_clock`, `ch08_barrier_lab`, `ch08_transit_times`,
  `ch09_joint_lab`, `ch10_ray_lab`, `ch10_light_curtain`, `ch10_jam_watch`,
  `ch10_neighbors`, the twin's physical hour with seed 42 with and without the
  obstacle, `ch11_twice` with and without `enhanced-determinism` (every hash),
  `ch11_physics_snapshot`, the saved and loaded scenario, the eight branches, the
  node's fault suite and `ch19_serve_cell --node`; Volume 3's `ch06_schedule_graphs`
  (same systems, sets, orderings and DOT sizes) and the first two parts of
  `ch07_collider_costs`. The screenshots of Volume 2's `ch07_chute` (all but the
  diagnostics panel's timings), `ch08_belt_sensors`, `ch09_pusher`, `ch09_scara_cell`,
  `ch10_light_curtain`, `ch10_jam_watch` and `ch19_commissioning` are identical pixel
  for pixel.
- **Changed, deterministically:**
  - Volume 2, Chapter 7: `ch07_chute_batch` at 16 and 32 Hz and at 64 Hz with one
    substep (rest position, penetration; the deepest overlap at 64 Hz x 1 from 2.986 to
    2.635 mm); the other three rows are the same. With a length unit of 1, the rest
    positions at 16 and 32 Hz moved from 0.801 and 0.819 to 0.771 and 0.830 m. The
    chapter has the new table, "2.6 mm", "within 8 mm" and the new positions. A probe
    confirmed its 3 m drop: swept, the housing rests on the 1 cm sheet at 16 and at 64
    Hz; with `CcdFilter::NONE` it falls through at both.
  - Chapter 9: `ch09_joint_sag` with one and two substeps, and the light quill with a
    120 mm stroke at six substeps (lifted: yes, now no); its prose still holds.
  - Chapter 19: `ch19_in_position` (113 runs of `place`, now 117), and one line of the
    twin's fault suite (3.7 s, now 3.8 s).
  - Chapter 11: the calibration's extremes and `cycle_cv` (0.049, now 0.050); its means
    over eight seeds are unchanged.
  - Volume 3, Chapter 7: the triangle-mesh shaft dropped onto a triangle-mesh V-block
    rests at 54.8 mm (65.9 mm before; exact 66.2 mm), with ten times the narrow phase:
    0.8.0 never sweeps a moving triangle mesh. The section now presents it as the
    tunneling the documentation warns of, with a new pitfall and summary line.
  - All of these are cases in which bodies move far in one step, which is what #1058
    reworked; no run isolated the cause.
- **Found while rerunning, not caused by the release:**
  - Chapter 11's calibration output (6190 parts, 4.39 s, 775 parts/h) did not match the
    code at the pinned commit either: Chapter 19 changed `twin2-physics` after it. The
    book's calibration command was run again with 0.8.0; its output, the text's "4.3
    seconds" and `line1-fast-calibrated.line.toml` (cycle 4.382 s from 6184 parts) are
    refreshed. The paragraph on the first full run (730 against 775 parts an hour) is
    history and stays.
  - `ch19_soft_plc` varies from run to run, as the chapter says of its rows without a
    hold. But its last quoted row (250 ms, hold 0.5 s: stopped at 8.5 s, Release timed
    out), which the chapter's finding "At 250 ms the cell stops" rests on, did not come
    back in three runs, one of them at the pinned commit: each made 10 grips at 7.2 to
    7.4 s and ran. Not changed; to decide.
  - `cargo fmt --check` fails in Volume 2 on `twin2-protocols/src/node/hil.rs:311`,
    from Chapter 19's commit. Not changed.
- **egui:** `bevy_egui` 0.43.1 is still the newest, on egui 0.36, with Dependabot's
  #508 for egui 0.37 open; `egui_dock` and `egui-snarl` have no egui 0.37 work. The
  workspaces' requirements (`egui_plot` 0.37.0, `egui_tiles` 0.17.1, `egui_table`
  0.10.0) already exclude the new releases. Volume 3's `egui_family` comment, which
  Chapter 2 includes, notes each newer release, and Chapter 2's text says that four of
  the workbench's five crates now have one on egui 0.37 and why `cargo update` cannot
  pull them in; its docking comparison notes `egui_tiles` 0.18. Volume 1's Chapter 23,
  its `egui-tools` manifest and Appendix E warn that `cargo add egui_plot` picks 0.38.
- **Text changed:** Volume 2: README status (also: Chapter 19 is written), preface, the
  notes at the top of Chapters 7 to 11, "the commit this volume builds" in Chapters 7,
  8, 9, 11 and 19 and in three code comments (now "Avian 0.8", each behavior in a file
  the release does not touch), Chapter 11's "Across versions" (the hashes did not
  change), the outputs listed above, and the Avian status of the sketches of Chapters
  12 (the character controller is in 0.8 as `MoveAndSlide`) and 20. Volume 3: README,
  preface, Chapters 6 and 7 (text, manifest comments, figure caption, test doc
  comment), Chapter 12's reference to Chapter 6, and the Avian status of the sketches
  of Chapters 10 (its picking names checked in 0.8) and 14. Volume 1: Appendix E
  refreshed (Section 12) and Chapter 23.
- **Not done:** the OpenPLC runs (`ch19_serve_cell` with a PLC and the suites with
  `--controller modbus`): the runtime's container is up but does not poll the twin, and
  loading the program again is outside this refresh. The twin's screenshots of Chapters
  8 to 10 (`ch08_twin_physical`, `ch09_twin_cell`, `ch10_twin_jam`) were not retaken:
  their commands are not recorded, and the runs they show are unchanged. The review of
  16 October's item 5, besides Appendix E and the plan: the layout statements in the
  README, `OUTLINE.md`, `SKETCHES.md` and `AUTHORING.md`, and the other drift in the
  sketches.
- **Changed in the plan:** the header, Sections 1, 2.1, 5.1, 7.1, 7.3, 10 (rules, both
  tables, the egui note), 10.1, 12, 13 (decision 4) and Appendix A.

### 19 October 2026: readiness checked in the evening

The crates of the chapters not yet written, and those of the written chapters that wait
for a release or run on a fallback, were checked again in the evening (about 20:30
UTC), with Appendix B's method and Section 10's rule, to see whether any chapter had
become ready since the morning.

- **Result: no change.** No crate a chapter waits for released anything, and no port
  was merged. Ready to write, as in the morning less the chapters written since: Volume
  3, Chapter 10 with its material fallback, and Chapter 14 once decision 4 is settled
  (only replicon is ready). Not ready: Volume 2, Chapters 12 and 18; Volume 3, Chapters
  8, 9, 11 and 13. The capstones come last. No written chapter can leave its fallback
  or its pinned commit yet.
- **Releases:** none for the chapters. On crates.io, Avian (0.7.0), `bevy_hanabi`
  (0.19.0), `vleue_navigator`, `bevy_landmass`, Copper (`cu29` 1.3.0, `cu-bevymon` on
  Bevy 0.19), `lightyear`, lyon, Vello, `bevy_svg`, `bevy_mod_outline`, `bevy_obj`,
  `bevy_stl`, `big_space` (0.14.0-rc.0), `bevy_slippy_tiles`, `bevy_ecs_tilemap`,
  `bevy_gaussian_splatting`, `bevy_fluent` and `bevy_panorbit_camera` are where
  Appendix A had them. New the same day, for egui 0.37: `egui_plot` 0.38.0, `egui_tiles`
  0.18.0 and `egui_table` 0.11.0 (Section 10's egui note).
- **Avian:** a sixth PR merged after the port, #1089 (contact clustering, 17:41 UTC, in
  the 0.8 milestone, which still has four open items; issue #1082 is still open). It is
  on by default in 3D and changes the contacts that Volume 2's Chapters 7 and 8 read
  and modify (Section 7.3). The chapters stay on `1070759b`.
- **`bevy_hanabi`:** no commit since `77630ff1`; #579 and #580 still open.
- **Copper:** master moved (#1524, #1528, #1531; version `1.4.0-dev`) but is still on
  Bevy 0.19.1 and Avian 0.7, with no 0.20 PR or issue.
- **New 0.20 work, not merged:** `bevy_panorbit_camera` #148, its first, opened at 20:17
  UTC by a contributor: Bevy 0.20 and `bevy_egui` 0.43, the versions Volume 3 pins, with
  the crate's egui example ported; no review yet. `bevy_fluent` #61 is in review by a
  collaborator (rounds on 18 and 19 October, the last at 17:39 UTC). `lightyear`: three
  more Dependabot bumps (#1797 to #1799); the draft #1779 is unchanged since 9 October
  and has merge conflicts.
- **Unchanged:** `vleue_navigator` (Dependabot #149 only), `big_space` (draft #83),
  `bevy_ecs_tilemap` (#646), `bevy_renet` (#206), `bevy_replicon_renet` (main on 0.20,
  `bevy_renet` from a git branch), `aeronet_replicon` (rc, on `bevy_replicon` 0.44),
  `bevy_mod_openxr` (#212), `bevy_framepace` (#81), `bevy_persistent` (#55),
  `bevy_pkv` (#80, #81). No work at all on lyon, Vello, `bevy_svg`, `bevy_mod_outline`,
  `bevy_obj`, `bevy_stl`, `bevy_slippy_tiles` and `bevy_gaussian_splatting`.
- **Correction:** `bevy_landmass`'s `bevy-0.20` branch has a draft PR, #195, opened on
  20 September on 0.20.0-rc.1 and not updated since; the morning's entry and Section
  10's table said "no PR". It does not count under the rule.
- **Changed in the plan:** Sections 1, 5.1 and 5.2 (`bevy_panorbit_camera`, the egui
  crates, `bevy_landmass`, `bevy_fluent`), 7.3 (contact clustering, new), 10 (both status
  tables, Avian's pin, the egui note), 10.1 (the camera row), 11.3, 12 (Appendix E's
  `egui_plot` row), 13 (decision 4) and Appendix A.
- **Not checked:** whether contact clustering changes any number the chapters print
  (the pinned commit predates it), and whether #148 builds or its examples run.

### 19 October 2026: Volume 3, Chapter 12

Chapter 12 (flow visualization with GPU particles) was written with `bevy_hanabi` from
the commit that merged its port to Bevy 0.20 (#576, `77630ff1eed8`, feature `2d` only,
in the chapter crate's own manifest), in `volume-3/code/crates/ch12-flow-particles`:
the windowed `ch12_cylinder_flow` (arrows and particles side by side, `--streaklines`
with ribbons from 16 points, `--euler` with Hanabi's own step, a free-stream slider, a
"jitter (illustrative)" switch) and `ch12_cleanroom` (four fan filter units, a machine
and two returns, the flow from a potential-flow model as a velocity texture; keys 1 to
4, `--switch-off N`), and the headless `ch12_cleanroom_report` (the model's answers
without a picture) and `ch12_particle_budget` (offscreen, frame time against particle
count); eleven tests. The sketch's two programs became four: the report shows the
model's side as real output, and the budget needed a bounded program of its own.
Decisions and findings, beyond the sketch:

- **Decisions:** both programs use a 2D camera, since the flows are plane sections and
  its linear tonemapping keeps colors exact against the legend. The flow formula is
  written once, generic over a `FieldMath` trait, with a CPU back end and one on Hanabi's
  `ExprWriter`, and the tests interpret the expression tree. The update writes the
  velocity half a step ahead, which turns Hanabi's Euler step into a midpoint step.
  Spawn rates are proportional to flow (one particle per 0.5 L of air), lifetimes come
  from the slowest RK4 pathline plus 10 %, capacities from Little's law (tested). The
  clean room is potential flow on a 5 cm grid, solved by over-relaxation in `f64`, with
  the returns at one common potential so that the split comes out of the solution; the
  texture is `Rgba16Float`, interpolated by hand. Labels say "computed" or
  "ILLUSTRATIVE".
- **Findings in `bevy_hanabi` at `77630ff1`:** properties set from systems through
  `EffectProperties::set` (a wrong type panics, an unknown name is dropped silently);
  expressions evaluate an analytic field per particle, inlined into WGSL (the midpoint
  velocity is one line of 11,177 characters); a texture can drive the update, new on
  main, through `TextureLoadExpr` (`TextureSampleExpr` fails outside the render pass);
  no collision of any kind, only kill volumes; ribbons work as streaklines; WebGPU is the
  only route on wasm. #577 affects only custom render modifiers that need the particle in
  the fragment shader, #578 only child effects; the chapter uses neither. **A bug of its
  own, not reported upstream:** `.x()` on an arithmetic expression generates `(a) +
  (b).x`, invalid WGSL or, for vectors, a wrong value; 0.19.0 has the same code, and a
  test pins it. A shader that fails to compile shows only a log line
  (`CompiledParticleEffect::is_ready()` covers init and update, not render); a full
  capacity stops spawning silently; the bind group of an effect's textures is cached by
  buffer and layout, not by image, so an image must be rewritten in place at the same
  size; the default particle is a quad of one world unit; no frustum culling; spawning
  more than 4,194,240 particles in one frame is a wgpu validation error, and Bevy 0.20
  then quits.
- **Measured** (dev profile, Apple M4 Pro, not a mid-range laptop GPU): offscreen at
  1280 x 720, waiting for the GPU each frame, 120 frames per level: 0 particles 1.25 ms,
  100,000 1.95 ms, 1 million 7.18 ms, 2 million 12.25 ms, 4 million 23.62 ms (about 5.5
  ms per million); without a size modifier, 100,000 particles took 307 ms a frame. With
  Euler steps, a particle released 1 cm from the pipe's axis leaves at 4.3 cm, with
  midpoint steps at 1.017 cm. The clean room: 4,666 m³/h, 472 air changes per hour,
  returns 54/46 (60/40 with FFU 4 off), about 18,700 particles alive; the `f64` solve
  takes 2,185 iterations, 131 to 168 ms, a face-velocity change 20 iterations, 1.3 ms
  (`f32` stalled at a change of 4.2e-6).
- **Not done:** the `3d` feature; more than 4,194,240 live particles; a velocity image of
  another size; two effects with different images in one texture layout (read in the
  source); an `Rgba32Float` texture, a GPU-computed field bound directly, a wasm build;
  naga validation of the generated shaders in tests (Hanabi's composition helpers are
  private); macOS only. Upstream reports for the swizzle bug and the bind-group cache are
  still to file.
- **The budget program, and the desktop:** its first version drew up to 16 million
  particles of one square meter each, in a window with vertical sync off, and slowed the
  whole machine down until it was stopped. It now renders offscreen, stops at 4 million
  and after 60 s of wall-clock time, and runs in 9 s.
- **Changed elsewhere:** the preface's and README's status; the Chapter 15 sketch
  (particles in `twin2-viz-extras`); Sections 1, 9.7, 10 and 10.1 and Appendix A of this
  plan.

### 19 October 2026: Volume 3, Chapter 7

Chapter 7 (engineering geometry) was written with the fallback of Section 10, custom
asset loaders over `stl_io` 0.11.0 and `tobj` 4.0.5, and with Avian from the commit
Volume 2 pins (`1070759b`, in the chapter crate's own manifest, features `3d`,
`parry-f32`, `parallel`, `collider-from-mesh` and `debug-plugin`), in
`volume-3/code/crates/ch07-engineering-geometry`: the headless `ch07_make_models` (writes
the sample models, or checks the committed ones; `--heavy K DIR` writes a detailed
housing outside the repository), `ch07_custom_loader` (the samples with their `.meta`
files, and four broken files from a `memory://` source) and `ch07_collider_costs` (build
costs, a V-HACD sweep, rest positions, narrow-phase costs, a triangle mesh on a moving
body), and the windowed `ch07_cad_viewer` (models kept in millimeters with Z up in frame
entities; `--wireframe`, `--heavy K`) and `ch07_mesh_colliders` (the fixture three
times, with a hull, a decomposition and a triangle mesh, and a shaft dropped on each);
16 tests. The sample models, an STL housing, an OBJ fixture with its MTL file and an
ASCII STL bracket in inches (33 KB), are made by code, for the book. The two programs
beyond the sketch keep the deterministic measurements out of the windows. Decisions and
findings, beyond the sketch:

- **Decisions:** both loaders produce one asset, `CadModel`, with named parts and
  statistics, and sub-assets `Mesh/<part>`, `Material/<name>` and `Collider/<part>`.
  `CadSettings` lives in `.meta` files (`unit`, `up`, `convert`, `crease_angle_deg`,
  `keep_main_world`, an optional `collider`). Corners are merged by equal bits, with -0.0
  as 0.0, and normals built with a crease angle of 30 degrees; STL facet normals are
  ignored, OBJ normals used when every vertex has one. Binary or ASCII STL is decided by
  the file's length. MTL libraries are read first, with `read_asset_bytes`.
  `CadModelRoot` spawns the parts in `PreUpdate` and triggers `CadModelSpawned`. The
  loader can build a part's collider on the IO pool. The text recommends converting in
  the loader for physics and the twin, and a frame entity for viewers. The windowed
  programs use `ch04-cameras` as a development dependency, for the camera input.
- **Findings in `stl_io` 0.11.0:** `read_stl` merges corners by exact bits, so -0.0 and
  0.0 stay apart; it takes a file as ASCII when its first line is valid UTF-8 and starts
  with `solid `, so a binary file with a `solid` header fails when the triangle count's
  low byte is 10 or the header holds a newline, and an ASCII file with a bare `solid`
  fails.
- **Findings in `tobj` 4.0.5:** `o` and `g` are treated alike; a `usemtl` inside an
  object starts another model of the same name; `triangulate` fans from the first corner,
  wrong for concave polygons; the material loader is a synchronous callback, and a
  materials error is reported only when no library yielded a material.
- **Findings in `bevy_obj` 0.19.0 and `bevy_stl` 0.18.0, read in their source:**
  `bevy_obj` parses with `wobj` 0.3.1 and loads a `Mesh` (every object merged) or a
  `WorldAsset` (an entity per mesh, with `Name` and `MeshGroups`), with numbered labels,
  MTL's PBR extension and maps but not `d`, and no unit or axis settings. `bevy_stl`
  calls `stl_io` 0.10's `read_stl` and undoes its merge (three vertices per triangle,
  facet normals, zero UVs), adds a `#wireframe` mesh with every shared edge twice, and
  has no settings and one error, "Failed to load STL".
- **Findings in Avian at `1070759b`:** every constructor the sketch names exists, plus
  `TrimeshFromMeshWithConfig` and `VoxelizedTrimeshFromMesh`; `ColliderCachePlugin` is
  part of `PhysicsPlugins`; the constructor systems run in `Update`. The three traps of
  Section 7.3 (a stale cache, a one-pass hierarchy, a panic on extracted meshes) each
  have a test. Colliders under a scaled frame match converted ones; Avian keeps the
  unscaled shape and a scaled copy, and multiplies scales component-wise. V-HACD's
  parameters are relative to the mesh. A triangle mesh on a dynamic body works, at ten to
  thirty times the narrow-phase cost of a cylinder.
- **Findings in Bevy 0.20:** `.meta` files are read by default, and `with_settings`
  applies after them; a second load of a path returns the first handle and ignores its
  settings (a test); mesh picking uses the `try_` accessors and finds nothing on
  extracted meshes, without a panic.
- **Measured** (dev profile, Apple M4 Pro): the housing's 528 triangles (1,584 corners)
  become 264 positions and 468 vertices, 14.4 KB for the GPU (`bevy_stl`'s layout would
  take about 57 KB), parsed in 0.05 ms and built in 0.44 ms. A detailed housing of
  508,364 triangles (25.4 MB) parses in 32 to 37 ms and builds in 68 to 80 ms (release:
  26 and 48 ms), 12.4 MB for the GPU and as much again in the main world. Thirty
  detailed housings (15.3 million triangles) drew in a median frame of 3.5 to 4.7 ms,
  thirty light ones in 3.5 to 4.9 ms, in the runs macOS did not pace at the display's 60
  Hz; it paced about half of them despite `AutoNoVsync`. Collider builds: hulls 0.02 and 0.07 ms, triangle meshes 0.12 and 0.13 ms, V-HACD 11
  to 105 ms for the V-block and 31 to 532 ms for the housing, with piece counts not
  monotonic in the resolution. A shaft rests at 90.0 mm on a hull (still moving), 67.2
  mm on the decomposition and 66.2 mm, exact, on the triangle mesh. In the window, the
  frame that built two decompositions took 56.0 and 57.8 ms against frames of 16.7 ms.
- **Measured again:** the chapter's first numbers for the window were taken under the
  screenshot tool, where frames were not paced (a median of 3.9 ms), and the heavy
  housings' during a locked screen and a busy machine; both were measured again from
  `cargo run` with the screen unlocked, and the text shows those runs.
- **Not done:** `bevy_obj` and `bevy_stl` were read, not built; hot reload was not
  exercised (the stale cache is shown with `get_mut`); no concave OBJ polygons were
  tested; no merging within a tolerance (Exercise 1); macOS only; the twin's piece is
  described, its view configuration marked as planned.
- **Changed elsewhere:** the sketches of Chapter 10 (Chapter 7's models are not scenes;
  split vertices for `generate_outline_normals`; `twin2-viz-extras`, not `twin2-viz`)
  and Chapter 15 (the loader's role); the preface's and README's status; Sections 1, 7.1
  to 7.3, 9.7, 10 and 10.1 of this plan. Section 7.1's `bevy_scene` row does not apply
  to Chapter 7.

### 19 October 2026: Volume 2, Chapter 19

Chapter 19 (virtual commissioning and hardware in the loop) was written on the Avian
commit Volume 2 pins, with its crate `volume-2/code/crates/ch19-commissioning`: the
windowed `ch19_commissioning` (the robot cell in the 3D view, run by default by the
ESP32's logic in the loop, with a panel of the cell's I/O and faults on purpose), the
headless `ch19_soft_plc` (the polling table), `ch19_fault_suite` (the suite against
the twin, the node, a soft PLC, or any Modbus controller behind a cable it can cut) and
`ch19_in_position`, and `ch19_serve_cell` (the twin served to OpenPLC; build-only);
tests of the cell as remote I/O, of the suite against three controllers, of the
monitor and of the cable. The OpenPLC project is in `openplc/cell-sequence`
(structured text, a remote device with four I/O groups), with `openplc.sh` and a
recipe for an image of the editor's command line. The firmware workspace gets
`twin2-cell-logic` (`no_std`, six tests) and `twin2-cell` (ESP32-C6, features `pins`
and `loop`, exclusive). The twin gets the line file's `cell_control`
(`twin2-core`, `twin2-scenarios`) and the plant `line1-commissioning`; a module of
`twin2-physics`, `cell_io` (Modbus addresses, the hand-over, a grip count, a reset
button), with the exit belt's gate counting grips under outside control, and
`pair_relayered`; `StuckAt` in `twin2-signals`; the process image's hold, watchdogs
that hold chosen actuators and a controller in the loop (`node::hil`,
`node::sim_cell`) in `twin2-protocols`; `--hold`, `--watchdog-hold` and `--cell-node`
in `twin2-app`. Decisions and findings, beyond the sketch:

- **Decisions:** the equipment under commissioning is the robot cell, whose sequence
  is Chapter 9's control logic; the stations keep Chapter 13's external decisions. The
  PLC is OpenPLC Runtime 4 (4.3.1, its official Docker image) with the command line of
  Editor 4.3.2 (`openplc-cli`, headless in a Debian container), since OpenPLC 3's
  repository was archived on 4 April 2026; the twin is its Modbus remote device (I/O
  groups of 50 ms, a task of 10 ms). The ESP32 runs new firmware, not Chapter 14's
  node; its six switches travel as one word (a `Hello` holds at most eight points);
  a build feature chooses pins or the loop, and the twin refuses a node whose inputs
  are not writable. A cell under outside control has no `Sequence`: the twin counts
  grips at the cup, raises no alarm for the controller's faults, and gives the
  controller a reset button (`cell.reset`, discrete input 69). A soft PLC runs
  `twin2-cell-logic`'s sequence over Modbus for tests and for the polling table. The
  suite judges from the plant alone, its moments from actuations and switches, never
  from the arm's feedback.
- **Measured, OpenPLC at real time, three minutes each:** the twin's own sequence grips
  every 4.3 s; OpenPLC polling every 50 ms, 5.36 s (33 grips, 3,470 writes per
  actuator: the master writes every cycle); with a hold of 0.1 s, 5.14 s; at 100 ms it
  stopped after 16 s; with a hold of 0.2 s, 5.68 s. The soft PLC, at four times real
  time for 90 s, without and with a hold of two periods: 20 ms 4.79 and 4.84 s, 50 ms
  5.27 and 5.08 s, 100 ms stopped at 54 s and 5.71 s, 250 ms stopped both ways (the
  limits of 0.5 s of Grip and Release are shorter than the round trip). Runs vary: at
  100 ms without a hold, an earlier run ran. The simulated node in the loop grips at
  6.95, 11.66 and 16.84 s, the twin's own sequence at 6.92, 11.47 and 16.97 s.
- **Findings:** Chapter 9's arm, holding a part, jitters at 32 Hz, and its feedback
  reads `place` for single steps (113 runs in 300 s, 102 of one step): the twin's own
  sequence and Chapter 11's calibration never missed it, a polling controller does;
  fixed on the I/O side by the process image's hold, the model's fix is exercise 1. The
  watchdog's defined state, off, drops the part in mid-swing and sends the arm home:
  every controller failed "the controller falls silent" until the vacuum valve and the
  arm held (`--watchdog-hold`). At `1070759b`, layers inserted on a resting collider
  add no contact pairs, so a part released at the pick spot was invisible to its
  barrier (`pair_relayered`, Section 7.3); the twin's normal grips are unchanged to the
  step. STruC++ 0.7.0 accepts `VAR CONSTANT` integers as `CASE` labels and the
  runtime's `g++` refuses them; an enumerated type works. A PLC that kept running while
  the twin restarted waits in a fault. The node's first version faulted at boot, before
  any input; the cable hung on drop while a switch it handed out lived. The hold does
  not serve a value that ends within the hold of the one before (documented, tested).
- **The suite:** the twin passes 5 of 5 ("silent" does not apply); the node, the soft
  PLC and OpenPLC 4 of 5, and 5 of 5 with the watchdog holding the vacuum valve and the
  arm.
- **Firmware:** `twin2-cell` builds for the ESP32-C6, 121,552 bytes with `pins` and
  119,456 with `loop`; both features stop the build.
- **Not done:** the board (a **Draft:** note); the node over MQTT (exercise 4); OPC UA
  for the PLC; a fault output from the PLC (exercise 2); commissioning a station
  (exercise 3); the OpenPLC script on Linux hosts, where the runtime's container needs
  `--add-host host.docker.internal:host-gateway`; Windows, which has no
  pseudo-terminals for the simulated node.
- **Changed elsewhere:** Chapter 9's `gate_exit` and Chapter 13's `twin_writes` and
  `apply_client_writes` gained a few lines, and `ProtocolServer` a method with a
  default (`watchdog_holds`); the forward references of Chapters 13 and 14 and their
  code; the crate table of the Chapter 20 sketch; Sections 1, 7.3, 9.6 and 10 of this
  plan. `tools/build_book.py` reads anchors in `(*` comments, for structured text.

### 19 October 2026: readiness checked again

The crates of the chapters not yet written were checked again with Appendix B's
method, to answer which chapters can be written next. A rule set the same day decides
it: a chapter is ready to write when each of its crates has a 0.20 release or a 0.20
port merged on its default branch, released or not; open and draft PRs, branches and
release candidates built against Bevy's rc do not count (Section 10).

- **Releases:** none since the morning's survey.
- **Avian:** still no release. Main moved past the port with five PRs merged on 19
  October: #1085 (OBVHS 0.4), #1058 (faster swept CCD), #1087, #1086 and #1040 (a
  counter type, docs, a benchmark). Three of them were in the 0.8 milestone, which now
  has four open items; #958 and #817 are still open, and so is issue #1082. The
  chapters stay on `1070759b`, so that they all move to 0.8 together (Section 10).
- **Copper:** #1508 ("upgrade to last compatible bevy", merged on 15 October, missed by
  the earlier surveys) moved the workspace and its examples to Bevy 0.19.1, the newest
  version Avian 0.7 supports, not to 0.20. Main is on Bevy 0.19.1 and Avian 0.7, with no
  0.20 PR.
- **`bevy_hanabi`:** no commit on main since the port (#576, merge commit `77630ff1`).
  Two bug reports were filed against main on 16 October, as that day's entry says: #577
  (a render shader fails validation when a render modifier needs the particle in the
  fragment shader) and #578 (a child effect that reads an attribute its parent does not
  store draws nothing). Section 10's table and Appendix A.2 said four; corrected.
- **No merged port:** `bevy_landmass` (branch `bevy-0.20` on rc.1, last commit 20
  September, no PR; main's commits of 11 October fix the core crate),
  `vleue_navigator` (Dependabot #149 open, main on 0.19.1), `lightyear` (draft #1779,
  unchanged since 9 October, and Dependabot bumps of its Bevy subcrates), `big_space`
  (draft #83), `bevy_ecs_tilemap` (#646 open), `bevy_fluent` (#61 open). No work at all:
  lyon, Vello, `bevy_mod_outline`, `bevy_obj`, `bevy_slippy_tiles`,
  `bevy_gaussian_splatting` and `bevy_panorbit_camera`, all on 0.19 on main, and
  `bevy_stl`, on Bevy's git main since January.
- **Ready to write:** Volume 2, Chapter 19; Volume 3, Chapters 7 and 12, Chapter 14
  once decision 4 is settled (only replicon is ready, since lightyear's port is a
  draft), and Chapter 10 with its material fallback. **Not ready:** Volume 2, Chapters
  12 and 18; Volume 3, Chapters 8, 9, 11 and 13. The capstones come last.
- **Changed in the plan:** Section 10 (the rule, what is ready next in Volume 3, Avian's
  pin, both status tables) and Section 10.1 (its introduction and table, and Chapter 12
  moved up to step 6 of the order); Section 7.3 and Appendix A (Avian's milestone,
  `bevy_hanabi`'s bug reports and merge commit).
- **Still to do before writing:** the sketches of three of the ready chapters (Volume
  2, Chapter 19; Volume 3, Chapters 12 and 14) are among those the review of 16 October
  found out of date (its item 5), and the plan's refresh of 19 October left them
  undone.
- **Not checked:** whether `bevy_hanabi`'s main runs the chapter's planned effects, and
  whether #577 or #578 affects them (Appendix B: check per crate before committing to a
  chapter).

### 19 October 2026: Volume 3, Chapter 6

Chapter 6 (developer tooling) was written with `bevy_console` 0.19.0,
`bevy_mod_debugdump` 0.17.0 and `bevy_brp_extras` 0.23.0, and with Avian from the commit
Volume 2 pins (`1070759b`, in the chapter crate's own manifest), in
`volume-3/code/crates/ch06-developer-tooling`: the windowed `ch06_console` (`--demo`,
`--read-only`), the headless `ch06_schedule_graphs` and `ch06_remote_driver`, which
starts the cell as a child process and drives it over BRP, or over MCP with
`bevy_brp_mcp` 0.23.0; eleven tests. The cell is Chapter 5's (a press, an oven and a
packer on two belts, discrete) with a physical outfeed: a kinematic pusher, a sensor
barrier and a static table. A `dev-tools` feature, on by default, gates the tools.
Decisions and findings, beyond the sketch:

- **Decisions:** one command layer for every front end, Chapter 5's with arguments:
  `CommandRequest { command, via }`, executed by a `CellControl` system parameter in
  one place; the console, BRP methods and agent tools all go through it, and every
  command is logged as a console line that can be replayed. Queries are kept apart from
  commands (`kpi` in the console, `cell.status` over BRP). The cell's methods are agent
  tools (`register_agent_tool`, with `schemars` schemas). A read-only mode is an
  allow-list of 14 methods, without screenshots, input, `world.observe` and
  `world.watch`; refused methods are replaced in `Plugin::finish`. The figure of
  `FixedPostUpdate` is filtered to the outfeed and Avian's sets; the physics schedule
  is drawn by hand from `schedule.graph` data.
- **Findings in `bevy_console` 0.19:** its `ConsoleCommand<T>` parameter declares no
  access, so the scheduler and ambiguity detection cannot see what it reads and writes
  (a test shows it); `ConsoleSet`'s ordering and `have_commands` are configured in
  `EguiPrimaryContextPass` while the command systems run in `Update`, where they do not
  apply; `make_layer` and `make_filtered_layer` clear their buffer without resetting the
  position, which leaves NUL bytes in the log (the chapter writes its own layer); a
  single-line `TextEdit` gives up focus on Enter; the derive takes the first `name =`
  value; the console cannot be a workbench tab (its UI function is private); a command
  entered in frame n runs in the next `Update`.
- **Findings in `bevy_mod_debugdump` 0.17:** a dark style by default; filtering drops
  nested sets without matching systems and chains the edges through them; its
  command-line plugin exits on unknown arguments; the render-graph module is no longer
  exported.
- **Findings in Bevy 0.20's remote protocol:** `schedule.graph` is
  `bevy_dev_tools::schedule_data`, with per-system filtered accesses, resources as
  components with `IsResource`; running schedules (`Main`, `RemoteLast`) are not
  available, and build-pass edges need `RemotePlugin`'s observer. A batch over HTTP is
  answered one request per frame, not as a transaction. A port that is taken fails
  silently, and the render world's port 15703 has no setter (Section 12).
- **Findings in Avian at `1070759b`:** three nested schedules (`PhysicsSystems` in
  `FixedPostUpdate`, `PhysicsStepSystems` in `PhysicsSchedule`, ten `SolverSystems` sets,
  and `SubstepSchedule` with velocity, warm start, constraints, position, relax and
  damping); it runs headless under `MinimalPlugins` and `TransformPlugin` with
  `3d`, `parry-f32`, `parallel` and `bevy_diagnostic`. `PhysicsSystems::First` is not
  empty in debug builds (`assert_components_finite` reads `LinearVelocity`), so a drive
  in it is an unordered conflict (Section 7.2). `Prepare` runs Bevy's transform
  propagation; the diagnostics resources are reflected.
- **Findings in `bevy_brp_extras` 0.23 and `bevy_brp_mcp` 0.23:** 21 methods; the plugin
  adds `RemotePlugin`, `RemoteHttpPlugin` and `FrameTimeDiagnosticsPlugin` if they are
  missing, so a `RemotePlugin` added after it panics as a duplicate (a test shows it).
  `send_keys` writes keyboard and window events in `RemoteLast`; `ButtonInput` sees them
  in the next `PreUpdate`; `type_text` takes two frames per character (its docs say one);
  a screenshot is answered once the PNG is written, black when the screen is locked. The
  MCP server speaks rmcp over stdio, with 52 tools in 10 groups, 17 of them read-only;
  `brp_launch` runs `cargo build --workspace --example X`, which unifies features and
  recompiled Bevy; `brp_list_bevy` guessed the BRP level wrong for the chapter's
  programs. Installing it failed with `LIBCLANG_PATH` pointing at the ESP toolchain,
  and worked with Xcode's libclang.
- **Measured:** `FixedPostUpdate` has 23 systems, 37 sets, 49 orderings and two
  conflicts; `PhysicsSchedule` 71, 99 and 143; `SubstepSchedule` 13, 20 and 13. The
  outfeed's step takes 0.027 to 0.031 ms. BRP lists 46 methods (23 built in, 2 of the
  cell's, 21 extras); an injected key lands between status reports two frames apart; a
  1280x720 screenshot takes 66 to 83 ms. The first `brp_launch` took 226 s, later ones 2
  to 7 s. `dev-tools` adds 34 crates (490 against 456).
- **Not done:** no AI assistant was driven through MCP; the console as a workbench tab
  is an exercise; `--read-only` is enforced in the handlers, not at the HTTP layer;
  mouse, gamepad and `type_text` are not exercised; macOS only. The driver's and MCP's
  screenshots came out black (the screen was locked); `run_examples.py --screens`
  should refresh the chapter's window screenshot, taken before two small changes to the
  demo's timing.

### 19 October 2026: Volume 3, Chapter 1

Chapter 1 (inspectors from reflection) was written with `bevy-inspector-egui` 0.38.0
(`default-features = false`, features `bevy` and `documentation`, behind the crate's
own feature `inspector`) in `volume-3/code/crates/ch01-inspectors`: the windowed
`ch01_world_inspector` (`--demo`) and `ch01_station_inspector`, the headless
`ch01_change_ticks` and `ch01_inspector_cost`; ten tests, with `egui_kittest` 0.36.2 as
a development dependency. The crate stands alone. Chapter 2's text now builds its
inspector tab with Chapter 1's crate. Decisions and findings, beyond the sketch:

- **Decisions:** the model has no dependency on the inspector. A `CellInspectorPlugin`
  registers limits, units, widgets and read-only fields by field name
  (`StructInfo::index_of`, `Target::Field`); the derive is used once, on `CellSpeed`,
  behind `cfg_attr`. F12 toggles the inspector. A machine panel is built from
  `RestrictedWorldView::split_off_component` and `InspectorUi::for_bevy`, and shows the
  model's components by `TypePathTable::crate_name()`. Custom type data,
  `ReflectReadOnly`, through `CreateTypeData`; a `Celsius` newtype with its own widget
  (unit, limit band, no update while editing, no clamping of existing values). Settings
  (`Oven`) are kept apart from measurements (`OvenTemperature`).
- **Findings in 0.38.0:** the quick plugins do not add `EguiPlugin`, and panic without it
  (the crate's front-page example omits it); each is one exclusive system in
  `EguiPrimaryContextPass`. Components are reached through `ReflectFromPtr`; unregistered
  types show "not registered"; immutable components, every relationship component among
  them, are read-only, while relationship targets are editable lists. Showing a value
  marks nothing changed (0 changes in 120 frames, measured with `egui_kittest`); a drag
  changes it once per moving frame; typing "200" wrote 50, 50 and 200 kN
  (`update_while_editing` is on by default and clamps to the minimum); showing a value
  outside its limits overwrote it (450 kN became 400; `clamp_existing_to_range` is on by
  default). Options are `dyn Any`: `NumberOptions<f64>` on an `f32` field is silently
  ignored. From 0.37: `FromType` became `CreateTypeData`, `to_dynamic()` returns a
  `Result`, Oklab color pickers and a `Name` widget; `ui_for_world_entities_filtered` is
  deprecated. `bevy_dev_tools::inspection` resolves labels only, with no UI. Headless egui
  needs `textures_delta.clear()`. Sub-states are freely mutable, so
  `StateInspectorPlugin<SimState>` compiles for the twin and bypasses its `RunState`
  (Section 9.7).
- **Measured** (dev profile, quiet machine): the world inspector, all collapsed, with
  100, 1,000 and 10,000 extra entities: 0.15, 1.34 and 15.35 ms a frame (egui's headers
  alone 0.09, 0.73 and 8.50); expanded lists of 100, 1,000 and 10,000, editable and
  read-only: 0.45 and 0.13, 4.66 and 1.10, 86.08 and 16.83 ms.
- **Not verified:** `track_location`, `highlight_changes` and documentation tooltips
  (read in the source only); the asset and filtered-query inspectors, `hierarchy_ui` and
  multi-editing were not run; no release or web build. The world inspector's screenshot
  was taken with the `--demo` driver; later captures came out black with the display
  asleep, so `run_examples.py --screens` should refresh both window screenshots.

### 19 October 2026: Volume 2, Chapter 11

Chapter 11 (reproducible physics) was written against the same Avian commit, with its
crate `volume-2/code/crates/ch11-reproducible-physics`: the headless `ch11_twice`, which
runs a belt scene's minute again and again, changing one thing at a time (with the
crate's feature `enhanced-determinism`, and as a child process with one compute
thread), and `ch11_physics_snapshot`, which saves a scene's dynamic bodies with
`moonshine-save` and measures how far the restored run drifts; two tests (a hash over
several slicings of steps, and invariants). The twin gets a determinism test of its
physical mode (`twin2-physics/tests/determinism.rs`), physics state in its scenarios
(`SavedExtras` in `twin2-core`, used by the physical transport), the feature
`enhanced-determinism` in `twin2-physics` and `twin2-app`, off by default, and a
discrete model of the robot cell: the line file's `[cell]` table (`twin2-core::cell`,
with a test), measured by the new binary `twin2-calibrate`, with the plants
`line1-fast` and `line1-fast-calibrated`. The headless binary accepts `--physical`
with `--scenario`, `--save` and `--branches`. Decisions and findings, beyond the
sketch:

- **Decisions:** state hashes visit parts by serial number and use FNV-1a, never query
  order or `DefaultHasher`. Comparisons stop at the same step, never after the same
  number of updates. The snapshot saves the grip as data of its own (`Grip`, with
  `#[entities]`) and rebuilds the joint and the colliders before the first step. The
  twin's robot cell is not saved: a loaded line gets a new cell at home. The cell's
  discrete model is a conveyor and a server (`transit_s`, `cycle_s`, `cycle_cv`,
  `buffer`) acting through the same `LineExit` as the physical exit belt; `twin2-calibrate`
  runs its seeds one after another (side by side they competed for the compute pool,
  and took 28 CPU-minutes before they were stopped).
- **Measured on one machine:** the same hash twice; with 1, 7 or 64 steps per update;
  with the static scene spawned in reverse order; with one compute thread or six. A
  different hash with a sensor drawing from the feeder's stream, and with an explicit
  order of two systems that change `LinearVelocity`; without an order, the schedule ran
  them in the reverse of the written order, both ways round. The twin's physical mode:
  five minutes, the same hash at 1, 64 and 3,840 steps per update.
- **`enhanced-determinism`:** every hash differs from the build without it on the same
  machine (`libm` against Apple's math library), the counts of parts do not, and the
  cost was not measurable (medians of 1,000 and 997 ms for the minute, over five
  alternating runs that ranged from 867 to 1,135 ms). Avian's CI checks a 2D scene only (`determinism_2d.rs`); nothing
  checks 3D across platforms, and this volume could not either, with one machine.
- **Findings in commit `1070759b` and Bevy 0.20:** under `FixedTimesteps`, the first
  update runs no step. A loaded body needs its `Transform`: `RigidBody` requires one, the
  loaded entity got the default, and Avian's sync of changed transforms moved the body to
  the origin. Bevy 0.20's loader maps entities through `Component::map_entities`, which
  Avian's joints leave empty (they implement the `MapEntities` trait and register
  `ReflectMapEntities`, which the loader does not use), so a loaded `FixedJoint` names the
  saving process's bodies (Section 7.3). Colliders are not serializable. Colliders rebuilt
  in `FixedFirst` of the next update arrived after that update's step had begun with
  bodies without mass properties: a resting part spun up to 1.7 rad/s.
- **Snapshot drift** after a save at 3 s, at 0.1, 1 and 5 s: 0.1, 0.7 and 0.9 mm with
  poses and velocities; 39, 339 and 85 mm with poses alone (the turntable stops); the
  sleep timers changed nothing (no body slept at 3 s); without the grip, the part falls.
- **The twin's scenarios:** half an hour of the physical mode, saved, and continued for
  half an hour in a new process, gives the uninterrupted hour's report to the last digit
  (63 good, 1 scrapped, 7.3 min, WIP 8.36, every station's row). Eight physical branches
  of half an hour: 29.1 ± 4.5 good parts, lead time 9.0 ± 1.3 min. The discrete mode
  refuses a physical scenario of Line 1 (the step is in the structure hash).
- **Calibration** (`line1-fast`, eight seeds of an hour): the exit belt's transit on a
  free belt 4.88 s, the cell's service 4.39 s with a coefficient of variation of 0.05,
  over 6,179 parts. Calibrated, the discrete mode gives 774 ± 62 parts an hour against
  the physical mode's 775 ± 62, lead time 1.96 against 1.95 min, WIP 26.1 in both, the
  last station blocked 38.4% against 38.2%; without the cell, 877 parts, 0.98 min, WIP
  14.9 and no blocking. Three faults found on the way: a service measured from `Down`
  back to `WaitPart` missed the arm's swing back, and a model without the exit belt's
  transit never blocked the line (0% against 38%); with parts waiting the arm never
  reports itself at the pick spot in `WaitPart`, so only 41 services were recorded
  until the start of a pick also ended the one before; and the discrete mode's 0.5 s
  tick rounded every cycle up (730 parts an hour against 775 with the cell, 826 against
  877 without), so `line1-fast` sets 1/64 s. At that step the discrete mode takes 4.2 s
  for an hour, the physical mode 38 s (dev profile).
- **Not done:** cross-platform checks (one machine); the robot cell in scenarios
  (exercise 4); belts calibrated from speeds rather than transit times (exercise 5); the
  cell's faults in the discrete model.

### 19 October 2026: Volume 2, Chapter 10

Chapter 10 (spatial queries) was written against the same Avian commit, with its crate
`volume-2/code/crates/ch10-spatial-queries`: the headless `ch10_ray_lab` (six
experiments: a beam race, the order and filters of hits, rays per step, spots and
casts) and `ch10_neighbors` (Volume 1's neighbor search against Avian's trees), the
windowed `ch10_light_curtain` (a gauge that names parts by a light curtain, a laser and
a profile scanner) and `ch10_jam_watch` (a funnel cell whose controller diagnoses a
jam); tests for both. `twin2-physics` gets `sensing` (a ray barrier, a laser distance
sensor, a measuring light curtain, a scanner, `spot_is_free` and `ahead`, which know
nothing about the twin) and `watch` (`LineWatchPlugin`: the stations as static bodies on
a layer of their own, `FlowLayer::Station`; a laser at the start of every belt, with the
signal `<station>.infeed_distance`; and a watch that names jams, counts them in
`TransportStats` and raises an alarm at the station fed). `twin2-viz` picks stations by
their colliders (`PhysicsPickingPlugin`) and draws the lasers and jammed parts; the
binaries get `--obstacle-at MIN`, and the window the key `J`, to drop an obstacle on the
first belt. Decisions and findings, beyond the sketch:

- **Decisions:** sensors that read every step are `RayCaster`s, those that read on
  demand use `SpatialQuery`; readings are stamped with physics time. A jam is a part at
  rest on a running belt, with nothing ahead of it to explain the rest (a part, or the
  belt's stop), for one second; the watch looks four times a second, and casts at every
  look. The twin's arrival and entry barriers stay Chapter 8's sensor colliders; the
  lasers are added beside them.
- **Findings in commit `1070759b`:** there is no `spatial_query` cargo feature (Avian 0.7
  had none either; Section 7.1 corrected): `SpatialQueryPlugin` is part of
  `PhysicsPlugins`. `ColliderTrees` holds four BVHs (dynamic, kinematic, static,
  standalone); the dynamic and kinematic trees are refitted at the end of the step, so a
  query after the step sees end-of-step positions while contacts are from its start;
  margins are the smaller of 0.05 length units and an eighth of the bounding radius,
  for static colliders only the contact tolerance. `RayCaster` casts in
  `SpatialQuerySystems`, after the step. Rays hit sensors and bodies with
  `RigidBodyDisabled`, not colliders with `ColliderDisabled`; `ray_hits` returns hits in
  the trees' order, not by distance; `SpatialQueryFilter` tests memberships only. A
  collider is in the trees as soon as it is inserted, so `spot_is_free` sees a part placed
  in the same tick, a sensor collider only in the next. A cast of a resting part's own
  shape hits the belt at distance 0: cast a slimmer copy. `PhysicsPickingPlugin`
  (feature `bevy_picking`) is added on its own, reports only the closest hit in 3D and
  respects `Pickable::IGNORE`. Bevy's mesh ray cast needs `Visibility` components
  headless. Edition 2024's `impl Trait` in return position captures argument lifetimes
  (`+ use<>`).
- **Measured** (Apple M4 Pro; dev profile, the neighbor search in release): a beam
  crossed at 0.3 m/s and 64 Hz is stamped 1.6 and 7.8 ms late by a ray, 14.0 ms early
  and 23.5 ms late by a 1 cm sensor box. A ray costs about a third of a microsecond in
  either form, with no disagreement among 400 moving parts; 10,000 rays a step add
  6.2 ms. A pointer's ray takes 162 µs against a mesh of 81,920 triangles and 0.08 µs
  against its collider. Neighbors of 100,000 points within radius 1: the sorted grid
  9.7 ms, Avian's box search 82, its sphere search 141 to 169 in three runs, the box
  search in parallel 12, the grid in parallel 2.6; a step with every point moving
  16 ms; the counts match Volume 1 (497,973). The gauge names every part; its lengths
  are quantized at 3.9 mm a step (121.1 mm for 120), the laser's minimum of noisy samples
  reads 0.4 to 0.9 mm high, and the profile's beam spacing gives the cover 84 mm for
  100. The funnel cell's diagnosis came at 17.73 s, its eye's timer at 18.66 s. The twin
  with seed 42 keeps its hour with the watch (63 good, 1 scrapped, 7.3 min) at about 165
  times real time; an obstacle at 20 min leaves 27 good parts, part 29 jammed 1.71 m
  before Mill's stop at 20.1 min, and Little's law no longer balances.
- **Design faults found by the programs:** a barrier timer stamped with the reading's own
  time never fired (the signal reports on change; it now uses the signal clock); the
  first watch renewed its explanation once a second and raised false jams when a station
  took the front part of a queue; a barrier at the funnel's mouth was left uncovered by a
  queue spreading in the wide lane (moved into the throat).
- **Not done:** the lasers and the robot cell's signals are not in the twin's tag map;
  jam detection by the twin's controller is an exercise; the 2D lidar on vehicles is
  Chapter 12's.

### 19 October 2026: the plan refreshed

Every crate of Appendix A surveyed again with Appendix B's method, and the plan brought
in line with Volume 2's Chapters 7 to 9 and with the plan's own items in the review of
16 October (item 5, and the plan's rows under "Sketches, plan and repository"). This
also settles what Chapter 7's entry left for Sections 7.1 and 10.

- **Releases:** `bevy-inspector-egui` 0.38.0 and `bevy_mod_debugdump` 0.17.0 (17
  October), both for Bevy 0.20, so Volume 3's Chapters 1 and 6 no longer wait for their
  crates; the inspector depends on `bevy_egui` 0.43 and egui 0.36, the versions Volume
  3 pins. Also `bevy_replicon_renet2` 1.0.0 (16 October, replicon 0.45), `bevior_tree`
  0.12.0 on Bevy 0.20 and `ros2-client` 0.11.1. `leafwing-input-manager` 0.22.0,
  `bevy_replicon` 0.45.2 and `egui_extras` 0.37.0 (15 October), noted on 16 October,
  are now in Appendix A's tables too.
- **Avian:** no release. Nothing has landed on main since the port (#1084, commit
  `1070759b`, the one Volume 2 pins), and issue #1082 is still open. The 0.8 milestone
  has five open items, among them #958 (one `Velocity` component) and #817, the fix for
  the pause delay Chapter 7 measured (issue #776); Section 7.3.
- **Pull requests:** `bevy_ecs_tilemap` #642 was closed on 18 October, and #646 (16
  October, no review yet) is the port now; `bevy_renet` #206 ports it (open since 23
  September, missed by the earlier surveys); `bevy_pkv` has a second port, #81;
  `bevy_fluent` #61 was updated on 19 October; `bevy_egui` has a Dependabot PR for egui
  0.37 (#508).
- **No change:** lyon, Vello, `bevy_svg`, `bevy_mod_outline`, `bevy_obj`, `bevy_stl`,
  `bevy_panorbit_camera`, `big_space`, `bevy_slippy_tiles`, `bevy_gaussian_splatting`,
  `bevy_hanabi` (ported on main, not released), `vleue_navigator`, `bevy_landmass`,
  Copper (Bevy 0.19.1), `lightyear` (Dependabot bumps only), `bevy_mod_openxr`,
  `bevy_framepace`.
- **Correction to Appendix A.3:** `parquet`'s highest version is 60.0.0 (15
  September), which Volume 2 uses; 59.3.1 (15 October) is a patch of the older line.
  Appendix B now says "highest".
- **Changed in the plan:** the summary (Section 1); Avian's effects and risks
  (Sections 2.1 and 7.3); Section 7.1, checked against the pinned commit (Chapter 7's
  corrections, collision hooks, joint motors, the character controller as a module);
  the status tables (Sections 5 and 10, Appendix A); the simulated devices (Section
  8.8); the status of the twelve refactorings (Section 9.3, where 7 and 10 are only
  partly done); the two modes (Section 9.4, settled by Chapters 7 and 8); the crate
  table (Section 9.6, with `twin2-edge` and the chapters of `twin2-app`); Volume 3's
  order (Section 10.1: Chapter 1 now, Chapters 6 and 7 at Avian's release or on the
  pinned commit); Volume 1's Appendix E (Section 12); decisions 4 and 10 (Section 13).
  From the review: the header, Section 2's introduction, "the next edition moves the
  three volumes together" (decision 29), Section 10's inspector and multi-user rows,
  and the ambiguous range and crate list in the 16 October entry below.
- **New in the plan, to confirm:** the fallback for Volume 3, Chapter 6 if Avian
  missed the cutoff (another schedule as the example graph), and the option of writing
  Volume 3's Chapters 6 and 7 on the commit Volume 2 pins.
- **Not done in this pass** (review of 16 October, item 5): the sketches of Volume 3,
  Chapters 1, 6, 12, 14 and 15, and of Volume 2, Chapters 19 and 20; Volume 1's
  Appendix E; and the stale statements about the layout in the README, `OUTLINE.md`,
  `SKETCHES.md` and `AUTHORING.md`.

### 19 October 2026: Volume 2, Chapter 9

Chapter 9 (mechanisms) was written against the same Avian commit as Chapters 7 and 8,
with its crate `volume-2/code/crates/ch09-mechanisms`: the headless `ch09_joint_lab` and
`ch09_joint_sag`, the windowed `ch09_pusher` (a sorter with a stop pin and a pusher) and
`ch09_scara_cell`. `twin2-physics` gets `mechanisms` (cylinders, encoders, a vacuum cup,
a SCARA arm with inverse kinematics and trapezoidal profiles, which know nothing about
the twin), `cell` (a pick-and-place cell with ten signals and a sequence that waits for
sensors, shared by the chapter's window and the twin) and `robot_cell`
(`RobotCellPlugin`, two tests); `twin2-core` gets a second seam, `LineExit` on the last
station; the binaries add the cell to `--physical`, and the window gets `--view cell`.
Decisions and findings, beyond the sketch:

- **Decisions:** SCARA, not a gantry, with a pneumatic quill and no wrist axis (the
  belts point at the arm, so parts keep their orientation; a wrist is an exercise). The
  gripper is a fixed joint created on grip, with the frame of the part's pose
  (`grip_frame`). Motors: velocity control (`AccelerationBased`, damping 1) with a force
  limit for cylinders, spring-dampers at 30 Hz for the arm, setpoints streamed along a
  joint-space trapezoid with velocity feedforward. The packing line is a 1.6 m belt at
  0.3 m/s after a 1.2 m exit belt that holds three parts (decision 21).
- **Findings in commit `1070759b`:** joint motors are in it (`LinearMotor`,
  `AngularMotor`, three `MotorModel`s; `JointForces::motor_force`). A joint whose body is
  despawned stays and holds the other body to where it was (the solver uses a static
  dummy with stale frames): joints need a `linked_spawn` relationship (`GripOf`). A
  dynamic child under `ChildOf` does not follow its parent. Changing a joint does not wake
  sleeping bodies. `max_force` 0 means no limit. The revolute motor wraps its position
  error to half a turn, so a far target goes the short way, into the limits. Default
  frames on a fixed joint snap the bodies together. `JointCollisionDisabled` removes
  existing contacts outside the collision-event path, so a sensor on the same body keeps
  the other body in `CollidingEntities` forever (the arm regripped a placed part); a held
  part changes its layers instead (`FlowLayer::Held`). A velocity motor pushes at most
  `m v / h` against a stall, and contacts are soft with a stiffness that follows the
  bodies' masses (a 0.5 kg rod at 94 N went through a 2 cm wall).
- **Measured:** a 16 mm cylinder at 0.5 m/s strokes 20 cm in 0.41 s with 1.2 kg, 0.88 s
  with 20 kg, and stalls at 4 bar beyond 80 N. The arm at full reach (0.75 m, 1.2 kg part)
  sags 12.6 mm at 64 Hz with six substeps, 3.9 mm with twelve, 1.5 mm with 24, and comes
  apart with one or two. A 0.8 kg quill between a 2.5 kg forearm and the part made the
  swing unstable; 2 kg keeps the part within 5 degrees. A quarter-turn swing takes 0.77 s
  and settles in 1.53 s at six substeps; the cell's cycle is 4.3 s. The physical twin
  with the cell keeps Chapter 8's KPIs (an hour with seed 42: 63 good, 1 scrapped,
  7.3 min) at 184 times real time, against 267.
- **The sorter's design faults,** each found by the simulation as a timeout or a part on
  the floor: a thin pusher plate (heads are blocks as deep as the stroke), a barrier too
  far before the pin, one belt through the stop (the belt after it runs faster and 5 mm
  lower: boxes catch on the edge of a box of the same height), a pusher head with steel
  friction.
- **Not done:** in the discrete mode there is no cell (the station whose cycle time comes
  from the physical mode is Chapter 11's); the cell's signals are not in the twin's tag
  map and have no protocol addresses (Chapter 19); the plan's encoder on a belt and the
  twin's stops and drives as actuators remain from Chapter 8.

### 19 October 2026: Volume 2, Chapter 8

Chapter 8 (material flow) was written against the same Avian commit as Chapter 7, with
its crate `volume-2/code/crates/ch08-material-flow`: the headless `ch08_barrier_lab` and
`ch08_transit_times`, the windowed `ch08_belt_sensors`. `twin2-physics` gets `flow`
(belts and barriers, which know nothing about the twin) and the physical transport
(`PhysicalTransportPlugin`, three tests); `twin2-core` gets the transport seam
(refactorings 2 and 4); the binaries get `--physical` (feature `physics` of `twin2-app`,
off in `twin2-edge`), and `twin2-viz` a view of the physical mode behind a feature of its
own, with Avian's debug rendering on `P`. Decisions and findings, beyond the sketch:

- **The belt:** a static body whose contacts carry a surface speed, set by
  `CollisionHooks::modify_contacts` through `tangent_velocity` (Avian's `conveyor_belt`
  example); the sketch's fallback, driven parts, was not needed. Avian takes one set of
  hooks per app, so `TwinPhysicsPlugin` owns them (`BeltHooks`).
- **Findings in commit `1070759b`:** inserting `ActiveCollisionHooks` after the collider
  updates only the pair-filter flag, so a `Belt` must be spawned with its collider. Hooks
  are skipped for sleeping bodies and for recycled contacts, so a belt's new speed does
  not reach parts at rest (waking them is not enough): `restart_belt_contacts` clears
  the pairs' recycling cache and wakes the sleepers. Contacts are found before the
  solver, so a barrier's level describes the start of the step; with the contact
  tolerance (2 mm at a length unit of 0.1) and recycling (one more step on release), a
  1 cm barrier at 0.3 m/s switched 4 ms early and released 32 ms late. A part despawned
  inside a sensor produces a `CollisionEnd` message but no observed event; a disabled one
  produces both. `Collider` requires `CollisionLayers`, so a barrier's layers must be
  explicit. `normal_impulse` divided by the step is about twice the force (a solve and a
  relax pass per substep); `warm_start_normal_impulse` divided by the substep gives it.
  `RigidBodyDisabled` and `ColliderDisabled` take a part out of the simulation and back.
- **Measured:** a 4.4 m belt with a 14 cm lane holds 36 housings and pushes its stop
  with about 220 N; with guides 30 cm apart, the full queue buckled into two lanes (76
  parts). A free part's travel time is exact (standard deviation zero). A barrier lags
  the part it sees by two steps, so a feeder needs a cycle of its own. The physical twin
  agrees with the discrete one (an hour with seed 42: 63 good, 1 scrapped, 7.3 min) at
  267 times real time, against 28,000.
- **Decisions for the twin:** the seam is `Transport` on each conveyor,
  `Carried::arrived_at`, `Conveyor::entry_blocked` and the set `SimSystems::Transport`;
  the discrete mode is unchanged to the sample (golden recording). Capacity stays a
  control limit (`has_room`), so the two modes describe the same line; a physical belt
  gets the configured transit time through its speed. Only the front part arrives in
  the physical mode, which matters to Chapter 4's dispatch rules. `PhysicalTransportPlugin`
  is separate from `TwinPhysicsPlugin`, so that Chapter 7's measurement of the empty step
  stays reproducible. The standard signals `infeed_arrived` and `infeed_full` come from
  the barriers through the seam; Volume 1's part positions moved into the model
  (`discrete_positions`).
- **Not done:** the twin's stops and drives are not actuators yet (the chapter's cell has
  both); a layout change while the twin runs does not move existing belts; a scenario
  saves no physics state (Chapter 11).

### 19 October 2026: Volume 2, Chapter 7

Avian's port to Bevy 0.20 was merged on 18 October (avianphysics/avian#1084, commit
`1070759b`, version `0.8.0-dev`); 0.8 is not released yet. Its dependencies
(`bevy_heavy` 0.6.0, `bevy_transform_interpolation` 0.6.0) are on crates.io, so the
workspace uses a git dependency pinned to that commit, without default features (members
ask for them), to be replaced by the release. Chapter 7 (the physics step) was written,
with its crate `volume-2/code/crates/ch07-physics`: the headless `ch07_clock_lab`,
`ch07_chute_batch` and `ch07_twin_clock`, the windowed `ch07_chute`. `twin2-physics`
starts with `TwinPhysicsPlugin` and three tests. Decisions and findings, beyond the plan:

- **Corrections to Section 7.1:** there is no `interpolation` feature; interpolation is
  part of `PhysicsPlugins` (`bevy_transform_interpolation`), opt-in per entity.
  `PhysicsDebugPlugin` is not in `PhysicsPlugins`. The step runs in `FixedPostUpdate`;
  `PhysicsSchedule` and `SubstepSchedule` use the single-threaded executor and report
  ambiguities as errors. Diagnostics resources exist without `bevy_diagnostic`.
- **Findings:** an app updated by hand needs `app.finish()`, or Avian panics on missing
  diagnostics resources. With default features, a headless app needs the asset, mesh
  and scene plugins, also when a slim crate is unified with a full one. The default
  density of 1 makes a 10 cm part weigh under a gram; `Mass` alone scales the shape's
  inertia to match. The length unit decides consistency: at 1.0 the chute's rest
  position scattered by 6 cm between step settings, at 0.1 by 7 mm. Pausing
  `Time<Physics>` runs one more step with the old delta (a likely off-by-one; the twin
  pauses the virtual clock). `Time<Physics>`'s relative speed shortens the solver's step;
  speed belongs to the virtual clock. Swept CCD is on by default in 0.8; without it a
  part dropped from 3 m falls through a 1 cm sheet at 64 Hz. At 1/64 s, the twin's `f32`
  countdowns are exact.
- **Measured:** the twin's model at 64 Hz makes the same parts as at 0.5 s (lead time
  1.8 s shorter: tick rounding), at about 1,150x real time; with Avian's empty step
  590x; with Bevy's multithreaded executor in the fixed schedules 169x.
- **Decisions for `twin2-physics`:** 64 Hz, six substeps, length unit 0.1, every fixed
  schedule single-threaded, speed capped at 16x, and Avian without its
  rendering-related features. The step comes from the line file (`step_s`, already
  allowed since Chapter 1), and the plugin replaces a step longer than 1/30 s. The
  binaries get the plugin in Chapter 8, behind a command-line option, because the
  configuration loads after the plugins are fixed.
- **Not done:** the tables of Sections 7.1 and 10 still describe 15 October; they wait
  for the refresh after Avian's release (review of 16 October, item 5).

### 16 October 2026: Volume 3, Chapter 4

Chapter 4 of Volume 3 (cameras for inspection) was written, with its crate
`volume-3/code/crates/ch04-cameras`: Bevy's built-in `PanOrbitCamera`, with the
`pan_orbit_gizmo` feature for its anchor indicator, and `bevy_egui`; no third-party camera
crate. Three programs (the headless `ch04_gesture_trace` and `ch04_view_math`, the
windowed `ch04_touch_orbit` with `--demo` and `--pivot`) and 20 tests.
`bevy_panorbit_camera` still had no 0.20 release (0.35.1 on Bevy 0.19, checked on
crates.io), so the planned `ch04_turntable` waits, and the chapter describes the crate's
0.35.1 API from its source, as Section 10's fallback says. Decisions and findings, beyond
the plan:

- **Choices left to the chapter:** a gesture recognizer of its own, a pure state machine
  over contacts (fingers, or the mouse with a button held): a slop of 6 logical pixels
  separates taps from gestures (egui's `max_click_dist` is 6 points too), a press is
  judged from its second frame, one finger orbits, two fingers pan and pinch in one
  `PanZoom` motion, a second finger turns an orbit into a pinch, and after a finger
  lifts, the remaining one waits until all are up. The mouse takes the same path, with
  the primary button orbiting (Volume 1's plugin orbits with the right button). Anchors
  come from `MeshRayCast`, also for the two-finger midpoint, instead of picking hits;
  over empty space, from the ray under the fingers at the last anchor depth. Taps are
  `CameraTap` messages, not picking clicks, which follow drags. A fixed pivot is an
  `OrbitPivot` component used as the anchor of every motion; zoom limits are kept as
  distances (`DistanceLimits`) and converted to pixel sizes whenever the view's height
  changes; a pitch limit (`PitchLimits`) clamps after the controller by rotating about
  the motion's anchor; views are set by yaw, pitch and distance (`set_view` stops the
  motion and sets `last_anchor_depth`). The 3D view is the central area of an egui root
  `Ui`, and its response's `hovered()` is the gate (`PointerGate`), as Chapter 2
  promised. The twin piece (touch input in `twin2-viz-extras`) is described, not built.
- **Findings:** the controller moves by the latest smoothed input only, so a second
  `send_zoom_input` in one frame replaces the first (measured: pinches did nothing until
  the plugin called it once per frame). Its smoothing runs on wall-clock time
  (`Instant::now()`), so the headless trace turns smoothing and momentum off. Its zoom
  limits are in *logical* pixels (a window of 2560 x 1600 physical pixels at scale factor
  2 measures 800 pixels high), and it checks them before each step without shortening
  the step (a fast pinch ended at 0.115 m for a limit of 0.12 m). The zoom input of a
  pinch with spread ratio r is `(1 - 1/r) h fov / (2 tan(fov/2))`, exact for an anchor in
  the middle of the view (measured: 0.400 m x 210 / 400 = 0.210 m). Rotating the camera
  about the anchor leaves the anchor's view-space position unchanged, so a clamp after
  the controller does not fight it. `Touch::delta()` repeats the last movement in frames
  without touch messages (tested). winit sends every touch as `TouchInput` and as
  `WindowEvent::TouchInput`, and picking reads only the latter. `PinchGesture` and the
  other gesture messages are documented as macOS and iOS only. `EguiWantsInput` is stale
  for a finger's first frame, and counts the pointer as used while a drag-sensing 3D
  view is pressed; `bevy_panorbit_camera`'s source documents the same one-frame lag.
  `LookToTrigger` stops the motion and turns about the point straight ahead at the last
  anchor depth. Bevy's default plugins without `WinitPlugin` and with
  `WgpuSettings { backends: None }` still compute camera viewports from a window entity,
  and `RenderTarget::None { size }` sizes a camera without a window. The anchor
  indicator is a gizmo, hidden inside the part unless gizmos draw on top
  (`depth_bias = -1`).
- **Not verified:** real touch hardware (no Windows touch screen, phone or tablet), and
  the web build: the workspace's `dev` feature enables `file_watcher`, which does not
  build for wasm (the chapter's Exercise 5).
- **Process:** the second screenshot, `ch04_touch_orbit_pivot`, is the same program at
  frame 230 (`tools/screenshot.py --volume 3 --package ch04-cameras ch04_touch_orbit
  --frame 230 --name ch04_touch_orbit_pivot -- --demo`); `run_examples.py --screens`
  refreshes only the first. The demo computes its touch positions at frame 10, from the
  view's rectangle and the camera.

### 16 October 2026: Volume 3, Chapter 5

Chapter 5 of Volume 3 (shortcuts and input actions) was written, with its crate
`volume-3/code/crates/ch05-input-actions`: `bevy_enhanced_input` 0.27.0 and
`leafwing-input-manager` 0.22.0 (without default features; `keyboard`, `mouse` and
`timing`), on Chapter 2's crate for the cell, the views and the dock. Three programs (the
headless `ch05_first_actions` and `ch05_shortcut_trial`, the windowed
`ch05_operator_keys` with `--leafwing`, `--defaults` and `--demo`) and 14 tests.
Chapter 2's `Orbit` got a `target`, in code its text does not show, so that the
selection can be framed. Decisions and findings, beyond the plan:

- **Decision 5:** the trial chose `bevy_enhanced_input` (Section 2.1). The same key
  scripts ran through three adapters: `bevy_enhanced_input`, and
  `leafwing-input-manager` with one input map per context and with one map for all.
  With a map per context, Ctrl+S in the scene runs Save and Side view, because leafwing
  resolves clashes only within a map; one map is right. leafwing has no counterpart of
  `Pulse` (the repeat is written from `current_duration`) or of `require_reset`. The
  adapters came to 133 and 147 lines of code.
- **Choices left to the chapter:** commands are a `CommandRequest { command, via }`
  message that shortcuts, menus, scripts and tests send; the shortcuts are data
  (`SHORTCUTS`, contexts Dialog, Workbench, Scene, Table and Operator, a platform-neutral
  "Primary" modifier), and both crates' bindings are rebuilt from them after every
  change; `bevy_enhanced_input` gets one action type for all shortcuts, with the
  shortcut's index on the action entity, and one context component with the context as
  data, on five entities; a `KeyFocus` resource (focused tab, typing, modal) decides
  which contexts are active, so headless tests need no egui; only the user's changes are
  saved, as chord texts (`Primary+Shift+KeyS`) in a `bevy_settings` group; key labels
  are learned from `KeyboardInput::logical_key`. The twin piece (shortcuts in
  `twin2-workbench`) is described, not built.
- **Findings:** both crates fire on key *states*: released modifier first, Ctrl+S runs
  Save and then Side view in both, so the adapters run a non-repeating shortcut only in
  the frame its key went down (`RequireKeyPress`), which also does leafwing's missing
  `require_reset`. `Press` on an action that consumes its input gives the keys back
  after one frame, and a held Ctrl+S then runs Side view (measured): keep `Down` and
  observe `Start`. A one-key `ButtonlikeChord` never clashes in leafwing. Both preludes
  export an `ActionState` (in `bevy_enhanced_input`, a deprecated alias of
  `TriggerState`), an ambiguity error when both are glob-imported. `EguiWantsInput`'s
  keyboard flag works for a docked text field, unlike its pointer flags (Chapter 2).
  bevy_egui takes text only from `KeyboardInput` messages addressed to its window.
  bevy_egui's optional absorb system runs in `PreUpdate`, unordered with both input
  crates. In egui 0.36 a click gives the keyboard focus only to widgets that ask for it
  (text fields). A paused virtual clock can be stepped with
  `Time<Fixed>::accumulate_overstep`.
- **Survey:** `bevy_enhanced_input` released 0.23 to 0.27 between 2 February and 14
  October 2026; `leafwing-input-manager` 0.20 (7 January), 0.21 (22 June) and 0.22 (15
  October). `bevy_brp_extras` 0.23 has a `brp_extras/send_keys` method (Chapter 6).
- **Process:** the second screenshot, `ch05_operator_keys_typing`, is the same program
  at frame 175 (`tools/screenshot.py --volume 3 --package ch05-input-actions
  ch05_operator_keys --frame 175 --name ch05_operator_keys_typing -- --demo
  --defaults`); `run_examples.py --screens` refreshes only the first. The demo sends its
  keys to the primary window, or egui would not see them as text.

### 16 October 2026: Volume 3, Chapter 2

Chapter 2 of Volume 3 (the workbench) was written, with its crate
`volume-3/code/crates/ch02-workbench`: `egui_dock` 0.21.1 (with `serde`), `egui_tiles`
0.17.1, `egui_table` 0.10.0, `egui_extras` 0.36.2, `egui_plot` 0.37, `rfd` 0.17.2 and
`fluent-bundle` 0.16 with `fluent-langneg` and `unic-langid`. The egui crates moved into
the workspace's shared dependencies. Four programs (`ch02_workbench`, `ch02_big_table`,
`ch02_tiles`, the headless `ch02_layout_roundtrip`) and 16 tests. Decisions and
findings, beyond the plan:

- **Decision 22:** the trial chose `egui_dock` (Section 2.1). `egui_tiles` has no
  floating windows and no way to map a tree's pane type; `egui_dock` has
  `filter_map_tabs`, close buttons, a tab menu and `Translations` for its own texts.
- **Choices left to the chapter:** views are a data-free enum drawn by functions over a
  `SystemParam`; the layout is a RON file of its own next to `settings.toml` (a
  `DockState` is serde, not `Reflect`), saved when it changes; old files are read with
  an untagged `SavedView` (unknown views dropped, renamed ones by serde alias, new
  ones added next to a neighbor, newer versions refused); localization uses the plan's
  fallback (`fluent-bundle` through a small asset loader, since `bevy_fluent` is still
  on 0.19), with English compiled in; numbers are formatted by the code; alarms and log
  entries store ids and arguments; recent files and the language are in
  `bevy_settings`. The twin piece, `twin2-workbench`, is described, not built (it waits
  for the twin's tagged release).
- **Findings:** `rfd`'s macOS dialog is created when `pick_file` is *called*, so it is
  opened from a `NonSendMarker` system and only awaited on the `IoTaskPool`; opening it
  cost one frame of about 0.25 s on an M4 Pro, later frames were normal. In bevy_egui
  0.43, a dock drawn in a background `Ui` does not count as egui for `EguiWantsInput`
  (measured; an egui window does), so the scene tab takes its input from its own
  `Response`. A scene tab cannot float (`allowed_in_windows`). `filter_map_tabs` also
  removes an emptied main surface. RON reads bare identifiers into an untagged enum.
  `fluent-bundle` writes numbers with `f64` formatting in every language; its Unicode
  isolation marks are invisible in egui but stay in exported text. `egui_table` sizes
  columns to their content on its first frame (a `range` keeps them wider) and calls
  `row_ui` before the cells, with no click sense of its own. `egui_plot` in auto-bounds
  mode must get the whole history, not last frame's range; its default grid puts time
  axes at powers of ten. `cargo add egui_extras` picks 0.37.0, a second egui.
- **Process:** with the screenshot tool, a window opened right after another one
  closed sometimes stayed behind and produced a black screenshot; a pause of a few
  seconds between runs avoids it.

### 16 October 2026: Volume 3's crates, surveyed again

Every crate of Volume 3 surveyed with Appendix B's method, for the order of writing
(Section 10.1). Changes since 15 October:

- **Releases:** egui 0.37.0 and `egui_extras` 0.37.0 (15 October; `bevy_egui` has no
  egui 0.37 work), `leafwing-input-manager` 0.22.0 on Bevy 0.20 (15 October),
  `bevy_replicon` 0.45.2.
- **Missed on 15 October:** `bevy_replicon_renet2` 0.21.0 and `bevy_replicon_quinnet`
  0.21.0, both released on 13 October for Bevy 0.20 and replicon 0.45.
- **Pull requests:** `bevy_hanabi` #576 merged on 15 October (main on 0.20, not
  released; two bug reports against main on 16 October); `bevy_ecs_tilemap` #643 closed
  by its author, #642 is the only port; `bevy-inspector-egui` #324 marked ready for
  review on 11 October, no review, and no longer depends on a fork of `bevy_egui`
  (correcting Section 10's table); `bevy_mod_debugdump` #62 approved by a contributor
  on 13 October, not a maintainer.
- **No change:** Avian (the promise for 17–18 October stands), `bevy_fluent`,
  `bevy_panorbit_camera`, lyon, Vello, `bevy_svg`, `bevy_mod_outline`, `bevy_obj`,
  `bevy_stl`, `big_space`, `bevy_slippy_tiles`, `bevy_gaussian_splatting` (still nightly
  by default), `lightyear`, `bevy_renet`, `bevy_mod_openxr`.

### 16 October 2026: Volume 3's preliminary edition

Chapter 3 of Volume 3 (node graphs) was written, with its crate
`volume-3/code/crates/ch03-node-graphs` (`egui-snarl` 0.12 with its `serde` feature) in
a new workspace, `volume-3/code/`, whose `default-members` is that crate until the
twin's crates arrive. The other 14 chapters moved into `volume-3/book/src/` as sketch
chapters; the sketches' `00-about.md` became the preface (`00-preface.md`), and
`volume-3/sketches/` was removed. Decisions and findings of the writing, beyond the plan:

- **Choices left to the chapter:** the graph is a draft compiled on Apply into an
  evaluation plan in a resource (not into entities; that is an exercise); a node keeps
  its state on Apply if its id, kind and parameters are unchanged; graphs are saved as
  RON documents with a format version, read and written with file I/O, not loaded as
  assets; the topological order is computed by hand (Kahn), not with `petgraph`. The
  optional twin piece (decision 27) is not built; the chapter names both candidates.
- **Findings on `egui-snarl` 0.12:** wires are kept in a hash set with a randomly seeded
  hasher, so `wires()` and saved files change order from run to run; node ids are slab
  indices, reused after a node is removed; `Snarl::connect` checks nothing and panics on
  a missing node; `show_input`/`show_output` return `impl SnarlPin` (returning `PinInfo`
  in the impl triggers `refining_impl_trait`); the first view fits the node positions
  plus 100 units, zooming up to `max_scale` (default 2), so wide nodes at the right edge
  are cut off; `get_selected_nodes(id, ctx)` needs an explicit `SnarlWidget::id`.
- **Finding on Bevy:** with `TimeUpdateStrategy::FixedTimesteps(n)`, the first `update`
  only records the first instant and runs no fixed step.
- **Not done:** the sketch's measurement of the widget with about two hundred nodes.
- **Survey:** `leafwing-input-manager` 0.22.0 (15 October) depends on Bevy 0.20, so both
  candidates of decision 5 now have a release; the sketch of Chapter 5 and Section 13
  still describe the state of 15 October.

### 16 October 2026: Volume 2's preliminary edition

Chapters 1–6 and 13–17 of Volume 2 were written on 15 and 16 October, each with a
crate of its own (`volume-2/code/crates/chNN-*`) and a piece of the twin's version 2.
The other chapters (Part II, Chapters 7–12, and Chapters 18–20) moved into
`volume-2/book/src/` as sketch chapters, so the volume prints all 20;
`volume-2/sketches/` was removed. Decisions and findings of the writing, beyond the
plan:

- **Crates.** Besides the crates Section 9.6 planned on 15 October: `twin2-protocols`
  (MQTT, OPC UA, Modbus, the ESP32 node driver; it needs both `twin2-io` and
  `twin2-signals`), `twin2-recording`
  (MCAP), `twin2-edge` (the slim headless twin for the Raspberry Pi) and a firmware
  workspace (`code/firmware/`: `ch14-node`, `twin2-node` and their `no_std` logic
  crates). The twin crates declare a slim Bevy of their own; `twin2-app` has the
  features `window` and `brp`.
- **Choices left to the chapters:** `ChaCha8Rng` with streams keyed on name and purpose
  (decision 25); the tag map in CSV with optional columns for scaling, periods, limits
  and timeouts; Rhai recommended for the twin's rules; egui with `egui_plot` for signal
  panels; `uom` not used in the signal layer; ESP32-C6-DevKitC-1 as the reference board,
  `minimq` as the firmware's MQTT client, `postcard` with COBS; the SHT40 (`sht4x`) as the
  shared temperature sensor; MCAP with JSON messages and one channel per signal.
- **Findings:** `serde_yaml` (used by `bevy_common_assets`) is deprecated; the
  `moonshine-save` README's entity-mapping recipe maps nothing without `#[entities]`;
  `bevy_rand`'s global generator is an entity and a saved `RngSeed` restarts its stream;
  `bevy_remote` always pulls in rendering and audio, so BRP cannot be slim; under edition
  2024, `default-features = false` next to `workspace = true` does turn Bevy's defaults
  off; Raspberry Pi kernels keep GPIO outputs at their last value after release; a
  Mosquitto bridge does not queue QoS 0.
- **Not yet verified on hardware** (marked **Draft:** in the chapters): the ESP32 links
  (flash log, serial, MQTT, Bluetooth; Chapter 14), Modbus RTU on RS-485 (Chapter 13),
  the dashboard, GPIO, I²C, CAN, the panel benchmark and the edge twin on a Pi 4 and a
  Pi 5 (Chapters 15 and 16).
- **Volume 1:** the twin's code was tagged `volume-1-twin` (local tag), as Section 12
  asks; Appendix E's version table was refreshed (entry below).

### 15 October 2026: Volume 1's Appendix E

The crates in Volume 1's Appendix E, and those its table now adds, surveyed again later
the same day to refresh that table (Section 12). No release since the refresh below:
Avian still has only PR #1070 and the maintainer's promise for 17–18 October.
`bevy_mod_debugdump` PR #62 was approved on 13 October by a contributor, not a
maintainer. Correction to Appendix A.1: `bevy_editor_cam`'s highest version is 0.10.1
(Bevy 0.19); 0.9.3, published seconds later the same day, is for Bevy 0.18.

### 15 October 2026

Releases since 12 October:

- `bevy_enhanced_input` 0.27.0 and `bevy_flair` 0.9.0 (14 October) now support Bevy
  0.20.
- `bevy_mod_scripting` 0.23.0 (14 October), a new breaking release, still on 0.20.
- Patch releases: `bevy_replicon` 0.45.1, `bevy_asset_loader` 0.28.1.

Other news:

- **Avian:** on 14 October the maintainer wrote in issue #1082 that a 0.20-compatible
  version will be published "this weekend" (17–18 October), and that PR #1070 can be
  used until then.
- New 0.20 PRs: `bevy_hanabi` #576, `bevy_fluent` #61, `bevy_pkv` #80,
  `bevy_persistent` #55.
- `bevy_mod_openxr` PR #212: a user reports it working on SteamVR.
- No change: `bevy-inspector-egui`, `bevy_panorbit_camera`, lyon, Vello, SVG,
  `bevy_mod_outline`, `bevy_obj`, `bevy_stl`, `lightyear`, `big_space`,
  `bevy_framepace`, `leafwing-input-manager`.

The 12 October snapshot missed:

- Avian PR #1070 (open since 20 September), reported as "none found";
- `bevy_mod_debugdump` PR #62 (open since 20 September), reported as only a
  `bevy-main` branch;
- `bevy_ecs_tilemap` PR #642 (opened 10 October), and the 0.20 ports on the main
  branches of `bevy_replicon_renet` (11 October) and `bevy_lunex`.

Next check: Avian after 18 October.

### 15 October 2026: decisions

Decisions 1, 2, 3, 6 and 7 registered (Section 2) and the plan revised to follow them.
Data gathered for them:

- Avian's cargo features and modules on main (Section 7.1), including joint motors
  and a character controller.
- `bevy_vello` renders scenes, text, SVG and Lottie, in world or UI space, with
  picking; `bevy_svg` tessellates SVG with lyon.
- Transports for `bevy_replicon` (Appendix A.2): `bevy_renet` is still on Bevy 0.19;
  `aeronet_replicon` 0.22.0-rc.1 targets the Bevy 0.20 release candidate but requires
  `bevy_replicon` 0.44; `bevy_replicon_example_backend` 0.45.0 supports 0.20 and is
  "intended only for examples".

### 15 October 2026: sensors and actuators

Directions 11 and 12 registered (Section 2), Section 8 and Part VI added, and the
sensor and actuator crates surveyed (Appendix A.3). Worth noting:

- `bevy_serialport` 0.13.0 supports Bevy 0.20 (9 October).
- `rppal` was archived in July 2025.
- `async-opcua` continues `opcua`, which has had no release since January 2024.
- Copper (`cu29` 1.3.0, released 15 October) runs its Raspberry Pi demo robot on
  hardware, in a Bevy and Avian simulation, or as a deterministic replay; it is on
  Bevy 0.19 and Avian 0.7.

### 15 October 2026: decisions 13 to 17

Decisions 13 (chapter 32's controllers: an ESP32 with the book's firmware, and
OpenPLC), 14 (ESP32-C3 or C6 by default), 15 (classic Raspberry Pi only, no Pico),
16 (ROS 2 only for interoperability, through Zenoh or `ros2-client`) and 17 (ESP32
code `no_std` with Embassy) registered (Section 2). For decision 17: `esp-rtos`
(0.4.0, August 2026) has replaced `esp-hal-embassy` as the Embassy integration of
`esp-hal`, and `esp-generate` creates `no_std` projects (Appendix A.3).

### 15 October 2026: corrections from the chapter sketches

Writing the 34 chapter sketches (`planning/volume-2-sketches/`) checked the plan
against the crates' sources and documentation. Corrected in place:

- The discrete twin runs an eight-hour shift in 0.5 to 1 s (Volume 1, Chapter 27),
  not "a simulated year in seconds" (Section 9.4).
- Avian's `bevy_scene` feature builds colliders for loaded scenes; only `serialize`
  is about saving (Section 7.1).
- `linux-embedded-hal` and `gpiocdev` are two GPIO stacks (Sections 8.6, 8.7).
- The ESP32 MQTT clients speak only MQTT 5; `sparkplug-rs` has no session handling
  (Section 8.7).
- OpenPLC 4 may not poll Modbus devices; a fallback swaps the roles (Sections 2.1, 10).
- `bevy_svg` is no safe fallback, and both vector crates can miss together; `big_space`
  is built against Bevy's release candidate; `bevy_gaussian_splatting` needs nightly
  Rust by default; Chapter 2's localization section waits for `bevy_fluent`; the
  inspector's PR depends on a fork of `bevy_egui`; `cross` has had no release since
  2023; `bevy_serialport` documents only string writes (Sections 5, 8, 10).
- `demo_line` is the anchor around `LineConfig`'s `Default`, not a function
  (Section 9).

Checked: Copper's balance-bot example depends on `avian3d` in its `Cargo.toml`, though
its README mentions only Bevy. New open decisions 18 to 27 (Section 13); decision 4
gains the transports and the interpolation gap.

### 15 October 2026: decisions 8, 9 and 18 to 27

The suggestions for open decisions 8, 9 and 18 to 27 were accepted (Section 2) and
carried into Sections 7, 8, 9 and 10, and into the chapter sketches. Section 9.3 now
has twelve refactorings, Section 9.6 maps crates to chapters, and Section 13 keeps
decisions 4, 5 and 10, and the repository question of decision 9.

### 15 October 2026: two volumes

Decision 28 split the plan into Volume 2, *Simulation, Physics and Devices*, and
Volume 3, *Engineering Tools and Visualization* (Sections 1, 2, 4 and 6 to 13).
Saving physics state moved from the saving chapter to reproducible physics; Volume 3
gained a capstone, the twin as an engineering tool (Section 9.7); open decisions 29
and 30 are new. The sketches moved to `planning/sketches/`, one directory per volume.

The entries above use the single-volume numbers, which map to the new ones as
follows:

- **To Volume 2:** 7 → 1, 11 → 2, 8 → 3, 12 → 4, 9 → 5, 26 → 6, 13–18 → 7–12,
  27 → 13, 28 → 14, 25 → 15, 29 → 16, 30 → 17, 31 → 18, 32 → 19, 34 → 20.
- **To Volume 3:** 1–6 → 1–6, 10 → 7, 19–24 → 8–13, 33 → 14; Chapter 15 is new.

### 15 October 2026: decision 31 and the plan's name

Decision 31 settles how the run state on the line entity (refactoring 10) and the
loading state (refactoring 12) fit together: loading stays a state, per process;
running or paused is data on the line entity, and `SimState` follows it (Sections 2
and 9.3; the sketches of Volume 2, Chapters 1, 3 and 20, and Volume 3, Chapter 5).
The plan moved from `planning/volume-2-ecosystem.md` to `planning/volumes-2-3-plan.md`.

### 15 October 2026: decisions 29 and 30

The suggestions for open decisions 29 and 30 were accepted (Section 2). Volume 3 stays
on Bevy 0.20, with a cutoff in spring 2027 reviewed at Volume 2's cutoff, and depends
on a tagged release of Volume 2's crates. Its additions to Volume 2's view and
binaries become new crates, `twin2-viz-extras` and `twin2-studio`, and its settings a
view configuration of its own (Sections 9.6, 9.7 and 10, and the sketches of Volume 3,
Chapters 1, 2, 4 to 7, 9 to 11 and 13 to 15). Section 13 keeps decisions 4, 5 and 10,
and the repository question of decision 9.

### 15 October 2026: three volumes in one repository

The book became a series of three equal volumes, *Bevy Beyond Games* (no version in
the title: each edition targets one Bevy version, the first one 0.20), with Volume 1
titled *Foundations*. The repository holds them side by side: `volume-1/`,
`volume-2/` and `volume-3/`, each with `book/` (sources, `SUMMARY.md`, generated
chapters and PDF), a Cargo workspace in `code/` once it has code, and `sketches/`
while it is planned. The tools in `tools/` take `--volume N` (`build_sketches.py`
replaces `planning/sketches/build.py`; `SKETCHES.md` replaces the sketches' README),
and CI checks every volume's workspace. This settles the open part of decision 9
(Sections 2 and 13). The repository stays private until the three volumes are
finished, so Volume 1's text is no longer frozen: it is revised with Volumes 2 and 3
in mind (Section 12).

