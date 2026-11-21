//! Decision points: where the plant asks and a controller answers
//! (refactoring 8 of the plan of this series; Volume 2, Chapter 4).
//!
//! The plant (stations, conveyors, parts, failures) stops at two points of
//! a simulation step and asks a question, with the facts needed to answer it:
//! - [`Dispatch`]: a station is free and parts have arrived at the end of its
//!   infeed. Which one does it take?
//! - [`Service`]: a working station has run another operating hour. Does it
//!   stop for preventive maintenance?
//!
//! A controller is a one-shot system (Volume 1, Chapter 6) that takes the
//! question and returns the decision, within the same step. The plant asks
//! the controllers registered in [`Controllers`]. Without one, it does what
//! Volume 1's twin did: it takes the part that arrived first and never stops
//! for service. `twin2-control` registers controllers that follow each
//! station's [`StationRules`]: built-in rules, rule files in Rune or Lua, or
//! an external controller over signals (Volume 2, Chapter 6), which answers
//! `Wait` until it has decided; the station then asks again at the next step.

use bevy::ecs::system::SystemId;
use bevy::prelude::*;

// ANCHOR: question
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
// ANCHOR_END: question

// ANCHOR: dispatch
/// "This station is free, and these parts have arrived: which one next?"
#[derive(Clone, Debug, PartialEq)]
pub struct Dispatch {
    pub station: Entity,
    pub station_name: String,
    /// The line's simulated time (`SimClock`), in seconds.
    pub now_s: f64,
    /// The parts at the end of the station's infeed, in arrival order.
    pub waiting: Vec<WaitingPart>,
}

/// A part that has arrived at a station, as a dispatching rule sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct WaitingPart {
    pub serial: u64,
    /// When the part entered the line.
    pub released_s: f64,
    /// When it reached the end of the infeed.
    pub arrived_s: f64,
    /// When it is due; infinity for a part without a due date.
    pub due_s: f64,
    /// The station's planned (mean) processing time.
    pub work_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DispatchDecision {
    /// Take the part with this serial number now. It must be waiting.
    Take(u64),
    /// Take nothing; the station asks again at the next step.
    Wait,
}

impl Question for Dispatch {
    type Answer = DispatchDecision;
}
// ANCHOR_END: dispatch

// ANCHOR: service
/// "I have worked another operating hour: should I stop for service?"
#[derive(Clone, Debug, PartialEq)]
pub struct Service {
    pub station: Entity,
    pub station_name: String,
    pub now_s: f64,
    /// Operating hours since the last repair or service, when the station
    /// was as good as new.
    pub hours_since_service: f64,
    /// How long a service takes at this station, in minutes.
    pub service_min: f64,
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
// ANCHOR_END: service

// ANCHOR: station_rules
/// Which rule answers each question at a station: a name from the line
/// configuration. The plant never reads it; the controllers do.
#[derive(Component, Reflect, Debug, Clone, PartialEq, Eq)]
#[reflect(Component, Default)]
#[type_path = "twin"]
pub struct StationRules {
    /// `fifo`, `spt`, `edd` or `mdd`, a rule file (`rules/x.rn`,
    /// `rules/x.lua`), or `external`.
    pub dispatch: String,
    /// `run_to_failure`, `every_hours(N)`, a rule file, or `external`.
    pub service: String,
}

impl Default for StationRules {
    /// Volume 1's rules.
    fn default() -> Self {
        Self {
            dispatch: "fifo".to_string(),
            service: "run_to_failure".to_string(),
        }
    }
}

/// What a rule name refers to.
#[derive(Debug, Clone, PartialEq)]
pub enum RuleRef {
    /// A rule compiled into the twin, by its name.
    Builtin(String),
    /// A rule file, by its asset path.
    Script(String),
    /// A controller outside the twin, over signals (Volume 2, Chapter 6).
    External,
}

/// The built-in dispatching rules.
pub const DISPATCH_RULES: [&str; 4] = ["fifo", "spt", "edd", "mdd"];

impl RuleRef {
    /// Reads a dispatching rule's name from the configuration.
    pub fn dispatch(name: &str) -> Result<Self, String> {
        Self::parse(name, |name| DISPATCH_RULES.contains(&name))
            .ok_or_else(|| unknown(name, "fifo, spt, edd, mdd"))
    }

    /// Reads a service rule's name from the configuration.
    pub fn service(name: &str) -> Result<Self, String> {
        Self::parse(name, |name| {
            name == "run_to_failure" || every_hours(name).is_some()
        })
        .ok_or_else(|| unknown(name, "run_to_failure, every_hours(N)"))
    }

    fn parse(name: &str, builtin: impl Fn(&str) -> bool) -> Option<Self> {
        let name = name.trim();
        if name == "external" {
            Some(Self::External)
        } else if name.ends_with(".rn") || name.ends_with(".lua") {
            Some(Self::Script(name.to_string()))
        } else if builtin(name) {
            Some(Self::Builtin(name.to_string()))
        } else {
            None
        }
    }
}

/// The hours of `every_hours(N)`, if `name` has that form with N > 0.
pub fn every_hours(name: &str) -> Option<f64> {
    let hours: f64 = name
        .strip_circumfix("every_hours(", ')')?
        .trim()
        .parse()
        .ok()?;
    (hours > 0.0).then_some(hours)
}

fn unknown(name: &str, builtin: &str) -> String {
    format!(
        "unknown rule `{name}`: expected one of {builtin}, a rule file \
         (`.rn` or `.lua`) or `external`"
    )
}
// ANCHOR_END: station_rules

// ANCHOR: rule_versions
/// On the line entity: every version of every rule file the run used, so
/// that a report or a saved scenario says which rule was active when.
#[derive(Component, Reflect, Debug, Default, Clone, PartialEq)]
#[reflect(Component, Default)]
#[type_path = "twin"]
pub struct RuleVersions {
    pub entries: Vec<RuleVersion>,
}

#[derive(Reflect, Debug, Clone, PartialEq)]
#[type_path = "twin"]
pub struct RuleVersion {
    /// The rule file's asset path.
    pub path: String,
    /// FNV-1a hash of the file's content.
    pub hash: u64,
    /// The line's simulated time (`SimClock`) at which it appeared.
    pub since_s: f64,
    /// Why the scripting host refused this content, if it did; the previous
    /// version then stayed active.
    pub refused: Option<String>,
}
// ANCHOR_END: rule_versions

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_names_parse() {
        assert_eq!(RuleRef::dispatch("edd"), Ok(RuleRef::Builtin("edd".into())));
        assert_eq!(
            RuleRef::dispatch("rules/edd.rn"),
            Ok(RuleRef::Script("rules/edd.rn".into()))
        );
        assert_eq!(RuleRef::service("external"), Ok(RuleRef::External));
        assert_eq!(every_hours("every_hours(150)"), Some(150.0));
        assert!(RuleRef::service("every_hours(0)").is_err());
        assert!(RuleRef::dispatch("lifo").is_err());
    }

    #[test]
    fn rule_names_are_trimmed_and_hours_must_be_positive_numbers() {
        assert_eq!(
            RuleRef::dispatch("  spt "),
            Ok(RuleRef::Builtin("spt".into()))
        );
        assert_eq!(
            RuleRef::service(" rules/wear.lua"),
            Ok(RuleRef::Script("rules/wear.lua".into()))
        );
        assert_eq!(every_hours("every_hours( 2.5 )"), Some(2.5));
        for name in [
            "every_hours(-1)",
            "every_hours(abc)",
            "every_hours()",
            "every_hours(3",
        ] {
            assert_eq!(every_hours(name), None, "{name}");
        }
        let refused = RuleRef::service("weekly").unwrap_err();
        assert!(refused.contains("`weekly`") && refused.contains("every_hours(N)"));
    }
}
