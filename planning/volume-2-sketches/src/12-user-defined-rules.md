# User-Defined Rules with Scripting

> [!NOTE]
> **Sketch, 15 October 2026.** Part III, second chapter. Builds on Volume 1, Chapters
> 15 (reflection, and the function that edits any component) and 27 (the twin's
> station systems), and on Chapters 7 and 11. Crates: `bevy_mod_scripting` 0.23 (Lua
> and Rhai). Bevy 0.20 status: 0.23.0 released for 0.20 on 14 October, a breaking
> release; can be written now. Plan: Sections 5.1, 9.3 (item 8) and 9.5.

In Volume 1's twin, the rules that decide what happens on the line are compiled in. A
station takes the next part from its infeed as soon as it is idle; parts leave a
conveyor in the order they arrived; a station is repaired when it breaks, never
before. Real plants argue about exactly these rules. Which waiting part should a
shared machine take next: the oldest, the shortest job, the one due earliest? Should a
machine be serviced every 200 operating hours, or when its vibration starts to drift?
Should the line release a new part whenever the first station is free, or only while
the work in progress stays under a limit? Each of these is a what-if question, and
each would otherwise mean a change to Rust code, a rebuild and a release.

The people who know these rules are production engineers and planners, not Rust
programmers. Scripting moves the rules out of the binary into files they can edit, in
a small language, while the twin runs. Volume 1, Chapter 15 ended its tour of
reflection with a function that read and wrote any component by name, and a remark:
every editor, inspector and scripting bridge in the Bevy ecosystem is a more polished
version of that function. `bevy_mod_scripting` is that bridge, for Lua and Rhai.

Before any script can run, though, the twin needs a place to put it. In Volume 1 the
station systems both model the machines and decide what they do. A script cannot
replace the decision without also replacing the model, unless the two are separated
first. That separation, of the plant from its control, is one of the central
refactorings of version 2, and this chapter is where it starts.

**In this chapter you will learn:**
- why the plant and its control should be separate, and what the interface between
  them looks like
- which rules of a production line are worth scripting
- how `bevy_mod_scripting` loads Lua and Rhai scripts as assets and calls them
- how scripts reach the world through reflection, and why rules should not
- how to call a rule from the simulation tick and keep runs reproducible
- what happens when a rule is reloaded or fails
- how to choose between Lua and Rhai

## Plant and control

Look at what the twin's transfer system does in one pass (Volume 1, Chapter 27). It
moves a finished part onto the next conveyor if the conveyor has room, and it makes an
idle station take the next part from its infeed. The first is a fact about the
equipment: a conveyor has a capacity, and a full one accepts nothing. The second is a
decision somebody made: take the oldest part, and take it now.

Version 2 separates the two. The **plant** is everything that would exist without a
controller: stations that process what they are given, conveyors that carry, failures
that happen. The **control** is everything that decides: which part, when to release,
when to service. Between them is a narrow interface. At a decision point, the plant
asks a question and supplies the facts needed to answer it: "the mill is idle; these
parts are waiting, with these types and due times". A controller answers with a
decision: "take part 1042". The built-in rules from Volume 1 are one controller, and a
script is another. In Part VI the same interface moves down a level, to sensor
readings and actuator commands (Chapter 26), and a PLC or an ESP32 becomes the
controller (Chapter 32).

Plan:
- Decision points as messages or entity events (Volume 1, Chapter 7); decisions as
  components or commands, within the same tick; decide whether a missing answer means
  "wait" or "apply the built-in rule".
- A diagram: the plant, decision requests, a controller (built-in, script or
  external), decisions.

## Rules worth scripting

| Rule | Decides | Policies to compare |
|---|---|---|
| Dispatching | which waiting part a station takes next | first in first out, shortest processing time, earliest due date |
| Release | when the first station starts a new part | whenever possible; a cap on work in progress (CONWIP) |
| Maintenance | when a station stops for service | run to failure, every N operating hours, on a drifting sensor |
| Routing | which of two parallel stations gets a part | alternate, shortest queue |

Every rule in the table takes a small set of facts and returns a small decision. That
is what makes them good candidates: the script needs the question, not the world.
Volume 1's serial line has little to dispatch, since each conveyor delivers its parts
in order to one station; the chapter's example adds a shared station, part types and
due dates.

## Scripts as assets

Plan:
- `BMSPlugin` with the language plugins `LuaScriptingPlugin` and
  `RhaiScriptingPlugin`; one cargo feature per language (`lua54`, `luajit`, `luau`,
  `rhai` and others).
- Scripts are `ScriptAsset`s loaded through the `AssetServer` (`.lua`, `.rhai`); keep
  strong handles; hot reloading through Bevy's file watcher (Volume 1, Chapter 16).
- Attaching: a `ScriptComponent` on an entity, for a rule per station, or a static
  script attached with an `AttachScript` command, for one rule for the line.
- The line configuration (Chapter 7) names each station's rule file.
- Names from the crate's book; check every one against 0.23.

## Calling a rule

Plan:
- Callbacks: labels declared with `callback_labels!`, triggered with a
  `ScriptCallbackMessage`, run by an `event_handler::<Label, LuaScriptingPlugin>`
  system that you add to a schedule; arguments as `ScriptValue`s or
  `ReflectReference`s. `RunScriptCallback` calls a script directly from an exclusive
  system.
- The twin decides inside its fixed tick, so the handler must run in `FixedUpdate`,
  in a control set between the plant's sets, and the answer must be available in the
  same tick (check whether callbacks return values to Rust, and how).
- Under the hood: script contexts and what crosses the boundary on each call.

## What a script may touch

Through reflection, a script can reach any reflected component or resource: read the
clock, change a cycle time, despawn a station. For a tool, that is the point; the
script is an inspector with a language. For a rule, it is a liability. A dispatching
rule that also shortens the mill's cycle time is no longer a dispatching rule, and a
result produced with it can be neither trusted nor reproduced from the rule's
description.

Give rules the narrowest door: the facts of the question as arguments, the decision
as the return value, and a few registered functions such as a random draw or a log
line. The principle that separates the plant from its control applies inside the
control too.

Plan:
- How to withhold world access from rule scripts (check the book's chapter on
  controlling script bindings).
- Tool scripts (batch experiments, scripted test runs) may get the whole world.

## Determinism and cost

Plan:
- No randomness or clocks of the script's own: Lua's `math.random` and `os.time` break
  reproducibility. A rule that needs randomness gets a draw from the station's control
  stream (Chapter 11), as an argument or through a registered function.
- Iteration order: Lua's `pairs` visits a table's keys in no defined order; pass
  arrays and use `ipairs` (check Rhai's map iteration order).
- Cost per call: the discrete twin decides a few times per simulated minute per
  station, but Volume 1's headless runs reach about 45,000 times real time; measure
  how much a script call per decision slows a year-long batch run.

## Failures and reloads

Plan:
- A script error must neither crash the line nor stop it silently: log it, raise an
  alarm, and apply the built-in rule for that decision.
- Reloading a rule during a run changes the experiment: record which version (path
  and content hash) was active when, in the run report and in saved scenarios
  (Chapter 8). Batch runs load their rules once.

## Lua or Rhai

|  | Lua | Rhai |
|---|---|---|
| Implementation | C, through `mlua`; several versions, LuaJIT and Luau | pure Rust |
| Feels familiar to | users of tools that embed Lua | Rust programmers; syntax close to Rust |
| Speed | fast, especially LuaJIT and Luau (measure) | slower (measure) |
| Building | needs a C compiler; check cross-compiling for the Pi (Chapter 29) | plain `cargo build` |
| Sandboxing | restrict the standard libraries; unsafe modules only behind a feature | sandboxed by default (check) |

The chapter writes the dispatching rules in Lua and the maintenance rule in Rhai, so
the reader sees both, and recommends one for the twin after measuring.

## The example

Plan:
- `ch12_dispatch_rules` (headless): three machines feed one shared station through a
  buffer, with two part types and due dates. First-in-first-out,
  shortest-processing-time and earliest-due-date rules are Lua scripts; each runs on
  the same seeds (common random numbers, Chapter 11), and the output compares lead
  time, tardiness and throughput.
- `ch12_maintenance` (headless): run to failure against a preventive rule in Rhai, on
  a station whose failure rate grows with operating hours; the output compares
  availability and maintenance hours.
- `ch12_live_rules` (window): the twin with a rule file open in an editor; saving it
  reloads the rule, and a deliberately broken save shows the alarm and the fallback.

## The twin, version 2

Plan:
- Section 9.3, item 8 lands here: `twin2-core` separates the plant (stations,
  conveyors, parts, failures) from a controller interface, and `twin2-control`
  (decision 25) holds the built-in controller and the scripting host. Volume 1's
  behavior becomes the built-in controller, and Volume 1's tests must still pass with
  it.
- User-defined dispatch and maintenance rules (Section 9.5), named per station in the
  line configuration (Chapter 7) and recorded in saved scenarios (Chapter 8).
- The same interface, lowered to signals, lets an external controller drive the line
  (Chapters 26, 27 and 32).

## When not to use scripting

Plan:
- A few known policies: an enum in the configuration (`dispatch: earliest_due_date`)
  is simpler, faster and easier to test. Scripting pays when users invent rules you
  did not anticipate.
- Rules that need the whole world, or heavy computation such as an optimizer: Rust, in
  a plugin.
- Control logic that will run on a real PLC: write it in the PLC's languages and test
  it against the twin (Chapter 32), not in Lua.
- Script authors you do not trust: a script is code. Sandbox it, or do not load it.

> [!IMPORTANT]
> **Open questions.** 0.23.0 is a breaking release from 14 October and the crate's
> book may lag behind it: check every name in this sketch against 0.23. Check whether
> the event handler can run in `FixedUpdate`, whether callbacks return values
> synchronously, how to withhold world access from rule scripts, and the context
> policies. Measure call overhead in Lua and Rhai on the twin's batch runs, and try
> cross-compiling `mlua` for the Pi. Design the controller interface together with
> Chapters 26 and 32, so the script controller and a PLC share it. Risk: frequent
> breaking releases; pin the version. Fallback: none needed (released for 0.20); if
> the crate fell behind, rules as configurable built-in policies.
