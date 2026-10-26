//! # twin2-net: several operators sharing one twin
//!
//! Chapter 15's pieces for Volume 2's twin, with Replicon and renet2
//! (decision 4 of the plan): one process runs the twin and decides (the
//! server, with the authority of `twin2-commands`); clients mirror it
//! through replication and send it commands, each with an identity and a
//! role from its connect token.
//!
//! - `protocol`: the replication rules and command messages, on both sides;
//!   Volume 2's model types travel through reflection, since its crates
//!   stay as released;
//! - `identity`: identities in connect tokens;
//! - `server`: marking the model, identities, commands to the authority;
//! - `client`: the desk, the view clock, and the snapshot buffer for the
//!   physical mode.
//!
//! The twin needs no refactoring for it: Volume 2 split the model from the
//! simulation (refactoring 1), gave every entity field mapping (5), and put
//! the line-wide state on the line entity (10); decision 20 makes discrete
//! positions a function of the conveyors' loads and the clock.

pub mod client;
pub mod identity;
pub mod protocol;
pub mod server;

pub mod prelude {
    pub use crate::client::{TwinClientPlugin, connect};
    pub use crate::protocol::{RATE_HZ, TwinProtocolPlugin, replication_rules};
    pub use crate::server::{TwinServerPlugin, start_server};
}

/// The twin's default port, beside Chapter 15's 5714.
pub const PORT: u16 = 5720;
