//! ROS 2 messages as Rust types, and the wire format of `rmw_zenoh`, the
//! Zenoh middleware of ROS 2.
//!
//! The message types are plain `serde` structs whose fields follow the
//! ROS 2 interface files in order: CDR, ROS 2's encoding, has no field
//! names, so the order is the contract. `ros2-client` serializes them with
//! its own CDR code; [`to_cdr`] and [`from_cdr`] do it for the messages this
//! crate writes on Zenoh by hand.

use std::time::{SystemTime, UNIX_EPOCH};

use byteorder::LittleEndian;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

// ANCHOR: messages
/// `builtin_interfaces/msg/Time`
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Time {
    pub sec: i32,
    pub nanosec: u32,
}

/// `std_msgs/msg/Header`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Header {
    pub stamp: Time,
    pub frame_id: String,
}

/// `sensor_msgs/msg/JointState`: one entry per joint in each array, in the
/// order of `name`; an array may be empty if the robot does not report it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct JointState {
    pub header: Header,
    pub name: Vec<String>,
    pub position: Vec<f64>,
    pub velocity: Vec<f64>,
    pub effort: Vec<f64>,
}

/// `geometry_msgs/msg/Vector3`
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vector3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// `geometry_msgs/msg/Twist`: a velocity, linear in m/s and angular in
/// rad/s, in the vehicle's own frame (`x` forward, `z` up).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Twist {
    pub linear: Vector3,
    pub angular: Vector3,
}
// ANCHOR_END: messages

impl Time {
    /// The wall clock, as ROS 2 stamps messages.
    pub fn now() -> Time {
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Time {
            sec: since.as_secs() as i32,
            nanosec: since.subsec_nanos(),
        }
    }
}

// ANCHOR: ros_type
/// A ROS 2 message type: its package and name, and the REP-2016 hash of
/// its definition, as ROS 2 reports it (`ros2 topic info --verbose`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RosType {
    pub package: &'static str,
    pub name: &'static str,
    pub hash: &'static str,
}

impl RosType {
    /// The type's name on the wire: `sensor_msgs::msg::dds_::JointState_`.
    pub fn wire_name(&self) -> String {
        format!("{}::msg::dds_::{}_", self.package, self.name)
    }
}

/// The two types of this chapter, with their hashes in ROS 2 Lyrical.
pub const JOINT_STATE: RosType = RosType {
    package: "sensor_msgs",
    name: "JointState",
    hash: "RIHS01_a13ee3a330e346c9d87b5aa18d24e11690752bd33a0350f11c5882bc9179260e",
};
pub const TWIST: RosType = RosType {
    package: "geometry_msgs",
    name: "Twist",
    hash: "RIHS01_9c45bf16fe0983d80e3cfe750d6835843d265a9a6c46bd2e609fcddde6fb8d2a",
};
// ANCHOR_END: ros_type

// ANCHOR: topic_key
/// The key expression of a topic under `rmw_zenoh`: the domain, the topic's
/// name without its outer slashes, the type and its hash.
/// `0/joint_states/sensor_msgs::msg::dds_::JointState_/RIHS01_a13e...`
pub fn topic_key(domain: u32, topic: &str, ros_type: &RosType) -> String {
    let name = topic.trim_matches('/');
    format!("{domain}/{name}/{}/{}", ros_type.wire_name(), ros_type.hash)
}

/// The same with a wildcard for the hash: what a subscriber listens on, so
/// that it hears a publisher whatever its version of the type's hash.
pub fn topic_key_any_hash(domain: u32, topic: &str, ros_type: &RosType) -> String {
    let name = topic.trim_matches('/');
    format!("{domain}/{name}/{}/*", ros_type.wire_name())
}
// ANCHOR_END: topic_key

// ANCHOR: cdr
/// The encapsulation header of CDR, little-endian: the first four bytes of
/// every ROS 2 message on the wire.
pub const CDR_LE: [u8; 4] = [0x00, 0x01, 0x00, 0x00];

pub fn to_cdr<T: Serialize>(message: &T) -> Result<Vec<u8>, cdr_encoding::Error> {
    let mut bytes = CDR_LE.to_vec();
    bytes.extend(cdr_encoding::to_vec::<T, LittleEndian>(message)?);
    Ok(bytes)
}

pub fn from_cdr<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    match bytes {
        [0x00, 0x01, _, _, body @ ..] => {
            cdr_encoding::from_bytes::<T, LittleEndian>(body)
                .map(|(message, _)| message)
                .map_err(|e| e.to_string())
        }
        _ => Err("not little-endian CDR".to_string()),
    }
}
// ANCHOR_END: cdr

// ANCHOR: attachment
/// What `rmw_zenoh` attaches to every message: a sequence number, the
/// time it was sent, and the id of the publisher (its GID). A subscriber
/// on `rmw_zenoh` drops a message without it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub seq: i64,
    pub time_ns: i64,
    pub gid: [u8; 16],
}

impl Attachment {
    /// 33 bytes: both numbers little-endian, the GID's length, the GID.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(33);
        bytes.extend_from_slice(&self.seq.to_le_bytes());
        bytes.extend_from_slice(&self.time_ns.to_le_bytes());
        bytes.push(16);
        bytes.extend_from_slice(&self.gid);
        bytes
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Attachment> {
        let (seq, rest) = bytes.split_first_chunk::<8>()?;
        let (time_ns, rest) = rest.split_first_chunk::<8>()?;
        let (&16, rest) = rest.split_first()? else {
            return None;
        };
        Some(Attachment {
            seq: i64::from_le_bytes(*seq),
            time_ns: i64::from_le_bytes(*time_ns),
            gid: *rest.first_chunk::<16>()?,
        })
    }
}
// ANCHOR_END: attachment

// ANCHOR: liveliness
/// The liveliness token that makes a node visible to ROS 2's tools
/// (`ros2 node list`). `session` is the Zenoh session's id; a `/` in a
/// name becomes `%`, and `%` alone stands for an empty enclave and the
/// root namespace.
pub fn node_token(domain: u32, session: &str, node: &str) -> String {
    format!("@ros2_lv/{domain}/{session}/0/0/NN/%/%/{node}")
}

/// What an entity of a node is, in its liveliness token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entity {
    Publisher,
    Subscription,
}

/// The token of a publisher or subscription of `node`, entity number `id`
/// within it. The last chunk is its quality of service, written as a
/// difference from ROS 2's defaults: a history of 10 messages, and every
/// other setting at its default.
pub fn topic_token(
    domain: u32,
    session: &str,
    node: &str,
    id: u32,
    entity: Entity,
    topic: &str,
    ros_type: &RosType,
) -> String {
    let kind = match entity {
        Entity::Publisher => "MP",
        Entity::Subscription => "MS",
    };
    let topic = topic.replace('/', "%");
    let (wire, hash) = (ros_type.wire_name(), ros_type.hash);
    format!(
        "@ros2_lv/{domain}/{session}/0/{id}/{kind}/%/%/{node}/{topic}/{wire}/{hash}/::,10:,:,:,,"
    )
}
// ANCHOR_END: liveliness
