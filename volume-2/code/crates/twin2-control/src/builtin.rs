//! The built-in rules: Volume 1's behavior, and the classic alternatives.
//! Every rule file is tested against these.

use twin2_core::decisions::every_hours;
use twin2_core::prelude::*;

// ANCHOR: builtin
/// The built-in dispatching rule `rule` (`fifo`, `spt`, `edd`, `mdd`). Ties
/// go to the part that arrived first: `min_by` keeps the first of equals.
pub fn dispatch(rule: &str, question: &Dispatch) -> DispatchDecision {
    let parts = question.waiting.iter();
    let chosen = match rule {
        "spt" => parts.min_by(|a, b| a.work_s.total_cmp(&b.work_s)),
        "edd" => parts.min_by(|a, b| a.due_s.total_cmp(&b.due_s)),
        "mdd" => parts.min_by(|a, b| {
            let due = |p: &WaitingPart| p.due_s.max(question.now_s + p.work_s);
            due(a).total_cmp(&due(b))
        }),
        // `fifo`, Volume 1's rule, and the fallback of every other rule.
        _ => question.waiting.first(),
    };
    chosen.map_or(DispatchDecision::Wait, |part| {
        DispatchDecision::Take(part.serial)
    })
}

/// The built-in service rule `rule` (`run_to_failure`, `every_hours(N)`).
pub fn service(rule: &str, question: &Service) -> ServiceDecision {
    match every_hours(rule) {
        Some(hours) if question.hours_since_service >= hours => {
            ServiceDecision::Service
        }
        // `run_to_failure`, Volume 1's rule, and the fallback.
        _ => ServiceDecision::Continue,
    }
}
// ANCHOR_END: builtin
