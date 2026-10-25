//! The rule host: rules written in Lua or Rhai, loaded as assets, that answer
//! the plant's questions (`control.rs`) through a narrow door.
//!
//! - [`lua_for_rules`] and [`rhai_for_rules`] configure the language plugins
//!   of `bevy_mod_scripting` so that a rule sees its arguments and the plain
//!   language, and nothing of the world, the clock, files or randomness.
//! - [`ScriptQuestion`] says how a question crosses the boundary.
//! - [`script_controller`] turns a rule file into a controller that falls back
//!   to a built-in rule whenever the script fails.
//! - [`RuleLog`] records every rule's versions, calls and failures.

use bevy::asset::AssetLoadFailedEvent;
use bevy::ecs::system::Command;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_mod_scripting::asset::ScriptAsset;
use bevy_mod_scripting::bindings::{InteropError, ScriptValue};
use bevy_mod_scripting::core::BMSScriptingInfrastructurePlugin;
use bevy_mod_scripting::core::commands::{AttachScript, RunScriptCallback};
use bevy_mod_scripting::core::error::ScriptError;
use bevy_mod_scripting::core::event::{CallbackLabel, ScriptErrorMessage};
use bevy_mod_scripting::core::pipeline::{PipelineSet, ProcessInterrupted};
use bevy_mod_scripting::core::script::ScriptContexts;
use bevy_mod_scripting::display::WithTypeInfo;
use bevy_mod_scripting::lua::mlua::{self, HookTriggers, VmState};
use bevy_mod_scripting::lua::{IntoInteropError, LuaContext, LuaScriptingPlugin};
use bevy_mod_scripting::rhai::rhai::Engine;
use bevy_mod_scripting::rhai::rhai::packages::{
    BasicArrayPackage, BasicMapPackage, BasicMathPackage, CorePackage, LogicPackage,
    MoreStringPackage, Package,
};
use bevy_mod_scripting::rhai::{RhaiRuntime, RhaiScriptingPlugin};
use bevy_mod_scripting::script::ScriptAttachment;

use crate::control::{
    Controller, Dispatch, DispatchDecision, Question, Service, ServiceDecision, ask,
};

// ANCHOR: lua_for_rules
/// Lua, configured for rules: the language and its harmless libraries, but
/// nothing of the world, and nothing that reads the clock, draws random
/// numbers or touches files.
pub fn lua_for_rules() -> LuaScriptingPlugin {
    let mut lua = LuaScriptingPlugin::default();
    // The defaults give every context the `world` global and every registered
    // type and function as globals, and set `entity` and `script_asset`
    // before every call. A rule gets none of them.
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
// ANCHOR_END: lua_for_rules

/// Thousands of instructions used by the current call.
struct InstructionBudget(u32);
const LUA_BUDGET_STEP: u32 = 1_000;
const LUA_BUDGET_STEPS: u32 = 1_000;

// ANCHOR: rhai_for_rules
/// Rhai, configured for rules: the same narrow door.
pub fn rhai_for_rules() -> RhaiScriptingPlugin {
    let mut rhai = RhaiScriptingPlugin::default();
    rhai.scripting_plugin.runtime_initializers = vec![rhai_engine_for_rules];
    rhai.scripting_plugin.context_initializers = vec![];
    rhai.scripting_plugin.context_pre_handling_initializers = vec![];
    rhai
}

/// Rhai has no files, processes or random numbers to begin with, but
/// `Engine::new` adds `timestamp()` (the clock) and loads `import`ed modules
/// from files. A raw engine with the packages a rule needs has neither.
fn rhai_engine_for_rules(runtime: &RhaiRuntime) -> Result<(), ScriptError> {
    let mut engine = runtime.write();
    *engine = Engine::new_raw();
    engine.register_global_module(CorePackage::new().as_shared_module());
    engine.register_global_module(LogicPackage::new().as_shared_module());
    engine.register_global_module(BasicMathPackage::new().as_shared_module());
    engine.register_global_module(BasicArrayPackage::new().as_shared_module());
    engine.register_global_module(BasicMapPackage::new().as_shared_module());
    engine.register_global_module(MoreStringPackage::new().as_shared_module());
    // Rhai counts operations per call: the same kind of budget as for Lua.
    engine.set_max_operations(1_000_000);
    // A misspelled variable is an error when the file loads, and a misspelled
    // field an error when the rule runs, instead of an empty value `()`.
    engine.set_strict_variables(true);
    engine.set_fail_on_invalid_map_property(true);
    Ok(())
}
// ANCHOR_END: rhai_for_rules

// ANCHOR: host_plugin
/// The scripting infrastructure, both languages configured for rules, and
/// the rule log. Requires an `AssetPlugin`.
pub struct RuleHostPlugin;

impl Plugin for RuleHostPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            BMSScriptingInfrastructurePlugin::default(),
            lua_for_rules(),
            rhai_for_rules(),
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
// ANCHOR_END: host_plugin

// ANCHOR: script_question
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
// ANCHOR_END: script_question

// ANCHOR: dispatch_script
impl ScriptQuestion for Dispatch {
    const FUNCTION: &'static str = "dispatch";

    /// `dispatch(now, parts)`: the time, and the waiting parts as a list of
    /// tables (Lua) or maps (Rhai), in arrival order.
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
// ANCHOR_END: dispatch_script

impl ScriptQuestion for Service {
    const FUNCTION: &'static str = "service";

    /// `service(machine)`: one table (Lua) or map (Rhai) of facts.
    fn arguments(&self) -> Vec<ScriptValue> {
        vec![ScriptValue::Map(HashMap::from_iter([
            (
                "name".to_string(),
                ScriptValue::String(self.machine.clone().into()),
            ),
            ("now_s".to_string(), ScriptValue::Float(self.now_s)),
            (
                "hours_since_service".to_string(),
                ScriptValue::Float(self.hours_since_service),
            ),
            (
                "vibration_mm_s".to_string(),
                ScriptValue::Float(self.vibration_mm_s),
            ),
        ]))]
    }

    /// `true`: stop for service now; `false`: continue.
    fn answer(&self, value: ScriptValue) -> Result<ServiceDecision, String> {
        match value {
            ScriptValue::Bool(true) => Ok(ServiceDecision::Service),
            ScriptValue::Bool(false) => Ok(ServiceDecision::Continue),
            other => Err(unexpected(other, "true or false")),
        }
    }
}

/// The message for a return value that is not a decision. `bevy_mod_scripting`
/// returns `Unit` when the function does not exist, so "nothing" usually
/// means a misspelled function name.
fn unexpected(value: ScriptValue, expected: &str) -> String {
    match value {
        ScriptValue::Unit => format!("returned nothing, expected {expected}"),
        other => format!("returned {other:?}, expected {expected}"),
    }
}

/// The language of a rule file, from its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleLanguage {
    Lua,
    Rhai,
}

impl RuleLanguage {
    pub fn of(path: &str) -> Option<Self> {
        match path.rsplit_once('.')?.1 {
            "lua" => Some(Self::Lua),
            "rhai" => Some(Self::Rhai),
            _ => None,
        }
    }
}

/// What the host knows about each rule file.
#[derive(Resource, Default, Debug)]
pub struct RuleLog {
    pub rules: Vec<RuleRecord>,
}

#[derive(Clone, Debug)]
pub struct RuleRecord {
    /// The asset path of the rule file.
    pub path: String,
    pub language: RuleLanguage,
    pub handle: Handle<ScriptAsset>,
    /// Every content the file had, in order (a run report records them).
    pub versions: Vec<RuleVersion>,
    pub calls: u64,
    pub failures: u64,
    /// The first failure: the most useful one to read.
    pub first_failure: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RuleVersion {
    /// Simulated time at which this content appeared.
    pub since_s: f64,
    /// FNV-1a hash of the file's bytes.
    pub hash: u64,
    /// Why the scripting plugin refused this content, if it did. A refused
    /// reload leaves the previous version running.
    pub rejected: Option<String>,
}

impl RuleLog {
    pub fn get(&self, path: &str) -> Option<&RuleRecord> {
        self.rules.iter().find(|rule| rule.path == path)
    }

    fn index_of(&self, path: &str) -> Option<usize> {
        self.rules.iter().position(|rule| rule.path == path)
    }
}

// ANCHOR: rule
/// Which rule answers a question: one compiled into the program, or a rule
/// file.
pub enum Rule<Q: Question> {
    Builtin(&'static str, fn(In<Q>) -> Q::Answer),
    Script(String),
}

impl<Q: Question> Clone for Rule<Q> {
    fn clone(&self) -> Self {
        match self {
            Self::Builtin(name, rule) => Self::Builtin(name, *rule),
            Self::Script(path) => Self::Script(path.clone()),
        }
    }
}

impl<Q: Question> Rule<Q> {
    pub fn name(&self) -> &str {
        match self {
            Self::Builtin(name, _) => name,
            Self::Script(path) => path,
        }
    }
}

/// Registers the controller for `rule`. A script falls back to `fallback`.
pub fn register_rule<Q: ScriptQuestion>(
    world: &mut World,
    rule: &Rule<Q>,
    fallback: fn(In<Q>) -> Q::Answer,
) -> Controller<Q> {
    match rule {
        Rule::Builtin(_, rule) => world.register_system(*rule),
        Rule::Script(path) => {
            let fallback = world.register_system(fallback);
            script_controller(world, path, fallback)
        }
    }
}
// ANCHOR_END: rule

// ANCHOR: load_rule
/// Loads the rule file at `path` (an asset path ending in `.lua` or `.rhai`)
/// and attaches it as a static script: a script that belongs to no entity,
/// with a context of its own.
pub fn load_rule(world: &mut World, path: &str) -> Handle<ScriptAsset> {
    if let Some(rule) = world.resource::<RuleLog>().get(path) {
        return rule.handle.clone();
    }
    let language = RuleLanguage::of(path).expect("a rule file ends in .lua or .rhai");
    let handle: Handle<ScriptAsset> =
        world.resource::<AssetServer>().load(path.to_string());
    let attachment = ScriptAttachment::StaticScript(handle.clone());
    match language {
        RuleLanguage::Lua => {
            AttachScript::<LuaScriptingPlugin>::new(attachment).apply(world)
        }
        RuleLanguage::Rhai => {
            AttachScript::<RhaiScriptingPlugin>::new(attachment).apply(world)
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
// ANCHOR_END: load_rule

// ANCHOR: script_controller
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
// ANCHOR_END: script_controller

/// One call into the rule: the facts in, the decision out.
fn call_rule<Q: ScriptQuestion>(
    world: &mut World,
    rule: usize,
    label: &CallbackLabel,
    question: &Q,
) -> Result<Q::Answer, String> {
    let record = &world.resource::<RuleLog>().rules[rule];
    let (language, handle) = (record.language, record.handle.clone());
    let value =
        call_script(world, language, handle, label.clone(), question.arguments())?;
    question.answer(value)
}

// ANCHOR: call_script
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
        RuleLanguage::Rhai => RunScriptCallback::<RhaiScriptingPlugin>::new(
            attachment, function, arguments, false,
        )
        .with_send_errors(false)
        .apply(world),
    };
    result.map_err(|error| match error.downcast_ref::<ScriptError>() {
        Some(error) => short_message(error),
        None => error.to_string(),
    })
}
// ANCHOR_END: call_script

/// The first line of a script error, without the wrappers around it.
///
/// `bevy_mod_scripting` 0.23 loads Lua code under a chunk name that is its own
/// Rust source location, so Lua reports `.../src/lib.rs:278:7: message`; the
/// number after the Rust line is the line in the script.
pub fn short_message(error: &ScriptError) -> String {
    let reason = WithTypeInfo::new(&error.reason).to_string();
    let mut text = reason.lines().next().unwrap_or_default();
    for prefix in ["External error: ", "runtime error: "] {
        while let Some(rest) = text.strip_prefix(prefix) {
            text = rest;
        }
    }
    if let Some((_, after)) = text.split_once(".rs:")
        && let Some((_rust_line, rest)) = after.split_once(':')
        && let Some((script_line, message)) = rest.split_once(':')
        && script_line.chars().all(|c| c.is_ascii_digit())
    {
        return format!("line {script_line}:{message}");
    }
    text.to_string()
}

// ANCHOR: track_versions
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
// ANCHOR_END: track_versions

// ANCHOR: note_refusal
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
// ANCHOR_END: note_refusal

/// FNV-1a over the bytes of a file: a short, stable fingerprint.
pub fn content_hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Whether the rule's script has a context that can answer calls.
pub fn rule_is_loaded(world: &World, rule: &RuleRecord) -> bool {
    let attachment = ScriptAttachment::StaticScript(rule.handle.clone());
    match rule.language {
        RuleLanguage::Lua => world
            .resource::<ScriptContexts<LuaScriptingPlugin>>()
            .read()
            .get_context(&attachment)
            .is_some_and(|context| context.as_loaded().is_some()),
        RuleLanguage::Rhai => world
            .resource::<ScriptContexts<RhaiScriptingPlugin>>()
            .read()
            .get_context(&attachment)
            .is_some_and(|context| context.as_loaded().is_some()),
    }
}

// ANCHOR: wait_for_rules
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
// ANCHOR_END: wait_for_rules
