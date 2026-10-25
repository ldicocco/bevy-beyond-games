//! The MQTT link, the application's side: the `twin2-io` driver for one node
//! behind a broker (`rumqttc`), in `twin2-protocols` since the twin's turn
//! of Chapter 14. Its topics are `twin2_protocols::Topics`, root `plant`.

pub use twin2_protocols::Topics;
pub use twin2_protocols::node::MqttNode;
