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
