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

#[cfg(test)]
mod tests {
    use bevy::prelude::Entity;

    use super::*;

    /// Parts as (serial, due, work), in arrival order.
    fn asked(now_s: f64, parts: &[(u64, f64, f64)]) -> Dispatch {
        Dispatch {
            station: Entity::PLACEHOLDER,
            station_name: "Mill".to_string(),
            now_s,
            waiting: parts
                .iter()
                .map(|&(serial, due_s, work_s)| WaitingPart {
                    serial,
                    released_s: 0.0,
                    arrived_s: serial as f64,
                    due_s,
                    work_s,
                })
                .collect(),
        }
    }

    #[test]
    fn each_dispatching_rule_takes_its_part() {
        let question = asked(
            100.0,
            &[(1, 500.0, 30.0), (2, 200.0, 50.0), (3, 300.0, 20.0)],
        );
        let take = |rule| dispatch(rule, &question);
        assert_eq!(take("fifo"), DispatchDecision::Take(1));
        assert_eq!(take("spt"), DispatchDecision::Take(3));
        assert_eq!(take("edd"), DispatchDecision::Take(2));
        // Modified due dates: part 2 cannot finish before 150, part 3 is due
        // at 300, part 1 at 500; the earliest is part 2's.
        assert_eq!(take("mdd"), DispatchDecision::Take(2));
        // Late parts all count as due when they could finish: the shortest.
        let late = asked(
            1000.0,
            &[(1, 500.0, 30.0), (2, 200.0, 50.0), (3, 300.0, 20.0)],
        );
        assert_eq!(dispatch("mdd", &late), DispatchDecision::Take(3));
    }

    #[test]
    fn ties_go_to_the_part_that_arrived_first() {
        let question = asked(0.0, &[(4, 60.0, 30.0), (5, 60.0, 30.0)]);
        for rule in ["fifo", "spt", "edd", "mdd"] {
            assert_eq!(
                dispatch(rule, &question),
                DispatchDecision::Take(4),
                "{rule}"
            );
        }
    }

    #[test]
    fn an_empty_infeed_waits_and_an_unknown_rule_is_fifo() {
        assert_eq!(dispatch("edd", &asked(0.0, &[])), DispatchDecision::Wait);
        let question = asked(0.0, &[(7, 90.0, 40.0), (8, 10.0, 5.0)]);
        assert_eq!(dispatch("lifo", &question), DispatchDecision::Take(7));
    }

    #[test]
    fn every_hours_services_from_its_hour_on() {
        let asked = |rule, hours_since_service| {
            let question = Service {
                station: Entity::PLACEHOLDER,
                station_name: "Mill".to_string(),
                now_s: 0.0,
                hours_since_service,
                service_min: 30.0,
            };
            service(rule, &question)
        };
        assert_eq!(asked("every_hours(2)", 1.9), ServiceDecision::Continue);
        assert_eq!(asked("every_hours(2)", 2.0), ServiceDecision::Service);
        assert_eq!(asked("every_hours(0.5)", 0.5), ServiceDecision::Service);
        assert_eq!(asked("run_to_failure", 1000.0), ServiceDecision::Continue);
        assert_eq!(asked("every_hours(0)", 1000.0), ServiceDecision::Continue);
    }
}
