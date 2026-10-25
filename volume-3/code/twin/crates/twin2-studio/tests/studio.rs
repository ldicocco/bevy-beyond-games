//! The engineering tool leaves Volume 2's model alone, and its command
//! lines reach the twin through the authority.

use bevy::prelude::*;
use twin2_app::{history_csv, kpi_report};
use twin2_commands::prelude::*;
use twin2_core::prelude::*;
use twin2_studio::lines::{Named, parse_line, resolve};
use twin2_studio::{batch_app, run_batch};

/// The report and the hourly CSV of an eight-hour batch run.
fn run(seed: u64, commands: bool) -> (String, String) {
    let mut app = batch_app("line1", Some(seed), commands);
    run_batch(&mut app, 8.0).expect("the plant loads");
    let csv = history_csv(line_state::<KpiHistory>(app.world()));
    (kpi_report(app.world_mut()), csv)
}

// ANCHOR: run_for_run
#[test]
fn the_twin_runs_as_volume_2_runs_it() {
    for seed in [7, 42] {
        let (report, csv) = run(seed, false);
        let (with_commands, csv_with_commands) = run(seed, true);
        assert_eq!(csv, csv_with_commands, "seed {seed}");
        assert_eq!(report, with_commands, "seed {seed}");
        assert_eq!(csv.lines().count(), 9, "a header and eight hours");
    }
}
// ANCHOR_END: run_for_run

#[test]
fn lines_parse_with_the_consoles_grammar() {
    assert_eq!(
        parse_line("speed 60"),
        Ok(Named::Command(TwinCommand::SetSpeed(60.0)))
    );
    assert_eq!(
        parse_line("restart --seed 9"),
        Ok(Named::Command(TwinCommand::Restart { seed: Some(9) }))
    );
    assert_eq!(
        parse_line("save"),
        Ok(Named::Command(TwinCommand::SaveScenario {
            name: String::new()
        }))
    );
    assert_eq!(
        parse_line("cycle Mill 50"),
        Ok(Named::CycleTime("Mill".into(), 50.0))
    );
    assert!(parse_line("cycle Mill").is_err());
    let unknown = parse_line("explode").unwrap_err();
    assert!(
        unknown.starts_with("unknown command `explode`"),
        "{unknown}"
    );
}

#[test]
fn a_line_reaches_the_twin_through_the_authority() {
    let mut app = batch_app("line1", Some(7), true);
    run_batch(&mut app, 0.5).expect("the plant loads");
    let world = app.world_mut();
    let user = world
        .query_filtered::<Entity, With<LocalUser>>()
        .single(world)
        .unwrap();
    let command = resolve(parse_line("cycle mill 50").unwrap(), world).unwrap();
    assert_eq!(execute(world, user, &command), Outcome::Applied);
    let mut stations = world.query::<(&Name, &StationParams)>();
    let mill = stations
        .iter(world)
        .find(|(n, _)| n.as_str() == "Mill")
        .unwrap();
    assert_eq!(mill.1.mean_cycle_s, 50.0);
    assert_eq!(
        resolve(parse_line("ack Lathe").unwrap(), world),
        Err("no station named `Lathe`".to_string())
    );
    let log = world.resource::<CommandLog>();
    assert_eq!(log.0.len(), 1);
    assert_eq!(log.0[0].who, "batch");
}
