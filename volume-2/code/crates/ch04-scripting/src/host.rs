//! The rule host: rules written in Lua or Rune, loaded as assets, that answer
//! the plant's questions (`control.rs`) through a narrow door.
//!
//! - [`lua_for_rules`] and [`rune_for_rules`] configure the language plugins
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
use bevy_mod_scripting::rune::RuneScriptingPlugin;
use bevy_mod_scripting::rune::rune::runtime::budget;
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
// ANCHOR_END: lua_for_rules

/// Thousands of instructions used by the current call.
struct InstructionBudget(u32);
const LUA_BUDGET_STEP: u32 = 1_000;
const LUA_BUDGET_STEPS: u32 = 1_000;

// ANCHOR: rune_for_rules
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
// ANCHOR_END: rune_for_rules

// ANCHOR: host_plugin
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
// ANCHOR_END: dispatch_script

impl ScriptQuestion for Service {
    const FUNCTION: &'static str = "service";

    /// `service(machine)`: one table (Lua) or object (Rune) of facts.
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
    Rune,
}

impl RuleLanguage {
    pub fn of(path: &str) -> Option<Self> {
        match path.rsplit_once('.')?.1 {
            "lua" => Some(Self::Lua),
            "rn" => Some(Self::Rune),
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
#[derive(Clone)]
pub enum Rule<Q: Question> {
    Builtin(&'static str, fn(In<Q>) -> Q::Answer),
    Script(String),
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
// ANCHOR_END: call_script

/// Rune stops a call that used up its budget with "Halted for unexpected
/// reason `limited`"; the rule log says it as for Lua.
fn out_of_budget(error: BevyError) -> BevyError {
    if error.to_string().contains("reason `limited`") {
        BevyError::from("the rule used up its budget of a million instructions")
    } else {
        error
    }
}

/// The first line of a script error, without the wrappers around it.
///
/// `bevy_mod_scripting` loads Lua code under a chunk name that is its own
/// Rust source location, so Lua reports `.../src/lib.rs:191:7: message`; the
/// number after the Rust line is the line in the script. Rune describes an
/// error over several lines, with the script's text.
pub fn short_message(error: &ScriptError) -> String {
    short_reason(&WithTypeInfo::new(&error.reason).to_string())
}

/// `short_message` on the text of the error.
fn short_reason(reason: &str) -> String {
    if let Some(message) = rune_message(reason) {
        return message;
    }
    let first_line = reason.lines().next().unwrap_or_default();
    let text = strip_prefixes(first_line, &["External error: ", "runtime error: "]);
    if let Some((_, after)) = text.split_once(".rs:")
        && let Some((_rust_line, rest)) = after.split_once(':')
        && let Some((script_line, message)) = rest.split_once(':')
        && script_line.chars().all(|c| c.is_ascii_digit())
    {
        return format!("line {script_line}:{message}");
    }
    text.to_string()
}

/// A Rune diagnostic in one line: `error: message`, the place as
/// `┌─ path:line:column`, and the line of code it points at.
fn rune_message(reason: &str) -> Option<String> {
    let place = reason
        .lines()
        .find_map(|line| line.trim_start().strip_prefix("┌─ "))?;
    let mut fields = place.rsplit(':');
    let (_column, line) = (fields.next()?, fields.next()?);
    let message = reason.lines().find_map(|text| {
        strip_prefixes(text, &["External error: "]).strip_prefix("error: ")
    })?;
    let message = strip_prefixes(message, &["Panicked: ", "External error: "]);
    let code = reason.lines().find_map(|text| {
        let (number, code) = text.split_once('│')?;
        (number.trim() == line).then(|| code.trim())
    });
    Some(match code {
        Some(code) => format!("line {line}: {message} (`{code}`)"),
        None => format!("line {line}: {message}"),
    })
}

/// `text` without the wrappers that error types put around a message: each
/// prefix in turn, as often as it repeats.
fn strip_prefixes<'a>(mut text: &'a str, prefixes: &[&str]) -> &'a str {
    for prefix in prefixes {
        while let Some(rest) = text.strip_prefix(prefix) {
            text = rest;
        }
    }
    text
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
        RuleLanguage::Rune => world
            .resource::<ScriptContexts<RuneScriptingPlugin>>()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::WaitingPart;

    // Errors as `bevy_mod_scripting` 0.24 words them, from `tests/broken.lua`,
    // `tests/clock.lua` and `tests/broken.rn`.
    const LUA_SYNTAX: &str = "External error: External error: syntax error: \
        ...f8c6b5b557f/bevy_mod_scripting_lua-0.24.0/src/lib.rs:191:4: 'end' \
        expected (to close 'function' at line 2) near <eof>";
    const LUA_RUNTIME: &str = "External error: External error: runtime error: \
        ...f8c6b5b557f/bevy_mod_scripting_lua-0.24.0/src/lib.rs:191:3: attempt \
        to index a nil value (global 'os')\nstack traceback:\n\t[C]: in \
        metamethod 'index'";
    const RUNE_COMPILE: &str = "External error: External error: failed to \
        compile the script:\nerror: Expected expression but got eof\n  \
        ┌─ tests/broken.rn:3:20\n  │\n3 │     parts[0].serial\n  │          \
        ^ Expected expression but got eof\n\n";

    #[test]
    fn lua_errors_name_the_line_of_the_script_not_of_rust() {
        assert_eq!(
            short_reason(LUA_SYNTAX),
            "line 4: 'end' expected (to close 'function' at line 2) near <eof>"
        );
        assert_eq!(
            short_reason(LUA_RUNTIME),
            "line 3: attempt to index a nil value (global 'os')"
        );
    }

    #[test]
    fn a_rune_diagnostic_becomes_one_line_with_its_code() {
        assert_eq!(
            short_reason(RUNE_COMPILE),
            "line 3: Expected expression but got eof (`parts[0].serial`)"
        );
        assert_eq!(rune_message(LUA_SYNTAX), None);
    }

    #[test]
    fn other_errors_keep_their_first_line_without_wrappers() {
        let budget = "External error: External error: runtime error: the rule used \
            up its budget of a million instructions";
        assert_eq!(
            short_reason(budget),
            "the rule used up its budget of a million instructions"
        );
        assert_eq!(
            short_reason("No context found for script\nmore"),
            "No context found for script"
        );
        assert_eq!(strip_prefixes("a: a: b: a: c", &["a: ", "b: "]), "a: c");
    }

    #[test]
    fn the_language_comes_from_the_extension() {
        assert_eq!(RuleLanguage::of("rules/edd.lua"), Some(RuleLanguage::Lua));
        assert_eq!(RuleLanguage::of("rules/edd.rn"), Some(RuleLanguage::Rune));
        assert_eq!(RuleLanguage::of("rules/edd.rhai"), None);
        assert_eq!(RuleLanguage::of("edd"), None);
    }

    #[test]
    fn the_content_hash_is_fnv_1a() {
        assert_eq!(content_hash(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(content_hash(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_ne!(content_hash(b"ab"), content_hash(b"ba"));
    }

    fn dispatch() -> Dispatch {
        Dispatch {
            station: "CMM".to_string(),
            now_s: 600.0,
            waiting: vec![WaitingPart {
                serial: 7,
                kind: "cover",
                arrived_s: 100.0,
                due_s: 4000.0,
                work_s: 180.0,
            }],
        }
    }

    #[test]
    fn a_dispatching_rule_gets_the_time_and_the_parts() {
        let arguments = dispatch().arguments();
        assert_eq!(arguments.len(), 2);
        assert_eq!(arguments[0], ScriptValue::Float(600.0));
        let ScriptValue::List(parts) = &arguments[1] else {
            panic!("the parts are a list");
        };
        let ScriptValue::Map(part) = &parts[0] else {
            panic!("a part is a map");
        };
        assert_eq!(parts.len(), 1);
        assert_eq!(part.len(), 5);
        assert_eq!(part["serial"], ScriptValue::Integer(7));
        assert_eq!(part["kind"], ScriptValue::String("cover".into()));
        assert_eq!(part["work_s"], ScriptValue::Float(180.0));
    }

    #[test]
    fn only_a_waiting_serial_or_wait_is_a_dispatching_decision() {
        let question = dispatch();
        assert_eq!(
            question.answer(ScriptValue::Integer(7)),
            Ok(DispatchDecision::Take(7))
        );
        assert_eq!(
            question.answer(ScriptValue::String("wait".into())),
            Ok(DispatchDecision::Wait)
        );
        let refused = |value| question.answer(value).unwrap_err();
        assert_eq!(
            refused(ScriptValue::Integer(8)),
            "returned Integer(8), expected the serial number of a waiting part"
        );
        assert_eq!(
            refused(ScriptValue::Unit),
            "returned nothing, expected the serial number of a waiting part"
        );
    }

    #[test]
    fn only_a_boolean_is_a_service_decision() {
        let question = Service {
            machine: "CNC 01".to_string(),
            now_s: 3600.0,
            hours_since_service: 1.0,
            vibration_mm_s: 2.0,
        };
        let [ScriptValue::Map(facts)] = &question.arguments()[..] else {
            panic!("service(machine)");
        };
        assert_eq!(facts["name"], ScriptValue::String("CNC 01".into()));
        assert_eq!(facts.len(), 4);
        assert_eq!(
            question.answer(ScriptValue::Bool(true)),
            Ok(ServiceDecision::Service)
        );
        assert_eq!(
            question.answer(ScriptValue::Bool(false)),
            Ok(ServiceDecision::Continue)
        );
        assert_eq!(
            question.answer(ScriptValue::Float(1.5)),
            Err("returned Float(1.5), expected true or false".to_string())
        );
    }
}
