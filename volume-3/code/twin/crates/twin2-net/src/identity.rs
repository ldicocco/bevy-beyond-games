//! Who is connecting: identities in netcode connect tokens (Chapter 15).
//! A trusted service issues a token whose user data, which the client can
//! neither read nor change, names the user and their role; the server
//! learns both from the connection itself.

use std::net::SocketAddr;
use std::time::SystemTime;

use bevy_replicon_renet2::netcode::ConnectToken;
use twin2_commands::prelude::{Operator, Role};

/// The key shared by the token service and the server. The book's programs
/// issue tokens themselves and so know it: fine on one machine, never in a
/// plant, where a login service would issue them (Chapter 15).
pub const DEMO_KEY: [u8; 32] = *b"bevy-beyond-games-twin2-net-key!";

/// The twin's protocol: a server rejects tokens issued for another one.
pub const PROTOCOL_ID: u64 = 0x5457_494e_3201;

pub const USER_DATA_BYTES: usize = 256;

// ANCHOR: user_data
/// A role and a name in a token's user data: a byte for the role, a byte
/// for the name's length, then the name in UTF-8.
pub fn encode_user_data(who: &Operator) -> [u8; USER_DATA_BYTES] {
    let mut data = [0u8; USER_DATA_BYTES];
    let name = who.name.as_bytes();
    let len = who.name.floor_char_boundary(USER_DATA_BYTES - 2);
    data[0] = match who.role {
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

/// What a token service hands a user who logged in: a token for these
/// server addresses, with the identity sealed inside.
pub fn issue_token(
    servers: &[SocketAddr],
    client_id: u64,
    who: &Operator,
) -> ConnectToken {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("clock after 1970");
    ConnectToken::generate(
        now,
        PROTOCOL_ID,
        3600, // seconds until the token expires
        client_id,
        15, // seconds of silence before the connection times out
        0,
        servers.to_vec(),
        Some(&encode_user_data(who)),
        &DEMO_KEY,
    )
    .expect("a valid token")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(name: &str, role: Role) -> Operator {
        Operator {
            name: name.into(),
            role,
        }
    }

    #[test]
    fn identities_survive_the_token() {
        for role in [Role::Viewer, Role::Operator, Role::Engineer] {
            let back = decode_user_data(&encode_user_data(&who("Zoë", role)));
            assert_eq!(back, Some(who("Zoë", role)));
        }
    }

    #[test]
    fn a_long_name_is_cut_to_fit() {
        let long = who(&"x".repeat(300), Role::Operator);
        let back = decode_user_data(&encode_user_data(&long)).unwrap();
        assert_eq!(back.name.len(), USER_DATA_BYTES - 2);
        // A character that would straddle the end is left out whole.
        let accented = who(&("x".repeat(253) + "é"), Role::Operator);
        let back = decode_user_data(&encode_user_data(&accented)).unwrap();
        assert_eq!(back.name, "x".repeat(253));
    }

    #[test]
    fn data_the_server_did_not_write_is_refused() {
        // No role, a length past the end, a name that is not UTF-8.
        let mut data = [0; USER_DATA_BYTES];
        assert_eq!(decode_user_data(&data), None);
        data[..2].copy_from_slice(&[3, 255]);
        assert_eq!(decode_user_data(&data), None);
        data[..4].copy_from_slice(&[3, 2, 0xc3, 0x28]);
        assert_eq!(decode_user_data(&data), None);
    }
}
