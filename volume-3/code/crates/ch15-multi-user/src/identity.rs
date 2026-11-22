//! Who is connecting: identities carried in netcode connect tokens.
//!
//! Both renet2 and lightyear use netcode.io for connections over UDP. A
//! client connects with a *connect token* that a trusted service issued:
//! its private part is encrypted with a key that only that service and the
//! server know, and it carries 256 bytes of user data that the client can
//! neither read nor change. Here the user data is the operator's name and
//! role, so the server learns both from the connection itself.

use crate::commands::{Operator, Role};

/// The key shared by the token service and the server.
///
/// A real deployment keeps it in the server's configuration and in a login
/// service that authenticates users (a directory, single sign-on) before it
/// issues tokens. The examples issue tokens in the client process, which
/// therefore knows the key: fine on one machine, never in a plant.
pub const DEMO_KEY: [u8; 32] = *b"bevy-beyond-games-ch14-demo-key!";

/// Identifies the application and its protocol version: a server rejects
/// tokens issued for another protocol id.
pub const PROTOCOL_ID: u64 = 0x5457_494e_0014;

pub const USER_DATA_BYTES: usize = 256;

// ANCHOR: user_data
/// Writes a role and a name into a token's user data: one byte for the
/// role, one for the name's length, then the name in UTF-8.
pub fn encode_user_data(operator: &Operator) -> [u8; USER_DATA_BYTES] {
    let mut data = [0u8; USER_DATA_BYTES];
    let name = operator.name.as_bytes();
    let len = operator.name.floor_char_boundary(USER_DATA_BYTES - 2);
    data[0] = match operator.role {
        Role::Viewer => 1,
        Role::Operator => 2,
        Role::Engineer => 3,
    };
    data[1] = len as u8;
    data[2..2 + len].copy_from_slice(&name[..len]);
    data
}

/// The inverse, for the server; `None` for data it did not write.
pub fn decode_user_data(data: &[u8; USER_DATA_BYTES]) -> Option<Operator> {
    let role = match data[0] {
        1 => Role::Viewer,
        2 => Role::Operator,
        3 => Role::Engineer,
        _ => return None,
    };
    let len = usize::from(data[1]);
    let name = std::str::from_utf8(data.get(2..2 + len)?).ok()?;
    Some(Operator {
        name: name.to_string(),
        role,
    })
}
// ANCHOR_END: user_data
