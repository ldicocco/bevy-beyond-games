//! The scripting host of Volume 2, Chapter 4, for the twin: rule files in
//! Rune or Lua, loaded as assets, called synchronously, behind a narrow door
//! (no world, no clock, no files, no random numbers of their own, a budget
//! per call). The chapter's crate `ch04-scripting` explains every piece.

use bevy::asset::AssetLoadFailedEvent;
use bevy::ecs::system::Command;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_mod_scripting::asset::ScriptAsset;
use bevy_mod_scripting::bindings::{InteropError, ScriptValue};
use bevy_mod_scripting::core::commands::{AttachScript, RunScriptCallback};
use bevy_mod_scripting::core::error::ScriptError;
use bevy_mod_scripting::core::event::{CallbackLabel, ScriptErrorMessage};
use bevy_mod_scripting::core::pipeline::ProcessInterrupted;
use bevy_mod_scripting::core::script::ScriptContexts;
use bevy_mod_scripting::display::WithTypeInfo;
use bevy_mod_scripting::lua::mlua::{self, HookTriggers, VmState};
use bevy_mod_scripting::lua::{IntoInteropError, LuaContext, LuaScriptingPlugin};
use bevy_mod_scripting::rune::RuneScriptingPlugin;
use bevy_mod_scripting::rune::rune::runtime::budget;
use bevy_mod_scripting::script::ScriptAttachment;
use twin2_core::prelude::*;

/// Lua for rules: no `world`, no `io`, `os`, `package`, `load`, `require`,
/// `dofile`, `loadfile`, `math.random`; a budget of a million instructions
/// per call.
pub fn lua_for_rules() -> LuaScriptingPlugin {
    let mut lua = LuaScriptingPlugin::default();
    lua.scripting_plugin.context_initializers = vec![restrict_lua];
    lua.scripting_plugin.context_pre_handling_initializers = vec![reset_lua_budget];
    lua
}

const LUA_REMOVED: [&str; 7] = [
    "io", "os", "package", "require", "dofile", "loadfile", "load",
];

struct InstructionBudget(u32);
const LUA_BUDGET_STEP: u32 = 1_000;
const LUA_BUDGET_STEPS: u32 = 1_000;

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

fn reset_lua_budget(
    _: &ScriptAttachment,
    lua: &mut LuaContext,
) -> Result<(), InteropError> {
    if let Some(mut used) = lua.app_data_mut::<InstructionBudget>() {
        used.0 = 0;
    }
    Ok(())
}

/// Rune for rules: its default modules have no clock, files, processes or
/// random numbers, and the twin does not register `bevy_mod_scripting`'s
/// core functions, so the `bms` namespace has no `world`. The budget, a
/// million instructions per call, is set around each call (`call_rule`).
pub fn rune_for_rules() -> RuneScriptingPlugin {
    RuneScriptingPlugin::default()
}

/// Rune's budget per call, in virtual machine instructions.
const RUNE_BUDGET: usize = 1_000_000;

// ANCHOR: script_question
/// A question that a rule file can answer: the function it calls, the facts
/// as arguments, and how to read the decision from the return value.
pub trait ScriptQuestion: Question {
    const FUNCTION: &'static str;
    fn arguments(&self) -> Vec<ScriptValue>;
    fn answer(&self, value: ScriptValue) -> Result<Self::Answer, String>;
}

impl ScriptQuestion for Dispatch {
    const FUNCTION: &'static str = "dispatch";

    /// `dispatch(now, parts)`, as in Chapter 4's shop. A part without a due
    /// date is due at infinity (`math.huge` in Lua).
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
                    (
                        "released_s".to_string(),
                        ScriptValue::Float(part.released_s),
                    ),
                    ("arrived_s".to_string(), ScriptValue::Float(part.arrived_s)),
                    ("due_s".to_string(), ScriptValue::Float(part.due_s)),
                    ("work_s".to_string(), ScriptValue::Float(part.work_s)),
                ]))
            })
            .collect();
        vec![ScriptValue::Float(self.now_s), ScriptValue::List(parts)]
    }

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

impl ScriptQuestion for Service {
    const FUNCTION: &'static str = "service";

    /// `service(station)`: one table (Lua) or object (Rune) of facts.
    fn arguments(&self) -> Vec<ScriptValue> {
        vec![ScriptValue::Map(HashMap::from_iter([
            (
                "name".to_string(),
                ScriptValue::String(self.station_name.clone().into()),
            ),
            ("now_s".to_string(), ScriptValue::Float(self.now_s)),
            (
                "hours_since_service".to_string(),
                ScriptValue::Float(self.hours_since_service),
            ),
            (
                "service_min".to_string(),
                ScriptValue::Float(self.service_min),
            ),
        ]))]
    }

    fn answer(&self, value: ScriptValue) -> Result<ServiceDecision, String> {
        match value {
            ScriptValue::Bool(true) => Ok(ServiceDecision::Service),
            ScriptValue::Bool(false) => Ok(ServiceDecision::Continue),
            other => Err(unexpected(other, "true or false")),
        }
    }
}
// ANCHOR_END: script_question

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

/// What the host knows about each rule file of this process.
#[derive(Resource, Default, Debug)]
pub struct RuleLog {
    pub rules: Vec<RuleFile>,
}

#[derive(Clone, Debug)]
pub struct RuleFile {
    pub path: String,
    pub language: RuleLanguage,
    pub handle: Handle<ScriptAsset>,
    /// Every content the file had, in order.
    pub versions: Vec<RuleVersion>,
    pub calls: u64,
    pub failures: u64,
    pub first_failure: Option<String>,
}

impl RuleLog {
    pub fn get(&self, path: &str) -> Option<&RuleFile> {
        self.rules.iter().find(|rule| rule.path == path)
    }

    pub fn index_of(&self, path: &str) -> Option<usize> {
        self.rules.iter().position(|rule| rule.path == path)
    }
}

/// Loads the rule file at `path` (an asset path) and attaches it as a static
/// script, once; returns its index in the `RuleLog`.
pub fn load_rule(world: &mut World, path: &str) -> usize {
    if let Some(index) = world.resource::<RuleLog>().index_of(path) {
        return index;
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
    let mut log = world.resource_mut::<RuleLog>();
    log.rules.push(RuleFile {
        path: path.to_string(),
        language,
        handle,
        versions: Vec::new(),
        calls: 0,
        failures: 0,
        first_failure: None,
    });
    log.rules.len() - 1
}

/// One call into a rule file: the facts in, the decision out, or why not.
pub fn call_rule<Q: ScriptQuestion>(
    world: &mut World,
    rule: usize,
    question: &Q,
) -> Result<Q::Answer, String> {
    let record = &world.resource::<RuleLog>().rules[rule];
    let attachment = ScriptAttachment::StaticScript(record.handle.clone());
    let label = CallbackLabel::new(Q::FUNCTION).expect("a valid function name");
    let arguments = question.arguments();
    let result = match record.language {
        RuleLanguage::Lua => RunScriptCallback::<LuaScriptingPlugin>::new(
            attachment, label, arguments, false,
        )
        .with_send_errors(false)
        .apply(world),
        // The budget is the calling thread's, and the call runs on it.
        RuleLanguage::Rune => budget::with(RUNE_BUDGET, || {
            RunScriptCallback::<RuneScriptingPlugin>::new(
                attachment, label, arguments, false,
            )
            .with_send_errors(false)
            .apply(world)
        })
        .call()
        .map_err(out_of_budget),
    };
    let value = result.map_err(|error| match error.downcast_ref::<ScriptError>() {
        Some(error) => short_message(error),
        None => error.to_string(),
    })?;
    question.answer(value)
}

/// Rune stops a call that used up its budget with "Halted for unexpected
/// reason `limited`"; the rule log says it as for Lua.
fn out_of_budget(error: BevyError) -> BevyError {
    if error.to_string().contains("reason `limited`") {
        BevyError::from("the rule used up its budget of a million instructions")
    } else {
        error
    }
}

/// The first line of a script error, without its wrappers. Lua's messages
/// start with the Rust location of the loader; the number after it is the
/// line in the script. Rune's are a diagnostic over several lines.
pub fn short_message(error: &ScriptError) -> String {
    let reason = WithTypeInfo::new(&error.reason).to_string();
    if let Some(message) = rune_message(&reason) {
        return message;
    }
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

/// A Rune diagnostic in one line: `error: message`, the place as
/// `┌─ path:line:column`, and the line of code it points at.
fn rune_message(reason: &str) -> Option<String> {
    let place = reason
        .lines()
        .find_map(|line| line.trim_start().strip_prefix("┌─ "))?;
    let mut fields = place.rsplit(':');
    let (_column, line) = (fields.next()?, fields.next()?);
    let message = reason.lines().find_map(|mut text| {
        while let Some(rest) = text.strip_prefix("External error: ") {
            text = rest;
        }
        text.strip_prefix("error: ")
    })?;
    let mut message = message;
    for prefix in ["Panicked: ", "External error: "] {
        while let Some(rest) = message.strip_prefix(prefix) {
            message = rest;
        }
    }
    let code = reason.lines().find_map(|text| {
        let (number, code) = text.split_once('│')?;
        (number.trim() == line).then(|| code.trim())
    });
    Some(match code {
        Some(code) => format!("line {line}: {message} (`{code}`)"),
        None => format!("line {line}: {message}"),
    })
}

/// FNV-1a over the bytes of a file.
pub fn content_hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Whether the rule file has a context that can answer calls.
pub fn rule_is_loaded(world: &World, rule: &RuleFile) -> bool {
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

/// Whether every rule file is loaded or refused.
pub fn rules_settled(world: &World) -> bool {
    world.resource::<RuleLog>().rules.iter().all(|rule| {
        rule_is_loaded(world, rule)
            || rule.versions.last().is_some_and(|v| v.refused.is_some())
    })
}

/// The line's clock, for the versions' times.
fn now_s(clocks: &Query<&SimClock, With<ProductionLine>>) -> f64 {
    clocks.iter().next().map_or(0.0, |clock| clock.now_s)
}

/// Records each new content of a rule file, with the line's time.
pub(crate) fn track_rule_versions(
    mut asset_events: MessageReader<AssetEvent<ScriptAsset>>,
    mut failed_loads: MessageReader<AssetLoadFailedEvent<ScriptAsset>>,
    assets: Res<Assets<ScriptAsset>>,
    clocks: Query<&SimClock, With<ProductionLine>>,
    mut log: ResMut<RuleLog>,
) {
    let now = now_s(&clocks);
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
                    path: rule.path.clone(),
                    hash,
                    since_s: now,
                    refused: None,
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
            rule.versions.push(RuleVersion {
                path: rule.path.clone(),
                hash: 0,
                since_s: now,
                refused: Some(failed.error.to_string()),
            });
        }
    }
}

/// The scripting pipeline refused a load or reload: the previous version of
/// the script, if any, stays active.
pub(crate) fn note_refusal(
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
            version.refused.get_or_insert_with(|| reason.clone());
        }
    }
}
