//! # twin2-commands: one command layer for the twin's front ends
//!
//! Volume 3 gives Volume 2's twin many front ends: shortcuts and menus in
//! the workbench (Chapters 2 and 5), console lines and BRP methods (Chapter
//! 6), and operators on other machines (Chapter 15). They all send the same
//! requests, and one authority decides: it checks each request against the
//! sender's role and who controls the line, applies it to the model, logs
//! it and answers the sender. Nothing here knows about keys, egui or the
//! network:
//!
//! - `command`: what can be asked (`TwinCommand`), the request and reply;
//! - `authority`: roles, control, the check, and the systems that apply
//!   commands, where the simulation runs;
//! - `alarms`: the stations' alarms, raised by the model and acknowledged
//!   by operators;
//! - `desk`: the sender's side, which issues requests and keeps their
//!   outcome;
//! - `local`: a standalone twin, whose desk talks to its own authority.
//!
//! A standalone twin adds `LocalCommandsPlugin`, which brings all of them;
//! `twin2-net` carries the requests and replies between processes instead.
//!
//! Required plugins: `twin2_core::TwinCorePlugin` (or, on a client of
//! `twin2-net`, `TwinModelPlugin`).

use bevy::prelude::*;

pub mod alarms;
pub mod authority;
pub mod command;
pub mod desk;
pub mod local;

pub mod prelude {
    pub use crate::CommandSystems;
    pub use crate::alarms::{AlarmPlugin, StationAlarm};
    pub use crate::authority::{
        AuthorityPlugin, CommandLog, LineControl, LogEntry, Operator, ReceivedCommand,
        ReplyTo, Role, check, execute,
    };
    pub use crate::command::{
        CommandReply, CommandRequest, Outcome, SPEEDS, TwinCommand, faster, slower,
    };
    pub use crate::desk::{Desk, DeskEntry, DeskPlugin, DeskState, Issue};
    pub use crate::local::{LocalCommandsPlugin, LocalUser};
}

/// The systems that carry out commands, in `Update`. A front end that
/// issues requests in `Update` runs before this set, so that a standalone
/// twin carries a request out in the frame it was made.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum CommandSystems {
    /// The desk turns issued commands into requests.
    Send,
    /// The authority checks and applies them.
    Apply,
    /// The desk settles the replies.
    Settle,
}
