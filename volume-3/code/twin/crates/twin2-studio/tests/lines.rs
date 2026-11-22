//! Command lines and command-line options, without a twin: what parses, and
//! what each error says.

use std::net::SocketAddr;
use std::path::PathBuf;

use twin2_commands::prelude::*;
use twin2_studio::StudioArgs;
use twin2_studio::lines::{Named, parse_line};
use twin2_viz_extras::prelude::Look;

#[test]
fn every_console_command_parses() {
    let command = |c| Ok(Named::Command(c));
    assert_eq!(parse_line("pause"), command(TwinCommand::Pause));
    assert_eq!(parse_line("resume"), command(TwinCommand::Resume));
    assert_eq!(parse_line("take"), command(TwinCommand::TakeControl));
    assert_eq!(parse_line("release"), command(TwinCommand::ReleaseControl));
    assert_eq!(
        parse_line("restart"),
        command(TwinCommand::Restart { seed: None })
    );
    assert_eq!(
        parse_line("load night"),
        command(TwinCommand::LoadScenario {
            name: "night".into()
        })
    );
    // Quotes keep a name with a space in one word.
    assert_eq!(
        parse_line("ack \"Wash 2\""),
        Ok(Named::Acknowledge("Wash 2".into()))
    );
}

#[test]
fn bad_lines_say_what_is_wrong() {
    assert_eq!(parse_line(""), Err("empty command line".into()));
    assert_eq!(parse_line("ack \"Mill"), Err("unbalanced quotes".into()));
    let unknown = parse_line("explode").unwrap_err();
    assert!(
        unknown.ends_with("known: pause, resume, speed, ack, cycle, save, load, restart, take, release"),
        "{unknown}"
    );
    // clap's own messages, for arguments.
    assert!(parse_line("speed fast").is_err());
    assert!(parse_line("pause now").is_err());
    assert!(parse_line("restart --seed").is_err());
}

#[test]
fn options_have_defaults_and_take_values() {
    let parse =
        |line: &str| StudioArgs::parse(line.split_whitespace().map(String::from));
    let defaults = parse("").unwrap();
    assert_eq!(
        (defaults.plant.as_str(), defaults.speed, defaults.role),
        ("line1", 10.0, Role::Engineer)
    );
    let args = parse(
        "--plant line2 --seed 7 --speed 60 --physical --look presentation \
         --role operator --name Omar --layout desk.ron --connect 127.0.0.1:5720 \
         --recording night.mcap --recording-at 90",
    )
    .unwrap();
    assert_eq!(args.plant, "line2");
    assert_eq!(args.seed, Some(7));
    assert_eq!(args.speed, 60.0);
    assert!(args.physical);
    assert_eq!(args.look, Look::Presentation);
    assert_eq!((args.name.as_str(), args.role), ("Omar", Role::Operator));
    assert_eq!(args.layout, Some(PathBuf::from("desk.ron")));
    let server: SocketAddr = "127.0.0.1:5720".parse().unwrap();
    assert_eq!(args.connect, Some(server));
    assert_eq!(args.recording, Some(PathBuf::from("night.mcap")));
    assert_eq!(args.recording_at, Some(90.0));
}

#[test]
fn bad_options_are_named() {
    let error = |line: &str| {
        StudioArgs::parse(line.split_whitespace().map(String::from)).unwrap_err()
    };
    assert_eq!(error("--speed"), "--speed needs a value");
    assert_eq!(error("--speed fast"), "--speed: fast");
    assert_eq!(error("--seed -1"), "--seed: -1");
    assert_eq!(error("--role boss"), "boss: viewer, operator or engineer");
    assert_eq!(error("--look dark"), "--look: engineering or presentation");
    assert_eq!(error("--connect nowhere"), "--connect: nowhere");
    assert_eq!(error("--fast 1"), "unknown option --fast");
}
