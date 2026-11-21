# Chapter 4 · User-Defined Rules with Scripting

In Volume 1's twin, the rules that decide what happens on the line are compiled in. A
station takes the next part from its infeed as soon as it is idle; parts leave a
conveyor in the order they arrived; a station is repaired when it breaks, never
before. Real plants argue about exactly these rules. Which waiting part should a
shared machine take next: the oldest, the shortest job, the one due earliest? Should a
machine be serviced every 150 operating hours, or when its vibration starts to rise?
Each of these is a what-if question, and in Volume 1 each would mean a change to Rust
code, a rebuild and a release.

The people who know these rules are production engineers and planners, not Rust
programmers. Scripting moves the rules out of the binary into small files they can
edit, in a small language, while the twin runs. Volume 1, Chapter 15 ended its tour of
reflection with a function that read and wrote any component by name, and a remark:
every editor, inspector and scripting bridge in the Bevy ecosystem is a more polished
version of that function. `bevy_mod_scripting` is that bridge, for Lua and Rune.

Before a script can take a decision, though, there has to be a place where decisions
are taken. In Volume 1 the station systems both model the machines and decide what
they do, and a script cannot replace the decision without replacing the model with
it. Separating the two, the plant from its control, is one of the central refactorings
of the twin's version 2, and this chapter is where it starts.

**In this chapter you will learn:**

- why the plant and its control should be separate, and how a question-and-answer
  interface between them looks in Bevy
- which rules of a production line are worth scripting
- how `bevy_mod_scripting` loads Lua and Rune scripts as assets, gives them contexts
  and calls them, and how to get an answer back within the same simulation step
- how scripts reach the world through reflection, and how to keep rules away from it
- how to keep scripted runs reproducible, and what a call into a script costs
- what happens when a rule fails or is reloaded, and how to choose between Lua and Rune

## Plant and control

Look at what the twin's transfer system does in one pass (Volume 1, Chapter 27). It
moves a finished part onto the next conveyor if the conveyor has room, and it makes an
idle station take the next part from its infeed. The first is a fact about the
equipment: a conveyor has a capacity, and a full one accepts nothing. The second is a
decision somebody made: take the oldest part, and take it now.

Version 2 separates the two. The **plant** is everything that would exist without a
controller: stations that process what they are given, buffers and conveyors that
hold parts, machines that wear out and break. The **control** is everything that
decides: which part next, when to release a new one, when to stop for service.
Between them is a narrow interface. At a decision point, the plant asks a question
and supplies the facts needed to answer it: "the measuring machine is free; these
parts are waiting, with these kinds and due dates". A controller answers with a
decision: "take part 2007". The rules of Volume 1 become one controller, a script is
another, and in Chapter 6 the same interface moves down a level, to sensor readings
and actuator commands, so that in Chapter 19 a PLC or an ESP32 can be the controller.

![The plant asks a question at a decision point; one controller per kind of question answers it within the same step: a built-in rule, a rule file, or, in later chapters, an external controller over signals. A rule file that fails is answered by the built-in rule.](../images/ch04-plant-control.svg)

### A question and its answer

The code of this chapter is in the crate `code/crates/ch04-scripting`: a library in
`src/` with the interface (`control.rs`), the rule host (`host.rs`), two small plants
(`shop.rs` and `fleet.rs`) and helpers for batch runs (`batch.rs`); five programs in
`examples/`; the rule files in `assets/rules/`; and tests in `tests/`. The interface
comes first, and it does not mention scripts at all:

```rust
/// A decision point of the plant: the facts it supplies (the implementing
/// type) and the decisions a controller may take (`Answer`).
pub trait Question: Clone + Send + Sync + 'static {
    type Answer: Clone + std::fmt::Debug + PartialEq + Send + Sync + 'static;
}

/// A controller of one kind of question: a registered system that takes the
/// question and returns the answer, within the same simulation step.
pub type Controller<Q> = SystemId<In<Q>, <Q as Question>::Answer>;
```

A question is a plain Rust type, and its `Answer` is the set of decisions a
controller may take. A controller is a one-shot system (Volume 1, Chapter 6) whose
input is the question and whose output is the answer: `SystemId<In<Q>, Q::Answer>`.
That shape was chosen for three reasons. A built-in rule is then an ordinary function
system. A controller that needs the whole world, such as the script host below, can
take `&mut World` as a parameter. And the plant calls every controller the same way,
at the moment the question arises, and gets the answer back before it continues.

The first question is the one this chapter's main example asks:

```rust
/// "This station is free, and these parts are waiting: which one next?"
#[derive(Clone, Debug, PartialEq)]
pub struct Dispatch {
    pub station: String,
    /// The simulated time of the question, in seconds.
    pub now_s: f64,
    /// The waiting parts, in the order they arrived.
    pub waiting: Vec<WaitingPart>,
}

/// A waiting part, as a dispatching rule sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct WaitingPart {
    pub serial: u64,
    pub kind: &'static str,
    /// When the part arrived in front of the station, in simulated seconds.
    pub arrived_s: f64,
    /// When the part is due at the customer, in simulated seconds.
    pub due_s: f64,
    /// The planned processing time at this station (the routing's standard
    /// time, not the time the part will actually take).
    pub work_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DispatchDecision {
    /// Start the part with this serial number now.
    Take(u64),
    /// Start nothing; the station asks again at the next step.
    Wait,
}

impl Question for Dispatch {
    type Answer = DispatchDecision;
}
```

Three details are deliberate. The waiting parts come **in arrival order**, so that a
rule that wants first in, first out takes the first one and every rule can break ties
the same way. `work_s` is the **planned** time from the routing, not the time the part
will actually take: a planner knows standard times, not the future. And the answer
`Wait` is an explicit decision, "start nothing now, ask me again at the next step".
A missing answer is never taken to mean "wait": as you will see, a script that has
lost its function returns nothing at all, and a station that waits on such a script
would stand still forever without anyone noticing.

The built-in rules are short, and they are the reference every script is tested
against:

```rust
/// First in, first out: the part that has waited longest.
pub fn first_in_first_out(In(question): In<Dispatch>) -> DispatchDecision {
    match question.waiting.first() {
        Some(part) => DispatchDecision::Take(part.serial),
        None => DispatchDecision::Wait,
    }
}

/// Shortest processing time first. `min_by` returns the first of several
/// equal minima, so ties go to the part that arrived first.
pub fn shortest_processing_time(In(question): In<Dispatch>) -> DispatchDecision {
    question
        .waiting
        .iter()
        .min_by(|a, b| a.work_s.total_cmp(&b.work_s))
        .map_or(DispatchDecision::Wait, |part| {
            DispatchDecision::Take(part.serial)
        })
}

/// Earliest due date first; ties go to the part that arrived first.
pub fn earliest_due_date(In(question): In<Dispatch>) -> DispatchDecision {
    question
        .waiting
        .iter()
        .min_by(|a, b| a.due_s.total_cmp(&b.due_s))
        .map_or(DispatchDecision::Wait, |part| {
            DispatchDecision::Take(part.serial)
        })
}

/// No preventive maintenance: a machine runs until it breaks.
pub fn run_to_failure(In(_): In<Service>) -> ServiceDecision {
    ServiceDecision::Continue
}
```

The plant asks through one function:

```rust
/// Asks `controller` the question and returns its answer. The plant calls
/// this from an exclusive system, at the moment the question arises.
pub fn ask<Q: Question>(
    world: &mut World,
    controller: Controller<Q>,
    question: Q,
) -> Q::Answer {
    world
        .run_system_with(controller, question)
        .expect("a controller is a registered system with the right input and output")
}
```

### The decision point inside the step

Why a function call and not a message or an observer (Volume 1, Chapter 7)? Because
the answer is needed *now*. In a time-stepped model, a station that becomes free in a
step starts its next part in the same step; Volume 1's transfer system even walks the
line backwards so that a part taken off a conveyor frees room for the station
upstream in the same step. A message would be read by the controller later in the
step, and its answer later still. A call keeps the order of the step exactly as it
was. The cost is that the decision point must be an exclusive system, which in a
single-threaded fixed tick (Volume 1, Chapter 27) costs nothing.

This is the decision point of the chapter's shop, a system in `FixedUpdate` after the
systems that make and measure parts:

```rust
/// The decision point: a free CMM with parts in its buffer asks its
/// controller which part to measure next, and does what it is told.
fn dispatch(world: &mut World) {
    let mut cmm = world.query::<&Cmm>();
    let cmm = cmm.single(world).expect("one CMM");
    if cmm.measuring.is_some() || cmm.buffer.is_empty() {
        return;
    }
    let question = Dispatch {
        station: "CMM".to_string(),
        now_s: now_s(world),
        waiting: cmm
            .buffer
            .iter()
            .map(|job| WaitingPart {
                serial: job.serial,
                kind: job.kind,
                arrived_s: job.arrived_s,
                due_s: job.due_s,
                work_s: job.planned_s,
            })
            .collect(),
    };
    let controller = world.resource::<CmmController>().0;
    world.resource_mut::<Questions>().0 += 1;
    let DispatchDecision::Take(serial) = ask(world, controller, question) else {
        return;
    };
    let mut cmm = world.query::<&mut Cmm>();
    let mut cmm = cmm.single_mut(world).expect("one CMM");
    let index = cmm
        .buffer
        .iter()
        .position(|job| job.serial == serial)
        .expect("controllers only take waiting parts");
    let job = cmm.buffer.remove(index);
    let actual_s = job.actual_s;
    cmm.measuring = Some((job, actual_s));
}
```

The plant builds the facts, asks, and does what it is told. It trusts the answer to
name a waiting part, and the script host below makes sure it does. An external
controller fits the same shape: a PLC that has not decided yet answers `Wait`, and the
station asks again at the next step, which is how a PLC's scan cycle sees the world
anyway.

## Rules worth scripting

| Rule | Decides | Policies to compare |
|---|---|---|
| Dispatching | which waiting part a station takes next | first in first out, shortest processing time, earliest due date |
| Release | when the first station starts a new part | whenever possible; a cap on work in progress |
| Maintenance | when a machine stops for service | run to failure, every N operating hours, on a rising sensor value |
| Routing | which of two parallel stations gets a part | alternate, shortest queue |

Every rule in the table takes a small set of facts and returns a small decision. That
is what makes them good candidates: the script needs the question, not the world.
Volume 1's serial line has little to dispatch, since each conveyor delivers its parts
in order to one station, so the main example builds a small shop where dispatching
matters: three mills feed one shared coordinate measuring machine (a CMM) through a
buffer. Covers have a short measuring program, housings a long one, and every part
has a due date:

```rust
/// The measuring programs: the planned time on the CMM per kind of part.
pub const KINDS: [(&str, f64); 2] = [("cover", 180.0), ("housing", 600.0)];
/// Mean and coefficient of variation of a mill's cycle, in seconds. Three
/// mills deliver a part every 410 s on average; measuring takes 390 s on
/// average, so the CMM is busy about 95 % of the time.
const MILL_CYCLE_S: (f64, f64) = (1230.0, 0.6);
/// Actual measuring times scatter around the plan.
const MEASURE_CV: f64 = 0.1;
/// Due dates: between 20 minutes and two hours after milling.
const DUE_AFTER_MIN: (f64, f64) = (20.0, 120.0);
```

At about 95 % utilization, a queue forms in front of the CMM, and the order in which it
measures decides how long parts wait and which ones are late. The randomness follows
Chapter 2, with one addition. Each mill has two streams keyed on its name, one for its
cycle times and one for the parts it makes, and every random property of a part is
drawn when the part is made:

```rust
/// A new part: kind, due date and actual measuring time, three draws from the
/// mill's order stream for every part, whatever the rule.
fn new_job(serial: u64, now: f64, rng: &mut ChaCha8Rng) -> Job {
    let (kind, planned_s) = KINDS[usize::from(rng.random_bool(0.5))];
    let due_after_min = Uniform::new(DUE_AFTER_MIN.0, DUE_AFTER_MIN.1)
        .expect("a valid range")
        .sample(rng);
    Job {
        serial,
        kind,
        arrived_s: now,
        due_s: now + 60.0 * due_after_min,
        planned_s,
        actual_s: sample(rng, (planned_s, MEASURE_CV)),
    }
}
```

A part's measuring time therefore belongs to the part, not to the moment the CMM
happens to start it. Under any rule, the same parts arrive at the same times with the
same properties; only the order of measuring differs. This is common random numbers
(Chapter 2) taken one step further: had the CMM drawn each measuring time when it
started a part, a rule that changes the order would also change which part gets which
time.

## Scripts as assets

`bevy_mod_scripting` 0.24.0 is a family of crates behind one facade: a core with the
script lifecycle and the calling machinery, a bindings crate that turns reflected
values into script values, one crate per language family (`bevy_mod_scripting_lua`
on top of `mlua`, `bevy_mod_scripting_rune` on top of `rune`), and bindings for many
of Bevy's own types. Each language is a cargo feature: `lua51` to `lua54`, `luajit`,
`luajit52`, `luau`, and `rune`. Rune is new in 0.24 (12 November 2026), which removed
the Rhai backend of earlier versions. The default features are `core_functions` and
seven groups of bindings (ECS, input, math, time, transforms, colors and windows),
which tool scripts use and rules do not, so the chapter's crate turns them off and
enables `core_functions` alone again:

```toml
# Without the default features: they add generated bindings for many Bevy
# types (vectors, transforms, colors, ...), which rules do not need.
# `lua54` builds Lua 5.4 from its C sources (mlua's `vendored` feature), so no
# system library is needed; `core_functions` gives scripts the `world` API.
bevy_mod_scripting = { workspace = true, default-features = false, features = [
    "lua54",
    "rune",
    "core_functions",
] }
```

The Lua plugin depends on `mlua` with its `vendored` feature: the build compiles Lua
5.4.9 from the C sources bundled in the `lua-src` crate, so no system library is
needed, but a C compiler is. Rune 0.14 is written in Rust and needs nothing more.
`core_functions` registers the functions that give scripts the world, used in the
section "What a script may touch".

### Plugins

The crate's `BMSPlugin` is a plugin group: `ScriptFunctionsPlugin` (the `world` API
and the core functions), `CoreScriptGlobalsPlugin` (the namespaces from which scripts
import types and functions), `ConstructorsPlugin`, `BMSScriptingInfrastructurePlugin`
(the asset type, the messages, the systems that run the lifecycle) and one plugin per
enabled language, `LuaScriptingPlugin` and `RuneScriptingPlugin`. A tool adds the group; the
rule host of this chapter adds only the infrastructure and the two language plugins,
configured for rules:

```rust
/// The scripting infrastructure, both languages configured for rules, and
/// the rule log. Requires an `AssetPlugin`.
pub struct RuleHostPlugin;

impl Plugin for RuleHostPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            BMSScriptingInfrastructurePlugin::default(),
            lua_for_rules(),
            rune_for_rules(),
        ))
        .init_resource::<RuleLog>()
        // Before the scripting pipeline reloads a changed file, so that a
        // refusal is noted against the version that was refused.
        .add_systems(
            PreUpdate,
            track_rule_versions.before(PipelineSet::ListeningPhase),
        )
        .add_observer(note_refusal);
    }
}
```

### Script files are assets

A script is a `ScriptAsset`: the file's bytes and its `Language`. Each language plugin
registers a loader for its extensions (`lua` and `luau`, or `rn`), so
`asset_server.load::<ScriptAsset>("rules/edd.lua")` works like any load of Volume 1,
Chapter 16: a handle at once, the content later, and, with Bevy's `file_watcher`
feature (part of the volume's `dev` feature), a reload when the file changes on disk.

A loaded asset is only text. To run, a script must be **attached**, and there are two
kinds of attachment. An *entity script* belongs to an entity: put a
`ScriptComponent(vec![handle, ...])` on it, and its component hooks report the
attachment. A *static script* belongs to no entity: the command
`AttachScript::<P>::new(ScriptAttachment::StaticScript(handle))` attaches it, and
`DetachScript` removes it. A rule file is a static script; which station uses it is the
plant's business, not the script's:

```rust
/// Loads the rule file at `path` (an asset path ending in `.lua` or `.rn`)
/// and attaches it as a static script: a script that belongs to no entity,
/// with a context of its own.
pub fn load_rule(world: &mut World, path: &str) -> Handle<ScriptAsset> {
    if let Some(rule) = world.resource::<RuleLog>().get(path) {
        return rule.handle.clone();
    }
    let language = RuleLanguage::of(path).expect("a rule file ends in .lua or .rn");
    let handle: Handle<ScriptAsset> =
        world.resource::<AssetServer>().load(path.to_string());
    let attachment = ScriptAttachment::StaticScript(handle.clone());
    match language {
        RuleLanguage::Lua => {
            AttachScript::<LuaScriptingPlugin>::new(attachment).apply(world)
        }
        RuleLanguage::Rune => {
            AttachScript::<RuneScriptingPlugin>::new(attachment).apply(world)
        }
    }
    world.resource_mut::<RuleLog>().rules.push(RuleRecord {
        path: path.to_string(),
        language,
        handle: handle.clone(),
        versions: Vec::new(),
        calls: 0,
        failures: 0,
        first_failure: None,
    });
    handle
}
```

### Contexts and the loading pipeline

Attaching starts a small state machine, the crate's loading pipeline, which runs in
`PreUpdate`. It waits until the asset is loaded, then creates a **context** for the
script, runs the file in it, and calls the script's `on_script_loaded` function if it
has one. For Lua, a context is a Lua state, an `mlua::Lua` behind a mutex; for Rune,
it is the compiled unit with the runtime it was compiled against, and running the
file means running its `main` function, if it has one, since Rune has no statements
outside functions. While a context is created, it is `Loading`; then
it is `Loaded`, the only state in which callbacks run. When the asset changes, the
pipeline calls `on_script_unloaded`, runs the new content in the context
(`Reloading`), and calls `on_script_reloaded` with whatever `on_script_unloaded`
returned, so that a script can hand state to its next version. The pipeline can be
limited to a number of loading steps per frame (`tick_budget`), so that a thousand
scripts do not freeze a window. The limit counts steps, not milliseconds, so the frame
in which a script finishes loading does not depend on the machine; by default there
is none, and batch runs simply update until the pipeline is done.

Which scripts share a context is a **context policy**, set with
`set_context_policy` on a language plugin. The default,
`ContextPolicy::per_entity_and_script()`, gives every entity-script pair a context of
its own, and every static script one per file. `per_script()` shares a file's context
between all entities that use it, `per_entity()` puts all scripts of an entity into
one context, and `shared()` puts every script into one. Sharing saves memory and
load time, but a context is a namespace: two rule files loaded into one shared
context both define `dispatch`, and the second simply replaces the first, as the
crate's own documentation warns. Rules get a context per file.

## Calling a rule

`bevy_mod_scripting` calls into scripts through **callbacks**: named functions of the
script. The crate's own pattern is a message. You declare labels with the
`callback_labels!` macro, write a `ScriptCallbackMessage` naming the label, the
arguments and the recipients, and an `event_handler::<Label, Plugin>` system, which
you add to a schedule, delivers it. The question in the plan of this chapter was
whether that works inside the twin's fixed step, and with an answer. It does: the
handler is an ordinary exclusive system, it runs in `FixedUpdate` like any other, and
a message created `with_response()` produces a `ScriptCallbackResponseMessage` that a
system later in the same step can read. In outline, verified in a probe while writing
this chapter and repeated with 0.24:

```rust
callback_labels!(OnTick => "on_tick");

app.add_systems(
    FixedUpdate,
    (
        |mut writer: MessageWriter<ScriptCallbackMessage>, rule: Res<Rule>| {
            writer.write(
                ScriptCallbackMessage::new_for_static_script(OnTick, args, rule.0.clone())
                    .with_response(),
            );
        },
        event_handler::<OnTick, LuaScriptingPlugin>,
        |mut responses: MessageReader<ScriptCallbackResponseMessage>| {
            for response in responses.read() { /* response.response: Result<ScriptValue, _> */ }
        },
    )
        .chain(),
);
```

That is three systems and two messages for one question, and the answer arrives
detached from the code that asked. For events that scripts *react* to, such as a
failure announced to every script that cares, messages are the right shape. For a
decision, the core has a more direct tool: the command `RunScriptCallback`. Applied
through the `Command` trait, its `apply` returns the script's return value, as
`Result<ScriptValue, BevyError>`, synchronously:

```rust
/// Calls `function` in a loaded script, synchronously, and returns its value
/// or a one-line description of what went wrong.
pub fn call_script(
    world: &mut World,
    language: RuleLanguage,
    script: Handle<ScriptAsset>,
    function: CallbackLabel,
    arguments: Vec<ScriptValue>,
) -> Result<ScriptValue, String> {
    let attachment = ScriptAttachment::StaticScript(script);
    let result = match language {
        RuleLanguage::Lua => RunScriptCallback::<LuaScriptingPlugin>::new(
            attachment, function, arguments, false,
        )
        .with_send_errors(false)
        .apply(world),
        // Rune's budget belongs to the calling thread, and the call runs on it.
        RuleLanguage::Rune => budget::with(RUNE_BUDGET, || {
            RunScriptCallback::<RuneScriptingPlugin>::new(
                attachment, function, arguments, false,
            )
            .with_send_errors(false)
            .apply(world)
        })
        .call()
        .map_err(out_of_budget),
    };
    result.map_err(|error| match error.downcast_ref::<ScriptError>() {
        Some(error) => short_message(error),
        None => error.to_string().trim_end().to_owned(),
    })
}
```

`with_send_errors(false)` keeps the error out of the crate's own error channel
(`ScriptErrorMessage`, which it logs), because the host reports failures itself. A
Rune call runs inside `budget::with`, which limits the instructions it may execute;
the section "What a script may touch" explains why there.

### What crosses the boundary

The facts cross the boundary as `ScriptValue`s, the crate's language-neutral value
type, and each language plugin converts them into its own:

| `ScriptValue` | Lua | Rune |
|---|---|---|
| `Unit` | `nil` | `()` |
| `Bool`, `Integer`, `Float`, `String` | boolean, integer, float, string | `bool`, `i64`, `f64`, `String` |
| `List` | a table with keys 1 to n | a `Vec`, from index 0 |
| `Map` | a table with string keys | an object |
| `Reference` | userdata: a reflected value | a reflected value |

A `Reference` is the bridge to the world: a reflected value, a component for
instance, that the script reads and writes through reflection. Rules receive no
references, only plain values. On the way back, a Lua table with exactly the keys 1 to
n becomes a `List`, any other table a `Map`.

What a question sends, and what it accepts as an answer, is the second half of the
interface, and the host defines it in one trait:

```rust
/// A question that a script can answer: the function it calls, the facts
/// as arguments, and how to read the decision from the return value.
pub trait ScriptQuestion: Question {
    /// The name of the script function that answers the question.
    const FUNCTION: &'static str;
    /// The facts, as the function's arguments.
    fn arguments(&self) -> Vec<ScriptValue>;
    /// The decision, read from the function's return value.
    fn answer(&self, value: ScriptValue) -> Result<Self::Answer, String>;
}
```

```rust
impl ScriptQuestion for Dispatch {
    const FUNCTION: &'static str = "dispatch";

    /// `dispatch(now, parts)`: the time, and the waiting parts as a list of
    /// tables (Lua) or objects (Rune), in arrival order.
    fn arguments(&self) -> Vec<ScriptValue> {
        let parts = self
            .waiting
            .iter()
            .map(|part| {
                ScriptValue::Map(HashMap::from_iter([
                    (
                        "serial".to_string(),
                        ScriptValue::Integer(part.serial as i64),
                    ),
                    ("kind".to_string(), ScriptValue::String(part.kind.into())),
                    ("arrived_s".to_string(), ScriptValue::Float(part.arrived_s)),
                    ("due_s".to_string(), ScriptValue::Float(part.due_s)),
                    ("work_s".to_string(), ScriptValue::Float(part.work_s)),
                ]))
            })
            .collect();
        vec![ScriptValue::Float(self.now_s), ScriptValue::List(parts)]
    }

    /// The serial number of a waiting part, or `"wait"`. Anything else is a
    /// failure of the rule, not a decision.
    fn answer(&self, value: ScriptValue) -> Result<DispatchDecision, String> {
        match value {
            ScriptValue::Integer(serial)
                if self.waiting.iter().any(|part| part.serial as i64 == serial) =>
            {
                Ok(DispatchDecision::Take(serial as u64))
            }
            ScriptValue::String(text) if text == "wait" => Ok(DispatchDecision::Wait),
            other => Err(unexpected(other, "the serial number of a waiting part")),
        }
    }
}
```

The answer is checked strictly. A serial number that is not waiting, a float, a table,
or nothing at all is not a decision; it is a failure of the rule, and the host treats
it as one.

### The rule as a controller

Turning a rule file into a controller takes one registered system. It calls the
script, counts the call, and on any failure records the message and asks the fallback
controller instead:

```rust
/// A controller that answers `Q` with the rule file at `path`, and with
/// `fallback` whenever the rule fails: an error in the script, a missing
/// function, an answer that is not a decision, a script that is not loaded.
pub fn script_controller<Q: ScriptQuestion>(
    world: &mut World,
    path: &str,
    fallback: Controller<Q>,
) -> Controller<Q> {
    load_rule(world, path);
    let rule = world
        .resource::<RuleLog>()
        .index_of(path)
        .expect("just loaded");
    let label = CallbackLabel::new(Q::FUNCTION).expect("a valid function name");
    world.register_system(move |In(question): In<Q>, world: &mut World| -> Q::Answer {
        let result = call_rule(world, rule, &label, &question);
        let record = &mut world.resource_mut::<RuleLog>().rules[rule];
        record.calls += 1;
        match result {
            Ok(answer) => answer,
            Err(message) => {
                record.failures += 1;
                record.first_failure.get_or_insert(message);
                ask(world, fallback, question)
            }
        }
    })
}
```

![One call of a rule. The file is an asset; the loading pipeline turns it into a context. In the fixed step, the plant asks; the controller converts the facts, calls the function in the context and reads the decision from the return value, or hands the question to the built-in rule.](../images/ch04-rule-call.svg)

The scripts themselves are the short part. Earliest due date in Lua:

```lua
-- Earliest due date: the part that is due first; among equals, the one
-- that arrived first.
function dispatch(now, parts)
    local best = parts[1]
    for _, part in ipairs(parts) do
        if part.due_s < best.due_s then
            best = part
        end
    end
    return best.serial
end
```

`ipairs` walks the parts in order, and the strict `<` keeps the first of equal parts,
so the script breaks ties exactly as the built-in rule's `min_by` does. The same rule
in Rune looks like Rust without types. It counts from 0, and the function is `pub`,
because the host may call only what the file exports:

```rune
// Earliest due date, in Rune: lists count from 0, an object's fields are
// read as in Lua, and a function a host may call is `pub`.
pub fn dispatch(now, parts) {
    let best = parts[0];
    for part in parts {
        if part.due_s < best.due_s {
            best = part;
        }
    }
    best.serial
}
```

A rule a planner might invent rather than find in a textbook is just as short. The
modified due date rule treats a part that can no longer be on time as due when it
could be finished at the earliest:

```lua
-- Modified due date: a part that can no longer make its due date counts as
-- due when it could be finished at the earliest. Late parts then compete by
-- their measuring time, as in SPT; parts on time, by their due dates.
function dispatch(now, parts)
    local best, best_due = nil, math.huge
    for _, part in ipairs(parts) do
        local due = math.max(part.due_s, now + part.work_s)
        if due < best_due then
            best, best_due = part, due
        end
    end
    return best.serial
end
```

A shop is built with a rule, the built-in first-in-first-out rule as its fallback,
and the mills' streams:

```rust
/// Builds the shop with the rule, its fallback (first in, first out), and
/// the mills' streams keyed on their names. Returns once the rule is loaded.
pub fn build_shop(setup: &ShopSetup) -> App {
    let mut app = batch_app(1.0, 3600);
    app.add_plugins(ShopPlugin);
    app.finish();
    app.cleanup();
    let world = app.world_mut();
    let controller = register_rule(world, &setup.rule, first_in_first_out);
    world.insert_resource(CmmController(controller));
    world.spawn((Name::new("CMM"), Cmm::default()));
    for (index, name) in MILLS.iter().enumerate() {
        let mut cycle = CycleTimeRng(stream_rng(setup.run_seed, name, "cycle_time"));
        let first = sample(&mut cycle, MILL_CYCLE_S);
        world.spawn((
            Name::new(*name),
            Mill {
                number: index as u64 + 1,
                remaining_s: first,
                made: 0,
            },
            cycle,
            OrderRng(stream_rng(setup.run_seed, name, "orders")),
        ));
    }
    wait_for_rules(&mut app);
    app
}
```

`register_rule` registers a built-in rule as it is, or a rule file through
`script_controller`. The last line matters for reproducibility: `wait_for_rules`
updates the app with the fixed clock held still until every rule is loaded or
refused, so that no decision of the run is taken while a rule file is still on its
way from the disk:

```rust
/// Updates the app without advancing simulated time until every rule is
/// loaded or refused, so that no decision of the run is taken while a rule
/// is still on its way from the disk.
pub fn wait_for_rules(app: &mut App) {
    let world = app.world_mut();
    let strategy = world.remove_resource::<TimeUpdateStrategy>();
    world.insert_resource(TimeUpdateStrategy::FixedTimesteps(0));
    for _ in 0..10_000 {
        app.update();
        let world = app.world();
        let log = world.resource::<RuleLog>();
        let settled = log.rules.iter().all(|rule| {
            rule_is_loaded(world, rule)
                || rule.versions.last().is_some_and(|v| v.rejected.is_some())
        });
        if settled {
            break;
        }
    }
    if let Some(strategy) = strategy {
        app.world_mut().insert_resource(strategy);
    }
}
```

## What a script may touch

Through reflection, a script can reach any reflected component or resource: read the
clock, change a cycle time, despawn a station. For a tool, that is the point; the
script is Volume 1, Chapter 15's inspector with a language around it. For a rule, it
is a liability. A dispatching rule that also shortens the mill's cycle time is no
longer a dispatching rule, and a result produced with it can be neither trusted nor
reproduced from the rule's description.

The program `ch04_world_access` runs two tool files twice each. The Lua file holds a
tool, which finds every station through the world and shortens its cycle time by ten
percent, and a function that reports what the script can see:

```lua
-- A tool script: through reflection it finds every entity with
-- `StationParams` and shortens its cycle time by ten percent.
function speed_up()
    local world = import_namespace("bms").world
    -- The full type path: Chapter 2's crate, linked into the same program,
    -- registers a `StationParams` of its own, so the short name is ambiguous.
    local Params = world.get_type_by_name("ch04_world_access::StationParams")
    local changed = 0
    -- Each result is a list: the entity, then the components asked for.
    for _, result in ipairs(world.query():component(Params):build()) do
        local params = result[2]
        params.mean_cycle_s = params.mean_cycle_s * 0.9
        changed = changed + 1
    end
    return changed
end

-- What the script can see.
function inventory()
    local names = 0
    for _ in pairs(_G) do
        names = names + 1
    end
    local reached, bms = pcall(import_namespace, "bms")
    return {
        names = names,
        world = reached and bms.world ~= nil,
        io = io ~= nil,
        os = os ~= nil,
        random = math.random ~= nil,
    }
end
```

The Rune file holds the same tool. Rune has no globals, so the world is fetched in the
function that uses it, and its lists count from 0:

```rune
// The same tool in Rune, which has no globals: the world comes from the
// `bms` namespace, and lists count from 0.
pub fn speed_up() {
    let world = import_namespace("bms").world;
    let params = world.get_type_by_name("ch04_world_access::StationParams");
    let changed = 0;
    for result in world.query().component(params).build() {
        let station = result[1];
        station.mean_cycle_s = station.mean_cycle_s * 0.9;
        changed += 1;
    }
    changed
}
```

The first time, the app has `BMSPlugin`, as a tool would:

```rust
println!("== as a tool, with BMSPlugin ==");
let mut tool = App::new();
tool.add_plugins((MinimalPlugins, AssetPlugin::default(), BMSPlugin))
    .register_type::<StationParams>();
tool.finish();
tool.cleanup();
let lua = tool.world().resource::<AssetServer>().load(LUA);
AttachScript::<LuaScriptingPlugin>::new(ScriptAttachment::StaticScript(
    lua.clone(),
))
.apply(tool.world_mut());
let rune = tool.world().resource::<AssetServer>().load(RUNE);
AttachScript::<RuneScriptingPlugin>::new(ScriptAttachment::StaticScript(
    rune.clone(),
))
.apply(tool.world_mut());
```

The second time, it has the rule host:

```rust
println!();
println!("== as a rule, with the rule host ==");
let mut rule = App::new();
rule.add_plugins((MinimalPlugins, AssetPlugin::default(), RuleHostPlugin))
    .register_type::<StationParams>();
rule.finish();
rule.cleanup();
let lua = load_rule(rule.world_mut(), LUA);
let rune = load_rule(rule.world_mut(), RUNE);
```

```sh
cargo run -p ch04-scripting --example ch04_world_access
```

```text
== as a tool, with BMSPlugin ==
global names: 39; world: yes, io: yes, os: yes, math.random: yes
before: Drill 45.0 s, Mill 55.0 s, Saw 40.0 s
speed_up() returned Integer(3)
after : Drill 40.5 s, Mill 49.5 s, Saw 36.0 s
in Rune:
before: Drill 45.0 s, Mill 55.0 s, Saw 40.0 s
speed_up() returned Integer(3)
after : Drill 40.5 s, Mill 49.5 s, Saw 36.0 s

== as a rule, with the rule host ==
loaded tools/speed_up.lua, version f0c1abf8ee143eaa
loaded tools/speed_up.rn, version 6648162f85862134
global names: 29; world: no, io: no, os: no, math.random: no
before: Drill 45.0 s, Mill 55.0 s, Saw 40.0 s
speed_up() failed: line 4: attempt to call a nil value (global 'import_namespace')
after : Drill 45.0 s, Mill 55.0 s, Saw 40.0 s
in Rune:
before: Drill 45.0 s, Mill 55.0 s, Saw 40.0 s
speed_up() failed: line 4: the namespace has no member `world` (`let world = import_namespace("bms").world;`)
after : Drill 45.0 s, Mill 55.0 s, Saw 40.0 s
```

As a tool, the Lua script sees 39 global names: Lua's standard library and the
crate's builtins, among them `import_namespace`. Everything else is in namespaces,
and `import_namespace("bms")` returns the crate's own, with the `world` and the
crate's functions (`log_info` and its family, `system_builder` and more). This is new
in 0.24: up to 0.23, the `world` and every registered type were globals, 1,098 of them
in this program. `world.get_type_by_name` returns a type registration,
`world.query():component(T):build()` runs a dynamic query whose results are lists,
the entity and then the components, and assigning to `params.mean_cycle_s` writes
through a reflected reference, like the `set_field` function of Volume 1, Chapter 15.
The Rune tool does the same. As rules, both fail at the first line that reaches for
the world, each in its own way: Lua finds no `import_namespace` at all, while in Rune
the namespace `bms` exists but has no `world` in it.

### The narrowest door

Where do those names come from? Each language plugin has two lists of functions it
runs on a context: *context initializers*, run when a script is loaded or reloaded,
and *pre-handling initializers*, run before every call. The Lua plugin's default
context initializer sets the builtins as globals, `import_namespace`,
`export_namespace` and `register_callback`; it has no pre-handling initializers. Both
lists are public fields of the plugin's `scripting_plugin`, so the rule host replaces
them:

```rust
/// Lua, configured for rules: the language and its harmless libraries, but
/// nothing of the world, and nothing that reads the clock, draws random
/// numbers or touches files.
pub fn lua_for_rules() -> LuaScriptingPlugin {
    let mut lua = LuaScriptingPlugin::default();
    // The defaults give every context the builtins, `import_namespace` among
    // them, through which a script reaches the world and every registered
    // type. A rule gets none of them.
    lua.scripting_plugin.context_initializers = vec![restrict_lua];
    lua.scripting_plugin.context_pre_handling_initializers = vec![reset_lua_budget];
    lua
}

/// Standard functions that reach outside the rule: files and processes
/// (`io`, `os`), other code (`require`, `dofile`, `loadfile`, `load`), the
/// clock (`os.time`, `os.clock`) and a generator that Lua 5.4 seeds randomly.
const LUA_REMOVED: [&str; 7] = [
    "io", "os", "package", "require", "dofile", "loadfile", "load",
];

fn restrict_lua(
    _: &ScriptAttachment,
    lua: &mut LuaContext,
) -> Result<(), InteropError> {
    let globals = lua.globals();
    for name in LUA_REMOVED {
        globals
            .set(name, mlua::Nil)
            .map_err(IntoInteropError::to_bms_error)?;
    }
    let math: mlua::Table = globals
        .get("math")
        .map_err(IntoInteropError::to_bms_error)?;
    for name in ["random", "randomseed"] {
        math.set(name, mlua::Nil)
            .map_err(IntoInteropError::to_bms_error)?;
    }
    // A budget per call, counted in instructions so that it is the same on
    // every machine: a rule stuck in a loop fails instead of freezing the run.
    lua.set_app_data(InstructionBudget(0));
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(LUA_BUDGET_STEP),
        |lua, _| {
            let mut used = lua
                .app_data_mut::<InstructionBudget>()
                .ok_or_else(|| mlua::Error::runtime("no instruction budget"))?;
            used.0 += 1;
            if used.0 > LUA_BUDGET_STEPS {
                return Err(mlua::Error::runtime(
                    "the rule used up its budget of a million instructions",
                ));
            }
            Ok(VmState::Continue)
        },
    )
    .map_err(IntoInteropError::to_bms_error)?;
    Ok(())
}

/// Runs before every call: a new call gets a full budget.
fn reset_lua_budget(
    _: &ScriptAttachment,
    lua: &mut LuaContext,
) -> Result<(), InteropError> {
    if let Some(mut used) = lua.app_data_mut::<InstructionBudget>() {
        used.0 = 0;
    }
    Ok(())
}
```

Note what Lua itself brings. `mlua`'s `Lua::new()` loads what it calls the *safe*
standard libraries, and safe means only "no C modules and no `debug` library": `io`,
`os` and `package` are all there, so a script can open files, delete them, run
programs with `os.execute`, and read the clock. The host removes them, with `load`,
`dofile` and friends, and it removes `math.random`, for the reason the next section
explains. The hook gives every call a budget of about a million Lua instructions:
counted in instructions rather than milliseconds, it ends a rule stuck in a loop at
the same point on every machine, and the run continues with the fallback. (A script
that catches the error with `pcall` and loops on can still defeat it: the budget
protects against mistakes, not against malice.)

Rune starts out narrower. It is written in Rust, and its default modules have no
files, no processes, no clock and no random numbers; its only way out is printing to
the standard output. The Rune plugin installs the builtins while it compiles a script,
not through initializers, so they cannot be removed, and a Rune rule can always call
`import_namespace`. What it finds there is up to the app: the `world` is a member of
the namespace `bms` only when `ScriptFunctionsPlugin`, part of `BMSPlugin`, has
registered it, and the rule host does not add it. So the plugin keeps its defaults:

```rust
/// Rune, configured for rules: its defaults are already the narrow door.
pub fn rune_for_rules() -> RuneScriptingPlugin {
    // Rune's default modules have no files, processes, clock or random
    // numbers. The builtins are compiled into every context and stay, but
    // the world is a member of the `bms` namespace only when the app
    // registers the crate's core functions, as `BMSPlugin` does and the rule
    // host does not. The budget is set around each call (`call_script`).
    RuneScriptingPlugin::default()
}

/// Rune counts instructions too: a million per call, as for Lua.
const RUNE_BUDGET: usize = 1_000_000;
```

The budget cannot be set on the plugin. Rune counts the instructions of its virtual
machine against a budget that belongs to the calling thread, so `call_script` runs
each call inside `budget::with`, as the section "Calling a rule" showed. A rule that
uses it up stops with "Halted for unexpected reason `limited`", which the host
reports in the same words as for Lua.

Tool scripts, such as a scripted experiment or a test that drives the twin, may keep
the whole world, through `BMSPlugin`, in an app of their own; never let a rule file
be loaded into it.

## Determinism

A twin's what-if runs are only worth something if they can be repeated (Chapter 2).
Scripts add three ways to lose that:

- **Randomness of their own.** Lua 5.4 seeds `math.random` at startup from the time
  and an address (`randseed` in `lmathlib.c`); `bevy_mod_scripting` 0.24 seeds every
  new Lua state with 0 instead, so a script draws the same numbers in every run, but
  they are still the script's own stream, outside the plant's common random numbers
  (Chapter 2): a change to the rule changes which draws other decisions get. And
  `os.time` and `os.clock` read the clock, which gives a different run every time. The
  host removes all of them; a rule that needs a random draw must get it as a fact,
  drawn by the plant from a stream of its own. The test
  `rules_cannot_read_the_clock_or_draw_random_numbers` in `tests/rules.rs` checks that
  such a rule fails into its fallback. Rune has neither a clock nor random numbers.
- **Iteration order.** Lua's `pairs` visits a table's keys in no defined order, and a
  Rune object is a hash map with none either. Lists arrive as sequences, so rules walk
  them with `ipairs` in Lua, which goes from 1 upwards, and with `for` in Rune.
- **State inside the script.** Globals of a Lua context survive from call to call, so
  a rule can count, remember and drift. Rune has no globals, but the builtin `state()`
  is a store per context that survives calls, and reloads too. That state is invisible
  to the plant, to a saved scenario (Chapter 3) and to anyone who reads the rule's
  description. Rules in this chapter are functions of their facts; a rule that needs a
  memory gets it as a fact, such as the operating hours since the last service.

With those three closed, a rule in a script is as deterministic as one in Rust, as
long as it computes only from the values of its facts: `pairs` over a part's map, or
`tostring` of a table, which prints an address, would bring chance back in. The next
program shows it in the strongest form: the built-in first-in-first-out rule and
`fifo.lua` produce the same forty shifts to the last floating-point digit.

## Putting it together: four dispatching rules

`ch04_dispatch_rules` runs the shop for forty eight-hour shifts after a one-hour
warm-up, on seeds 1 to 40, once per rule:

```rust
/// Eight-hour shifts after a one-hour warm-up, on seeds 1 to 40.
const SHIFTS: u64 = 40;

fn rules() -> Vec<Rule<Dispatch>> {
    vec![
        Rule::Builtin("FIFO, built in", first_in_first_out),
        Rule::Script("rules/fifo.lua".to_string()),
        Rule::Script("rules/spt.lua".to_string()),
        Rule::Script("rules/edd.lua".to_string()),
        Rule::Script("rules/mdd.lua".to_string()),
    ]
}
```

Each run is an app of its own on a worker thread, as in Chapter 2. A run continues
after the shift until every part that arrived during the shift has been measured, so
that no rule looks better by leaving its slowest parts unfinished. The report gives
the mean per shift; the 95th percentile of the lead time pools all parts of all
shifts:

```rust
println!("Three mills, one CMM, {SHIFTS} shifts of 8 h on the same seeds per rule");
println!();
println!(
    "{:<16} {:>8} {:>10} {:>9} {:>10} {:>6} {:>9}",
    "rule", "parts/h", "lead, min", "p95, min", "late, min", "late", "failures"
);
for (rule, runs) in rules.iter().zip(&by_rule) {
    let mut leads: Vec<f64> =
        runs.iter().flat_map(|r| r.lead_min.clone()).collect();
    leads.sort_by(f64::total_cmp);
    let p95 = leads[(0.95 * leads.len() as f64) as usize];
    let per_run = |f: fn(&ShopResult) -> f64| {
        runs.iter().map(f).sum::<f64>() / runs.len() as f64
    };
    println!(
        "{:<16} {:>8.2} {:>10.1} {:>9.1} {:>10.1} {:>5.0}% {:>9}",
        rule.name().trim_start_matches("rules/"),
        per_run(|r| r.throughput_per_h),
        per_run(ShopResult::mean_lead_min),
        p95,
        per_run(ShopResult::mean_tardiness_min),
        100.0 * per_run(ShopResult::late_share),
        runs.iter().map(|r| r.rule_failures).sum::<u64>(),
    );
}
let questions: u64 = by_rule[1].iter().map(|r| r.questions).sum();
println!("questions asked per rule: {questions}");
println!(
    "fifo.lua identical to the built-in rule in every shift: {}",
    by_rule[0] == by_rule[1]
);
```

Because every rule sees the same parts, the comparison is paired by seed, with
Chapter 2's `Difference::paired`:

```rust
println!();
println!("difference to FIFO, paired by seed, 95 % CI");
println!(
    "{:<16} {:>20} {:>20}",
    "rule", "lead time, min", "lateness, min"
);
for (rule, runs) in rules.iter().zip(&by_rule).skip(2) {
    let paired = |f: fn(&ShopResult) -> f64| {
        let differences: Vec<f64> = runs
            .iter()
            .zip(by_rule[0])
            .map(|(r, fifo)| f(r) - f(fifo))
            .collect();
        let difference = Difference::paired(&Estimate::of(&differences));
        let (low, high) = difference.interval(0.95);
        format!("{:+.1} ({:+.1}, {:+.1})", difference.mean, low, high)
    };
    println!(
        "{:<16} {:>20} {:>20}",
        rule.name().trim_start_matches("rules/"),
        paired(ShopResult::mean_lead_min),
        paired(ShopResult::mean_tardiness_min),
    );
}
```

```sh
cargo run -p ch04-scripting --example ch04_dispatch_rules
```

```text
Three mills, one CMM, 40 shifts of 8 h on the same seeds per rule

rule              parts/h  lead, min  p95, min  late, min   late  failures
FIFO, built in       8.41       24.4      65.7        1.6    10%         0
fifo.lua             8.41       24.4      65.7        1.6    10%         0
spt.lua              8.51       20.1      70.1        1.7     7%         0
edd.lua              8.37       24.6      80.8        0.5     3%         0
mdd.lua              8.39       24.4      80.1        0.4     3%         0
questions asked per rule: 3351
fifo.lua identical to the built-in rule in every shift: true

difference to FIFO, paired by seed, 95 % CI
rule                   lead time, min        lateness, min
spt.lua             -4.4 (-5.5, -3.2)    +0.1 (-0.1, +0.3)
edd.lua             +0.2 (-0.2, +0.5)    -1.1 (-1.7, -0.5)
mdd.lua             -0.1 (-0.5, +0.3)    -1.3 (-1.9, -0.6)
```

The whole program takes a few seconds. Read it as a planner would. Measuring the
short programs first (SPT) cuts the mean lead time by 4.4 minutes, about 18 %, the
classic result for this rule; but its 95th percentile rises from 65.7 to 70.1
minutes, because housings wait behind every cover that arrives, and it barely changes
lateness. Earliest due date cuts the mean lateness from 1.6 to 0.5 minutes
per part and the late parts from 10 % to 3 %, without changing the mean lead time,
and pays with the longest tail: parts due late can wait a long time. The planner's own
rule, modified due date, does about as well as EDD on lateness here (1.3 against 1.1
minutes less than FIFO); telling the two apart would take a comparison of the two
with each other, and probably more shifts. Which rule is best depends
on what the shop is measured by, and that is exactly why the rule belongs in a file
that the people who are measured by it can change.

Note the throughput: 8.51 parts per hour for SPT against 8.41 for FIFO, although the
CMM measures the same parts. The shift ends while it is busy, and SPT has finished
more short parts by then; in work content, all four rules did the same. And the
paired intervals are narrow, because rules compared on the same seed differ far less
than the shifts themselves.

## What a call costs

`ch04_rule_cost` measures one decision at a time, the same rule built in, in Lua and in
Rune, and then a year-long batch run:

```rust
/// Mean time of one call to `controller`, in microseconds.
fn time_calls<Q: ch04_scripting::control::Question>(
    world: &mut World,
    controller: Controller<Q>,
    question: &Q,
) -> f64 {
    for _ in 0..1000 {
        ask(world, controller, question.clone());
    }
    let start = Instant::now();
    for _ in 0..CALLS {
        ask(world, controller, question.clone());
    }
    start.elapsed().as_secs_f64() * 1e6 / f64::from(CALLS)
}
```

```text
One decision, microseconds per call (mean of 100000 calls)
question                      built in     Lua    Rune
dispatch, 1 waiting               0.06    1.32    1.51
dispatch, 4 waiting               0.07    2.69    3.34
dispatch, 16 waiting              0.11    8.23   10.45
service                           0.05    1.06    1.16

A year of 20 machines, one service question per operating hour
built in                170085 questions   1.03 s  availability 97.22%
every_150h.lua          170085 questions   1.24 s  availability 97.22%
every_150h.rn           170085 questions   1.25 s  availability 97.22%
```

These numbers come from the author's machine, in the workspace's development profile,
which optimizes all dependencies. Two things stand out. Lua and Rune cost about the
same for a small question: for rules this small, the time goes into crossing the
boundary, not into running the script. And the cost grows with the facts, because
each part is a map of five named values that is built in Rust and converted into a
Lua table or a Rune object on every call: about 0.46 µs per waiting part in Lua and
0.6 µs in Rune. The fixed part, locking the
context, preparing the world guard and converting the result, is around a
microsecond. Version 0.24 made the crossing cheaper: with 0.23, the same Lua calls
took 1.81, 4.14 and 13.38 µs.

The year-long fleet above pays more, 20 % for Lua and 21 % for Rune, because its model
does almost nothing besides asking. A model whose every step is a decision should keep its facts
small (Exercise 2 measures how much that saves). The twin decides about once per
simulated minute and station, and the section "The twin, version 2" measures what
scripts cost it: next to nothing.

## Failures and reloads

A rule file is code that someone edits while the twin runs. It will fail, and a
failure must neither crash the line nor stop it silently. The host's answer is in
`script_controller`: any failure is counted, its first message is kept, and the
fallback controller answers instead. The failures it covers:

- an error while the script runs: a `nil` indexed in Lua, a missing field in Rune;
- a script that never returns, ended by the budget;
- a missing function, or an answer that is not a decision;
- a script that is not loaded: the file is missing, or does not compile.

The third case hides a trap of `bevy_mod_scripting`. When a script has no function of
the callback's name, the call does not fail: it returns `Unit`, by design, so that a
message sent to all scripts only reaches those that implement it. A misspelled
function name therefore returns nothing, silently, and so does, in Rune, a function
that is not `pub`: the host finds only what the file exports. The host treats nothing
as a failure, which is why `answer` checks every return value. (A call to an unknown
function *inside* a Rune rule is caught earlier: Rune resolves names when it compiles,
so the file is refused.)

`ch04_maintenance` shows the host at work on the second kind of rule. A fleet of
twenty machines wears out: a machine's life, its operating hours until a failure, is
drawn from a Weibull distribution whose failure rate grows with age, a repair takes
eight hours on average, a planned service ninety minutes, and both renew the machine.
A vibration sensor reads higher as a machine nears the end of its life, for four
failures out of five; the fifth gives no warning. Once per operating hour, each machine
asks the `Service` question:

```rust
/// "I have run another hour: should I stop for preventive maintenance?"
#[derive(Clone, Debug, PartialEq)]
pub struct Service {
    pub machine: String,
    pub now_s: f64,
    /// Operating hours since the last repair or service.
    pub hours_since_service: f64,
    /// The latest reading of the machine's vibration sensor, in mm/s.
    pub vibration_mm_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ServiceDecision {
    Continue,
    /// Stop now for preventive maintenance.
    Service,
}

impl Question for Service {
    type Answer = ServiceDecision;
}
```

The rules are Rune files, `rules/vibration.rn` for example:

```rune
// Condition-based maintenance: service when the vibration sensor reads
// more than 4 mm/s, twice the level of a new machine.
pub fn service(machine) {
    machine.vibration_mm_s > 4.0
}
```

The last rule of the program, `vibration_typo.rn`, is the same rule with
`machine.vibraton_mm_s`:

```sh
cargo run -p ch04-scripting --example ch04_maintenance
```

```text
20 machines, 365 days, 5 seeds; totals per machine and year

rule                   failures services  repair h  service h availability
run to failure            46.64     0.00     374.0        0.0       95.73%
every_100h.rn             10.13    76.72      81.9      115.1       97.75%
every_150h.rn             21.80    40.37     177.5       60.5       97.28%
vibration.rn              12.09    47.78      98.2       71.7       98.06%
vibration_typo.rn         46.64     0.00     374.0        0.0       95.73%

rules/vibration_typo.rn: failed 836212 of 836212 calls
  first failure: line 3: Missing index by static string slot `0` (`machine.vibraton_mm_s > 4.0`)
  every failed call was answered by the built-in rule
```

Preventive maintenance pays here because the failure rate grows with age; with the
exponential failures of Volume 1's twin, a serviced machine would be no less likely to
fail than one that was not, and every service would be lost time. Servicing every 100
hours prevents almost four failures in five and raises availability by two points; the
vibration rule does better with fewer services, because it services a machine when it
is actually wearing out, and it still misses the failures that give no warning.

The typo is the instructive row. Its numbers are those of run to failure, because
every call failed and the fallback answered, and the host can say so because the call
fails at all. Rune is strict without being asked: a field missing from an object is an
error at run time, and a misspelled variable an error when the file compiles. Not every
language is. Rhai, which `bevy_mod_scripting` supported up to 0.23 and this chapter
used for these rules then, reads a missing field as `()` by default, and comparing
`()` with a number is simply false: the rule silently became run to failure, with
the numbers of the first row and not a single error, until two strict settings of the
engine were turned on. In Lua, the same typo is a `nil`, and comparing `nil` with a
number raises an error by itself.

Rune's message is less helpful than its strictness. It does not name the missing
field: `static string slot 0` is the field's name as an index into the compiled
unit's strings. The line and the code are there, though, because the plugin builds the
error from the script's text, and the host's `short_message` keeps both.

### Reloading a rule

When a rule file is saved while the twin runs, the asset reloads and the pipeline runs
the new content. Three behaviors are worth knowing, and `tests/rules.rs` checks each:

- **A save that does not compile changes nothing.** The pipeline reports the error and
  marks the old context active again: the previous version keeps answering, as an
  invalid configuration left the last valid one running in Chapter 1.
- **Lua keeps what the new version no longer defines.** The new content runs *in the
  existing Lua state*, so a function that was renamed or deleted in the file is still
  there, still answering. Rune compiles the new file into a new unit, so a deleted
  `dispatch` is gone and the rule fails into its fallback; only what the script put
  into `state()` is kept.
- **A reload changes the experiment.** From the moment of the save, the run follows
  another rule. A report or a saved scenario must say which version of each rule was
  active when, and batch runs load their rules once and do not watch the files.

The host records versions as content hashes, with the simulated time each appeared,
and notes a refusal against the version that was refused:

```rust
/// Records each new content of a rule file. Batch runs load their rules
/// once; a live twin records here which version of a rule was active when.
fn track_rule_versions(
    mut asset_events: MessageReader<AssetEvent<ScriptAsset>>,
    mut failed_loads: MessageReader<AssetLoadFailedEvent<ScriptAsset>>,
    assets: Res<Assets<ScriptAsset>>,
    time: Res<Time<Fixed>>,
    mut log: ResMut<RuleLog>,
) {
    for event in asset_events.read() {
        let (AssetEvent::LoadedWithDependencies { id } | AssetEvent::Modified { id }) =
            event
        else {
            continue;
        };
        let Some(asset) = assets.get(*id) else {
            continue;
        };
        let hash = content_hash(&asset.content);
        for rule in log.rules.iter_mut().filter(|rule| rule.handle.id() == *id) {
            if rule.versions.last().is_none_or(|last| last.hash != hash) {
                rule.versions.push(RuleVersion {
                    since_s: time.elapsed_secs_f64(),
                    hash,
                    rejected: None,
                });
            }
        }
    }
    for failed in failed_loads.read() {
        for rule in log
            .rules
            .iter_mut()
            .filter(|rule| rule.handle.id() == failed.id)
        {
            // A file that cannot be read has no content: hash 0.
            rule.versions.push(RuleVersion {
                since_s: time.elapsed_secs_f64(),
                hash: 0,
                rejected: Some(failed.error.to_string()),
            });
        }
    }
}
```

```rust
/// The scripting pipeline could not load or reload a script: it wrote the
/// error, then triggered `ProcessInterrupted` for the attachment. A refused
/// reload leaves the previous version of the script running.
fn note_refusal(
    interrupted: On<ProcessInterrupted>,
    errors: Res<Messages<ScriptErrorMessage>>,
    mut log: ResMut<RuleLog>,
) {
    let script = interrupted.0.script();
    let reason = errors.iter_current_update_messages().last().map_or_else(
        || "refused".to_string(),
        |message| short_message(&message.error),
    );
    for rule in log
        .rules
        .iter_mut()
        .filter(|rule| rule.handle.id() == script.id())
    {
        if let Some(version) = rule.versions.last_mut() {
            version.rejected.get_or_insert_with(|| reason.clone());
        }
    }
}
```

The pipeline's error does not name the script, but it is written just before the
`ProcessInterrupted` event that does, so the observer takes the last error of the
frame. The test of the first behavior edits the asset in memory, as a saved file
would change it:

```rust
#[test]
fn a_broken_save_keeps_the_last_good_version_running() {
    let (mut app, rule) = host_with(Rule::Script("rules/edd.lua".to_string()));
    assert_eq!(ask(app.world_mut(), rule, question()), EDD);

    // A save with a syntax error: refused, and the EDD rule keeps answering.
    edit(
        &mut app,
        "function dispatch(now, parts)\n  return parts[1].serial\n",
    );
    assert_eq!(ask(app.world_mut(), rule, question()), EDD);

    // The fixed save: first in, first out from now on.
    edit(
        &mut app,
        "function dispatch(now, parts)\n  return parts[1].serial\nend\n",
    );
    assert_eq!(ask(app.world_mut(), rule, question()), FIFO);

    let log = app.world().resource::<RuleLog>();
    let versions = &log.rules[0].versions;
    assert_eq!(versions.len(), 3);
    assert!(versions[0].rejected.is_none());
    assert!(versions[2].rejected.is_none());
    let refused = versions[1].rejected.as_ref().expect("refused");
    println!("version 2 refused: {refused}");
    assert_eq!(log.rules[0].failures, 0);
}
```

With `--nocapture`, it prints the reason the second version was refused:

```text
version 2 refused: line 3: 'end' expected (to close 'function' at line 1) near <eof>
```

That message has been tidied up by the host's `short_message`. The Lua plugin loads
every script under a chunk name that is the Rust source location of its own loader,
so Lua's raw message reads
`...bevy_mod_scripting_lua-0.24.0/src/lib.rs:191:3: ...`: the `191` is a line of
Rust, and only the number after it, `3`, is the line in your script. Neither Lua's text
nor the load error names the script; only the `ProcessInterrupted` event does. Rune's
errors are diagnostics over several lines, with the script's path, the line and
column, and the line of code; `short_message` turns them into one line too, here for
`tests/broken.rn`, a function without its closing brace:

```text
line 3: Expected expression but got eof (`parts[0].serial`)
```

## Lua or Rune

|  | Lua (`lua54`) | Rune |
|---|---|---|
| Implementation | C, through `mlua`; also LuaJIT and Luau | pure Rust |
| Feels familiar to | users of the many tools that embed Lua | Rust programmers: Rust's syntax without types |
| Cost of a small rule | about the same (measured above) | about the same, a little more per fact |
| Building | needs a C compiler, also when cross-compiling | plain `cargo build` |
| Out of the box | files, processes and the clock: remove them | no files, processes or clock; builtins that stay |
| Typos | `nil`, an error in most uses | an error: a variable when compiling, a field when running |
| Numbers | integers and floats mix | `100` and `100.0` do not compare: an error |
| Reloads | old functions survive | functions replaced, `state()` kept |
| Error positions | after a Rust location | path, line, column and code; fields by slot, not name |

For rules this size, the boundary costs more than the language; LuaJIT and Luau would
matter only for rules that compute a lot. Lua needs a C compiler for the target, on
the Raspberry Pi (Chapter 16) a cross compiler: a test program with `mlua` (vendored
Lua 5.4) and Rune, built on macOS for `aarch64-unknown-linux-gnu` with `zig cc` as C
compiler and linker (what `cargo-zigbuild` automates), ran unchanged in an arm64
Debian container. Rune needs nothing beyond Rust.

The twin accepts both, by extension, and its examples use **Rune**: it builds
anywhere Rust builds, it starts closer to a sandbox, it catches the typos that rule
authors make without being asked, its reloads replace what they should, and its errors
point at the line. Two of its habits need a word in the rule authors' guide: a
function the host calls must be `pub`, and a number compared with a float must be
written as one (`150.0`). Lua is the better choice when the people who write the rules
already know it, or when a rule needs a faster interpreter. The dispatching rules of
this chapter are in Lua so that you have seen both.

Rune is younger than Lua by decades, and new in `bevy_mod_scripting`: its backend
came with 0.24.0, the release that removed Rhai, which the twin used until then. The
twin followed. A language that a crate can drop in one release is a reason for the narrow
interface of this chapter: the plant asks its questions through `Question` and
`ScriptQuestion`, and the move from Rhai to Rune changed the host and the rule files,
not the plant.

## The twin, version 2

In the twin, this chapter's separation is refactoring 8 of version 2. `twin2-core`
keeps the plant (stations, conveyors, parts and failures) and asks questions; a new
crate, `twin2-control`, answers them; and `twin2-scenarios` reads each station's rules
from the line file of Chapter 1.

### The plant asks

`twin2-core` has a module `decisions` with this chapter's interface, adapted to the
twin. A question carries the entity of the station that asks, so that a controller
can look up its rules, and a resource holds one controller per kind of question:

```rust
/// A decision point of the plant: the facts it supplies (the implementing
/// type) and the decisions a controller may take (`Answer`).
pub trait Question: Clone + Send + Sync + 'static {
    type Answer: Clone + std::fmt::Debug + PartialEq + Send + Sync + 'static;
}

/// A controller of one kind of question: a registered system that takes the
/// question and returns the answer, within the same simulation step.
pub type Controller<Q> = SystemId<In<Q>, <Q as Question>::Answer>;

/// The controllers the plant asks. `None`: the plant's own default, which is
/// Volume 1's behavior (first arrived, first taken; no preventive service).
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct Controllers {
    pub dispatch: Option<Controller<Dispatch>>,
    pub service: Option<Controller<Service>>,
}

/// Asks `controller` the question and returns its answer. The plant calls
/// this from exclusive systems, at the moment the question arises.
pub fn ask<Q: Question>(
    world: &mut World,
    controller: Controller<Q>,
    question: Q,
) -> Q::Answer {
    world
        .run_system_with(controller, question)
        .expect("a controller is a registered system with the right input and output")
}
```

The dispatch question sits where Volume 1's transfer system took the front part off
the infeed. `transfer_parts` is now an exclusive system that still walks the line
backwards, and each starved station with parts at the end of its infeed calls:

```rust
/// The first decision point. Without a dispatch controller, the part that
/// arrived first, as in Volume 1. With one, the station asks which of the
/// arrived parts to take, or whether to wait.
fn choose_part(
    world: &mut World,
    station: Entity,
    conveyor: Entity,
    now: f64,
    controller: Option<Controller<Dispatch>>,
) -> Result<Option<Entity>> {
    let Some(controller) = controller else {
        let mut belt = world.get_mut::<Conveyor>(conveyor).ok_or("a conveyor")?;
        return Ok(belt.pop_arrived());
    };
    let belt = world.get::<Conveyor>(conveyor).ok_or("a conveyor")?;
    let arrived: Vec<Carried> = belt.arrived().copied().collect();
    if arrived.is_empty() {
        return Ok(None);
    }
    let work_s = world
        .get::<StationParams>(station)
        .map_or(0.0, |params| f64::from(params.mean_cycle_s));
    let waiting = arrived
        .iter()
        .filter_map(|carried| {
            let part = world.get::<Part>(carried.part)?;
            Some(WaitingPart {
                serial: part.serial,
                released_s: part.released_at,
                arrived_s: carried.arrived_at.unwrap_or(now),
                due_s: part.due_at.unwrap_or(f64::INFINITY),
                work_s,
            })
        })
        .collect();
    let station_name = world
        .get::<Name>(station)
        .map_or_else(String::new, |name| name.to_string());
    let question = Dispatch {
        station,
        station_name,
        now_s: now,
        waiting,
    };
    let DispatchDecision::Take(serial) = ask(world, controller, question) else {
        return Ok(None);
    };
    let chosen = arrived.iter().map(|carried| carried.part).find(|&part| {
        world
            .get::<Part>(part)
            .is_some_and(|part| part.serial == serial)
    });
    let Some(part) = chosen else {
        // A controller's answer that names no waiting part takes nothing.
        warn!("dispatch: part {serial} is not waiting; the station waits");
        return Ok(None);
    };
    world
        .get_mut::<Conveyor>(conveyor)
        .ok_or("a conveyor")?
        .take(part);
    Ok(Some(part))
}
```

Without a controller, the station takes the part that arrived first, as in Volume 1,
so every program and test that uses `TwinCorePlugin` alone runs as before. The second decision point, `ask_service`,
runs after the failures in each step: a working station asks once per operating hour
whether to stop for a service, which puts it in a new status, `Maintenance`, for its
`service_s`. A planned stop does not count against availability.

Services only pay when failures come with age, and Volume 1's stations fail at a
constant rate. `StationParams` has a new `wear_shape`:

```rust
/// The operating time until a station's next failure. With a wear shape of
/// 1, Volume 1's exponential failures, drawn exactly as before. Above 1, a
/// Weibull life with the same mean: failures crowd toward an age, so an old
/// station is likelier to fail than a new one (Volume 2, Chapter 4).
pub fn sample_life(rng: &mut impl Rng, params: &StationParams) -> f32 {
    if params.wear_shape == 1.0 {
        return sample_exponential(rng, params.mtbf_s);
    }
    let shape = f64::from(params.wear_shape);
    // The mean of a Weibull life is scale * Gamma(1 + 1 / shape).
    let scale = f64::from(params.mtbf_s) / gamma(1.0 + 1.0 / shape);
    Weibull::new(scale, shape)
        .expect("a positive MTBF and wear shape")
        .sample(rng) as f32
}
```

With the default shape of 1, the function draws exactly as before. Parts, finally,
can have due dates: the first station draws them from a stream of its own, `orders`,
so that a line with due dates draws every other number as before (the test
`due_dates_change_nothing_else` checks it). New fields of saved types load with
defaults from older scenario files, and the committed file of Chapter 3 still loads,
with Volume 1's behavior.

### Rules in the line file

A station names its rules in the line file, next to its parameters:

```rust
/// The rule that picks the next part from the infeed: `fifo` (the
/// default), `spt`, `edd`, `mdd`, a rule file such as `rules/edd.rn`,
/// or `external` (Volume 2, Chapter 4).
#[serde(default)]
pub dispatch: Option<String>,
/// The rule that decides when to stop for preventive maintenance:
/// `run_to_failure` (the default), `every_hours(N)`, a rule file, or
/// `external`.
#[serde(default)]
pub service: Option<String>,
/// 1 (the default): failures at a constant rate, as in Volume 1. Above
/// 1: failures that come with age, the Weibull shape.
#[serde(default)]
pub wear_shape: Option<f32>,
/// How long a preventive service takes, in minutes (default 30).
#[serde(default)]
pub service_min: Option<f32>,
```

The plant `line1-rules` in `twin2-app/assets` gives parts due dates, lets the drill
take them by `rules/edd.rn`, and makes the mill wear:

```toml
# Parts are due 6 to 15 minutes after their release.
due_window_min = [6.0, 15.0]
```

```toml
[[stations]]
name = "Mill"
mean_cycle_s = 55.0
cycle_cv = 0.20
mtbf_h = 1.5
mttr_min = 10.0
scrap_rate = 0.01
# Failures come with the tools' age (a Weibull shape of 3, the same mean of
# 1.5 h); a planned service takes 4 minutes, a repair 10 on average.
wear_shape = 3.0
service_min = 4.0
service = "rules/mill_service.rn"
```

The checks of Chapter 1 report an unknown rule like any other problem, through
`RuleRef::dispatch` and `RuleRef::service` in `twin2-core`. A changed rule is a
parameter in Chapter 1's sense: it is patched into the station's `StationRules`, and
takes over at the next decision.

### The controllers

```rust
/// The controllers of the twin's decisions, and the host of its rule files.
pub struct TwinControlPlugin;

impl Plugin for TwinControlPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            BMSScriptingInfrastructurePlugin::default(),
            host::lua_for_rules(),
            host::rune_for_rules(),
        ))
        .init_resource::<RuleLog>()
        .init_resource::<ExternalControllers>()
        .init_resource::<router::ParsedRules>()
        .init_resource::<router::Alarmed>()
        // Before the scripting pipeline reloads a changed file, so that a
        // refusal is noted against the version that was refused.
        .add_systems(
            PreUpdate,
            host::track_rule_versions.before(PipelineSet::ListeningPhase),
        )
        .add_observer(host::note_refusal)
        .add_systems(
            Update,
            (
                router::load_configured_rules
                    .run_if(resource_exists_and_changed::<LineConfig>),
                router::record_rule_versions.run_if(in_state(AppState::Ready)),
            )
                .chain(),
        );

        // The plant asks these two controllers; they ask the stations' rules.
        let world = app.world_mut();
        let dispatch = world.register_system(router::route_dispatch);
        let service = world.register_system(router::route_service);
        let mut controllers = world.get_resource_or_init::<Controllers>();
        controllers.dispatch = Some(dispatch);
        controllers.service = Some(service);
        // `external` stations decide over their signals (Volume 2, Chapter
        // 6): from the commands that reached their `load` and `service`
        // actuators, whoever wrote them.
        if let Some(signals) = world.get_resource::<SignalControllers>().copied() {
            let mut external = world.resource_mut::<ExternalControllers>();
            external.dispatch = Some(signals.dispatch);
            external.service = Some(signals.service);
        }
    }

    fn finish(&self, app: &mut App) {
        // With `twin2-scenarios`' loading state: `Ready` only once every rule
        // file is loaded or refused, so that no decision of a run is taken
        // by a fallback while a rule is still on its way from the disk.
        if app.is_plugin_added::<ProgressPlugin<AppState>>() {
            app.add_systems(
                Update,
                router::rules_ready
                    .track_progress::<AppState>()
                    .after(router::load_configured_rules)
                    .run_if(in_state(AppState::Loading)),
            );
        }
    }
}
```

The plugin registers two controllers in the core's `Controllers`, and each routes a
question to the rule the asking station names:

```rust
/// The dispatch controller: asks the rule the station's `StationRules` names.
/// A rule file that fails is answered by `fifo`, Volume 1's rule.
pub(crate) fn route_dispatch(
    In(question): In<Dispatch>,
    world: &mut World,
) -> DispatchDecision {
    let name = world
        .get::<StationRules>(question.station)
        .map_or_else(|| "fifo".to_string(), |rules| rules.dispatch.clone());
    let rule = parsed(
        world,
        &name,
        |parsed| &mut parsed.dispatch,
        RuleRef::dispatch,
    );
    match rule {
        Ok(RuleRef::Builtin(rule)) => builtin::dispatch(&rule, &question),
        Ok(RuleRef::Script(path)) => scripted(world, &path, question, "fifo", |q| {
            builtin::dispatch("fifo", q)
        }),
        Ok(RuleRef::External) => match world.resource::<ExternalControllers>().dispatch
        {
            Some(controller) => ask(world, controller, question),
            None => DispatchDecision::Wait,
        },
        Err(problem) => {
            raise_alarm(world, &name, 0, &question.station_name, &problem);
            builtin::dispatch("fifo", &question)
        }
    }
}
```

Built-in rules are plain Rust (`fifo`, `spt`, `edd`, `mdd`, `run_to_failure`,
`every_hours(N)`); rule files go through the host of this chapter, with the same
narrow door, budgets and checked answers. A failing rule file is answered by `fifo`
or `run_to_failure`, counted, and reported once per version of the file on the
twin's alarm list. A test gives the mill a Rune rule that reads a field parts do not
have, and prints the alarm:

```text
Mill: rule rules/broken.rn failed, fifo used: line 3: Missing index by static string slot `0` (`parts[0].priority`)
```

A station whose rule is `external` is asked through `ExternalControllers`. When the
twin has its signal layer (Chapter 6), the end of `build` fills them with the core's
`SignalControllers`, which answer from the station's actuators, whoever wrote them:
with `load` on, the station takes the part that arrived first, otherwise it waits;
with `service` on, it stops for a service.
In `finish`, the plugin adds a task to the loading state of Chapter 1, so that
`Ready` comes only once every rule file is loaded or refused, and no decision of a
run is taken by a fallback because a file was still on its way from the disk.

That the built-in rules are Volume 1's behavior is a test, run for two seeds; with
the controllers in place, `twin2-headless --hours 8 --seed 42` also prints the same
report as before, byte for byte:

```rust
#[test]
fn the_built_in_controller_keeps_volume_1s_behavior() {
    for seed in [7, 42] {
        let config = LineConfig { seed, ..default() };
        let alone = run(config.clone(), false, 8.0);
        let controlled = run(config, true, 8.0);
        assert_eq!(alone, controlled, "seed {seed}");
    }
}
```

### A line with rules

`twin2-headless` reports the rules when a line has any:

```sh
cargo run -p twin2-app --bin twin2-headless -- --plant line1-rules --hours 8 --seed 42 --report
```

```text
Line KPIs after 8.0 h
  output        454 good, 23 scrapped, 9 failures
  throughput    56.8 parts/h
...
station   avail   perf   qual    OEE   util starved blocked fails
Saw       91.6%  64.8%  99.8%  59.2%  66.6%    0.0%   25.0%     7
Mill      99.5%  86.0%  98.5%  84.3%  95.1%    4.4%    0.0%     1
...
Rules
  Mill     dispatch fifo, service rules/mill_service.rn: 6 services, 0.4 h
  Drill    dispatch rules/edd.rn, service run_to_failure: 0 services, 0.0 h
  rules/mill_service.rn (version 60ccc47d): 7 calls, 0 failed
  rules/edd.rn (version d25f469a): 467 calls, 0 failed
  due dates: 120 of 454 parts late, 0.4 min late on average
```

The plant `line1-wear` is the same line without the mill's service rule. In its
shift the mill broke down four times, was available 92.8 % of its planned time and
worked 89.5 % of it; with six four-minute services, it broke down once and worked
95.1 % of its planned time. In the twin, planned stops are not planned production
time, so services do not count against availability; the fleet of `ch04_maintenance`
counts them, dividing each machine's running time by the whole year. One shift is an
anecdote, not a result: Chapter 2's method, replications with common random numbers,
turns it into one.

### What scripts cost the twin

The plant `line1-scripted` sends every decision of line 1 to a rule file that does
what Volume 1's rules do: `rules/fifo.rn` and `rules/run_to_failure.rn` at every
station. Its KPIs are line 1's, byte for byte, and its section on rules counts 1,734
calls of the dispatching rule in eight hours. Ten days of simulated time, three runs of each plant in turn on
the author's machine, gave:

| plant | decisions by rule files | wall time of three runs |
|---|---|---|
| `line1` | none | 13.2 s, 13.1 s, 13.3 s |
| `line1-scripted` | about 53,000 | 13.1 s, 13.3 s, 13.2 s |

Runs of one plant differ as much as the two plants do. The calls themselves are cheap
enough to compute: 1.5 to 3.3 µs each in Rune with one to four parts waiting, as
measured in "What a call costs", or a tenth to a fifth of a second for those 53,000,
about one percent of the run. A year of the twin with every decision scripted costs a
few seconds more.

### Versions and live edits

The line entity carries a `RuleVersions` component, saved with scenarios: every
version of every rule file the run used, with its content hash and the time it
appeared. When a scenario is loaded and a rule file has changed since it was saved,
the twin says so on its alarm list. The program `ch04_live_rules` runs the twin on
copies of `line1-rules`'s files, and a scripted operator edits the drill's rule while
it runs: first a save with a missing brace, then a correct new rule, least slack:

```rust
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
pub fn dispatch(now, parts) {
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
pub fn dispatch(now, parts) {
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
```

```sh
cargo run -p ch04-scripting --example ch04_live_rules
```

![The twin with a live rule file: the refused save is on the alarm list and in the panel of versions at the top right, the previous version kept deciding, and the corrected rule took over half a minute later; the mill's last planned service is on the alarm list too.](../images/screens/ch04_live_rules.png)

## When not to use scripting

- **A few known policies.** If the choice is between FIFO, SPT and EDD, an enum in the
  configuration (`dispatch = "edd"`) is simpler, faster, and easier to test. Scripting
  pays when users invent rules you did not anticipate, like the modified due date rule
  above.
- **Scripts that are only ever rules.** The rule host uses almost nothing of
  `bevy_mod_scripting`: no bindings, no world, no callbacks of its own. A plain
  `rune::Vm` behind the same `Question` trait, with an asset loader of Volume 1,
  Chapter 16 for the files, does the same job in about a hundred lines and without a
  dependency that follows Bevy's releases. The crate earns its place when scripts need
  the world, many languages, or its lifecycle for many scripts on many entities.
- **Rules that need the whole world, or heavy computation** such as an optimizer that
  plans the next shift: write them in Rust, as a plugin.
- **Control logic that will run on a real PLC.** Write it in the PLC's languages and
  test it against the twin (Chapter 19), not in Lua.
- **Script authors you do not trust.** A script is code. The narrow door of this
  chapter keeps honest mistakes from spreading; it is not a security boundary against
  a hostile author. Run untrusted code in another process, or do not run it.

Volume 1's Appendix E advises looking at a crate's release history. For
`bevy_mod_scripting` it shows speed and churn: Bevy 0.18 (13 January 2026) was
followed by 0.19.0 two weeks later, Bevy 0.19 (19 June) by 0.21.0 six weeks later,
Bevy 0.20 (8 October) by 0.22.0 three days later and 0.23.0, breaking again, three
days after that, and 0.24.0 followed on 12 November with more than twenty breaking
changes, Rhai's removal among them: seven breaking releases in 2026. Pin the version
(for a 0.x crate, the requirement `0.24.0` admits only 0.24 patch releases, and
`Cargo.lock` fixes the exact one), and keep the scripts behind an interface of your
own, as the `Question` trait does here; the section "Lua or Rune" tells what that
interface saved when Rhai went.

## Common pitfalls

- **Treating nothing as a decision.** A missing function returns `Unit` without an
  error, and so does, in Rune, a function that is not `pub`. Check every return value,
  and treat anything that is not a decision as a failure.
- **Integers against floats in Rune.** `machine.hours_since_service >= 150` compares a
  float with an integer, which Rune refuses when the rule runs. Write `150.0`.
- **The default plugins for rules.** `BMSPlugin` gives every script the world, and
  `mlua`'s safe libraries include `io` and `os`. Configure the plugins for rules, and
  keep `BMSPlugin` out of an app that loads them: Rune's builtins cannot be removed.
- **Randomness and time inside rules.** `math.random` is the script's own stream, and
  `os.time` reads the clock. Draw random numbers in the plant, from named streams, and
  pass them as facts.
- **Deciding before the rules are loaded.** A run that starts while a script is still
  `Loading` takes its first decisions with the fallback. Wait for the rules.
- **A rule file that fails its first load.** Its context stays `Loading`, and saving a
  corrected file does not retry it: the pipeline reloads only a loaded context. The
  fallback answers until the program starts again.
- **Expecting a Lua reload to remove functions.** It runs the new file in the old state.
- **A shared context for rule files.** They overwrite each other's functions.
- **Short type names in tool scripts.** `world.get_type_by_name` returns nothing when
  two registered types share a short name, as `StationParams` does in the
  `ch04_world_access` program, where Chapter 2's crate defines one too. Use the full
  type path.
- **Lua's integers and floats.** Lua 5.4 has both, and `/` always produces a float:
  a serial number computed with `/` comes back as `1042.0`, which is not a serial.

## Summary

- Separate the plant from its control: the plant asks a question with the facts at a
  decision point, a controller answers with a decision. In Bevy, a controller is a
  one-shot system, `SystemId<In<Q>, Q::Answer>`, called from an exclusive system
  within the same step.
- Built-in rules, rule files and, later, external controllers all have that shape;
  `Wait` is an explicit answer, and a failed rule is answered by a built-in fallback.
- `bevy_mod_scripting` 0.24 loads `.lua` and `.rn` files as `ScriptAsset`s, attaches
  them to entities (`ScriptComponent`) or as static scripts (`AttachScript`), and runs
  them in contexts that a context policy assigns.
- Callbacks run through `ScriptCallbackMessage` and `event_handler`, which work in
  `FixedUpdate`, or synchronously through `RunScriptCallback`, whose `apply` returns
  the script's value.
- By default, scripts reach the whole world through reflection, from the `bms`
  namespace, and Lua's standard library reaches files, processes and the clock. Rules
  get a configuration of their own: no world, no clock, no randomness, a budget per
  call.
- Keep rules functions of their facts; then a scripted rule is as reproducible as a
  built-in one, down to the last digit.
- A call costs about a microsecond plus the conversion of the facts, about the same
  in Lua and Rune: negligible at the twin's decision rate.
- Reloads replace a running rule: record versions, keep the last good one when a save
  does not compile, and know that Lua keeps functions a new version no longer defines.
- In the twin, `twin2-core` asks and `twin2-control` answers: each station names its
  rules in the line file, Volume 1's rules are the built-in default, and a rule file
  that fails is answered by them.

## Exercises

1. **Critical ratio.** Write `rules/cr.lua`, which takes the part with the smallest
   ratio of time left until its due date to its planned work, and add it to
   `ch04_dispatch_rules`. Where does it land between SPT and EDD?
   *Hint:* a part already late has a negative ratio and should come first; break ties
   by arrival, as the other rules do.
2. **Smaller facts.** Pass the waiting parts to `dispatch` as three parallel lists
   (serials, due dates, planned times) instead of a list of maps, and measure the
   cost with `ch04_rule_cost` for 16 waiting parts.
   *Hint:* change `Dispatch::arguments` and the rule files together; Lua's lists
   start at 1, Rune's at 0.
3. **A rule per station.** Give the shop a second CMM, attach a different rule file to
   each as an entity script, and route each question to the station's own script.
   *Hint:* put a `ScriptComponent` on each CMM entity and call `RunScriptCallback` with
   `ScriptAttachment::EntityScript(entity, handle)`; with the default context policy,
   each pair gets a context of its own.
4. **Belt and braces.** Write a Rune maintenance rule that services on a rising
   vibration *or* after 250 operating hours, whichever comes first, and compare its
   availability with `vibration.rn`.
   *Hint:* the failures the vibration misses are the ones a time limit can catch.
5. **A release rule.** Add a second question to the shop: before a mill starts a new
   part, it asks whether to start, given the number of parts in the buffer. Compare a
   cap on work in progress with unlimited release.
   *Hint:* a new `Question` type with an answer `Start` or `Wait`, an `impl
   ScriptQuestion`, and a decision point in `make_parts`, which must become an
   exclusive system, as `dispatch` is, to call `ask`; a mill that waits must ask again
   at the next step.
