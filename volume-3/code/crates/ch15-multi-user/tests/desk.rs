//! The client's desk without a network: requests numbered as they leave,
//! settled when their replies come back.

use bevy::ecs::message::Messages;
use bevy::prelude::*;
use ch15_multi_user::commands::{CommandReply, CommandRequest, LineCommand, Outcome};
use ch15_multi_user::desk::{Desk, DeskPlugin, DeskState, Issue};

fn desk() -> App {
    let mut app = App::new();
    // The protocol plugins register the two messages; here the test does.
    app.add_plugins((MinimalPlugins, DeskPlugin))
        .add_message::<CommandRequest>()
        .add_message::<CommandReply>();
    app
}

fn reply(app: &mut App, id: u32, outcome: Outcome) {
    app.world_mut().write_message(CommandReply { id, outcome });
}

fn states(app: &App) -> Vec<(u32, &str, DeskState)> {
    let desk = app.world().resource::<Desk>();
    (desk.entries.iter())
        .map(|e| {
            let state = match &e.state {
                // The round trip's length is the machine's.
                DeskState::Applied { .. } => DeskState::Applied {
                    after: Default::default(),
                },
                state => state.clone(),
            };
            (e.id, e.what.as_str(), state)
        })
        .collect()
}

#[test]
fn requests_are_numbered_and_settled_by_their_replies() {
    let mut app = desk();
    app.world_mut().write_message(Issue(LineCommand::Pause));
    app.world_mut()
        .write_message(Issue(LineCommand::TakeControl));
    app.update();
    let mut requests = app.world_mut().resource_mut::<Messages<CommandRequest>>();
    let sent: Vec<(u32, LineCommand)> =
        requests.drain().map(|r| (r.id, r.command)).collect();
    assert_eq!(
        sent,
        [(1, LineCommand::Pause), (2, LineCommand::TakeControl)]
    );
    assert_eq!(app.world().resource::<Desk>().pending(), 2);

    // Replies settle their own entries, in any order; an unknown id is
    // ignored.
    reply(&mut app, 2, Outcome::Rejected("Omar has control".into()));
    reply(&mut app, 99, Outcome::Applied);
    app.update();
    assert_eq!(app.world().resource::<Desk>().pending(), 1);
    reply(&mut app, 1, Outcome::Applied);
    app.update();
    let applied = DeskState::Applied {
        after: Default::default(),
    };
    let rejected = DeskState::Rejected {
        reason: "Omar has control".into(),
    };
    assert_eq!(
        states(&app),
        [(1, "pause", applied), (2, "take control", rejected)]
    );
}
