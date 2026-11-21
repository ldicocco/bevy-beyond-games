//! The application as a queryable: it answers questions about the robot
//! with what the signal layer knows, under a key of its own.
//!
//! Every signal under a tag prefix gets a key below the server's root:
//! `arm1.elbow` becomes `twin/arm1/elbow`. A query names the keys it wants,
//! with wildcards, and gets one reply per matching signal.
//!
//! As with Chapter 13's servers, the answers come from a snapshot taken in
//! `SignalSystems::Publish`, when the step is complete, and handed to the
//! server's task through a `watch` channel that keeps only the latest one.
//! The task never touches the `World`.

use std::sync::Arc;

use bevy::prelude::*;
use serde_json::json;
use tokio::sync::watch;
use twin2_io::IoRuntime;
use twin2_signals::prelude::*;
use zenoh::key_expr::KeyExpr;

/// One answer per signal: its key, and its reading as JSON.
type Snapshot = Arc<Vec<(KeyExpr<'static>, String)>>;

// ANCHOR: state_server
/// The latest snapshot of the signals under one tag prefix.
#[derive(Resource)]
pub struct StateServer {
    root: String,
    prefix: String,
    latest: watch::Sender<Snapshot>,
}

impl StateServer {
    /// Serves the signals whose tags start with `prefix` under the key
    /// `root`, from a session opened with `config`, on the I/O layer's
    /// runtime.
    pub fn start(
        runtime: &IoRuntime,
        config: zenoh::Config,
        root: &str,
        prefix: &str,
    ) -> Self {
        let (latest, snapshots) = watch::channel(Snapshot::default());
        let all = format!("{root}/**");
        runtime.0.spawn(async move {
            if let Err(error) = answer(config, &all, snapshots).await {
                warn!("state server on `{all}`: {error}");
            }
        });
        Self {
            root: root.to_string(),
            prefix: prefix.to_string(),
            latest,
        }
    }
}

async fn answer(
    config: zenoh::Config,
    all: &str,
    snapshots: watch::Receiver<Snapshot>,
) -> Result<(), zenoh::Error> {
    let session = zenoh::open(config).await?;
    let queryable = session.declare_queryable(all).await?;
    while let Ok(query) = queryable.recv_async().await {
        let snapshot = snapshots.borrow().clone();
        for (key, reading) in snapshot.iter() {
            if query.key_expr().intersects(key) {
                query.reply(key.clone(), reading.as_str()).await?;
            }
        }
    }
    Ok(())
}
// ANCHOR_END: state_server

// ANCHOR: take_snapshot
/// `Publish`: the step is complete; replace the snapshot.
pub fn take_snapshot(server: Res<StateServer>, signals: Query<(&Signal, &Reading)>) {
    let mut snapshot = Vec::new();
    for (signal, reading) in &signals {
        let Some(name) = signal.tag.strip_prefix(&server.prefix) else {
            continue;
        };
        if !reading.has_value() {
            continue;
        }
        let value = match reading.value {
            Value::Bool(b) => json!(b),
            Value::Number(x) => json!((x * 1000.0).round() / 1000.0),
        };
        let reading = json!({
            "value": value,
            "unit": signal.unit,
            "quality": reading.quality.to_string(),
        });
        let Ok(key) = KeyExpr::try_from(format!("{}/{name}", server.root)) else {
            continue;
        };
        snapshot.push((key, reading.to_string()));
    }
    snapshot.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
    server.latest.send_replace(Arc::new(snapshot));
}
// ANCHOR_END: take_snapshot

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    /// The snapshot holds the signals under the prefix that have a value,
    /// sorted by key, with numbers to three decimals.
    #[test]
    fn a_snapshot_has_one_answer_per_signal_with_a_value() {
        let (latest, snapshots) = watch::channel(Snapshot::default());
        let mut world = World::new();
        world.insert_resource(StateServer {
            root: "twin/arm1".to_string(),
            prefix: "arm1.".to_string(),
            latest,
        });
        let signal = |tag: &str| {
            let signals = crate::arm_tag_map().signals;
            signals.into_iter().find(|s| s.tag == tag).unwrap()
        };
        let reading = |value, quality| Reading {
            value,
            at_s: 1.0,
            arrived_s: 1.0,
            quality,
        };
        let stale = Quality::Uncertain(Cause::Stale);
        world.spawn((
            signal("arm1.shoulder"),
            reading(Value::Number(1.234_56), Quality::Good),
        ));
        world.spawn((signal("arm1.gripping"), reading(Value::Bool(true), stale)));
        // No value yet.
        world.spawn((signal("arm1.elbow"), Reading::none(ValueKind::Number)));
        // Another robot's signal, under another prefix.
        let quill = Signal {
            tag: "arm2.quill".to_string(),
            ..signal("arm1.quill")
        };
        world.spawn((quill, reading(Value::Number(0.1), Quality::Good)));
        world.run_system_once(take_snapshot).unwrap();

        let snapshot = snapshots.borrow().clone();
        let keys: Vec<&str> = snapshot.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, ["twin/arm1/gripping", "twin/arm1/shoulder"]);
        let answer = |i: usize| -> serde_json::Value {
            serde_json::from_str(&snapshot[i].1).unwrap()
        };
        let shoulder = answer(1);
        assert_eq!(shoulder["value"], json!(1.235));
        assert_eq!(shoulder["unit"], json!("rad"));
        assert_eq!(shoulder["quality"], json!(Quality::Good.to_string()));
        let gripping = answer(0);
        assert_eq!(gripping["value"], json!(true));
        assert_eq!(gripping["quality"], json!(stale.to_string()));
    }
}
